use crate::{decode_wide, personalize, reg::Key, services, wide};
use core_model::{DriveInfo, EditionInfo, EnvVarEntry, SystemSummary};
use windows::{
    Win32::System::{
        Diagnostics::Debug::{
            GetThreadErrorMode, SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE,
        },
        Registry::*,
        SystemInformation::*,
        WindowsProgramming::{GetComputerNameW, GetUserNameW},
    },
    Win32::{
        Foundation::{LPARAM, WPARAM},
        Storage::FileSystem::*,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
        UI::WindowsAndMessaging::*,
    },
    core::{Error, PCWSTR, PWSTR, w},
};

const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

pub(crate) fn build_number() -> Result<u32, String> {
    Key::open(HKEY_LOCAL_MACHINE, VERSION, KEY_READ)?
        .string("CurrentBuildNumber")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "CurrentBuildNumber is unavailable".into())
}

pub(crate) fn get_system_summary() -> Result<SystemSummary, String> {
    let mut computer = [0u16; 256];
    let mut user = [0u16; 257];
    let mut computer_len = computer.len() as u32;
    let mut user_len = user.len() as u32;
    let mut info = SYSTEM_INFO::default();
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        GetComputerNameW(Some(PWSTR(computer.as_mut_ptr())), &mut computer_len)
            .map_err(|e| e.to_string())?;
        GetUserNameW(Some(PWSTR(user.as_mut_ptr())), &mut user_len).map_err(|e| e.to_string())?;
        GetSystemInfo(&mut info);
        GlobalMemoryStatusEx(&mut memory).map_err(|e| e.to_string())?;
    }
    let version = Key::open(HKEY_LOCAL_MACHINE, VERSION, KEY_READ)?;
    let edition_id = version.string("EditionID").unwrap_or_default();
    let build_number = build_number()?;
    let (apps_use_light_theme, system_uses_light_theme, _) = personalize::theme();
    let tamper = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows Defender\Features",
        KEY_READ,
    )
    .ok()
    .and_then(|key| key.dword("TamperProtection"));
    Ok(SystemSummary {
        computer_name: decode_wide(&computer[..computer_len as usize]),
        user_name: decode_wide(&user[..user_len as usize]),
        cpu_name: Key::open(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            KEY_READ,
        )?
        .string("ProcessorNameString")
        .unwrap_or_default()
        .trim()
        .into(),
        logical_cores: info.dwNumberOfProcessors,
        total_ram_mb: memory.ullTotalPhys / (1024 * 1024),
        used_ram_mb: memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys) / (1024 * 1024),
        uptime_seconds: unsafe { GetTickCount64() / 1000 },
        apps_use_light_theme,
        system_uses_light_theme,
        edition: EditionInfo {
            is_home: edition_id.starts_with("Core"),
            edition_id,
            product_name: version.string("ProductName").unwrap_or_default(),
            display_version: version.string("DisplayVersion").unwrap_or_default(),
            build_number,
            ubr: version.dword("UBR").unwrap_or(0),
            is_24h2_or_newer: build_number >= 26100,
            ucpd_active: services::is_running("UCPD"),
            defender_tamper_protected: tamper.map(|value| value & 1 != 0),
        },
    })
}

pub(crate) fn list_drives() -> Result<Vec<DriveInfo>, String> {
    struct RestoreThreadMode(THREAD_ERROR_MODE);
    impl Drop for RestoreThreadMode {
        fn drop(&mut self) {
            let _ = unsafe { SetThreadErrorMode(self.0, None) };
        }
    }
    let mut previous = THREAD_ERROR_MODE::default();
    unsafe {
        SetThreadErrorMode(
            THREAD_ERROR_MODE(GetThreadErrorMode()) | SEM_FAILCRITICALERRORS,
            Some(&mut previous),
        )
    }
    .map_err(|e| e.to_string())?;
    let _mode = RestoreThreadMode(previous);
    let mut roots = Vec::new();
    loop {
        let size = unsafe { GetLogicalDriveStringsW(Some(&mut roots)) } as usize;
        if size == 0 {
            return Err(Error::from_thread().to_string());
        }
        if size < roots.len() {
            roots.truncate(size);
            break;
        }
        roots.resize(size + 1, 0);
    }
    const GIB: f64 = 1_073_741_824.0;
    let mut drives = Vec::new();
    for root in roots.split(|&ch| ch == 0).filter(|root| !root.is_empty()) {
        let root = decode_wide(root);
        let path = wide(&root);
        let path = PCWSTR(path.as_ptr());
        if !matches!(
            unsafe { GetDriveTypeW(path) },
            DRIVE_FIXED | DRIVE_REMOVABLE
        ) {
            continue;
        }
        let (mut total, mut free) = (0, 0);
        if unsafe { GetDiskFreeSpaceExW(path, None, Some(&mut total), Some(&mut free)) }.is_err() {
            continue;
        }
        let (mut label, mut file_system) = ([0u16; 261], [0u16; 261]);
        let metadata = unsafe {
            GetVolumeInformationW(
                path,
                Some(&mut label),
                None,
                None,
                None,
                Some(&mut file_system),
            )
        };
        drives.push(DriveInfo {
            root,
            label: if metadata.is_ok() {
                decode_wide(&label)
            } else {
                String::new()
            },
            file_system: if metadata.is_ok() {
                decode_wide(&file_system)
            } else {
                String::new()
            },
            total_gb: total as f64 / GIB,
            free_gb: free as f64 / GIB,
        });
    }
    Ok(drives)
}

const ENVIRONMENT: &str = "Environment";

pub(crate) fn list_user_env_vars() -> Result<Vec<EnvVarEntry>, String> {
    list_env_vars(HKEY_CURRENT_USER, ENVIRONMENT)
}

pub(crate) fn list_system_env_vars() -> Result<Vec<EnvVarEntry>, String> {
    list_env_vars(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    )
}

fn list_env_vars(root: HKEY, path: &str) -> Result<Vec<EnvVarEntry>, String> {
    let Some(key) = Key::open_optional(root, path, KEY_READ)? else {
        return Ok(Vec::new());
    };
    Ok(key
        .value_names()?
        .into_iter()
        .filter_map(|name| {
            let value = key.string(&name)?;
            Some(EnvVarEntry { name, value })
        })
        .collect())
}

pub(crate) fn set_user_env_var(name: &str, value: Option<&str>) -> Result<(), String> {
    if name.is_empty() || name.contains(['=', '\0']) {
        return Err("Invalid environment variable name".into());
    }
    if let Some(value) = value {
        let mut segments = value.split('%').skip(1);
        let has_reference = std::iter::from_fn(|| {
            let name = segments.next()?;
            segments.next()?;
            Some(name)
        })
        .any(|name| !name.is_empty());
        let kind = if has_reference { REG_EXPAND_SZ } else { REG_SZ };
        Key::create(HKEY_CURRENT_USER, ENVIRONMENT)?.set_typed_string(name, value, kind)?;
    } else if let Some(key) = Key::open_optional(HKEY_CURRENT_USER, ENVIRONMENT, KEY_SET_VALUE)? {
        key.delete_value_if_present(name)?;
    }
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    Ok(())
}

pub(crate) fn list_credentials() -> Result<Vec<core_model::CredentialEntry>, String> {
    use windows::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};
    let mut count = 0;
    let mut raw = std::ptr::null_mut();
    if let Err(error) = unsafe { CredEnumerateW(PCWSTR::null(), None, &mut count, &mut raw) } {
        if error.code() == ERROR_NOT_FOUND.to_hresult() {
            return Ok(Vec::new());
        }
        return Err(error.to_string());
    }
    struct Credentials(*mut *mut CREDENTIALW);
    impl Drop for Credentials {
        fn drop(&mut self) {
            unsafe { CredFree(self.0.cast()) };
        }
    }
    let buffer = Credentials(raw);
    if buffer.0.is_null() || count == 0 {
        return Ok(Vec::new());
    }
    Ok(
        unsafe { std::slice::from_raw_parts(buffer.0, count as usize) }
            .iter()
            .filter_map(|ptr| {
                let cred = unsafe { ptr.as_ref() }?;
                let read = |value: PWSTR| {
                    if value.is_null() {
                        String::new()
                    } else {
                        unsafe { value.to_string() }.unwrap_or_default()
                    }
                };
                Some(core_model::CredentialEntry {
                    target_name: read(cred.TargetName),
                    user_name: read(cred.UserName),
                    kind: match cred.Type {
                        CRED_TYPE_GENERIC => "Generic",
                        CRED_TYPE_DOMAIN_PASSWORD => "Domain password",
                        CRED_TYPE_DOMAIN_CERTIFICATE => "Domain certificate",
                        CRED_TYPE_DOMAIN_VISIBLE_PASSWORD => "Domain visible password",
                        CRED_TYPE_GENERIC_CERTIFICATE => "Generic certificate",
                        CRED_TYPE_DOMAIN_EXTENDED => "Domain extended",
                        _ => "Unknown",
                    }
                    .into(),
                    persistence: match cred.Persist {
                        CRED_PERSIST_SESSION => "Session",
                        CRED_PERSIST_LOCAL_MACHINE => "Local machine",
                        CRED_PERSIST_ENTERPRISE => "Enterprise",
                        _ => "Unknown",
                    }
                    .into(),
                })
            })
            .collect(),
    )
}

pub(crate) fn delete_credential(target: &str) -> Result<(), String> {
    use windows::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};
    if target.is_empty() || target.contains('\0') {
        return Err("Invalid credential target".into());
    }
    // Credential Manager permits the same target under different credential types.
    let matches: Vec<_> = list_credentials()?
        .into_iter()
        .filter(|entry| entry.target_name.eq_ignore_ascii_case(target))
        .collect();
    if matches.len() > 1 {
        return Err("Multiple credential types share this target".into());
    }
    let target = wide(target);
    for kind in [
        CRED_TYPE_GENERIC,
        CRED_TYPE_DOMAIN_PASSWORD,
        CRED_TYPE_DOMAIN_CERTIFICATE,
        CRED_TYPE_DOMAIN_VISIBLE_PASSWORD,
        CRED_TYPE_GENERIC_CERTIFICATE,
        CRED_TYPE_DOMAIN_EXTENDED,
    ] {
        match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), kind, None) } {
            Ok(()) => return Ok(()),
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("Credential target was not found".into())
}
