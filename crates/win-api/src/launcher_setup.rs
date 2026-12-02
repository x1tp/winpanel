use crate::{personalize::broadcast_setting, reg::Key};
use std::path::Path;
use windows::{
    Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
    core::w,
};

const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const SETTINGS: &str = r"Software\WinPanel\Launcher";
const MODE: &str = "SearchboxTaskbarMode";
const STARTUP: &str = "WinPanel Search";
const SNAPSHOT: &str = "RestoreState";

#[derive(serde::Serialize, serde::Deserialize)]
struct RestoreState {
    previous_mode: Option<u32>,
    startup_command: String,
}

fn mode(key: &Key) -> Result<Option<u32>, String> {
    match key.read_value(MODE, RRF_RT_REG_DWORD) {
        Ok(bytes) => Ok(Some(u32::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| "Invalid taskbar search mode")?,
        ))),
        Err(ERROR_FILE_NOT_FOUND) => Ok(None),
        Err(e) => Err(format!("Read {MODE}: {e:?}")),
    }
}

pub fn enabled() -> bool {
    Key::open(HKEY_CURRENT_USER, SETTINGS, KEY_READ)
        .ok()
        .and_then(|key| key.string(SNAPSHOT))
        .is_some()
}

fn enable_at(settings: &Key, search: &Key, run: &Key, exe: &Path) -> Result<(), String> {
    let command = format!("\"{}\" --resident", exe.display());
    let backup = match settings.string(SNAPSHOT) {
        Some(json) => serde_json::from_str::<RestoreState>(&json).map_err(|e| e.to_string())?,
        None => RestoreState {
            previous_mode: mode(search)?,
            startup_command: command.clone(),
        },
    };
    if run
        .value_names()?
        .iter()
        .any(|name| name.eq_ignore_ascii_case(STARTUP))
        && !run
            .string(STARTUP)
            .is_some_and(|v| v == backup.startup_command || v == command)
    {
        return Err("Another startup entry already uses the name WinPanel Search.".into());
    }
    let next = RestoreState {
        startup_command: command.clone(),
        ..backup
    };
    settings.set_string(
        SNAPSHOT,
        &serde_json::to_string(&next).map_err(|e| e.to_string())?,
    )?;
    run.set_string(STARTUP, &command)?;
    search.set_dword(MODE, 0)
}

fn restore_at(settings: &Key, search: &Key, run: &Key) -> Result<(), String> {
    let Some(json) = settings.string(SNAPSHOT) else {
        return Ok(());
    };
    let backup: RestoreState = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if mode(search)? == Some(0) {
        if let Some(value) = backup.previous_mode {
            search.set_dword(MODE, value)?;
        } else {
            search.delete_value_if_present(MODE)?;
        }
    }
    if run.string(STARTUP).as_deref() == Some(&backup.startup_command) {
        run.delete_value_if_present(STARTUP)?;
    }
    settings.delete_value_if_present(SNAPSHOT)
}

pub fn configure(exe: Option<&Path>) -> Result<(), String> {
    if exe.is_none() && !enabled() {
        return Ok(());
    }
    let key = |path| Key::create(HKEY_CURRENT_USER, path);
    let (settings, search, run) = (key(SETTINGS)?, key(SEARCH)?, key(RUN)?);
    if let Some(exe) = exe {
        enable_at(&settings, &search, &run, exe)?;
    } else {
        restore_at(&settings, &search, &run)?;
    }
    broadcast_setting(w!("ShellState"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wide;
    use windows::core::PCWSTR;

    #[test]
    fn repeated_registration_restores_present_and_absent_modes() {
        let path = format!(r"Software\WinPanel\LauncherTest_{}", std::process::id());
        let exe = Path::new(r"C:\test folder\rcp-launcher.exe");
        {
            let key = |name| Key::create(HKEY_CURRENT_USER, &format!(r"{path}\{name}")).unwrap();
            let (settings, search, run) = (key("Settings"), key("Search"), key("Run"));
            for before in [None, Some(2)] {
                if let Some(value) = before {
                    search.set_dword(MODE, value).unwrap()
                }
                enable_at(&settings, &search, &run, exe).unwrap();
                enable_at(&settings, &search, &run, exe).unwrap();
                assert_eq!(mode(&search).unwrap(), Some(0));
                assert_eq!(
                    run.string(STARTUP).unwrap(),
                    r#""C:\test folder\rcp-launcher.exe" --resident"#
                );
                restore_at(&settings, &search, &run).unwrap();
                restore_at(&settings, &search, &run).unwrap();
                assert_eq!(mode(&search).unwrap(), before);
                assert!(run.string(STARTUP).is_none() && settings.string(SNAPSHOT).is_none());
            }
        }
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(&path).as_ptr())) }
            .ok()
            .unwrap();
    }
}
