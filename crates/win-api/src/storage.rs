use crate::reg::{Key, read_user_dword, write_user_dword};
use core_model::StorageCleanupInfo;
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT, UI::Shell::*},
    core::PCWSTR,
};

const POLICY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy";
const MIB: u64 = 1024 * 1024;

fn walk(path: &Path, budget: &mut usize, deadline: Option<Instant>, clean: bool) -> (u64, u64) {
    let mut totals = (0u64, 0u64);
    if !fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
    {
        return totals;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return totals;
    };
    for entry in entries {
        if *budget == 0 || deadline.is_some_and(|time| Instant::now() >= time) {
            break;
        }
        *budget -= 1;
        let Ok(entry) = entry else { continue };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            continue;
        }
        let path = entry.path();
        if metadata.is_dir() {
            let (bytes, items) = walk(&path, budget, deadline, clean);
            totals.0 = totals.0.saturating_add(bytes);
            totals.1 += items;
            if clean && fs::remove_dir(&path).is_ok() {
                totals.1 += 1;
            }
        } else if metadata.is_file() && (!clean || fs::remove_file(&path).is_ok()) {
            totals.0 = totals.0.saturating_add(metadata.len());
            totals.1 += 1;
        }
    }
    totals
}

pub(crate) fn get_storage_cleanup_info() -> Result<StorageCleanupInfo, String> {
    let scan = |path: PathBuf| {
        let deadline = Instant::now() + Duration::from_millis(48);
        walk(&path, &mut 25_000, Some(deadline), false).0 / MIB
    };
    let windows = std::env::var_os("WINDIR").map(PathBuf::from);
    let mut bin = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    let _ = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut bin) };
    Ok(StorageCleanupInfo {
        user_temp_mb: std::env::var_os("TEMP").map(PathBuf::from).map_or(0, scan),
        windows_temp_mb: windows.as_ref().map_or(0, |path| scan(path.join("Temp"))),
        delivery_opt_mb: windows.map_or(0, |path| scan(path.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"))),
        recycle_bin_mb: bin.i64Size.max(0) as u64 / MIB,
        recycle_bin_items: bin.i64NumItems.max(0) as u64,
        storage_sense_enabled: read_user_dword(POLICY, "01").unwrap_or(0) != 0,
    })
}

pub(crate) fn clean_user_temp() -> Result<String, String> {
    use windows::Win32::System::Registry::*;
    // Use the user's configured temporary directory and avoid the Windows fallback.
    let path = std::env::var_os("TEMP")
        .map(PathBuf::from)
        .ok_or("TEMP is unavailable")?;
    let profile = Key::open(HKEY_CURRENT_USER, r"Volatile Environment", KEY_READ)
        .ok()
        .and_then(|key| key.string("USERPROFILE"));
    let resolved = path
        .canonicalize()
        .map_err(|e| format!("Could not resolve TEMP: {e}"))?;
    let profile = profile
        .as_deref()
        .and_then(|profile| Path::new(profile).canonicalize().ok());
    if !path.is_absolute()
        || resolved.parent().is_none()
        || profile.as_ref().is_some_and(|profile| {
            resolved
                .to_string_lossy()
                .eq_ignore_ascii_case(&profile.to_string_lossy())
        })
    {
        return Err("Invalid user temporary directory".into());
    }
    let mut budget = usize::MAX;
    let (bytes, items) = walk(&path, &mut budget, None, true);
    Ok(format!(
        "Deleted {items} items and freed {:.1} MB",
        bytes as f64 / MIB as f64
    ))
}

pub(crate) fn empty_recycle_bin() -> Result<String, String> {
    unsafe {
        SHEmptyRecycleBinW(
            None,
            PCWSTR::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    }
    .map_err(|e| e.to_string())?;
    Ok("Recycle Bin emptied".into())
}

pub(crate) fn set_storage_sense_enabled(enabled: bool) -> Result<(), String> {
    write_user_dword(POLICY, "01", enabled.into())
}
