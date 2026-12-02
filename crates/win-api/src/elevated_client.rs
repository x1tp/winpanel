pub(crate) const APPROVAL_DECLINED: &str = "Administrator approval was declined.";

use core_model::rpc::{AdminCommand, AdminEvent, AdminResponse, validate_admin_command};
use std::{
    os::windows::ffi::OsStrExt,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Security::Cryptography::*,
        Storage::FileSystem::*,
        System::{Com::*, Pipes::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::SW_HIDE},
    },
    core::{PCWSTR, w},
};

// A 64 KiB hosts file can expand to six JSON bytes per input byte.
const REQUEST_LIMIT: usize = 6 * 65_536 + 1024;
const EVENT_LIMIT: usize = 4096;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(crate) fn execute_admin_command(command: AdminCommand) -> Result<AdminResponse, String> {
    execute_admin_command_stream(command, &mut |_| {})
}

pub(crate) fn execute_admin_command_stream(
    command: AdminCommand,
    on_event: &mut dyn FnMut(AdminEvent),
) -> Result<AdminResponse, String> {
    validate_admin_command(&command)?;
    let request = serde_json::to_vec(&command).map_err(|e| e.to_string())?;
    if request.len() > REQUEST_LIMIT {
        return Err("Admin request is too large".into());
    }
    let mut nonce = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut nonce, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|e| e.to_string())?;
    let pipe_name = format!(
        r"\\.\pipe\WinPanelAdmin_{}_{:032x}",
        std::process::id(),
        u128::from_ne_bytes(nonce)
    );
    let helper = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("rcp-helper.exe");
    if !helper.is_file() {
        return Err(format!("Admin helper is missing at {}", helper.display()));
    }
    let file = helper
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let args = crate::wide(&format!("--pipe {pipe_name}"));
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let initialized =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if initialized != RPC_E_CHANGED_MODE {
        initialized.ok().map_err(|e| e.to_string())?;
    }
    let started = unsafe { ShellExecuteExW(&mut launch) };
    if initialized.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
    started.map_err(|e| {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            APPROVAL_DECLINED.into()
        } else {
            format!("Could not elevate the admin helper: {e}")
        }
    })?;
    if launch.hProcess.is_invalid() {
        return Err("Windows returned no admin helper process".into());
    }
    let helper = Handle(launch.hProcess);
    let pid = unsafe { GetProcessId(helper.0) };
    if pid == 0 {
        return Err("Could not identify the admin helper process".into());
    }
    let name = crate::wide(&pipe_name);
    let deadline = Instant::now() + Duration::from_secs(15);
    let pipe = loop {
        match unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                FILE_READ_DATA.0
                    | FILE_WRITE_DATA.0
                    | FILE_READ_ATTRIBUTES.0
                    | FILE_WRITE_ATTRIBUTES.0
                    | SYNCHRONIZE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        } {
            Ok(handle) => break Handle(handle),
            Err(e)
                if [ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY]
                    .iter()
                    .any(|code| e.code() == code.to_hresult()) => {}
            Err(e) => return Err(format!("Could not open the admin pipe: {e}")),
        }
        if unsafe { WaitForSingleObject(helper.0, 0) } == WAIT_OBJECT_0 {
            let mut code = 0;
            unsafe { GetExitCodeProcess(helper.0, &mut code) }.map_err(|e| e.to_string())?;
            return Err(format!(
                "Admin helper exited before connecting (exit code {code})"
            ));
        }
        if Instant::now() >= deadline {
            return Err("Timed out connecting to the admin helper".into());
        }
        thread::sleep(Duration::from_millis(25));
    };
    let mut server_pid = 0;
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server_pid) }.map_err(|e| e.to_string())?;
    if server_pid != pid {
        return Err("Admin pipe belongs to an unexpected process".into());
    }

    unsafe { SetNamedPipeHandleState(pipe.0, Some(&PIPE_READMODE_MESSAGE), None, None) }
        .map_err(|e| e.to_string())?;
    let mut count = 0;
    unsafe { WriteFile(pipe.0, Some(&request), Some(&mut count), None) }
        .map_err(|e| e.to_string())?;
    if count as usize != request.len() {
        return Err("Incomplete admin request".into());
    }

    let installing_updates = matches!(command, AdminCommand::InstallWindowsUpdates { .. });
    let timeout = Duration::from_secs(if installing_updates { 150 } else { 45 });
    let mut deadline = Instant::now() + timeout;
    loop {
        let mut available = 0;
        unsafe { PeekNamedPipe(pipe.0, None, 0, None, None, Some(&mut available)) }
            .map_err(|e| e.to_string())?;
        if available as usize > EVENT_LIMIT {
            return Err("Admin response is too large".into());
        }
        if available != 0 {
            let mut buffer = vec![0u8; available as usize];
            unsafe { ReadFile(pipe.0, Some(&mut buffer), Some(&mut count), None) }
                .map_err(|e| e.to_string())?;
            let event: AdminEvent =
                serde_json::from_slice(&buffer[..count as usize]).map_err(|e| e.to_string())?;
            if let AdminEvent::Done(response) = &event {
                let response = response.clone();
                on_event(event);
                return Ok(response);
            }
            if installing_updates {
                deadline = Instant::now() + timeout;
            }
            on_event(event);
        }
        if Instant::now() >= deadline {
            let message = if installing_updates {
                "Timed out waiting for Windows Update. Installation may still be running"
            } else {
                "Timed out waiting for the admin response"
            };
            return Err(message.into());
        }
        thread::sleep(Duration::from_millis(25));
    }
}
