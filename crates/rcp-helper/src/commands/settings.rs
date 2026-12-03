use super::{RegistryKey, encode_startup_approved, interface_luid, power_guid, system_directory};
use crate::wide;
use std::{
    ffi::c_void,
    fs::{self, OpenOptions},
    io::Write,
    net::Ipv4Addr,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::*,
        NetworkManagement::{IpHelper::ConvertInterfaceLuidToAlias, WiFi::*},
        Storage::FileSystem::*,
        System::{
            Com::CoTaskMemFree, Registry::*, SystemInformation::*, Threading::CREATE_NO_WINDOW,
            Time::FileTimeToSystemTime,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, PWSTR, w},
};

const ENVIRONMENT: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
const GRAPHICS: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers");
const APP_UNLOCK: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock");
const FILE_SYSTEM: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\FileSystem");
const SUDO: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo");
const TERMINAL_SERVER: PCWSTR = w!(r"SYSTEM\CurrentControlSet\Control\Terminal Server");
const UPDATE: PCWSTR = w!(r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings");
const DELIVERY: PCWSTR =
    w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\DeliveryOptimization\Config");

fn create_key(path: PCWSTR) -> Result<RegistryKey, String> {
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            path,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut key,
            None,
        )
    }
    .ok()
    .map_err(|e| e.to_string())?;
    Ok(RegistryKey(key))
}

fn set_value(
    key: &RegistryKey,
    name: PCWSTR,
    kind: REG_VALUE_TYPE,
    bytes: &[u8],
) -> Result<(), String> {
    unsafe { RegSetValueExW(key.0, name, None, kind, Some(bytes)) }
        .ok()
        .map_err(|e| e.to_string())
}

fn delete_value(key: &RegistryKey, name: PCWSTR) -> Result<(), String> {
    let status = unsafe { RegDeleteValueW(key.0, name) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok().map_err(|e| e.to_string())
}

fn set_dword(key: &RegistryKey, name: PCWSTR, value: u32) -> Result<(), String> {
    set_value(key, name, REG_DWORD, &value.to_le_bytes())
}

fn set_string(
    key: &RegistryKey,
    name: PCWSTR,
    kind: REG_VALUE_TYPE,
    value: &str,
) -> Result<(), String> {
    let bytes: Vec<_> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
    set_value(key, name, kind, &bytes)
}

pub(super) fn rename(name: &str) -> Result<(), String> {
    unsafe { SetComputerNameExW(ComputerNamePhysicalDnsHostname, PCWSTR(wide(name).as_ptr())) }
        .map_err(|e| e.to_string())
}

pub(super) fn set_system_environment(name: &str, value: Option<&str>) -> Result<(), String> {
    let key = RegistryKey::open(ENVIRONMENT, KEY_SET_VALUE)?;
    let name = wide(name);
    let name = PCWSTR(name.as_ptr());
    if let Some(value) = value {
        let expanded = value
            .split('%')
            .skip(1)
            .zip(value.split('%').skip(2))
            .step_by(2)
            .any(|(name, _)| !name.is_empty());
        set_string(
            &key,
            name,
            if expanded { REG_EXPAND_SZ } else { REG_SZ },
            value,
        )?;
    } else {
        delete_value(&key, name)?;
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

fn delete_non_reparse_by_handle(path: &Path, expect_dir: bool) -> Option<u64> {
    let file = OpenOptions::new()
        .access_mode((DELETE | FILE_READ_ATTRIBUTES).0)
        .share_mode(0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }
    if expect_dir && !metadata.is_dir() || !expect_dir && !metadata.is_file() {
        return None;
    }
    let size = if expect_dir { 0 } else { metadata.len() };
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&raw const info).cast::<c_void>(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .ok()?;
    Some(size)
}

fn clean_temp_contents(path: &Path) -> (u64, u64) {
    let mut freed = 0u64;
    let mut deleted = 0;
    // Keep the directory open without delete sharing so paths below it cannot be
    // redirected by renaming or replacing the directory while walking it.
    let Ok(directory) = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
    else {
        return (0, 0);
    };
    if !directory
        .metadata()
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
    {
        return (0, 0);
    }
    let Ok(entries) = fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            continue;
        }
        let path = entry.path();
        if metadata.is_dir() {
            let (bytes, items) = clean_temp_contents(&path);
            freed = freed.saturating_add(bytes);
            deleted += items + u64::from(delete_non_reparse_by_handle(&path, true).is_some());
        } else if metadata.is_file() {
            if let Some(bytes) = delete_non_reparse_by_handle(&path, false) {
                freed = freed.saturating_add(bytes);
                deleted += 1;
            }
        }
    }
    (freed, deleted)
}

pub(super) fn clean_windows_temp() -> Result<String, String> {
    let mut buffer = [0u16; 32768];
    let len = unsafe { GetWindowsDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("Could not locate the Windows directory".into());
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])).join("Temp");
    let (freed, deleted) = clean_temp_contents(&path);
    Ok(format!(
        "Deleted {deleted} items and freed {:.1} MB",
        freed as f64 / 1_048_576.0
    ))
}

fn run_system_command(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(system_directory()?.join(program))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let text = if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    Err(format!(
        "{program} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(text).trim()
    ))
}

pub(super) fn set_hibernate(enabled: bool) -> Result<(), String> {
    run_system_command(
        "powercfg.exe",
        &["/hibernate", if enabled { "on" } else { "off" }],
    )
}

fn is_valid_interface_alias(alias: &str) -> bool {
    !alias.is_empty()
        && alias.len() <= 256
        && alias
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
}

pub(super) fn set_static_ipv4(
    index: u32,
    address: Option<&str>,
    prefix: u8,
    gateway: Option<&str>,
) -> Result<(), String> {
    let mut alias = [0u16; 257];
    unsafe { ConvertInterfaceLuidToAlias(&interface_luid(index)?, &mut alias) }
        .ok()
        .map_err(|e| e.to_string())?;
    let end = alias
        .iter()
        .position(|unit| *unit == 0)
        .ok_or("Invalid interface alias")?;
    let alias = String::from_utf16(&alias[..end]).map_err(|e| e.to_string())?;
    if !is_valid_interface_alias(&alias) {
        return Err("Adapter name contains characters unsupported by the admin helper".into());
    }
    let name = format!("name={alias}");
    let mut args = vec!["interface", "ipv4", "set", "address", &name];
    let Some(address) = address else {
        args.push("source=dhcp");
        return run_system_command("netsh.exe", &args);
    };
    let address: Ipv4Addr = address.parse().map_err(|_| "Invalid IPv4 address")?;
    if !(1..=32).contains(&prefix) {
        return Err("IPv4 prefix length must be 1 to 32".into());
    }
    let mask = Ipv4Addr::from(u32::MAX << (32 - prefix));
    let address = format!("address={address}");
    let mask = format!("mask={mask}");
    let gateway = match gateway.map(str::trim).filter(|value| !value.is_empty()) {
        Some(address) => format!(
            "gateway={}",
            address
                .parse::<Ipv4Addr>()
                .map_err(|_| "Invalid IPv4 gateway")?
        ),
        None => "gateway=none".into(),
    };
    args.extend(["source=static", &address, &mask, &gateway]);
    run_system_command("netsh.exe", &args)
}

struct Wlan(HANDLE);

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

fn profile_xml(
    handle: &Wlan,
    guid: &windows::core::GUID,
    name: PCWSTR,
    mut flags: u32,
) -> Result<String, WIN32_ERROR> {
    let mut ptr = PWSTR::null();
    let status = WIN32_ERROR(unsafe {
        WlanGetProfile(handle.0, guid, name, None, &mut ptr, Some(&mut flags), None)
    });
    if status != ERROR_SUCCESS {
        return Err(status);
    }
    if ptr.is_null() {
        return Err(ERROR_INVALID_DATA);
    }
    let xml = unsafe { ptr.to_string() }.map_err(|_| ERROR_INVALID_DATA);
    unsafe { WlanFreeMemory(ptr.as_ptr().cast()) };
    xml
}

fn xml_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    Some(
        xml.split_once(&format!("<{tag}>"))?
            .1
            .split_once(&format!("</{tag}>"))?
            .0,
    )
}

fn decode_xml_text(mut text: &str) -> String {
    let mut result = String::new();
    while let Some((before, rest)) = text.split_once('&') {
        result.push_str(before);
        let Some((entity, after)) = rest.split_once(';') else {
            result.push('&');
            result.push_str(rest);
            return result;
        };
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            value if value.starts_with("#x") => u32::from_str_radix(&value[2..], 16)
                .ok()
                .and_then(char::from_u32),
            value if value.starts_with('#') => value[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        if let Some(decoded) = decoded {
            result.push(decoded);
        } else {
            result.push('&');
            result.push_str(entity);
            result.push(';');
        }
        text = after;
    }
    result.push_str(text);
    result
}

fn profile_names(handle: &Wlan, guid: &windows::core::GUID) -> Result<Vec<String>, String> {
    let mut list = std::ptr::null_mut();
    WIN32_ERROR(unsafe { WlanGetProfileList(handle.0, guid, None, &mut list) })
        .ok()
        .map_err(|e| e.to_string())?;
    if list.is_null() {
        return Ok(Vec::new());
    }
    let names = unsafe {
        let entries = std::slice::from_raw_parts(
            (*list).ProfileInfo.as_ptr(),
            (*list).dwNumberOfItems as usize,
        );
        let names = entries
            .iter()
            .map(|item| {
                let end = item
                    .strProfileName
                    .iter()
                    .position(|u| *u == 0)
                    .unwrap_or(item.strProfileName.len());
                String::from_utf16_lossy(&item.strProfileName[..end])
            })
            .collect();
        WlanFreeMemory(list.cast());
        names
    };
    Ok(names)
}

pub(super) fn reveal_wifi_password(interface_guid: &str, ssid: &str) -> Result<String, String> {
    let guid = power_guid(interface_guid)?;
    let mut handle = HANDLE::default();
    let mut version = 0;
    WIN32_ERROR(unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) })
        .ok()
        .map_err(|e| e.to_string())?;
    let handle = Wlan(handle);
    let no_password = || "No stored password found".to_owned();
    let mut name = ssid.to_owned();
    let raw_name = wide(&name);
    let mut xml = profile_xml(
        &handle,
        &guid,
        PCWSTR(raw_name.as_ptr()),
        WLAN_PROFILE_GET_PLAINTEXT_KEY,
    );
    if matches!(xml, Err(ERROR_NOT_FOUND | ERROR_FILE_NOT_FOUND)) {
        let matched = profile_names(&handle, &guid)?.into_iter().find(|name| {
            profile_xml(&handle, &guid, PCWSTR(wide(name).as_ptr()), 0)
                .ok()
                .and_then(|xml| {
                    xml_text(&xml, "SSID")
                        .and_then(|section| xml_text(section, "name"))
                        .map(decode_xml_text)
                })
                .as_deref()
                == Some(ssid)
        });
        let Some(matched) = matched else {
            return Ok(no_password());
        };
        name = matched;
        xml = profile_xml(
            &handle,
            &guid,
            PCWSTR(wide(&name).as_ptr()),
            WLAN_PROFILE_GET_PLAINTEXT_KEY,
        );
    }
    let xml = match xml {
        Ok(xml) => xml,
        Err(ERROR_NOT_FOUND | ERROR_FILE_NOT_FOUND) => return Ok(no_password()),
        Err(status) => return Err(status.to_hresult().message()),
    };
    let Some(key) = xml_text(&xml, "sharedKey") else {
        return Ok(no_password());
    };
    if !matches!(
        xml_text(key, "protected").map(str::trim),
        Some("false" | "0")
    ) {
        return Ok(no_password());
    }
    Ok(xml_text(key, "keyMaterial")
        .filter(|text| !text.is_empty())
        .map(decode_xml_text)
        .unwrap_or_else(no_password))
}

pub(super) fn set_hags(enabled: bool) -> Result<(), String> {
    set_dword(
        &create_key(GRAPHICS)?,
        w!("HwSchMode"),
        if enabled { 2 } else { 1 },
    )
}

pub(super) fn set_developer_options(
    developer: Option<bool>,
    long_paths: Option<bool>,
    sudo: Option<u32>,
) -> Result<(), String> {
    for (key, name, value) in [
        (
            APP_UNLOCK,
            w!("AllowDevelopmentWithoutDevLicense"),
            developer.map(u32::from),
        ),
        (
            FILE_SYSTEM,
            w!("LongPathsEnabled"),
            long_paths.map(u32::from),
        ),
        (SUDO, w!("Enabled"), sudo),
    ] {
        if let Some(value) = value {
            set_dword(&create_key(key)?, name, value)?;
        }
    }
    Ok(())
}

pub(super) fn set_remote_desktop(enabled: bool) -> Result<(), String> {
    let version = RegistryKey::open(
        w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
        KEY_READ,
    )?;
    let mut edition = [0u16; 128];
    let mut size = (edition.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            version.0,
            PCWSTR::null(),
            w!("EditionID"),
            RRF_RT_REG_SZ,
            None,
            Some(edition.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .map_err(|e| e.to_string())?;
    if String::from_utf16_lossy(&edition).starts_with("Core") {
        return Err("Remote Desktop hosting is unavailable on Windows Home".into());
    }
    set_dword(
        &RegistryKey::open(TERMINAL_SERVER, KEY_SET_VALUE)?,
        w!("fDenyTSConnections"),
        (!enabled).into(),
    )
}

pub(super) fn write_hosts(content: &str) -> Result<(), String> {
    let directory = system_directory()?.join(r"drivers\etc");
    let hosts = directory.join("hosts");
    let mut temp = None;
    for index in 0..100 {
        let candidate = directory.join(format!("hosts.rcp.{}.{}.tmp", std::process::id(), index));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                temp = Some((candidate, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    let (path, mut file) = temp.ok_or("Could not create a temporary hosts file")?;
    let written = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = written.map_err(|e| e.to_string()).and_then(|_| {
        let target: Vec<_> = hosts.as_os_str().encode_wide().chain([0]).collect();
        let replacement: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            ReplaceFileW(
                PCWSTR(target.as_ptr()),
                PCWSTR(replacement.as_ptr()),
                PCWSTR::null(),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            )
        }
        .map_err(|e| e.to_string())
    });
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn pause_expiry(days: u32) -> Result<String, String> {
    let now = unsafe { GetSystemTimeAsFileTime() };
    let ticks = (u64::from(now.dwHighDateTime) << 32) | u64::from(now.dwLowDateTime);
    let expiry = ticks + u64::from(days) * 864_000_000_000;
    let mut date = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(
            &FILETIME {
                dwHighDateTime: (expiry >> 32) as u32,
                dwLowDateTime: expiry as u32,
            },
            &mut date,
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        date.wYear, date.wMonth, date.wDay, date.wHour, date.wMinute, date.wSecond
    ))
}

pub(super) fn set_update_policy(
    start: Option<u32>,
    end: Option<u32>,
    pause: Option<u32>,
    p2p: Option<bool>,
) -> Result<(), String> {
    if start.is_some() || end.is_some() || pause.is_some() {
        let key = create_key(UPDATE)?;
        for (name, value) in [(w!("ActiveHoursStart"), start), (w!("ActiveHoursEnd"), end)] {
            if let Some(value) = value {
                set_dword(&key, name, value)?;
            }
        }
        match pause {
            Some(0) => delete_value(&key, w!("PauseUpdatesExpiryTime"))?,
            Some(days) => set_string(
                &key,
                w!("PauseUpdatesExpiryTime"),
                REG_SZ,
                &pause_expiry(days)?,
            )?,
            None => (),
        }
    }
    if let Some(enabled) = p2p {
        set_dword(&create_key(DELIVERY)?, w!("DODownloadMode"), enabled.into())?;
    }
    Ok(())
}

pub(super) fn update_common_startup(name: &str, enabled: Option<bool>) -> Result<(), String> {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':'])
        || name.chars().any(char::is_control)
        || name.eq_ignore_ascii_case("desktop.ini")
    {
        return Err("Invalid startup file name".into());
    }
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_CommonStartup, KF_FLAG_DEFAULT, None) }
        .map_err(|e| e.to_string())?;
    let folder = unsafe { raw.to_string() }.map_err(|e| e.to_string());
    unsafe { CoTaskMemFree(Some(raw.as_ptr().cast())) };
    let file = PathBuf::from(folder?).join(name);
    if !fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
        return Err("Startup file no longer exists".into());
    }
    const APPROVAL: PCWSTR =
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder");
    let value = wide(name);
    let value = PCWSTR(value.as_ptr());
    if let Some(enabled) = enabled {
        set_value(
            &create_key(APPROVAL)?,
            value,
            REG_BINARY,
            &encode_startup_approved(enabled),
        )
    } else {
        fs::remove_file(file).map_err(|e| e.to_string())?;
        if let Ok(key) = RegistryKey::open(APPROVAL, KEY_SET_VALUE | KEY_WOW64_64KEY) {
            delete_value(&key, value)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_temp_contents_deletes_nested_files_by_handle() {
        let root = std::env::temp_dir().join(format!(
            "winpanel_clean_temp_test_{}",
            std::process::id()
        ));
        let nested = root.join("sub");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&nested).expect("create temp test dir");
        fs::write(root.join("a.tmp"), b"hello").expect("write root file");
        fs::write(nested.join("b.tmp"), b"world!").expect("write nested file");

        let (freed, deleted) = clean_temp_contents(&root);
        assert_eq!(freed, 11);
        assert_eq!(deleted, 3);
        assert!(!root.join("a.tmp").exists());
        assert!(!nested.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn interface_alias_allowlist_blocks_netsh_delimiters() {
        assert!(is_valid_interface_alias("Ethernet"));
        assert!(is_valid_interface_alias("Wi-Fi (2)"));
        assert!(!is_valid_interface_alias(""));
        assert!(!is_valid_interface_alias("Ethernet source=dhcp"));
        assert!(!is_valid_interface_alias("Wi-Fi\"bad"));
    }
}
