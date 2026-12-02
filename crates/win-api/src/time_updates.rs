use crate::{com::with_instance, decode_wide, reg::Key};
use core_model::{TimeRegionInfo, TimezoneOption, UpdateSummary, WindowsUpdateItem};
use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, SYSTEMTIME, WIN32_ERROR},
        Globalization::GetUserDefaultLocaleName,
        System::{
            Ole::VarR8FromDec,
            Registry::{HKEY_LOCAL_MACHINE, KEY_READ},
            SystemInformation::GetLocalTime,
            SystemServices::{LOCALE_NAME_MAX_LENGTH, TIME_ZONE_ID_DAYLIGHT},
            Time::*,
            UpdateAgent::*,
            Variant::VariantTimeToSystemTime,
        },
    },
    core::{BSTR, Error},
};

pub(crate) fn get_time_region_info() -> Result<TimeRegionInfo, String> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let status = unsafe { GetDynamicTimeZoneInformation(&mut zone) };
    if status == TIME_ZONE_ID_INVALID {
        return Err(format!(
            "Could not read the time zone: {}",
            Error::from_thread()
        ));
    }
    let mut locale = [0u16; LOCALE_NAME_MAX_LENGTH as usize];
    if unsafe { GetUserDefaultLocaleName(&mut locale) } == 0 {
        return Err(format!(
            "Could not read the locale: {}",
            Error::from_thread()
        ));
    }
    let dst_active = status == TIME_ZONE_ID_DAYLIGHT;
    let (name, bias) = if dst_active {
        (&zone.DaylightName, zone.DaylightBias)
    } else {
        (&zone.StandardName, zone.StandardBias)
    };
    let ntp_server = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Services\W32Time\Parameters",
        KEY_READ,
    )?
    .string("NtpServer")
    .unwrap_or_default();
    Ok(TimeRegionInfo {
        local_time_display: format_time(unsafe { GetLocalTime() }),
        timezone_id: decode_wide(&zone.TimeZoneKeyName),
        available_timezones: available_timezones()?,
        timezone_name: decode_wide(name),
        utc_offset_minutes: -(zone.Bias + bias),
        dst_active,
        locale_name: decode_wide(&locale),
        ntp_server,
        language: language_settings(decode_wide(&locale)),
        update_policy: update_policy(),
    })
}

fn available_timezones() -> Result<Vec<TimezoneOption>, String> {
    let root = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones",
        KEY_READ,
    )?;
    let mut zones = Vec::new();
    for index in 0.. {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let status = WIN32_ERROR(unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) });
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status.ok().map_err(|e| e.to_string())?;
        let id = decode_wide(&zone.TimeZoneKeyName);
        let display_name = root
            .child(&id)
            .ok()
            .and_then(|key| key.string("Display"))
            .unwrap_or_else(|| id.clone());
        zones.push(TimezoneOption { id, display_name });
    }
    Ok(zones)
}

fn format_time(time: SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    )
}

pub(crate) fn automation_date(date: f64) -> Option<String> {
    let mut time = SYSTEMTIME::default();
    (date > 0.0 && unsafe { VariantTimeToSystemTime(date, &mut time) } != 0)
        .then(|| format_time(time))
}

fn title_kb_ids(title: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for word in title.split(|ch: char| !ch.is_ascii_alphanumeric()) {
        let upper = word.to_ascii_uppercase();
        if upper.strip_prefix("KB").is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|ch| ch.is_ascii_digit())
        }) && !ids.contains(&upper)
        {
            ids.push(upper);
        }
    }
    ids
}

fn update_history(searcher: &IUpdateSearcher) -> windows::core::Result<Vec<WindowsUpdateItem>> {
    unsafe {
        let count = searcher.GetTotalHistoryCount()?.min(40);
        if count <= 0 {
            return Ok(Vec::new());
        }
        let history = searcher.QueryHistory(0, count)?;
        Ok((0..history.Count()?)
            .filter_map(|index| {
                let read = || -> windows::core::Result<WindowsUpdateItem> {
                    let entry = history.get_Item(index)?;
                    let title = entry.Title()?.display().to_string();
                    let result = entry.ResultCode()?;
                    Ok(WindowsUpdateItem {
                        id: entry.UpdateIdentity()?.UpdateID()?.display().to_string(),
                        kb_ids: title_kb_ids(&title),
                        title,
                        size_mb: 0,
                        is_mandatory: false,
                        is_installed: entry.Operation()? == uoInstallation
                            && (result == orcSucceeded
                                || (result == orcSucceededWithErrors && entry.HResult()? >= 0)),
                        date: automation_date(entry.Date()?).unwrap_or_default(),
                    })
                };
                read().ok()
            })
            .collect())
    }
}

pub(crate) fn get_update_history() -> Result<Vec<WindowsUpdateItem>, String> {
    with_instance(&UpdateSession, |session: IUpdateSession| {
        update_history(&unsafe { session.CreateUpdateSearcher() }?)
    })
}

pub(crate) fn check_windows_updates() -> Result<UpdateSummary, String> {
    with_instance(&UpdateSession, |session: IUpdateSession| unsafe {
        let searcher = session.CreateUpdateSearcher()?;
        let result = searcher.Search(&BSTR::from("IsInstalled=0 and Type='Software'"))?;
        let code = result.ResultCode()?;
        if code != orcSucceeded && code != orcSucceededWithErrors {
            return Err(Error::new(
                windows::Win32::Foundation::E_FAIL,
                format!("Windows Update search returned result code {}", code.0),
            ));
        }
        let updates = result.Updates()?;
        let mut pending = Vec::new();
        for index in 0..updates.Count()? {
            let update = updates.get_Item(index)?;
            let ids = update.KBArticleIDs()?;
            let mut kb_ids = Vec::new();
            for index in 0..ids.Count()? {
                let id = ids.get_Item(index)?.display().to_string();
                kb_ids.push(if id.starts_with("KB") {
                    id
                } else {
                    format!("KB{id}")
                });
            }
            pending.push(WindowsUpdateItem {
                id: update.Identity()?.UpdateID()?.display().to_string(),
                title: update.Title()?.display().to_string(),
                kb_ids,
                size_mb: (VarR8FromDec(&update.MaxDownloadSize()?)? / 1_048_576.0).ceil() as u64,
                is_mandatory: update.IsMandatory()?.as_bool(),
                is_installed: update.IsInstalled()?.as_bool(),
                date: automation_date(update.LastDeploymentChangeTime()?).unwrap_or_default(),
            });
        }
        Ok(UpdateSummary {
            pending,
            history: update_history(&searcher)?,
            last_checked: format_time(GetLocalTime()),
        })
    })
}

const TYPING: &str = r"Software\Microsoft\TabletTip\1.7";

fn language_settings(locale_name: String) -> core_model::LanguageRegionSettings {
    use crate::reg::read_user_dword;
    use windows::Win32::{System::Registry::HKEY_CURRENT_USER, UI::Input::KeyboardAndMouse::*};
    let intl = Key::open(HKEY_CURRENT_USER, r"Control Panel\International", KEY_READ).ok();
    let mut layouts = vec![HKL::default(); unsafe { GetKeyboardLayoutList(None) }.max(0) as usize];
    if !layouts.is_empty() {
        let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) };
        layouts.truncate(count.max(0) as usize);
    }
    core_model::LanguageRegionSettings {
        locale_name,
        short_date_format: intl
            .as_ref()
            .and_then(|key| key.string("sShortDate"))
            .unwrap_or_default(),
        time_format: intl
            .as_ref()
            .and_then(|key| key.string("sTimeFormat"))
            .unwrap_or_default(),
        keyboard_layouts: layouts
            .iter()
            .map(|layout| format!("{:08X}", layout.0 as usize as u32))
            .collect(),
        autocorrect_enabled: read_user_dword(TYPING, "EnableAutocorrect").unwrap_or(1) != 0,
        highlight_misspelled: read_user_dword(TYPING, "EnableSpellchecking").unwrap_or(1) != 0,
    }
}

pub(crate) fn set_language_typing_toggles(
    autocorrect: bool,
    highlight_misspelled: bool,
) -> Result<(), String> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    let key = Key::create(HKEY_CURRENT_USER, TYPING)?;
    key.set_dword("EnableAutocorrect", autocorrect.into())?;
    key.set_dword("EnableSpellchecking", highlight_misspelled.into())
}

fn update_policy() -> core_model::UpdatePolicyState {
    let settings = Key::open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
        KEY_READ,
    )
    .ok();
    let download_mode = crate::reg::read_dword(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\DeliveryOptimization\Config",
        "DODownloadMode",
    );
    let read = |name, default| {
        settings
            .as_ref()
            .and_then(|key| key.dword(name))
            .filter(|h| *h <= 23)
            .unwrap_or(default)
    };
    core_model::UpdatePolicyState {
        active_hours_start: read("ActiveHoursStart", 8),
        active_hours_end: read("ActiveHoursEnd", 17),
        paused_until: settings
            .and_then(|key| key.string("PauseUpdatesExpiryTime"))
            .filter(|date| !date.is_empty()),
        delivery_opt_p2p: matches!(download_mode, Some(1..=3)),
    }
}
