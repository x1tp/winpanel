use crate::{com::ComApartment, decode_wide, elevated_client, reg::Key, wide};
use core_model::rpc::AdminCommand;
use core_model::{AppKind, InstalledAppInfo, StartupEntry, undo::*};
use std::collections::HashSet;
use std::path::Path;
use windows::{
    Management::Deployment::PackageManager,
    Win32::{
        Storage::FileSystem::SearchPathW,
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
            Environment::ExpandEnvironmentStringsW,
            Registry::*,
            WinRT::*,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn extract_modify_args<'a>(raw: &'a str, exe: &str) -> &'a str {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix('"') {
        rest.strip_prefix(exe)
            .and_then(|tail| tail.strip_prefix('"'))
            .or_else(|| rest.split_once('"').map(|(_, tail)| tail))
            .unwrap_or("")
            .trim_start()
    } else {
        raw.strip_prefix(exe).unwrap_or("").trim_start()
    }
}

pub(crate) fn modify_app(app: &InstalledAppInfo) -> Result<String, String> {
    let command = app
        .modify_command
        .as_deref()
        .filter(|command| !command.contains('\0'))
        .ok_or("The app has no valid modify command")?;
    let expanded = expand_environment(command);
    let (exe, _) = core_model::parse_uninstall_command(&expanded)?;
    // The uninstall parser changes MSI /I to /X. Keep the original arguments for Modify.
    let args = extract_modify_args(&expanded, &exe);
    shell_open(&exe, args)?;
    Ok(format!("Launched maintenance for {}", app.name))
}

pub(crate) fn open_in_explorer(path: &str) -> Result<(), String> {
    let path = Path::new(path);
    if path.is_dir() {
        return shell_open(&path.to_string_lossy(), "");
    }
    if !path.is_file() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    let explorer = crate::windows_explorer_exe()?;
    shell_open(
        &explorer.to_string_lossy(),
        &format!("/select,\"{}\"", path.display()),
    )
}

fn shell_open(exe: &str, args: &str) -> Result<(), String> {
    let exe_wide = wide(exe);
    let args_wide = wide(args);
    let _apartment = ComApartment::initialize(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
        .map_err(|error| error.to_string())?;
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(exe_wide.as_ptr()),
            PCWSTR(args_wide.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code <= 32 {
        return Err(format!("Could not open {exe} (ShellExecuteW code {code})"));
    }
    Ok(())
}

fn expand_environment(value: &str) -> String {
    let input = wide(value);
    let input = PCWSTR(input.as_ptr());
    let required = unsafe { ExpandEnvironmentStringsW(input, None) };
    if required != 0 {
        let mut buffer = vec![0; required as usize];
        let written = unsafe { ExpandEnvironmentStringsW(input, Some(&mut buffer)) };
        if written != 0 && written <= required {
            return decode_wide(&buffer);
        }
    }
    value.to_owned()
}

fn icon_directory(icon: &str) -> Option<String> {
    let expanded = expand_environment(icon);
    let icon = expanded.trim();
    let path = match icon.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => icon
            .rsplit_once(',')
            .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
            .map_or(icon, |(path, _)| path.trim_end()),
    };
    let directory = Path::new(path).parent()?;
    directory
        .is_dir()
        .then(|| directory.to_string_lossy().into_owned())
}

fn startup_target(command: &str) -> Option<String> {
    let (exe, _) = core_model::parse_uninstall_command(&expand_environment(command)).ok()?;
    if Path::new(&exe).components().count() != 1 || Path::new(&exe).is_file() {
        return Some(exe);
    }
    let name = wide(&exe);
    let search = |buffer| unsafe {
        SearchPathW(
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            w!(".exe"),
            buffer,
            None,
        )
    };
    let required = search(None);
    if required != 0 {
        let mut buffer = vec![0; required as usize];
        let written = search(Some(&mut buffer));
        if written != 0 && written < required {
            return Some(decode_wide(&buffer));
        }
    }
    Some(exe)
}

pub(crate) fn uninstall_app(app: &InstalledAppInfo) -> Result<String, String> {
    if app.is_protected || core_model::is_protected_app(&app.name, app.kind) {
        return Err(format!("{} is a protected Windows app", app.name));
    }
    let command = app
        .uninstall_command
        .as_deref()
        .filter(|command| !command.trim().is_empty() && !command.contains('\0'))
        .ok_or("The app has no valid uninstall command")?;
    match app.kind {
        AppKind::Win32 => {
            let (exe, args) = core_model::parse_uninstall_command(command)?;
            let exe = wide(&expand_environment(&exe));
            let args = wide(
                &args
                    .iter()
                    .map(|arg| quote_argument(&expand_environment(arg)))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            let _apartment =
                ComApartment::initialize(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                    .map_err(|error| error.to_string())?;
            let result = unsafe {
                ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(exe.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            let code = result.0 as isize;
            if code <= 32 {
                return Err(format!(
                    "Could not launch the uninstaller for {} (ShellExecuteW code {code})",
                    app.name
                ));
            }
            Ok(format!("Launched uninstaller for {}", app.name))
        }
        AppKind::Msix => {
            if core_model::is_protected_app(command, AppKind::Msix) {
                return Err(format!("{} is a protected Windows app", app.name));
            }
            // Run the blocking WinRT wait on a fresh multithreaded apartment.
            std::thread::scope(|scope| scope.spawn(|| remove_package(command)).join())
                .map_err(|_| "The MSIX removal worker stopped unexpectedly".to_string())??;
            Ok(format!("Removed MSIX package {}", app.name))
        }
    }
}

fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.to_owned();
    }
    let mut result = String::from("\"");
    let mut backslashes = 0;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
            continue;
        }
        let count = if ch == '"' {
            2 * backslashes + 1
        } else {
            backslashes
        };
        result.extend(std::iter::repeat_n('\\', count));
        result.push(ch);
        backslashes = 0;
    }
    result.extend(std::iter::repeat_n('\\', 2 * backslashes));
    result.push('"');
    result
}

pub(crate) fn with_package_manager<T>(
    action: impl FnOnce(PackageManager) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    struct WinRtApartment;
    impl Drop for WinRtApartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let _apartment = match initialized {
        Ok(()) => Some(WinRtApartment),
        Err(error) if error.code() == windows::Win32::Foundation::RPC_E_CHANGED_MODE => None,
        Err(error) => return Err(error),
    };
    action(PackageManager::new()?)
}

pub(crate) fn remove_package(full_name: &str) -> Result<(), String> {
    with_package_manager(|manager| {
        let operation = manager.RemovePackageAsync(&HSTRING::from(full_name))?;
        let result = operation.join().map_err(|error| {
            operation
                .ErrorCode()
                .ok()
                .and_then(|code| code.ok().err())
                .unwrap_or(error)
        })?;
        result.ExtendedErrorCode()?.ok()
    })
    .map_err(|error| format!("Could not remove MSIX package {full_name}: {error}"))
}

pub(crate) fn list_installed_apps() -> Result<Vec<InstalledAppInfo>, String> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for (label, root, view) in [
        ("machine", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        ("machine32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        ("user", HKEY_CURRENT_USER, REG_SAM_FLAGS(0)),
    ] {
        let Ok(key) = Key::open(root, UNINSTALL, KEY_READ | view) else {
            continue;
        };
        for name in key.subkeys()? {
            let Ok(app) = key.child(&name) else { continue };
            if app.dword("SystemComponent") == Some(1) || app.string("ParentKeyName").is_some() {
                continue;
            }
            let Some(title) = app
                .string("DisplayName")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let version = app.string("DisplayVersion").unwrap_or_default();
            let publisher = app.string("Publisher").unwrap_or_default();
            if !seen.insert((
                title.to_lowercase(),
                version.to_lowercase(),
                publisher.to_lowercase(),
            )) {
                continue;
            }
            apps.push(InstalledAppInfo {
                id: format!("{label}:{name}"),
                name: title,
                publisher,
                version,
                kind: AppKind::Win32,
                size_kb: app.dword("EstimatedSize").map(u64::from),
                install_date: app
                    .string("InstallDate")
                    .filter(|s| !s.trim().is_empty())
                    .map(|date| {
                        if date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit()) {
                            format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..])
                        } else {
                            date
                        }
                    }),
                install_location: app
                    .string("InstallLocation")
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| expand_environment(&s))
                    .or_else(|| icon_directory(&app.string("DisplayIcon")?)),
                info_url: app.string("URLInfoAbout").filter(|s| !s.trim().is_empty()),
                modify_command: app.string("ModifyPath").filter(|s| !s.trim().is_empty()),
                uninstall_command: app
                    .string("UninstallString")
                    .filter(|s| !s.trim().is_empty()),
                is_protected: false,
            });
        }
    }
    if let Ok(packages) = Key::open(HKEY_CURRENT_USER, PACKAGES, KEY_READ) {
        let mut families = HashSet::new();
        for full_name in packages.subkeys()? {
            let fields: Vec<_> = full_name.split('_').collect();
            let [name, version, _, resource, publisher] = fields.as_slice() else {
                continue;
            };
            if !resource.is_empty() && *resource != "~" {
                continue;
            }
            let family = format!("{name}_{publisher}");
            if !families.insert(family.to_ascii_lowercase()) {
                continue;
            }
            apps.push(InstalledAppInfo {
                id: format!("msix:{family}"),
                name: (*name).into(),
                publisher: (*publisher).into(),
                version: (*version).into(),
                kind: AppKind::Msix,
                size_kb: None,
                install_date: None,
                install_location: packages
                    .child(&full_name)
                    .ok()
                    .and_then(|package| package.string("PackageRootFolder"))
                    .filter(|s| !s.trim().is_empty()),
                info_url: None,
                modify_command: None,
                uninstall_command: Some(full_name.clone()),
                is_protected: core_model::is_protected_app(name, AppKind::Msix),
            });
        }
    }
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    Ok(apps)
}

const LOCATIONS: [(&str, HKEY, REG_SAM_FLAGS, &str); 3] = [
    ("HKCU", HKEY_CURRENT_USER, REG_SAM_FLAGS(0), "Run"),
    ("HKLM", HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "Run"),
    ("HKLM32", HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "Run32"),
];

pub(crate) fn list_startup_entries() -> Result<Vec<StartupEntry>, String> {
    let mut entries = Vec::new();
    for (location, root, view, approved) in LOCATIONS {
        let Ok(run) = Key::open(root, RUN, KEY_READ | view) else {
            continue;
        };
        let approval = Key::open(
            root,
            &format!(r"{APPROVED}\{approved}"),
            KEY_READ | KEY_WOW64_64KEY,
        )
        .ok();
        for name in run.value_names()? {
            let Some(command) = run.string(&name) else {
                continue;
            };
            let enabled = approval
                .as_ref()
                .and_then(|key| key.binary(&name))
                .is_none_or(|value| parse_startup_approved_enabled(&value));
            let target_path = startup_target(&command);
            let target_exists = target_path
                .as_deref()
                .is_some_and(|path| Path::new(path).is_file());
            entries.push(StartupEntry {
                id: format!("{location}:{name}"),
                name,
                command,
                location: location.into(),
                enabled,
                requires_admin: root == HKEY_LOCAL_MACHINE,
                target_path,
                target_exists,
            });
        }
    }
    for (location, root, folder) in [
        (
            "StartupFolder",
            HKEY_CURRENT_USER,
            windows::Win32::UI::Shell::FOLDERID_Startup,
        ),
        (
            "CommonStartup",
            HKEY_LOCAL_MACHINE,
            windows::Win32::UI::Shell::FOLDERID_CommonStartup,
        ),
    ] {
        let Ok(folder) = resolve_startup_folder(&folder) else {
            continue;
        };
        let Ok(files) = std::fs::read_dir(folder) else {
            continue;
        };
        let approval = Key::open(
            root,
            &format!(r"{APPROVED}\StartupFolder"),
            KEY_READ | KEY_WOW64_64KEY,
        )
        .ok();
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if !valid_startup_filename(&name) || !file.file_type().is_ok_and(|kind| kind.is_file())
            {
                continue;
            }
            let path = file.path().to_string_lossy().into_owned();
            let enabled = approval
                .as_ref()
                .and_then(|key| key.binary(&name))
                .is_none_or(|bytes| parse_startup_approved_enabled(&bytes));
            entries.push(StartupEntry {
                id: format!("{location}:{name}"),
                name,
                command: path.clone(),
                location: location.into(),
                enabled,
                requires_admin: root == HKEY_LOCAL_MACHINE,
                target_path: Some(path),
                target_exists: true,
            });
        }
    }
    Ok(entries)
}

fn resolve_startup_folder(id: &windows::core::GUID) -> Result<std::path::PathBuf, String> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    let raw =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map_err(|e| e.to_string())?;
    let path = unsafe { raw.to_string() };
    unsafe { CoTaskMemFree(Some(raw.as_ptr().cast())) };
    path.map(std::path::PathBuf::from)
        .map_err(|e| e.to_string())
}

fn valid_startup_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', '/', ':'])
        && !name.chars().any(char::is_control)
        && !name.eq_ignore_ascii_case("desktop.ini")
}

pub(crate) fn set_startup_enabled(entry_id: &str, enabled: bool) -> Result<(), String> {
    update_startup_entry(entry_id, Some(enabled))
}

pub(crate) fn remove_startup_entry(entry_id: &str) -> Result<(), String> {
    update_startup_entry(entry_id, None)
}

fn update_startup_entry(entry_id: &str, enabled: Option<bool>) -> Result<(), String> {
    let (location, name) = entry_id
        .split_once(':')
        .filter(|(_, name)| !name.contains('\0'))
        .ok_or("Invalid startup entry ID")?;
    match location {
        "HKCU" => {
            let path = format!(r"{APPROVED}\Run");
            if let Some(enabled) = enabled {
                if Key::open(HKEY_CURRENT_USER, RUN, KEY_READ)?
                    .string(name)
                    .is_none()
                {
                    return Err("Startup entry no longer exists".into());
                }
                Key::create(HKEY_CURRENT_USER, &path)?
                    .set_binary(name, &encode_startup_approved(enabled))
            } else {
                Key::open(HKEY_CURRENT_USER, RUN, KEY_SET_VALUE)?.delete_value(name)?;
                if let Ok(key) = Key::open(HKEY_CURRENT_USER, &path, KEY_SET_VALUE) {
                    let _ = key.delete_value(name);
                }
                Ok(())
            }
        }
        "StartupFolder" => {
            if !valid_startup_filename(name) {
                return Err("Invalid startup file name".into());
            }
            let file =
                resolve_startup_folder(&windows::Win32::UI::Shell::FOLDERID_Startup)?.join(name);
            if !std::fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
                return Err("Startup file no longer exists".into());
            }
            let path = format!(r"{APPROVED}\StartupFolder");
            if let Some(enabled) = enabled {
                Key::create(HKEY_CURRENT_USER, &path)?
                    .set_binary(name, &encode_startup_approved(enabled))
            } else {
                std::fs::remove_file(file).map_err(|e| e.to_string())?;
                if let Some(key) = Key::open_optional(HKEY_CURRENT_USER, &path, KEY_SET_VALUE)? {
                    key.delete_value_if_present(name)?;
                }
                Ok(())
            }
        }
        "HKLM" | "HKLM32" | "CommonStartup" => {
            let location = location.to_owned();
            let name = name.to_owned();
            let command = match enabled {
                Some(enabled) => AdminCommand::SetStartupState {
                    location,
                    name,
                    enabled,
                },
                None => AdminCommand::RemoveStartupEntry { location, name },
            };
            let response = elevated_client::execute_admin_command(command)?;
            if response.ok {
                Ok(())
            } else {
                Err(response.message)
            }
        }
        _ => Err("Unknown startup location".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::extract_modify_args;

    #[test]
    fn extract_modify_args_handles_malformed_and_unicode_inputs_without_panicking() {
        assert_eq!(
            extract_modify_args(r#""C:\App\setup.exe" /modify"#, r"C:\App\setup.exe"),
            "/modify"
        );
        assert_eq!(
            extract_modify_args(r"C:\App\setup.exe /repair", r"C:\App\setup.exe"),
            "/repair"
        );
        assert_eq!(extract_modify_args(r#""unterminated"#, r"C:\VeryLongExePath\setup.exe"), "");
        assert_eq!(extract_modify_args(r#""日本語""#, "long-exe-name"), "");
    }
}
