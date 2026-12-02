use crate::reg::{read_user_dword, write_user_dword};
use core_model::AccessibilityState;
use windows::Win32::UI::{Accessibility::*, WindowsAndMessaging::*};

const ACCESSIBILITY: &str = r"Software\Microsoft\Accessibility";
const AUDIO: &str = r"Software\Microsoft\Multimedia\Audio";
const COLOR: &str = r"Software\Microsoft\ColorFiltering";

fn parameter<T>(
    action: SYSTEM_PARAMETERS_INFO_ACTION,
    value: &mut T,
    flags: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
) -> Result<(), String> {
    unsafe {
        SystemParametersInfoW(
            action,
            size_of::<T>() as u32,
            Some((value as *mut T).cast()),
            flags,
        )
    }
    .map_err(|e| e.to_string())
}

fn keyboard_options() -> Result<(STICKYKEYS, FILTERKEYS, TOGGLEKEYS), String> {
    let mut sticky = STICKYKEYS {
        cbSize: size_of::<STICKYKEYS>() as u32,
        ..Default::default()
    };
    let mut filter = FILTERKEYS {
        cbSize: size_of::<FILTERKEYS>() as u32,
        ..Default::default()
    };
    let mut toggle = TOGGLEKEYS {
        cbSize: size_of::<TOGGLEKEYS>() as u32,
        ..Default::default()
    };
    parameter(SPI_GETSTICKYKEYS, &mut sticky, Default::default())?;
    parameter(SPI_GETFILTERKEYS, &mut filter, Default::default())?;
    parameter(SPI_GETTOGGLEKEYS, &mut toggle, Default::default())?;
    Ok((sticky, filter, toggle))
}

pub(crate) fn get_accessibility_state() -> Result<AccessibilityState, String> {
    let (sticky, filter, toggle) = keyboard_options()?;
    Ok(AccessibilityState {
        text_scale_percent: read_user_dword(ACCESSIBILITY, "TextScaleFactor").unwrap_or(100),
        cursor_size: read_user_dword(ACCESSIBILITY, "CursorSize").unwrap_or(1),
        always_show_scrollbars: read_user_dword(ACCESSIBILITY, "DynamicScrollbars").unwrap_or(1)
            == 0,
        mono_audio: read_user_dword(AUDIO, "AccessibilityMonoMixState").unwrap_or(0) != 0,
        color_filter_enabled: read_user_dword(COLOR, "Active").unwrap_or(0) != 0,
        sticky_keys: (sticky.dwFlags.0 & SKF_STICKYKEYSON.0) != 0,
        filter_keys: filter.dwFlags & FKF_FILTERKEYSON != 0,
        toggle_keys: toggle.dwFlags & TKF_TOGGLEKEYSON != 0,
    })
}

pub(crate) fn set_accessibility_state(state: &AccessibilityState) -> Result<(), String> {
    let (mut sticky, mut filter, mut toggle) = keyboard_options()?;
    let changed = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    let toggle_bit = |flags: u32, bit: u32, enable| (flags & !bit) | if enable { bit } else { 0 };
    sticky.dwFlags = STICKYKEYS_FLAGS(toggle_bit(
        sticky.dwFlags.0,
        SKF_STICKYKEYSON.0,
        state.sticky_keys,
    ));
    filter.dwFlags = toggle_bit(filter.dwFlags, FKF_FILTERKEYSON, state.filter_keys);
    toggle.dwFlags = toggle_bit(toggle.dwFlags, TKF_TOGGLEKEYSON, state.toggle_keys);
    parameter(SPI_SETSTICKYKEYS, &mut sticky, changed)?;
    parameter(SPI_SETFILTERKEYS, &mut filter, changed)?;
    parameter(SPI_SETTOGGLEKEYS, &mut toggle, changed)?;
    write_user_dword(
        ACCESSIBILITY,
        "TextScaleFactor",
        state.text_scale_percent.clamp(100, 225),
    )?;
    write_user_dword(ACCESSIBILITY, "CursorSize", state.cursor_size.clamp(1, 15))?;
    write_user_dword(
        ACCESSIBILITY,
        "DynamicScrollbars",
        (!state.always_show_scrollbars).into(),
    )?;
    write_user_dword(AUDIO, "AccessibilityMonoMixState", state.mono_audio.into())?;
    write_user_dword(COLOR, "Active", state.color_filter_enabled.into())
}
