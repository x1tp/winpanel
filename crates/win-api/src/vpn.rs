use crate::decode_wide;
use core_model::VpnEntryInfo;
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_INVALID_HANDLE, WIN32_ERROR},
        NetworkManagement::Rras::*,
        System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW},
    },
    core::PCWSTR,
};

const BUFFER_TOO_SMALL: u32 = 603;

fn enumerate<T: Default + Clone>(
    mut entries: Vec<T>,
    set_size: impl Fn(&mut T),
    call: impl Fn(*mut T, &mut u32, &mut u32) -> u32,
) -> Result<Vec<T>, String> {
    for _ in 0..4 {
        set_size(&mut entries[0]);
        let mut bytes = (entries.len() * size_of::<T>()) as u32;
        let mut count = 0;
        let result = call(entries.as_mut_ptr(), &mut bytes, &mut count);
        if result != BUFFER_TOO_SMALL {
            WIN32_ERROR(result).ok().map_err(|e| e.to_string())?;
            entries.truncate(count as usize);
            return Ok(entries);
        }
        let required = (bytes as usize).div_ceil(size_of::<T>());
        if required <= entries.len() {
            break;
        }
        entries.resize(required, T::default());
    }
    Err("RAS entries changed during enumeration".into())
}

fn connections() -> Result<Vec<RASCONNW>, String> {
    enumerate(
        vec![RASCONNW::default()],
        |entry| entry.dwSize = size_of::<RASCONNW>() as u32,
        |entries, bytes, count| unsafe { RasEnumConnectionsW(Some(entries), bytes, count) },
    )
}

fn profiles() -> Result<Vec<(VpnEntryInfo, String)>, String> {
    let entries = enumerate(
        vec![RASENTRYNAMEW::default()],
        |entry| entry.dwSize = size_of::<RASENTRYNAMEW>() as u32,
        |entries, bytes, count| unsafe {
            RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(entries), bytes, count)
        },
    )?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let connected = connections()?;
    let mut profiles = Vec::new();
    for entry in entries {
        let mut properties = vec![RASENTRYW::default()];
        let mut bytes = size_of::<RASENTRYW>() as u32;
        properties[0].dwSize = size_of::<RASENTRYW>() as u32;
        let mut result = unsafe {
            RasGetEntryPropertiesW(
                PCWSTR(entry.szPhonebookPath.as_ptr()),
                PCWSTR(entry.szEntryName.as_ptr()),
                Some(properties.as_mut_ptr()),
                &mut bytes,
                None,
                None,
            )
        };
        if result == BUFFER_TOO_SMALL {
            properties.resize(
                (bytes as usize).div_ceil(size_of::<RASENTRYW>()),
                RASENTRYW::default(),
            );
            properties[0].dwSize = size_of::<RASENTRYW>() as u32;
            result = unsafe {
                RasGetEntryPropertiesW(
                    PCWSTR(entry.szPhonebookPath.as_ptr()),
                    PCWSTR(entry.szEntryName.as_ptr()),
                    Some(properties.as_mut_ptr()),
                    &mut bytes,
                    None,
                    None,
                )
            };
        }
        if result != 0 || properties[0].dwType != RASET_Vpn {
            continue;
        }
        let name = decode_wide(&entry.szEntryName);
        let phonebook = decode_wide(&entry.szPhonebookPath);
        let connected = connected.iter().any(|conn| {
            same_profile(conn, &name, &phonebook) && {
                let mut status = RASCONNSTATUSW {
                    dwSize: size_of::<RASCONNSTATUSW>() as u32,
                    ..Default::default()
                };
                (unsafe { RasGetConnectStatusW(conn.hrasconn, &mut status) }) == 0
                    && status.rasconnstate == RASCS_Connected
            }
        });
        // Packed RAS members need an aligned local copy before borrowing.
        let server = properties[0].szLocalPhoneNumber;
        profiles.push((
            VpnEntryInfo {
                name,
                connected,
                server: decode_wide(&server),
            },
            phonebook,
        ));
    }
    Ok(profiles)
}

fn same_profile(conn: &RASCONNW, name: &str, phonebook: &str) -> bool {
    let entry = conn.szEntryName;
    let path = conn.szPhonebook;
    decode_wide(&entry).eq_ignore_ascii_case(name)
        && decode_wide(&path).eq_ignore_ascii_case(phonebook)
}

pub(crate) fn list_vpn_entries() -> Result<Vec<VpnEntryInfo>, String> {
    Ok(profiles()?.into_iter().map(|(entry, _)| entry).collect())
}

fn profile(name: &str) -> Result<(VpnEntryInfo, String), String> {
    if name.is_empty() || name.starts_with('/') || name.contains(['\0', '"']) {
        return Err("Invalid VPN name".into());
    }
    let mut entries = profiles()?
        .into_iter()
        .filter(|(entry, _)| entry.name.eq_ignore_ascii_case(name));
    let profile = entries.next().ok_or("VPN profile was not found")?;
    if entries.next().is_some() {
        return Err("Multiple VPN profiles share this name".into());
    }
    Ok(profile)
}

pub(crate) fn connect_vpn(name: &str) -> Result<String, String> {
    let (entry, phonebook) = profile(name)?;
    if entry.connected {
        return Ok(format!("{} is already connected", entry.name));
    }
    let mut buffer = [0; 32768];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("Could not locate System32".into());
    }
    let output = Command::new(PathBuf::from(decode_wide(&buffer[..len])).join("rasdial.exe"))
        .arg(&entry.name)
        .arg(format!("/phonebook:{phonebook}"))
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!("VPN connection failed ({})", output.status));
    }
    Ok(format!("Connected to {}", entry.name))
}

pub(crate) fn disconnect_vpn(name: &str) -> Result<String, String> {
    let (entry, phonebook) = profile(name)?;
    let handles: Vec<_> = connections()?
        .into_iter()
        .filter(|conn| same_profile(conn, name, &phonebook))
        .collect();
    for conn in &handles {
        let status = WIN32_ERROR(unsafe { RasHangUpW(conn.hrasconn) });
        if status != ERROR_INVALID_HANDLE {
            status.ok().map_err(|e| e.to_string())?;
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while handles.iter().any(|conn| {
        let mut status = RASCONNSTATUSW {
            dwSize: size_of::<RASCONNSTATUSW>() as u32,
            ..Default::default()
        };
        WIN32_ERROR(unsafe { RasGetConnectStatusW(conn.hrasconn, &mut status) })
            != ERROR_INVALID_HANDLE
    }) {
        if Instant::now() >= deadline {
            return Err("Windows is still disconnecting the VPN".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(format!("{} is disconnected", entry.name))
}
