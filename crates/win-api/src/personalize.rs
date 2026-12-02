use crate::{
    com::ComApartment,
    decode_wide,
    reg::{Key, missing_ok},
    wide,
};
use core_model::{
    FontEntry, PersonalizeChange, PersonalizeState, TaskbarSearchMode, ThumbnailRgba,
    WallpaperMonitorInfo, WallpaperStyle,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, ERROR_CANCELLED, GENERIC_READ, LPARAM, WPARAM},
        Graphics::Imaging::{D2D::IWICImagingFactory2, *},
        System::{Com::*, Registry::*, SystemInformation::GetWindowsDirectoryW},
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Error, PCWSTR, PWSTR, w},
};

pub(crate) const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const DWM: &str = r"Software\Microsoft\Windows\DWM";
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const TASKBAR_DEVELOPER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings";
const FONTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
const DESKTOP: &str = r"Control Panel\Desktop";
const COLORS: &str = r"Control Panel\Colors";

const CLASSIC_MENU: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
const CLASSIC_SERVER: &str = concat!(
    r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}",
    r"\InprocServer32"
);

fn wallpaper_path() -> Result<String, String> {
    let mut path = [0u16; 260];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(decode_wide(&path))
}

fn registry_wallpaper_style() -> WallpaperStyle {
    let key = Key::open(HKEY_CURRENT_USER, DESKTOP, KEY_READ).ok();
    let value = |name| key.as_ref().and_then(|key| key.string(name));
    if value("TileWallpaper").as_deref() == Some("1") {
        return WallpaperStyle::Tile;
    }
    match value("WallpaperStyle").as_deref() {
        Some("2") => WallpaperStyle::Stretch,
        Some("6") => WallpaperStyle::Fit,
        Some("10") => WallpaperStyle::Fill,
        Some("22") => WallpaperStyle::Span,
        _ => WallpaperStyle::Center,
    }
}

fn wallpaper_position(style: WallpaperStyle) -> DESKTOP_WALLPAPER_POSITION {
    match style {
        WallpaperStyle::Fill => DWPOS_FILL,
        WallpaperStyle::Fit => DWPOS_FIT,
        WallpaperStyle::Stretch => DWPOS_STRETCH,
        WallpaperStyle::Tile => DWPOS_TILE,
        WallpaperStyle::Center => DWPOS_CENTER,
        WallpaperStyle::Span => DWPOS_SPAN,
    }
}

fn with_desktop_wallpaper<T>(
    run: impl FnOnce(IDesktopWallpaper) -> windows::core::Result<T>,
) -> Result<T, String> {
    let invoke = || {
        let _apartment = ComApartment::enter()?;
        let wallpaper = unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }?;
        run(wallpaper)
    };
    invoke().map_err(|error| error.to_string())
}

fn wallpaper_style() -> WallpaperStyle {
    with_desktop_wallpaper(|wallpaper| unsafe { wallpaper.GetPosition() })
        .ok()
        .and_then(|position| {
            WallpaperStyle::ALL
                .iter()
                .copied()
                .find(|style| wallpaper_position(*style) == position)
        })
        .unwrap_or_else(registry_wallpaper_style)
}

fn wallpaper_background() -> [u8; 3] {
    if let Ok(color) = with_desktop_wallpaper(|wallpaper| unsafe { wallpaper.GetBackgroundColor() })
    {
        return colorref_rgb(color.0);
    }
    let color = Key::open(HKEY_CURRENT_USER, COLORS, KEY_READ)
        .ok()
        .and_then(|key| key.string("Background"))
        .unwrap_or_default();
    let parsed = (|| -> Option<[u8; 3]> {
        let mut parts = color.split_whitespace();
        let rgb = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        parts.next().is_none().then_some(rgb)
    })();
    parsed.unwrap_or_default()
}

fn available_wallpapers() -> Vec<String> {
    let mut buffer = [0; 260];
    let length = unsafe { GetWindowsDirectoryW(Some(&mut buffer)) } as usize;
    let windows = if length != 0 && length < buffer.len() {
        PathBuf::from(decode_wide(&buffer[..length]))
    } else {
        PathBuf::from(r"C:\Windows")
    };
    let mut directories = vec![
        windows.join(r"Web\Wallpaper"),
        windows.join(r"Web\4K\Wallpaper"),
    ];
    let mut images = Vec::new();
    while let Some(directory) = directories.pop() {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                directories.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "png" | "bmp"
                        )
                    })
            {
                let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                let base = stem.rsplit_once('_').and_then(|(base, size)| {
                    let (width, height) = size.split_once('x')?;
                    width.parse::<u32>().ok()?;
                    height.parse::<u32>().ok()?;
                    Some(base)
                });
                images.push((base.is_some(), base.unwrap_or(stem).to_lowercase(), path));
            }
        }
    }
    images.sort();
    let mut seen = HashSet::new();
    images
        .into_iter()
        .filter(|(_, stem, _)| seen.insert(stem.clone()))
        .map(|(_, _, path)| path.to_string_lossy().into_owned())
        .collect()
}

// Shell returns these strings in memory owned by the COM task allocator.
pub(crate) fn take_com_string(value: PWSTR) -> windows::core::Result<String> {
    if value.is_null() {
        return Ok(String::new());
    }
    unsafe {
        let result = value.to_string();
        CoTaskMemFree(Some(value.as_ptr().cast()));
        Ok(result?)
    }
}

fn monitor_wallpapers() -> Vec<WallpaperMonitorInfo> {
    with_desktop_wallpaper(|wallpaper| unsafe {
        let count = wallpaper.GetMonitorDevicePathCount()?;
        Ok((0..count)
            .filter_map(|index| {
                let device_path =
                    take_com_string(wallpaper.GetMonitorDevicePathAt(index).ok()?).ok()?;
                if device_path.is_empty() {
                    return None;
                }
                let monitor = wide(&device_path);
                let wallpaper_path = wallpaper
                    .GetWallpaper(PCWSTR(monitor.as_ptr()))
                    .and_then(take_com_string)
                    .unwrap_or_default();
                Some(WallpaperMonitorInfo {
                    device_path,
                    label: format!("Monitor {}", index + 1),
                    wallpaper_path,
                })
            })
            .collect())
    })
    .unwrap_or_default()
}

pub(crate) fn pick_wallpaper_file() -> Result<Option<String>, String> {
    // A fresh thread guarantees an STA even if the caller already uses an MTA.
    std::thread::spawn(|| -> windows::core::Result<Option<String>> {
        let _apartment =
            ComApartment::initialize(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("Images"),
                pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp"),
            }])?;
            match dialog.Show(None) {
                Ok(()) => dialog
                    .GetResult()?
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .and_then(take_com_string)
                    .map(Some),
                Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
                Err(error) => Err(error),
            }
        }
    })
    .join()
    .map_err(|_| "Wallpaper picker thread stopped unexpectedly".to_string())?
    .map_err(|error| error.to_string())
}

fn apply_wallpaper_legacy(image_path: &str, style: WallpaperStyle) -> Result<(), String> {
    let (position, tile) = match style {
        WallpaperStyle::Fill => ("10", "0"),
        WallpaperStyle::Fit => ("6", "0"),
        WallpaperStyle::Stretch => ("2", "0"),
        WallpaperStyle::Tile => ("0", "1"),
        WallpaperStyle::Center => ("0", "0"),
        WallpaperStyle::Span => ("22", "0"),
    };
    let desktop = Key::create(HKEY_CURRENT_USER, DESKTOP)?;
    desktop.set_string("WallpaperStyle", position)?;
    desktop.set_string("TileWallpaper", tile)?;
    let mut path = wide(image_path);
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(path.as_mut_ptr().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|error| error.to_string())
}

pub(crate) fn set_monitor_wallpaper(
    monitor_device_path: Option<&str>,
    image_path: &str,
    style: WallpaperStyle,
) -> Result<(), String> {
    if image_path.contains('\0') || !Path::new(image_path).is_file() {
        return Err(format!("Wallpaper file does not exist: {image_path}"));
    }
    if monitor_device_path.is_some_and(|path| path.is_empty() || path.contains('\0')) {
        return Err("Invalid wallpaper monitor path".into());
    }
    let image = std::path::absolute(image_path).map_err(|error| error.to_string())?;
    let image = image.to_string_lossy();
    let path = wide(&image);
    let monitor = monitor_device_path.map(wide);
    let monitor = monitor
        .as_ref()
        .map_or(PCWSTR::null(), |value| PCWSTR(value.as_ptr()));
    let result = with_desktop_wallpaper(|wallpaper| unsafe {
        let previous = wallpaper.GetPosition()?;
        let position = wallpaper_position(style);
        if previous != position {
            wallpaper.SetPosition(position)?;
        }
        let result = wallpaper.SetWallpaper(monitor, PCWSTR(path.as_ptr()));
        if result.is_err() && previous != position {
            let _ = wallpaper.SetPosition(previous);
        }
        result
    });
    if result.is_err() && monitor_device_path.is_none() {
        return apply_wallpaper_legacy(&image, style);
    }
    result
}

pub(crate) fn theme() -> (bool, bool, bool) {
    let key = Key::open(HKEY_CURRENT_USER, THEME, KEY_READ).ok();
    let enabled = |name| key.as_ref().and_then(|key| key.dword(name)).unwrap_or(1) != 0;
    (
        enabled("AppsUseLightTheme"),
        enabled("SystemUsesLightTheme"),
        enabled("EnableTransparency"),
    )
}

pub(crate) fn get_personalize_state() -> Result<PersonalizeState, String> {
    let (apps_use_light_theme, system_uses_light_theme, transparency_enabled) = theme();
    let key = Key::open(HKEY_CURRENT_USER, EXPLORER, KEY_READ)?;
    let dwm_color = |name| read_dword(DWM, name);
    let mut animations = BOOL::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animations as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(PersonalizeState {
        start_layout: core_model::StartLayoutMode::from_reg_value(
            key.dword("Start_Layout").unwrap_or(0),
        ),
        start_recommendations: key.dword("Start_IrisRecommendations").unwrap_or(1) != 0,
        lock_screen_fun_facts: read_dword(CONTENT_DELIVERY, "SubscribedContent-338387Enabled")
            .unwrap_or(1)
            != 0,
        taskbar_auto_hide: taskbar_state() & ABS_AUTOHIDE != 0,
        taskbar_end_task: read_dword(TASKBAR_DEVELOPER, "TaskbarEndTask").unwrap_or(0) != 0,
        taskbar_clock_seconds: key.dword("ShowSecondsInSystemClock").unwrap_or(0) != 0,
        taskbar_search_mode: TaskbarSearchMode::from_reg_value(
            read_dword(SEARCH, "SearchboxTaskbarMode").unwrap_or(3),
        ),
        client_animations: animations.as_bool(),
        accent_rgb: colorref_rgb(dwm_color("AccentColor").unwrap_or(0)),
        accent_on_title_bars: dwm_color("ColorPrevalence").unwrap_or(0) != 0,
        accent_on_start_taskbar: read_dword(THEME, "ColorPrevalence").unwrap_or(0) != 0,
        apps_use_light_theme,
        system_uses_light_theme,
        transparency_enabled,
        taskbar_centered: key.dword("TaskbarAl").unwrap_or(1) == 1,
        show_file_extensions: key.dword("HideFileExt").unwrap_or(1) == 0,
        classic_context_menu: Key::open_optional(HKEY_CURRENT_USER, CLASSIC_SERVER, KEY_READ)?
            .and_then(|key| key.string(""))
            .as_deref()
            == Some(""),
        wallpaper_path: wallpaper_path()?,
        wallpaper_style: wallpaper_style(),
        wallpaper_background_rgb: wallpaper_background(),
        available_wallpapers: available_wallpapers(),
        monitor_wallpapers: monitor_wallpapers(),
        show_hidden_files: key.dword("Hidden").unwrap_or(2) == 1,
    })
}

fn read_dword(path: &str, name: &str) -> Option<u32> {
    Key::open(HKEY_CURRENT_USER, path, KEY_READ)
        .ok()?
        .dword(name)
}

fn colorref_rgb(value: u32) -> [u8; 3] {
    [value as u8, (value >> 8) as u8, (value >> 16) as u8]
}

fn appbar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    }
}

fn taskbar_state() -> u32 {
    (unsafe { SHAppBarMessage(ABM_GETSTATE, &mut appbar_data()) }) as u32
}

pub(crate) fn broadcast_setting(setting: PCWSTR) {
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(setting.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

const CONTENT_DELIVERY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";

pub(crate) fn apply_personalize_change(change: &PersonalizeChange) -> Result<(), String> {
    use PersonalizeChange::*;
    let (key, name, value, message) = match *change {
        AppsLightTheme(value) => (
            THEME,
            "AppsUseLightTheme",
            value.into(),
            w!("ImmersiveColorSet"),
        ),
        SystemLightTheme(value) => (
            THEME,
            "SystemUsesLightTheme",
            value.into(),
            w!("ImmersiveColorSet"),
        ),
        Transparency(value) => (
            THEME,
            "EnableTransparency",
            value.into(),
            w!("ImmersiveColorSet"),
        ),
        TaskbarCentered(value) => (EXPLORER, "TaskbarAl", value.into(), w!("ShellState")),
        TaskbarEndTask(value) => (
            TASKBAR_DEVELOPER,
            "TaskbarEndTask",
            value.into(),
            w!("ShellState"),
        ),
        TaskbarClockSeconds(value) => (
            EXPLORER,
            "ShowSecondsInSystemClock",
            value.into(),
            w!("ShellState"),
        ),
        TaskbarSearchMode(value) => (
            SEARCH,
            "SearchboxTaskbarMode",
            value.to_reg_value(),
            w!("ShellState"),
        ),
        StartLayout(value) => (
            EXPLORER,
            "Start_Layout",
            value.to_reg_value(),
            w!("ShellState"),
        ),
        StartRecommendations(value) => (
            EXPLORER,
            "Start_IrisRecommendations",
            value.into(),
            w!("ShellState"),
        ),
        LockScreenFunFacts(value) => (
            CONTENT_DELIVERY,
            "SubscribedContent-338387Enabled",
            value.into(),
            w!("ShellState"),
        ),
        ShowFileExtensions(value) => (EXPLORER, "HideFileExt", (!value).into(), w!("ShellState")),
        ShowHiddenFiles(value) => (
            EXPLORER,
            "Hidden",
            if value { 1 } else { 2 },
            w!("ShellState"),
        ),
        AccentOnTitleBars(value) => (
            DWM,
            "ColorPrevalence",
            value.into(),
            w!("ImmersiveColorSet"),
        ),
        AccentOnStartTaskbar(value) => (
            THEME,
            "ColorPrevalence",
            value.into(),
            w!("ImmersiveColorSet"),
        ),
        ClassicContextMenu(enabled) => {
            if enabled {
                Key::create(HKEY_CURRENT_USER, CLASSIC_SERVER)?.set_string("", "")?;
            } else {
                missing_ok(unsafe {
                    RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(CLASSIC_MENU).as_ptr()))
                })?;
            }
            broadcast_setting(w!("ShellState"));
            return Ok(());
        }
        TaskbarAutoHide(enabled) => {
            let mut bar = appbar_data();
            bar.hWnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
                .map_err(|e| e.to_string())?;
            bar.lParam = LPARAM(((taskbar_state() & !ABS_AUTOHIDE) | u32::from(enabled)) as isize);
            unsafe { SHAppBarMessage(ABM_SETSTATE, &mut bar) };
            if taskbar_state() & ABS_AUTOHIDE != u32::from(enabled) {
                return Err("Windows did not change the taskbar auto-hide state".into());
            }
            return Ok(());
        }
        ClientAnimations(enabled) => {
            return unsafe {
                SystemParametersInfoW(
                    SPI_SETCLIENTAREAANIMATION,
                    0,
                    Some(usize::from(enabled) as *mut std::ffi::c_void),
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                )
            }
            .map_err(|e| e.to_string());
        }
        SolidBackgroundColor(rgb) => {
            let color = COLORREF(u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]));
            return with_desktop_wallpaper(|wallpaper| unsafe {
                wallpaper.SetBackgroundColor(color)?;
                wallpaper.Enable(false)
            });
        }
    };
    Key::create(HKEY_CURRENT_USER, key)?.set_dword(name, value)?;
    broadcast_setting(message);
    Ok(())
}

pub(crate) fn list_installed_fonts() -> Result<Vec<FontEntry>, String> {
    let mut fonts = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Some(key) = Key::open_optional(root, FONTS, KEY_READ)? {
            for name in key.value_names()? {
                if let Some(file) = key.string(&name) {
                    fonts.push(FontEntry { name, file });
                }
            }
        }
    }
    fonts.sort_by_cached_key(|font| (font.name.to_lowercase(), font.file.to_lowercase()));
    Ok(fonts)
}

pub(crate) fn decode_image_thumbnail(
    path: &str,
    max_width: u32,
    max_height: u32,
) -> Result<ThumbnailRgba, String> {
    if path.contains('\0') || !Path::new(path).is_file() {
        return Err(format!("Wallpaper file does not exist: {path}"));
    }
    let filename = wide(path);
    let max_width = u64::from(max_width.clamp(16, 512));
    let max_height = u64::from(max_height.clamp(16, 512));
    let decode = || unsafe {
        let _apartment = ComApartment::enter()?;
        let factory: IWICImagingFactory2 =
            CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(filename.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        if width == 0 || height == 0 {
            return Err(Error::new(
                windows::Win32::Foundation::E_INVALIDARG,
                "Image has empty dimensions",
            ));
        }
        let (source_width, source_height) = (u64::from(width), u64::from(height));
        if source_width > max_width || source_height > max_height {
            if max_width * source_height <= max_height * source_width {
                width = max_width as u32;
                height = (source_height * max_width / source_width).max(1) as u32;
            } else {
                height = max_height as u32;
                width = (source_width * max_height / source_height).max(1) as u32;
            }
        }
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &frame,
            width,
            height,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok(ThumbnailRgba {
            width,
            height,
            pixels,
        })
    };
    decode().map_err(|e: Error| e.to_string())
}
