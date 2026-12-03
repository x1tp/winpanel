// The implement macro expects a windows_core crate path. Re-export the existing bindings.
extern crate self as windows_core;
pub use windows::core::{
    AsImpl, ComObject, ComObjectInner, ComObjectInterface, Compose, ComposeBase, GUID, HRESULT,
    IInspectable, IInspectable_Vtbl, IUnknown, IUnknownImpl, Interface, InterfaceRef,
    StaticComObject, imp,
};

mod commands;

use core_model::rpc::{AdminCommand, AdminEvent, AdminResponse, validate_admin_command};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        Storage::FileSystem::*,
        System::{LibraryLoader::*, Pipes::*, Threading::*},
    },
    core::{PCWSTR, PWSTR},
};

const PREFIX: &str = r"\\.\pipe\WinPanelAdmin_";
// Match the client limit, including worst-case JSON escaping of a hosts file.
const REQUEST_LIMIT: usize = 6 * 65_536 + 1024;
const LIMIT: usize = 4096;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn caller_sid(process: &Handle) -> windows::core::Result<String> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(process.0, TOKEN_QUERY, &mut token)?;
    }
    let token = Handle(token);
    let mut bytes = 0;
    unsafe {
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut bytes);
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        )?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut string = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut string)?;
        let value = string.to_string();
        let _ = LocalFree(Some(HLOCAL(string.as_ptr().cast())));
        Ok(value?)
    }
}

fn caller_image_path(process: &Handle) -> windows::core::Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )?;
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len as usize])))
}

fn canonical_paths_match(expected: &Path, actual: &Path) -> bool {
    let (Ok(expected), Ok(actual)) = (std::fs::canonicalize(expected), std::fs::canonicalize(actual))
    else {
        return false;
    };
    expected
        .to_string_lossy()
        .eq_ignore_ascii_case(&actual.to_string_lossy())
}

fn verify_caller_image(process: &Handle) -> Result<(), String> {
    let helper_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let expected = helper_exe.with_file_name("rcp-app.exe");
    let actual = caller_image_path(process).map_err(|e| e.to_string())?;
    if !canonical_paths_match(&expected, &actual) {
        return Err("Admin helper may only be invoked by WinPanel".into());
    }
    Ok(())
}

fn create_pipe(name: &str, sid: &str) -> windows::core::Result<Handle> {
    // The caller gets data and attribute access, READ_CONTROL, and synchronization. The owner-rights ACE
    // removes the owner's implicit permission to rewrite the DACL.
    let sddl = wide(&format!(
        "D:P(A;;GA;;;BA)(A;;0x12019B;;;{sid})(A;;0x12019B;;;OW)S:(ML;;NW;;;ME)"
    ));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            ..Default::default()
        };
        let pipe = CreateNamedPipeW(
            PCWSTR(wide(name).as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            LIMIT as u32,
            REQUEST_LIMIT as u32,
            0,
            Some(&attributes),
        );
        let result = if pipe.is_invalid() {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(Handle(pipe))
        };
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

fn connect(pipe: &Handle, caller_pid: u32) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let code = unsafe { ConnectNamedPipe(pipe.0, None) }
            .err()
            .map(|e| e.code());
        if code == Some(ERROR_PIPE_CONNECTED.to_hresult()) {
            let mut pid = 0;
            let connected = unsafe { GetNamedPipeClientProcessId(pipe.0, &mut pid) };
            if connected.is_ok() && pid == caller_pid {
                return Ok(());
            }
            unsafe { DisconnectNamedPipe(pipe.0) }.map_err(|e| e.to_string())?;
        } else if code == Some(ERROR_NO_DATA.to_hresult()) {
            unsafe { DisconnectNamedPipe(pipe.0) }.map_err(|e| e.to_string())?;
        } else if code.is_some() && code != Some(ERROR_PIPE_LISTENING.to_hresult()) {
            return Err(format!("Could not accept the pipe client ({code:?})"));
        }
        if Instant::now() >= deadline {
            return Err("Timed out waiting for the admin client".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn request(pipe: &Handle) -> Result<AdminCommand, String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut data = vec![0u8; REQUEST_LIMIT];
    loop {
        let mut count = 0;
        match unsafe { ReadFile(pipe.0, Some(&mut data), Some(&mut count), None) } {
            Ok(()) => {
                return serde_json::from_slice(&data[..count as usize])
                    .map_err(|e| format!("Invalid admin request: {e}"));
            }
            Err(e) if e.code() == ERROR_NO_DATA.to_hresult() => (),
            Err(e) => return Err(e.to_string()),
        }
        if Instant::now() >= deadline {
            return Err("Timed out reading the admin request".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn write_event(pipe: &Handle, event: &AdminEvent) -> Result<(), String> {
    let data = serde_json::to_vec(event).map_err(|e| e.to_string())?;
    if data.len() > LIMIT {
        return Err("Admin event exceeds the frame limit".into());
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut count = 0;
        unsafe { WriteFile(pipe.0, Some(&data), Some(&mut count), None) }
            .map_err(|e| e.to_string())?;
        if count as usize == data.len() {
            return Ok(());
        }
        if count != 0 || Instant::now() >= deadline {
            return Err("Incomplete admin event".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let flag = args.next();
    let name = args.next();
    let name = name
        .as_deref()
        .filter(|_| flag.as_deref() == Some("--pipe") && args.next().is_none())
        .ok_or("Expected --pipe <pipe_name>")?;
    let (pid, nonce) = name
        .strip_prefix(PREFIX)
        .and_then(|suffix| suffix.split_once('_'))
        .ok_or("Invalid pipe name")?;
    if nonce.len() != 32
        || !nonce.bytes().all(|b| b.is_ascii_hexdigit())
        || pid.is_empty()
        || !pid.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("Invalid pipe name".into());
    }
    let pid = pid
        .parse::<u32>()
        .map_err(|_| "Invalid caller process ID")?;
    let caller = Handle(
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
            .map_err(|e| e.to_string())?,
    );
    verify_caller_image(&caller)?;
    let sid = caller_sid(&caller).map_err(|e| e.to_string())?;
    let pipe = create_pipe(name, &sid).map_err(|e| e.to_string())?;
    connect(&pipe, pid)?;
    let result = request(&pipe).and_then(|cmd| {
        validate_admin_command(&cmd)?;
        commands::execute(cmd, &mut |event| {
            // A slow or disconnected client must not interrupt a Windows Update job.
            let _ = write_event(&pipe, &event);
        })
    });
    let mut response = result.unwrap_or_else(|message| AdminResponse {
        ok: false,
        message,
        reboot_required: false,
    });
    response.message = response.message.chars().take(512).collect();
    write_event(&pipe, &AdminEvent::Done(response))?;
    // Keep the server open until the client reads and closes its handle.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if unsafe { PeekNamedPipe(pipe.0, None, 0, None, None, None) }.is_err() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn main() {
    if let Err(error) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } {
        eprintln!("Could not restrict DLL search: {error}");
        std::process::exit(1);
    }
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_sddl_allows_client_open_and_roundtrip() {
        let pid = std::process::id();
        let process = Handle(
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                .expect("open test process"),
        );
        let sid = caller_sid(&process).expect("current user SID");
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("{PREFIX}{pid}_{nonce:032x}");
        let (ready, wait) = std::sync::mpsc::channel();
        let server_name = name.clone();
        let server = thread::spawn(move || {
            let pipe = create_pipe(&server_name, &sid).expect("create server pipe");
            ready.send(()).unwrap();
            connect(&pipe, pid).expect("accept expected client");
            let command = request(&pipe).expect("read Ping");
            assert_eq!(command, AdminCommand::Ping);
            let response = commands::execute(command, &mut |event| panic!("Unexpected {event:?}"))
                .expect("execute Ping");
            write_event(&pipe, &AdminEvent::Done(response)).expect("write Pong");
            unsafe { FlushFileBuffers(pipe.0) }.expect("flush Pong");
        });
        wait.recv().expect("wait for server pipe");
        let client = Handle(
            unsafe {
                CreateFileW(
                    PCWSTR(wide(&name).as_ptr()),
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
            }
            .expect("open client pipe"),
        );
        unsafe { SetNamedPipeHandleState(client.0, Some(&PIPE_READMODE_MESSAGE), None, None) }
            .expect("enable message reads");
        let mut server_pid = 0;
        unsafe { GetNamedPipeServerProcessId(client.0, &mut server_pid) }
            .expect("query server PID");
        assert_eq!(server_pid, pid);
        let data = serde_json::to_vec(&AdminCommand::Ping).unwrap();
        let mut written = 0;
        unsafe { WriteFile(client.0, Some(&data), Some(&mut written), None) }.expect("write Ping");
        assert_eq!(written as usize, data.len());
        let mut buffer = [0; LIMIT];
        let mut read = 0;
        unsafe { ReadFile(client.0, Some(&mut buffer), Some(&mut read), None) }.expect("read Pong");
        let response: AdminEvent = serde_json::from_slice(&buffer[..read as usize]).unwrap();
        assert_eq!(
            response,
            AdminEvent::Done(AdminResponse {
                ok: true,
                message: "Pong".into(),
                reboot_required: false,
            })
        );
        server.join().expect("server completed");
    }

    #[test]
    fn verify_caller_image_rejects_non_app_process() {
        let pid = std::process::id();
        let process = Handle(
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                .expect("open test process"),
        );
        assert!(verify_caller_image(&process).is_err());
    }

    #[test]
    fn canonical_paths_match_is_case_insensitive() {
        let current = std::env::current_exe().expect("current exe");
        let upper = PathBuf::from(current.to_string_lossy().to_uppercase());
        assert!(canonical_paths_match(&current, &upper));
        assert!(!canonical_paths_match(
            &current,
            &current.with_file_name("nonexistent-caller.exe")
        ));
    }
}
