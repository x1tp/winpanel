use crate::{decode_wide, reg::Key, system, wide};
use core_model::{AppGpuPreference, DisplayInfo, DisplayMode, DisplayTopology, GpuPreference};
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Devices::Display::*, Foundation::*, Graphics::Gdi::*, System::Registry::*,
        UI::Shell::GetScaleFactorForMonitor,
    },
    core::PCWSTR,
};

fn header<T>(
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
    adapter: LUID,
    id: u32,
) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size_of::<T>() as u32,
        adapterId: adapter,
        id,
    }
}

type DisplayConfiguration = (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>);

fn display_configuration() -> Result<DisplayConfiguration, String> {
    for _ in 0..5 {
        let mut path_count = 0;
        let mut mode_count = 0;
        unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        }
        .ok()
        .map_err(|e| e.to_string())?;
        if path_count == 0 {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        result.ok().map_err(|e| e.to_string())?;
        paths.truncate(path_count as usize);
        modes.truncate(mode_count as usize);
        return Ok((paths, modes));
    }
    Err("Display topology kept changing during enumeration".into())
}

fn mode_at(device: &[u16], index: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(device.as_ptr()),
            index,
            &mut mode,
            ENUM_DISPLAY_SETTINGS_FLAGS(0),
        )
    }
    .as_bool()
    .then_some(mode)
}

#[repr(C)]
struct AdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: i32,
    bits_per_color_channel: u32,
    active_color_mode: i32,
}

fn hdr(target: &DISPLAYCONFIG_PATH_TARGET_INFO, modern: bool) -> (bool, bool, bool) {
    if modern {
        let mut info = AdvancedColorInfo2 {
            header: header::<AdvancedColorInfo2>(
                DISPLAYCONFIG_DEVICE_INFO_TYPE(15),
                target.adapterId,
                target.id,
            ),
            flags: 0,
            color_encoding: 0,
            bits_per_color_channel: 0,
            active_color_mode: 0,
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } == 0 {
            return (
                info.flags & (1 << 4) != 0,
                info.flags & (1 << 5) != 0,
                info.active_color_mode == 2,
            );
        }
    }
    let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            target.adapterId,
            target.id,
        ),
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } != 0 {
        return (false, false, false);
    }
    let flags = unsafe { info.Anonymous.value };
    (flags & 1 != 0, flags & 2 != 0, !modern && flags & 2 != 0)
}

pub(crate) fn list_displays() -> Result<Vec<DisplayInfo>, String> {
    let modern = system::build_number().is_ok_and(|build| build >= 26100);
    let mut displays = Vec::new();
    for path in display_configuration()?.0 {
        let source = path.sourceInfo;
        let target = path.targetInfo;
        let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                source.adapterId,
                source.id,
            ),
            ..Default::default()
        };
        WIN32_ERROR(unsafe { DisplayConfigGetDeviceInfo(&mut source_name.header) } as u32)
            .ok()
            .map_err(|e| e.to_string())?;
        let device = &source_name.viewGdiDeviceName;
        let gdi_device_name = decode_wide(device);
        let current = mode_at(device, ENUM_CURRENT_SETTINGS)
            .ok_or_else(|| format!("No current mode for {gdi_device_name}"))?;
        let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(
                DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                target.adapterId,
                target.id,
            ),
            ..Default::default()
        };
        let friendly = if unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0 {
            decode_wide(&name.monitorFriendlyDeviceName)
        } else {
            String::new()
        };
        let position = unsafe { current.Anonymous1.Anonymous2.dmPosition };
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: position.x,
                    y: position.y,
                },
                MONITOR_DEFAULTTONULL,
            )
        };
        let mut monitor_info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let is_primary = unsafe { GetMonitorInfoW(monitor, &mut monitor_info) }.as_bool()
            && monitor_info.dwFlags & 1 != 0;
        let (dpi_scale_percent, available_scales, dpi_change_supported) =
            match dpi_info(source.adapterId, source.id) {
                Ok(info) => {
                    let recommended = info.recommended();
                    let max_index = info.max_index();
                    let current =
                        (recommended + i64::from(info.current)).clamp(0, max_index as i64);
                    (
                        DPI_SCALES[current as usize],
                        DPI_SCALES[..=max_index].to_vec(),
                        true,
                    )
                }
                Err(_) => {
                    let scale = unsafe { GetScaleFactorForMonitor(monitor) }
                        .map(|value| value.0 as u32)
                        .unwrap_or(100);
                    (scale, vec![scale], false)
                }
            };
        let (hdr_supported, hdr_enabled, hdr_active) = hdr(&target, modern);
        let mut available_modes = Vec::new();
        for idx in 0.. {
            let Some(mode) = mode_at(device, ENUM_DISPLAY_SETTINGS_MODE(idx)) else {
                break;
            };
            if mode.dmBitsPerPel != current.dmBitsPerPel {
                continue;
            }
            let mode = DisplayMode {
                width: mode.dmPelsWidth,
                height: mode.dmPelsHeight,
                refresh_hz: mode.dmDisplayFrequency,
            };
            if !available_modes.contains(&mode) {
                available_modes.push(mode);
            }
        }
        displays.push(DisplayInfo {
            id: format!(
                "{}:{}:{}",
                target.adapterId.HighPart, target.adapterId.LowPart, target.id
            ),
            adapter_luid_low: target.adapterId.LowPart,
            adapter_luid_high: target.adapterId.HighPart,
            target_id: target.id,
            source_id: source.id,
            friendly_name: if friendly.is_empty() {
                gdi_device_name.clone()
            } else {
                friendly
            },
            gdi_device_name,
            is_primary,
            x: position.x,
            y: position.y,
            width: current.dmPelsWidth,
            height: current.dmPelsHeight,
            refresh_hz: current.dmDisplayFrequency,
            rotation_deg: match target.rotation {
                DISPLAYCONFIG_ROTATION_ROTATE90 => 90,
                DISPLAYCONFIG_ROTATION_ROTATE180 => 180,
                DISPLAYCONFIG_ROTATION_ROTATE270 => 270,
                _ => 0,
            },
            dpi_scale_percent,
            hdr_supported,
            hdr_enabled,
            hdr_active,
            dpi_change_supported,
            available_scales,
            brightness_percent: monitor_brightness(monitor),
            available_modes,
        });
    }
    displays.sort_by_key(|display| !display.is_primary);
    Ok(displays)
}

#[derive(Serialize, Deserialize)]
struct ModeSnapshot {
    device: String,
    width: u32,
    height: u32,
    frequency: u32,
    bits_per_pixel: u32,
    flags: u32,
    x: i32,
    y: i32,
    orientation: u32,
    fixed_output: u32,
    fields: u32,
}

fn device_name(device: &str) -> Result<Vec<u16>, String> {
    if !device
        .strip_prefix(r"\\.\DISPLAY")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Invalid GDI display name".into());
    }
    Ok(wide(device))
}

fn change(device: &[u16], mode: &DEVMODEW, apply_flags: CDS_TYPE) -> Result<(), String> {
    for flags in [CDS_TEST, apply_flags] {
        let result = unsafe {
            ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), Some(mode), None, flags, None)
        };
        if result != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("ChangeDisplaySettingsExW returned {}", result.0));
        }
    }
    Ok(())
}

pub(crate) fn apply_display_mode(device: &str, requested: &DisplayMode) -> Result<Vec<u8>, String> {
    if requested.width == 0 || requested.height == 0 {
        return Err("Display dimensions must be nonzero".into());
    }
    let name = device_name(device)?;
    let mut current = mode_at(&name, ENUM_CURRENT_SETTINGS).ok_or("Display is unavailable")?;
    let snapshot = mode_snapshot(device, &current)?;
    current.dmDriverExtra = 0;
    current.dmFields =
        DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYORIENTATION | DM_DISPLAYFREQUENCY;
    current.dmPelsWidth = requested.width;
    current.dmPelsHeight = requested.height;
    current.dmDisplayFrequency = requested.refresh_hz;
    change(&name, &current, CDS_TYPE(0))?;
    Ok(snapshot)
}

fn mode_snapshot(device: &str, current: &DEVMODEW) -> Result<Vec<u8>, String> {
    let old = unsafe { current.Anonymous1.Anonymous2 };
    serde_json::to_vec(&DisplaySnapshot::Mode(ModeSnapshot {
        device: device.into(),
        width: current.dmPelsWidth,
        height: current.dmPelsHeight,
        frequency: current.dmDisplayFrequency,
        bits_per_pixel: current.dmBitsPerPel,
        flags: unsafe { current.Anonymous2.dmDisplayFlags },
        x: old.dmPosition.x,
        y: old.dmPosition.y,
        orientation: old.dmDisplayOrientation.0,
        fixed_output: old.dmDisplayFixedOutput.0,
        fields: current.dmFields.0,
    }))
    .map_err(|e| e.to_string())
}

pub(crate) fn revert_display_snapshot(snapshot: &[u8]) -> Result<(), String> {
    let old = match parse_snapshot(snapshot)? {
        DisplaySnapshot::Mode(mode) => mode,
        DisplaySnapshot::Topology { paths, modes } => {
            let paths: Vec<_> = paths
                .into_iter()
                .map(|path| unsafe {
                    std::mem::transmute::<[u32; 18], DISPLAYCONFIG_PATH_INFO>(path)
                })
                .collect();
            let modes: Vec<_> = modes.into_iter().map(ModeRecord::into_native).collect();
            return apply_configuration(&paths, &modes, SET_DISPLAY_CONFIG_FLAGS(0));
        }
    };
    let name = device_name(&old.device)?;
    let mut mode = mode_at(&name, ENUM_CURRENT_SETTINGS).ok_or("Display is unavailable")?;
    mode.dmDriverExtra = 0;
    mode.dmFields = DEVMODE_FIELD_FLAGS(old.fields)
        & (DM_POSITION
            | DM_DISPLAYORIENTATION
            | DM_DISPLAYFIXEDOUTPUT
            | DM_BITSPERPEL
            | DM_PELSWIDTH
            | DM_PELSHEIGHT
            | DM_DISPLAYFLAGS
            | DM_DISPLAYFREQUENCY);
    mode.dmPelsWidth = old.width;
    mode.dmPelsHeight = old.height;
    mode.dmDisplayFrequency = old.frequency;
    mode.dmBitsPerPel = old.bits_per_pixel;
    mode.Anonymous2.dmDisplayFlags = old.flags;
    mode.Anonymous1.Anonymous2 = DEVMODEW_0_1 {
        dmPosition: POINTL { x: old.x, y: old.y },
        dmDisplayOrientation: DEVMODE_DISPLAY_ORIENTATION(old.orientation),
        dmDisplayFixedOutput: DEVMODE_DISPLAY_FIXED_OUTPUT(old.fixed_output),
    };
    change(&name, &mode, CDS_TYPE(0))
}

pub(crate) fn set_display_hdr(
    low: u32,
    high: i32,
    target_id: u32,
    enable: bool,
) -> Result<(), String> {
    // The HDR and legacy Advanced Color packets share the header and a one-bit enable field.
    let mut packet = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
        header: header::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(
            DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            LUID {
                LowPart: low,
                HighPart: high,
            },
            target_id,
        ),
        Anonymous: DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE_0 {
            value: enable.into(),
        },
    };
    if system::build_number().is_ok_and(|build| build >= 26100) {
        packet.header.r#type = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
    }
    WIN32_ERROR(unsafe { DisplayConfigSetDeviceInfo(&packet.header) } as u32)
        .ok()
        .map_err(|e| e.to_string())
}

pub(crate) fn apply_display_rotation(device: &str, rotation_deg: u32) -> Result<Vec<u8>, String> {
    let orientation = match rotation_deg {
        0 => DMDO_DEFAULT,
        90 => DMDO_90,
        180 => DMDO_180,
        270 => DMDO_270,
        _ => return Err("Display rotation must be 0, 90, 180, or 270 degrees".into()),
    };
    let name = device_name(device)?;
    let mut current = mode_at(&name, ENUM_CURRENT_SETTINGS).ok_or("Display is unavailable")?;
    let snapshot = mode_snapshot(device, &current)?;
    let old = unsafe { current.Anonymous1.Anonymous2.dmDisplayOrientation };
    let portrait = |value| matches!(value, DMDO_90 | DMDO_270);
    if portrait(old) != portrait(orientation) {
        std::mem::swap(&mut current.dmPelsWidth, &mut current.dmPelsHeight);
    }
    current.Anonymous1.Anonymous2.dmDisplayOrientation = orientation;
    current.dmDriverExtra = 0;
    current.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYORIENTATION;
    change(&name, &current, CDS_TYPE(0))?;
    Ok(snapshot)
}

pub(crate) fn set_display_primary(device: &str) -> Result<(), String> {
    let name = device_name(device)?;
    let selected = mode_at(&name, ENUM_CURRENT_SETTINGS).ok_or("Display is unavailable")?;
    let origin = unsafe { selected.Anonymous1.Anonymous2.dmPosition };
    let mut displays = Vec::new();
    let mut found = false;
    for index in 0.. {
        let mut row = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut row, 0) }.as_bool() {
            break;
        }
        if !row.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
            continue;
        }
        let mut mode = mode_at(&row.DeviceName, ENUM_CURRENT_SETTINGS)
            .ok_or_else(|| format!("No current mode for {}", decode_wide(&row.DeviceName)))?;
        mode.dmDriverExtra = 0;
        mode.dmFields = DM_POSITION;
        let mut shifted = mode;
        let position = unsafe { mode.Anonymous1.Anonymous2.dmPosition };
        shifted.Anonymous1.Anonymous2.dmPosition = POINTL {
            x: position
                .x
                .checked_sub(origin.x)
                .ok_or("Display X position overflow")?,
            y: position
                .y
                .checked_sub(origin.y)
                .ok_or("Display Y position overflow")?,
        };
        let primary = decode_wide(&row.DeviceName) == device;
        found |= primary;
        displays.push((
            row.DeviceName,
            mode,
            shifted,
            row.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE),
            primary,
        ));
    }
    if !found {
        return Err("Display is not attached to the desktop".into());
    }
    let stage = |name: &[u16], mode: &DEVMODEW, primary| {
        let flags = CDS_UPDATEREGISTRY
            | CDS_NORESET
            | if primary {
                CDS_SET_PRIMARY
            } else {
                Default::default()
            };
        unsafe { ChangeDisplaySettingsExW(PCWSTR(name.as_ptr()), Some(mode), None, flags, None) }
    };
    let commit = || unsafe {
        ChangeDisplaySettingsExW(PCWSTR::null(), None, None, Default::default(), None)
    };
    let status = displays
        .iter()
        .map(|(name, _, mode, _, primary)| stage(name, mode, *primary))
        .find(|status| *status != DISP_CHANGE_SUCCESSFUL)
        .unwrap_or_else(commit);
    if status != DISP_CHANGE_SUCCESSFUL {
        let mut restored = true;
        for (name, mode, _, was_primary, _) in &displays {
            restored &= stage(name, mode, *was_primary) == DISP_CHANGE_SUCCESSFUL;
        }
        restored &= commit() == DISP_CHANGE_SUCCESSFUL;
        let detail = if restored {
            ""
        } else {
            ". Restoring the previous layout also failed"
        };
        return Err(format!(
            "Could not set the primary display (result {}){detail}",
            status.0
        ));
    }
    Ok(())
}

const DPI_SCALES: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

#[repr(C)]
struct DpiInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    min: i32,
    current: i32,
    max: i32,
}

impl DpiInfo {
    fn recommended(&self) -> i64 {
        -i64::from(self.min)
    }

    fn max_index(&self) -> usize {
        (self.recommended() + i64::from(self.max)).min((DPI_SCALES.len() - 1) as i64) as usize
    }
}

fn dpi_info(adapter: LUID, source_id: u32) -> Result<DpiInfo, String> {
    let mut info = DpiInfo {
        header: header::<DpiInfo>(DISPLAYCONFIG_DEVICE_INFO_TYPE(-3), adapter, source_id),
        min: 0,
        current: 0,
        max: 0,
    };
    WIN32_ERROR(unsafe { DisplayConfigGetDeviceInfo(&mut info.header) } as u32)
        .ok()
        .map_err(|e| format!("Could not query display DPI scaling: {e}"))?;
    if info.min > 0 || info.max < 0 || info.recommended() >= DPI_SCALES.len() as i64 {
        return Err("Windows returned an unsupported display DPI scale range".into());
    }
    Ok(info)
}

pub(crate) fn set_display_dpi_scale(
    low: u32,
    high: i32,
    source_id: u32,
    percent: u32,
) -> Result<(), String> {
    #[repr(C)]
    struct SetDpi {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
        relative: i32,
    }
    let adapter = LUID {
        LowPart: low,
        HighPart: high,
    };
    let info = dpi_info(adapter, source_id)?;
    let index = DPI_SCALES
        .iter()
        .position(|&scale| scale == percent)
        .ok_or_else(|| format!("{percent}% is not a supported Windows DPI scale step"))?;
    let packet = SetDpi {
        header: header::<SetDpi>(DISPLAYCONFIG_DEVICE_INFO_TYPE(-4), adapter, source_id),
        relative: (index as i32 - info.recommended() as i32).clamp(info.min, info.max),
    };
    WIN32_ERROR(unsafe { DisplayConfigSetDeviceInfo(&packet.header) } as u32)
        .ok()
        .map_err(|e| format!("Could not set display DPI scaling: {e}"))
}

#[derive(Serialize, Deserialize)]
enum DisplaySnapshot {
    Mode(ModeSnapshot),
    Topology {
        paths: Vec<[u32; 18]>,
        modes: Vec<ModeRecord>,
    },
}

#[derive(Serialize, Deserialize)]
struct ModeRecord {
    id: u32,
    luid_low: u32,
    luid_high: i32,
    mode: CcdMode,
}

#[derive(Serialize, Deserialize)]
enum CcdMode {
    Source([u32; 5]),
    Target([u32; 12]),
}

impl ModeRecord {
    fn from_native(mode: DISPLAYCONFIG_MODE_INFO) -> Result<Self, String> {
        // QDC_ONLY_ACTIVE_PATHS without virtual-mode awareness returns source and target modes.
        // These two native payloads consist entirely of integer fields with no padding.
        let payload = unsafe {
            match mode.infoType {
                DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE => {
                    CcdMode::Source(std::mem::transmute::<DISPLAYCONFIG_SOURCE_MODE, [u32; 5]>(
                        mode.Anonymous.sourceMode,
                    ))
                }
                DISPLAYCONFIG_MODE_INFO_TYPE_TARGET => {
                    CcdMode::Target(std::mem::transmute::<DISPLAYCONFIG_TARGET_MODE, [u32; 12]>(
                        mode.Anonymous.targetMode,
                    ))
                }
                _ => return Err("Windows returned an unsupported CCD mode type".into()),
            }
        };
        Ok(Self {
            id: mode.id,
            luid_low: mode.adapterId.LowPart,
            luid_high: mode.adapterId.HighPart,
            mode: payload,
        })
    }

    fn into_native(self) -> DISPLAYCONFIG_MODE_INFO {
        let (info_type, payload) = unsafe {
            match self.mode {
                CcdMode::Source(words) => (
                    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                    DISPLAYCONFIG_MODE_INFO_0 {
                        sourceMode: std::mem::transmute::<[u32; 5], DISPLAYCONFIG_SOURCE_MODE>(
                            words,
                        ),
                    },
                ),
                CcdMode::Target(words) => (
                    DISPLAYCONFIG_MODE_INFO_TYPE_TARGET,
                    DISPLAYCONFIG_MODE_INFO_0 {
                        targetMode: std::mem::transmute::<[u32; 12], DISPLAYCONFIG_TARGET_MODE>(
                            words,
                        ),
                    },
                ),
            }
        };
        DISPLAYCONFIG_MODE_INFO {
            infoType: info_type,
            id: self.id,
            adapterId: LUID {
                LowPart: self.luid_low,
                HighPart: self.luid_high,
            },
            Anonymous: payload,
        }
    }
}

fn parse_snapshot(snapshot: &[u8]) -> Result<DisplaySnapshot, String> {
    serde_json::from_slice(snapshot)
        .or_else(|_| serde_json::from_slice::<ModeSnapshot>(snapshot).map(DisplaySnapshot::Mode))
        .map_err(|e| e.to_string())
}

fn apply_configuration(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    flags: SET_DISPLAY_CONFIG_FLAGS,
) -> Result<(), String> {
    WIN32_ERROR(unsafe {
        SetDisplayConfig(
            Some(paths),
            Some(modes),
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | flags,
        )
    } as u32)
    .ok()
    .map_err(|e| format!("Could not apply captured display configuration: {e}"))
}

pub(crate) fn commit_display_snapshot(snapshot: &[u8]) -> Result<(), String> {
    match parse_snapshot(snapshot)? {
        DisplaySnapshot::Mode(old) => {
            let name = device_name(&old.device)?;
            let mut live = mode_at(&name, ENUM_CURRENT_SETTINGS).ok_or("Display is unavailable")?;
            live.dmDriverExtra = 0;
            change(&name, &live, CDS_UPDATEREGISTRY)
        }
        DisplaySnapshot::Topology { .. } => {
            let (paths, modes) = display_configuration()?;
            apply_configuration(&paths, &modes, SDC_SAVE_TO_DATABASE)
        }
    }
}

pub(crate) fn apply_display_topology(topology: DisplayTopology) -> Result<Vec<u8>, String> {
    let (paths, modes) = display_configuration()?;
    // DISPLAYCONFIG_PATH_INFO consists entirely of integer fields with no padding.
    let paths = paths
        .into_iter()
        .map(|path| unsafe { std::mem::transmute::<DISPLAYCONFIG_PATH_INFO, [u32; 18]>(path) })
        .collect();
    let modes = modes
        .into_iter()
        .map(ModeRecord::from_native)
        .collect::<Result<_, _>>()?;
    let snapshot = serde_json::to_vec(&DisplaySnapshot::Topology { paths, modes })
        .map_err(|e| e.to_string())?;
    set_display_topology(topology)?;
    Ok(snapshot)
}

fn set_display_topology(topology: DisplayTopology) -> Result<(), String> {
    let flag = match topology {
        DisplayTopology::Extend => SDC_TOPOLOGY_EXTEND,
        DisplayTopology::Clone => SDC_TOPOLOGY_CLONE,
        DisplayTopology::InternalOnly => SDC_TOPOLOGY_INTERNAL,
        DisplayTopology::ExternalOnly => SDC_TOPOLOGY_EXTERNAL,
    };
    WIN32_ERROR(unsafe { SetDisplayConfig(None, None, SDC_APPLY | flag) } as u32)
        .ok()
        .map_err(|e| format!("Could not change display topology: {e}"))
}

struct PhysicalMonitors(Vec<PHYSICAL_MONITOR>);

impl PhysicalMonitors {
    fn open(monitor: HMONITOR) -> windows::core::Result<Self> {
        let mut count = 0;
        unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }?;
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if count != 0 {
            unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut monitors) }?;
        }
        Ok(Self(monitors))
    }
}

impl Drop for PhysicalMonitors {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            let _ = unsafe { DestroyPhysicalMonitors(&self.0) };
        }
    }
}

fn brightness_range(monitor: HANDLE) -> Option<(u32, u32, u32)> {
    let (mut min, mut current, mut max) = (0, 0, 0);
    let supported = unsafe { GetMonitorBrightness(monitor, &mut min, &mut current, &mut max) };
    (supported != 0 && min < max).then_some((min, current, max))
}

fn monitor_brightness(monitor: HMONITOR) -> Option<u32> {
    let physical = PhysicalMonitors::open(monitor).ok()?;
    let (min, current, max) = physical
        .0
        .iter()
        .find_map(|row| brightness_range(row.hPhysicalMonitor))?;
    let range = u64::from(max - min);
    let offset = u64::from(current.clamp(min, max) - min);
    Some(((offset * 100 + range / 2) / range) as u32)
}

pub(crate) fn set_display_brightness(device: &str, percent: u32) -> Result<(), String> {
    struct Lookup<'a> {
        device: &'a str,
        monitor: Option<HMONITOR>,
    }
    unsafe extern "system" fn find(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> windows::core::BOOL {
        let lookup = unsafe { &mut *(data.0 as *mut Lookup<'_>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool()
            && decode_wide(&info.szDevice) == lookup.device
        {
            lookup.monitor = Some(monitor);
            return false.into();
        }
        true.into()
    }
    device_name(device)?;
    let mut lookup = Lookup {
        device,
        monitor: None,
    };
    // The callback returns FALSE to stop enumeration once it finds the monitor.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(find),
            LPARAM((&mut lookup as *mut Lookup<'_>) as isize),
        )
    };
    let monitor = lookup.monitor.ok_or("Display is unavailable")?;
    let physical = PhysicalMonitors::open(monitor)
        .map_err(|e| format!("Could not open DDC/CI monitors for {device}: {e}"))?;
    let mut supported = false;
    for row in &physical.0 {
        if let Some((min, _, max)) = brightness_range(row.hPhysicalMonitor) {
            supported = true;
            let offset = (u64::from(max - min) * u64::from(percent.min(100)) + 50) / 100;
            if unsafe { SetMonitorBrightness(row.hPhysicalMonitor, min + offset as u32) } == 0 {
                return Err(format!(
                    "Could not set DDC/CI brightness for {device}: {}",
                    windows::core::Error::from_thread()
                ));
            }
        }
    }
    if !supported {
        return Err(format!("DDC/CI brightness is unsupported for {device}"));
    }
    Ok(())
}

const GPU_PREFERENCES: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

pub(crate) fn list_app_gpu_preferences() -> Result<Vec<AppGpuPreference>, String> {
    let Some(key) = Key::open_optional(HKEY_CURRENT_USER, GPU_PREFERENCES, KEY_READ)? else {
        return Ok(Vec::new());
    };
    Ok(key
        .value_names()?
        .into_iter()
        .filter_map(|exe_path| {
            let value = key.string(&exe_path)?;
            let preference = value.split(';').find_map(|part| match part {
                "GpuPreference=0" => Some(GpuPreference::Auto),
                "GpuPreference=1" => Some(GpuPreference::PowerSaving),
                "GpuPreference=2" => Some(GpuPreference::HighPerformance),
                _ => None,
            })?;
            Some(AppGpuPreference {
                exe_path,
                preference,
            })
        })
        .collect())
}

pub(crate) fn set_app_gpu_preference(
    exe_path: &str,
    preference: Option<GpuPreference>,
) -> Result<(), String> {
    if exe_path.trim().is_empty() || exe_path.contains('\0') {
        return Err("Invalid executable path".into());
    }
    if let Some(preference) = preference {
        let value = match preference {
            GpuPreference::Auto => "GpuPreference=0;",
            GpuPreference::PowerSaving => "GpuPreference=1;",
            GpuPreference::HighPerformance => "GpuPreference=2;",
        };
        let key = Key::create(HKEY_CURRENT_USER, GPU_PREFERENCES)?;
        let previous = key.string(exe_path).unwrap_or_default();
        let mut settings = value.to_owned();
        for option in previous
            .split(';')
            .filter(|s| !s.is_empty() && !s.starts_with("GpuPreference="))
        {
            settings.push_str(option);
            settings.push(';');
        }
        key.set_string(exe_path, &settings)?;
    } else if let Some(key) = Key::open_optional(HKEY_CURRENT_USER, GPU_PREFERENCES, KEY_SET_VALUE)?
    {
        key.delete_value_if_present(exe_path)?;
    }
    Ok(())
}
