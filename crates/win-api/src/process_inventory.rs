use core_model::streamline::{ProcessGroupKind as Group, ProcessInventory, RunningProcessItem};
use std::collections::HashSet;
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES, HANDLE, HWND, LPARAM},
        System::{
            Diagnostics::ToolHelp::*,
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::*,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PWSTR},
};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

unsafe extern "system" fn window_pid(window: HWND, state: LPARAM) -> BOOL {
    if unsafe { IsWindowVisible(window) }.as_bool() && unsafe { GetWindowTextLengthW(window) } > 0 {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        if pid != 0 {
            unsafe { &mut *(state.0 as *mut HashSet<u32>) }.insert(pid);
        }
    }
    true.into()
}

fn process_info(pid: u32, path: &mut [u16]) -> (String, Option<f32>) {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (String::new(), None);
    };
    let handle = Handle(handle);
    let mut len = path.len() as u32;
    let exe_path = unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
    }
    .map(|()| crate::decode_wide(&path[..len as usize]))
    .unwrap_or_default();
    let usage = |handle: HANDLE| {
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: size,
            ..Default::default()
        };
        unsafe {
            GetProcessMemoryInfo(
                handle,
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            )
        }
        .ok()
        .map(|()| counters.PrivateUsage as f32 / (1024.0 * 1024.0))
    };
    let memory = usage(handle.0).or_else(|| {
        let handle = Handle(
            unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                    false,
                    pid,
                )
            }
            .ok()?,
        );
        usage(handle.0)
    });
    (exe_path, memory)
}

fn normalized(path: &str) -> String {
    path.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_lowercase()
}

fn basename(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

pub(crate) fn get() -> Result<ProcessInventory, String> {
    let mut ram = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut ram) }.map_err(|error| error.to_string())?;
    let mut inventory = ProcessInventory {
        total_ram_gb: ram.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0),
        ..Default::default()
    };
    let mut visible = HashSet::<u32>::new();
    let _ = unsafe {
        EnumWindows(
            Some(window_pid),
            LPARAM((&mut visible as *mut HashSet<u32>) as isize),
        )
    };
    let mut services = crate::services::active_service_names()?;
    let startup = crate::apps::list_startup_entries().unwrap_or_default();
    let startup: Vec<_> = startup
        .iter()
        .filter(|entry| entry.enabled)
        .filter_map(|entry| {
            let target = entry.target_path.clone().or_else(|| {
                core_model::parse_uninstall_command(&entry.command)
                    .ok()
                    .map(|(exe, _)| exe)
            })?;
            Some((normalized(&target), entry))
        })
        .collect();
    let system_root = std::env::var("SystemRoot")
        .ok()
        .map(|root| format!("{}\\", normalized(&root)));

    let snapshot = Handle(
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .map_err(|error| format!("Creating process snapshot: {error}"))?,
    );
    let mut row = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot.0, &mut row) }
        .map_err(|error| format!("Reading process snapshot: {error}"))?;
    let mut path_buffer = vec![0; 32_768];
    loop {
        let pid = row.th32ProcessID;
        let name = crate::decode_wide(&row.szExeFile);
        let name_lower = name.to_ascii_lowercase();
        let (exe_path, private_mb) = process_info(pid, &mut path_buffer);
        let normalized_path = normalized(&exe_path);
        let startup_match = startup
            .iter()
            .find(|(path, _)| *path == normalized_path)
            .or_else(|| {
                startup
                    .iter()
                    .find(|(path, _)| basename(path) == name_lower)
            });
        let hosted_services = services.remove(&pid).unwrap_or_default();
        let svchost = name_lower == "svchost.exe";
        inventory.svchost_count += usize::from(svchost);
        let core_name = matches!(
            name_lower.as_str(),
            "secure system"
                | "registry"
                | "memory compression"
                | "smss.exe"
                | "csrss.exe"
                | "wininit.exe"
                | "services.exe"
                | "lsass.exe"
                | "winlogon.exe"
                | "lsaiso.exe"
                | "dwm.exe"
                | "fontdrvhost.exe"
        );
        let trusted_path = normalized_path.is_empty()
            || system_root
                .as_ref()
                .is_some_and(|root| normalized_path.starts_with(root));
        let group = if pid == 0 || name_lower == "system" || (core_name && trusted_path) {
            Group::WindowsCore
        } else if svchost || !hosted_services.is_empty() {
            Group::WindowsServices
        } else if visible.contains(&pid) {
            Group::ActiveApps
        } else {
            Group::BackgroundStartup
        };
        let group_total = match group {
            Group::WindowsCore => &mut inventory.core_private_mb,
            Group::WindowsServices => &mut inventory.services_private_mb,
            Group::ActiveApps => &mut inventory.active_apps_private_mb,
            Group::BackgroundStartup => &mut inventory.background_private_mb,
        };
        *group_total += private_mb.unwrap_or_default();
        inventory.items.push(RunningProcessItem {
            pid,
            display_label: name.clone(),
            name,
            exe_path,
            private_mb,
            group,
            hosted_services,
            matched_startup_id: startup_match.map(|(_, entry)| entry.id.clone()),
            matched_startup_name: startup_match.map(|(_, entry)| entry.name.clone()),
            is_protected_core: group == Group::WindowsCore,
        });
        match unsafe { Process32NextW(snapshot.0, &mut row) } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => break,
            Err(error) => return Err(format!("Reading process snapshot: {error}")),
        }
    }
    inventory.total_processes = inventory.items.len();
    inventory.items.sort_by(|a, b| {
        b.private_mb
            .partial_cmp(&a.private_mb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.pid.cmp(&b.pid))
    });
    Ok(inventory)
}
