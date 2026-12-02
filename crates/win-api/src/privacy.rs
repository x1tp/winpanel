use crate::reg::Key;
use core_model::{ConsentState, PrivacyCapabilityInfo};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

const CONSENT: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

fn label(name: &str) -> String {
    match name {
        "webcam" => "Camera".into(),
        "microphone" => "Microphone".into(),
        "location" => "Location".into(),
        "userAccountInformation" => "Account info".into(),
        "bluetoothSync" => "Bluetooth sync".into(),
        "broadFileSystemAccess" => "File system".into(),
        _ => {
            let mut label = String::new();
            for (i, c) in name.chars().enumerate() {
                if i == 0 {
                    label.extend(c.to_uppercase());
                } else {
                    if c.is_ascii_uppercase() {
                        label.push(' ');
                    }
                    label.push(c);
                }
            }
            label
        }
    }
}

pub(crate) fn search_capabilities() -> Vec<(String, String)> {
    Key::open(HKEY_CURRENT_USER, CONSENT, KEY_READ)
        .and_then(|key| key.subkeys()).unwrap_or_default().into_iter()
        .map(|key| { let title = label(&key); (key, title) }).collect()
}

pub(crate) fn list_privacy_capabilities() -> Result<Vec<PrivacyCapabilityInfo>, String> {
    let root = Key::open(HKEY_CURRENT_USER, CONSENT, KEY_READ)?;
    let mut capabilities = Vec::new();
    for name in root.subkeys()? {
        let key = root.child(&name).ok();
        let state = match key
            .as_ref()
            .map(|key| key.read_value("Value", RRF_RT_REG_SZ))
        {
            Some(Ok(bytes)) => {
                let units: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect();
                match crate::decode_wide(&units).to_ascii_lowercase().as_str() {
                    "allow" => ConsentState::ExplicitAllow,
                    "deny" => ConsentState::ExplicitDeny,
                    _ => ConsentState::Unknown,
                }
            }
            Some(Err(ERROR_FILE_NOT_FOUND)) => ConsentState::Inherited,
            _ => ConsentState::Unknown,
        };
        let mut apps = Vec::new();
        if let Some(key) = key {
            for app in key.subkeys().unwrap_or_default() {
                let Ok(app_key) = key.child(&app) else {
                    continue;
                };
                if app == "NonPackaged" {
                    for path in app_key.subkeys().unwrap_or_default() {
                        if let Some(time) = app_key
                            .child(&path)
                            .ok()
                            .and_then(|key| key.qword("LastUsedTimeStart"))
                            .filter(|time| *time > 0)
                        {
                            apps.push((time, path.replace('#', "\\")));
                        }
                    }
                } else if let Some(time) =
                    app_key.qword("LastUsedTimeStart").filter(|time| *time > 0)
                {
                    apps.push((time, app));
                }
            }
        }
        apps.sort_by(|a, b| b.0.cmp(&a.0));
        capabilities.push(PrivacyCapabilityInfo {
            label: label(&name),
            description: core_model::privacy_capability_description(&name).into(),
            key: name,
            allowed: state != ConsentState::ExplicitDeny,
            state,
            recent_apps: apps.into_iter().map(|(_, app)| app).collect(),
        });
    }
    Ok(capabilities)
}

pub(crate) fn set_privacy_capability(key: &str, allowed: bool) -> Result<(), String> {
    if key.is_empty() || key.contains(['\\', '\0']) {
        return Err("Invalid capability key".into());
    }
    Key::open(
        HKEY_CURRENT_USER,
        &format!(r"{CONSENT}\{key}"),
        KEY_SET_VALUE,
    )?
    .set_string("Value", if allowed { "Allow" } else { "Deny" })
}
