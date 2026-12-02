use crate::reg::{Key, read_dword, read_user_dword, write_user_dword};
use core_model::*;
use windows::Win32::{
    System::{DataExchange::*, Registry::*},
    UI::WindowsAndMessaging::*,
};

const GAME_BAR: &str = r"Software\Microsoft\GameBar";
const GAME_DVR: &str = r"System\GameConfigStore";
const GRAPHICS: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const PUSH: &str = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications";
const NOTIFICATIONS: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
const TOASTS: &str = "NOC_GLOBAL_SETTING_TOASTS_ENABLED";
const CLIPBOARD: &str = r"Software\Microsoft\Clipboard";
const DESKTOP: &str = r"Control Panel\Desktop";
const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

pub(crate) fn get_gaming_state() -> Result<GamingState, String> {
    Ok(GamingState {
        game_mode_enabled: read_user_dword(GAME_BAR, "AutoGameModeEnabled").unwrap_or(1) != 0,
        game_bar_enabled: read_user_dword(GAME_BAR, "UseNexusForGameBarEnabled").unwrap_or(1) != 0,
        game_dvr_enabled: read_user_dword(GAME_DVR, "GameDVR_Enabled").unwrap_or(1) != 0,
        hags_enabled: read_dword(HKEY_LOCAL_MACHINE, GRAPHICS, "HwSchMode") == Some(2),
    })
}

pub(crate) fn set_gaming_user_toggles(
    game_mode: bool,
    game_bar: bool,
    game_dvr: bool,
) -> Result<(), String> {
    let key = Key::create(HKEY_CURRENT_USER, GAME_BAR)?;
    key.set_dword("AutoGameModeEnabled", game_mode.into())?;
    key.set_dword("UseNexusForGameBarEnabled", game_bar.into())?;
    write_user_dword(GAME_DVR, "GameDVR_Enabled", game_dvr.into())
}

pub(crate) fn get_notifications_state() -> Result<NotificationsState, String> {
    let mut apps = Vec::new();
    if let Some(key) = Key::open_optional(HKEY_CURRENT_USER, NOTIFICATIONS, KEY_READ)? {
        for app_id in key.subkeys_limit(60)? {
            let Ok(child) = key.child(&app_id) else {
                continue;
            };
            apps.push(AppNotificationSetting {
                label: child
                    .string("DisplayName")
                    .unwrap_or_else(|| app_id.clone()),
                enabled: child.dword("Enabled").unwrap_or(1) != 0,
                app_id,
            });
        }
    }
    Ok(NotificationsState {
        toast_enabled: read_user_dword(PUSH, "ToastEnabled").unwrap_or(1) != 0,
        lock_screen_notifications: read_user_dword(PUSH, "LockScreenToastEnabled").unwrap_or(1)
            != 0,
        do_not_disturb: read_user_dword(NOTIFICATIONS, TOASTS) == Some(0),
        apps,
    })
}

pub(crate) fn set_notifications_global(
    toast_enabled: bool,
    lock_screen: bool,
    do_not_disturb: bool,
) -> Result<(), String> {
    let key = Key::create(HKEY_CURRENT_USER, PUSH)?;
    key.set_dword("ToastEnabled", toast_enabled.into())?;
    key.set_dword("LockScreenToastEnabled", lock_screen.into())?;
    write_user_dword(NOTIFICATIONS, TOASTS, (!do_not_disturb).into())
}

pub(crate) fn set_app_notification_enabled(app_id: &str, enabled: bool) -> Result<(), String> {
    if app_id.is_empty() || app_id.contains(['\\', '/', '\0']) {
        return Err("Invalid notification app ID".into());
    }
    let path = format!(r"{NOTIFICATIONS}\{app_id}");
    Key::open(HKEY_CURRENT_USER, &path, KEY_SET_VALUE)?.set_dword("Enabled", enabled.into())
}

pub(crate) fn get_clipboard_snap_state() -> Result<ClipboardSnapState, String> {
    let desktop = Key::open_optional(HKEY_CURRENT_USER, DESKTOP, KEY_READ)?;
    Ok(ClipboardSnapState {
        clipboard_history_enabled: read_user_dword(CLIPBOARD, "EnableClipboardHistory")
            .unwrap_or(0)
            != 0,
        snap_windows_enabled: desktop
            .and_then(|key| key.string("WindowArrangementActive"))
            .as_deref()
            != Some("0"),
        snap_assist_enabled: read_user_dword(EXPLORER, "SnapAssist").unwrap_or(1) != 0,
        snap_layouts_flyout: read_user_dword(EXPLORER, "EnableSnapAssistFlyout").unwrap_or(1) != 0,
        alt_tab_browser_tabs: read_user_dword(EXPLORER, "MultiTaskingAltTabFilter")
            .unwrap_or(3)
            .min(3),
    })
}

pub(crate) fn set_clipboard_snap_state(state: &ClipboardSnapState) -> Result<(), String> {
    if state.alt_tab_browser_tabs > 3 {
        return Err("Alt+Tab browser tabs option must be 0 to 3".into());
    }
    write_user_dword(
        CLIPBOARD,
        "EnableClipboardHistory",
        state.clipboard_history_enabled.into(),
    )?;
    let explorer = Key::create(HKEY_CURRENT_USER, EXPLORER)?;
    explorer.set_dword("SnapAssist", state.snap_assist_enabled.into())?;
    explorer.set_dword("EnableSnapAssistFlyout", state.snap_layouts_flyout.into())?;
    explorer.set_dword("MultiTaskingAltTabFilter", state.alt_tab_browser_tabs)?;
    unsafe {
        SystemParametersInfoW(
            SPI_SETWINARRANGING,
            0,
            Some(usize::from(state.snap_windows_enabled) as *mut std::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|e| e.to_string())
}

pub(crate) fn clear_clipboard() -> Result<(), String> {
    unsafe { OpenClipboard(None) }.map_err(|e| e.to_string())?;
    let emptied = unsafe { EmptyClipboard() };
    let closed = unsafe { CloseClipboard() };
    emptied.and(closed).map_err(|e| e.to_string())
}

pub(crate) fn get_developer_state() -> Result<DeveloperState, String> {
    let read = |path, name| read_dword(HKEY_LOCAL_MACHINE, path, name).unwrap_or(0);
    let mut optional_features = Vec::new();
    const OPTIONAL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\OptionalFeatures";
    if let Ok(Some(features)) = Key::open_optional(HKEY_LOCAL_MACHINE, OPTIONAL, KEY_READ) {
        for name in features.subkeys_limit(60)? {
            let Ok(feature) = features.child(&name) else {
                continue;
            };
            if let Some(enabled) = feature.dword("Enabled").or_else(|| feature.dword("State")) {
                optional_features.push(OptionalFeatureInfo {
                    caption: feature
                        .string("DisplayName")
                        .unwrap_or_else(|| name.clone()),
                    name,
                    enabled: enabled == 1 || enabled == 112,
                });
            }
        }
    }
    if optional_features.is_empty() {
        const CBS: &str =
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages";
        if let Ok(Some(packages)) = Key::open_optional(HKEY_LOCAL_MACHINE, CBS, KEY_READ) {
            const FEATURES: &[(&str, &str, &str)] = &[
                (
                    "Microsoft-Windows-Subsystem-Linux",
                    "Windows Subsystem for Linux",
                    "Microsoft-Windows-Lxss-Optional-Package",
                ),
                (
                    "VirtualMachinePlatform",
                    "Virtual Machine Platform",
                    "Microsoft-Windows-VirtualMachinePlatform-Package",
                ),
                (
                    "Microsoft-Hyper-V-All",
                    "Hyper-V",
                    "Microsoft-Hyper-V-ClientEdition-Package",
                ),
                (
                    "Containers-DisposableClientVM",
                    "Windows Sandbox",
                    "Microsoft-Windows-Containers-DisposableClientVM-Package",
                ),
                (
                    "IIS-WebServerRole",
                    "Internet Information Services",
                    "Microsoft-Windows-IIS-WebServer-AddOn-Package",
                ),
            ];
            let names = packages.subkeys_limit(8_000)?;
            for &(name, caption, package) in FEATURES {
                let mut states = names
                    .iter()
                    .filter(|entry| entry.split('~').next() == Some(package))
                    .filter_map(|entry| packages.child(entry).ok()?.dword("CurrentState"))
                    .peekable();
                if states.peek().is_some() {
                    optional_features.push(OptionalFeatureInfo {
                        name: name.into(),
                        caption: caption.into(),
                        enabled: states.any(|state| state == 112),
                    });
                }
            }
        }
    }
    Ok(DeveloperState {
        developer_mode: read(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock",
            "AllowDevelopmentWithoutDevLicense",
        ) != 0,
        long_paths_enabled: read(
            r"SYSTEM\CurrentControlSet\Control\FileSystem",
            "LongPathsEnabled",
        ) != 0,
        sudo_mode: read(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Sudo", "Enabled").min(3),
        optional_features,
    })
}
