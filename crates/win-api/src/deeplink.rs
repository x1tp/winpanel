use crate::{decode_wide, wide};
use windows::{
    Win32::{
        System::SystemInformation::GetSystemDirectoryW,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};

pub(crate) fn launch_deep_link(target: &str) -> Result<(), String> {
    let lower = target.to_ascii_lowercase();
    let settings_uri = lower.starts_with("ms-settings:") || lower.starts_with("windowsdefender:");
    if target.contains('\0') {
        return Err("Unsupported Windows link".into());
    }
    let target = if settings_uri {
        wide(target)
    } else if [".msc", ".exe", ".cpl"]
        .iter()
        .any(|ext| lower.ends_with(ext))
        && target
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
    {
        let mut buffer = [0u16; 260];
        let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        if length == 0 || length >= buffer.len() {
            return Err("Could not resolve the Windows System32 directory".into());
        }
        let directory = decode_wide(&buffer[..length]);
        wide(&format!(r"{directory}\{target}"))
    } else {
        return Err("Unsupported Windows link".into());
    };
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code <= 32 {
        return Err(format!("ShellExecuteW returned {code}"));
    }
    Ok(())
}
