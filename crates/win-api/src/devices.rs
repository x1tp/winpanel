use crate::{decode_wide, wide};
use core_model::{
    DeviceNodeInfo, GameControllerInfo, InputSettings, PrinterInfo, rpc::is_critical_device,
};
use std::{ffi::c_void, sync::OnceLock};
use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, FreeLibrary, WIN32_ERROR},
        Graphics::Printing::*,
        Media::Multimedia::*,
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            SystemInformation::GetSystemDirectoryW,
        },
        UI::{Input::XboxController::*, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, PWSTR, s},
};

struct XInputLibrary {
    // The cached module reference keeps the exports loaded for the process lifetime.
    _module: usize,
    get_state: GetState,
    get_capabilities: Option<GetCapabilities>,
    get_battery: Option<GetBattery>,
    set_state: Option<SetState>,
}

impl XInputLibrary {
    fn cached() -> Option<&'static Self> {
        static LIBRARY: OnceLock<Option<XInputLibrary>> = OnceLock::new();
        LIBRARY.get_or_init(Self::load).as_ref()
    }

    fn load() -> Option<Self> {
        let mut directory = [0; 260];
        let length = unsafe { GetSystemDirectoryW(Some(&mut directory)) } as usize;
        if length == 0 || length >= directory.len() {
            return None;
        }
        let directory = decode_wide(&directory[..length]);
        ["xinput1_4.dll", "xinput9_1_0.dll"]
            .into_iter()
            .find_map(|name| {
                let path = wide(&format!(r"{directory}\{name}"));
                unsafe {
                    let module = LoadLibraryW(PCWSTR(path.as_ptr())).ok()?;
                    let Some(get_state) = GetProcAddress(module, s!("XInputGetState")) else {
                        let _ = FreeLibrary(module);
                        return None;
                    };
                    Some(Self {
                        _module: module.0 as usize,
                        get_state: std::mem::transmute::<_, GetState>(get_state),
                        get_capabilities: GetProcAddress(module, s!("XInputGetCapabilities"))
                            .map(|f| std::mem::transmute::<_, GetCapabilities>(f)),
                        get_battery: GetProcAddress(module, s!("XInputGetBatteryInformation"))
                            .map(|f| std::mem::transmute::<_, GetBattery>(f)),
                        set_state: GetProcAddress(module, s!("XInputSetState"))
                            .map(|f| std::mem::transmute::<_, SetState>(f)),
                    })
                }
            })
    }
}

type GetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
type GetCapabilities = unsafe extern "system" fn(u32, XINPUT_FLAG, *mut XINPUT_CAPABILITIES) -> u32;
type GetBattery =
    unsafe extern "system" fn(u32, BATTERY_DEVTYPE, *mut XINPUT_BATTERY_INFORMATION) -> u32;
type SetState = unsafe extern "system" fn(u32, *const XINPUT_VIBRATION) -> u32;

pub(crate) fn list_game_controllers() -> Result<Vec<GameControllerInfo>, String> {
    let mut controllers = Vec::new();
    if let Some(library) = XInputLibrary::cached() {
        controllers.extend(read_xinput(library));
    }
    // WinMM joystick IDs and XInput slots are independent. Keep both API labels
    // so a wheel or joystick sharing the same numeric slot remains visible.
    controllers.extend((0..unsafe { joyGetNumDevs() }).filter_map(read_winmm_controller));
    Ok(controllers)
}

fn read_xinput(library: &XInputLibrary) -> Vec<GameControllerInfo> {
    let XInputLibrary {
        get_state,
        get_capabilities,
        get_battery,
        ..
    } = *library;
    (0..4)
        .filter_map(|slot| {
            let mut state = XINPUT_STATE::default();
            if unsafe { get_state(slot, &mut state) } != 0 {
                return None;
            }
            let mut capabilities = XINPUT_CAPABILITIES::default();
            let subtype = get_capabilities
                .filter(|get| unsafe { get(slot, XINPUT_FLAG_ALL, &mut capabilities) } == 0)
                .map(|_| capabilities.SubType);
            let kind = match subtype {
                Some(XINPUT_DEVSUBTYPE_WHEEL) => "XInput Wheel",
                Some(XINPUT_DEVSUBTYPE_ARCADE_STICK) => "XInput Arcade Stick",
                Some(XINPUT_DEVSUBTYPE_FLIGHT_STICK) => "XInput Flight Stick",
                Some(XINPUT_DEVSUBTYPE_DANCE_PAD) => "XInput Dance Pad",
                Some(
                    XINPUT_DEVSUBTYPE_GUITAR
                    | XINPUT_DEVSUBTYPE_GUITAR_ALTERNATE
                    | XINPUT_DEVSUBTYPE_GUITAR_BASS,
                ) => "XInput Guitar",
                Some(XINPUT_DEVSUBTYPE_DRUM_KIT) => "XInput Drum Kit",
                _ => "XInput Gamepad",
            };
            let battery_level = get_battery.and_then(|get| {
                let mut battery = XINPUT_BATTERY_INFORMATION::default();
                if unsafe { get(slot, BATTERY_DEVTYPE_GAMEPAD, &mut battery) } != 0 {
                    return None;
                }
                match (battery.BatteryType, battery.BatteryLevel) {
                    (BATTERY_TYPE_WIRED, _) => Some("Wired"),
                    (BATTERY_TYPE_DISCONNECTED | BATTERY_TYPE_UNKNOWN, _) => None,
                    (_, BATTERY_LEVEL_FULL) => Some("Full"),
                    (_, BATTERY_LEVEL_MEDIUM) => Some("Medium"),
                    (_, BATTERY_LEVEL_LOW) => Some("Low"),
                    (_, BATTERY_LEVEL_EMPTY) => Some("Empty"),
                    _ => None,
                }
                .map(str::to_owned)
            });
            let gamepad = state.Gamepad;
            let buttons = [
                (XINPUT_GAMEPAD_A, "A"),
                (XINPUT_GAMEPAD_B, "B"),
                (XINPUT_GAMEPAD_X, "X"),
                (XINPUT_GAMEPAD_Y, "Y"),
                (XINPUT_GAMEPAD_LEFT_SHOULDER, "LB"),
                (XINPUT_GAMEPAD_RIGHT_SHOULDER, "RB"),
                (XINPUT_GAMEPAD_BACK, "Back"),
                (XINPUT_GAMEPAD_START, "Start"),
                (XINPUT_GAMEPAD_LEFT_THUMB, "LS"),
                (XINPUT_GAMEPAD_RIGHT_THUMB, "RS"),
                (XINPUT_GAMEPAD_DPAD_UP, "D-Up"),
                (XINPUT_GAMEPAD_DPAD_DOWN, "D-Down"),
                (XINPUT_GAMEPAD_DPAD_LEFT, "D-Left"),
                (XINPUT_GAMEPAD_DPAD_RIGHT, "D-Right"),
            ];
            let axis = |value: i16| f32::from(value) / if value < 0 { 32768.0 } else { 32767.0 };
            Some(GameControllerInfo {
                id: format!("xinput:{slot}"),
                name: format!("{kind} {}", slot + 1),
                kind: kind.into(),
                slot,
                xinput_index: Some(slot),
                connected: true,
                battery_level,
                left_x: axis(gamepad.sThumbLX),
                left_y: axis(gamepad.sThumbLY),
                right_x: axis(gamepad.sThumbRX),
                right_y: axis(gamepad.sThumbRY),
                left_trigger: f32::from(gamepad.bLeftTrigger) / 255.0,
                right_trigger: f32::from(gamepad.bRightTrigger) / 255.0,
                pressed_buttons: buttons
                    .into_iter()
                    .filter(|(flag, _)| gamepad.wButtons.0 & flag.0 != 0)
                    .map(|(_, label)| label.into())
                    .collect(),
                pov_degrees: None,
            })
        })
        .collect()
}

fn read_winmm_controller(slot: u32) -> Option<GameControllerInfo> {
    let mut caps = JOYCAPSW::default();
    let mut state = JOYINFOEX {
        dwSize: size_of::<JOYINFOEX>() as u32,
        dwFlags: (JOY_RETURNX
            | JOY_RETURNY
            | JOY_RETURNZ
            | JOY_RETURNR
            | JOY_RETURNPOV
            | JOY_RETURNBUTTONS) as u32,
        ..Default::default()
    };
    if unsafe { joyGetDevCapsW(slot as usize, &mut caps, size_of::<JOYCAPSW>() as u32) } != 0
        || unsafe { joyGetPosEx(slot, &mut state) } != 0
    {
        return None;
    }
    let axis = |value: u32, min: u32, max: u32| {
        if max <= min {
            0.0
        } else {
            2.0 * (value.clamp(min, max) - min) as f32 / (max - min) as f32 - 1.0
        }
    };
    let product_name = caps.szPname;
    let name = decode_wide(&product_name);
    Some(GameControllerInfo {
        id: format!("winmm:{slot}"),
        name: format!("WinMM joystick {} ({name})", slot + 1),
        kind: "HID / DirectInput Joystick (WinMM)".into(),
        slot,
        xinput_index: None,
        connected: true,
        battery_level: None,
        left_x: axis(state.dwXpos, caps.wXmin, caps.wXmax),
        left_y: axis(state.dwYpos, caps.wYmin, caps.wYmax),
        right_x: axis(state.dwZpos, caps.wZmin, caps.wZmax),
        right_y: axis(state.dwRpos, caps.wRmin, caps.wRmax),
        left_trigger: 0.0,
        right_trigger: 0.0,
        pressed_buttons: (0..caps.wNumButtons.min(32))
            .filter(|button| state.dwButtons & (1 << button) != 0)
            .map(|button| format!("Button {}", button + 1))
            .collect(),
        pov_degrees: (caps.wCaps & JOYCAPS_HASPOV != 0 && state.dwPOV < 36000)
            .then_some(state.dwPOV / 100),
    })
}

pub(crate) fn test_controller_rumble(xinput_index: u32) -> Result<(), String> {
    if xinput_index >= 4 {
        return Err("XInput slot must be between 0 and 3".into());
    }
    // Serialize pulses so one caller cannot stop another caller's pulse early.
    static RUMBLE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _pulse = RUMBLE.lock().map_err(|error| error.to_string())?;
    let library = XInputLibrary::cached().ok_or("XInput is unavailable")?;
    let set = library.set_state.ok_or("XInput rumble is unavailable")?;
    let apply = |motors: &XINPUT_VIBRATION| {
        WIN32_ERROR(unsafe { set(xinput_index, motors) })
            .ok()
            .map_err(|error| error.to_string())
    };
    apply(&XINPUT_VIBRATION {
        wLeftMotorSpeed: 32000,
        wRightMotorSpeed: 24000,
    })?;
    std::thread::sleep(std::time::Duration::from_millis(280));
    apply(&XINPUT_VIBRATION::default())
}

pub(crate) fn list_devices() -> Result<Vec<DeviceNodeInfo>, String> {
    let ids = loop {
        let mut len = 0;
        let status = unsafe { CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR::null(), 0) };
        if status != CR_SUCCESS {
            return Err(format!(
                "Could not size the device list (CONFIGRET {})",
                status.0
            ));
        }
        let mut ids = vec![0u16; len as usize];
        let status = unsafe { CM_Get_Device_ID_ListW(PCWSTR::null(), &mut ids, 0) };
        match status {
            CR_SUCCESS => break ids,
            CR_BUFFER_SMALL => continue,
            _ => return Err(format!("Could not list devices (CONFIGRET {})", status.0)),
        }
    };
    let mut devices = Vec::new();
    for id in ids
        .split_inclusive(|&ch| ch == 0)
        .take_while(|id| id.len() > 1)
    {
        let mut node = 0;
        if unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
            != CR_SUCCESS
        {
            continue;
        }
        let mut status = CM_DEVNODE_STATUS_FLAGS::default();
        let mut problem = CM_PROB::default();
        if unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) } != CR_SUCCESS {
            continue;
        }
        let instance_id = decode_wide(id);
        let name = device_property(node, CM_DRP_FRIENDLYNAME)
            .or_else(|| device_property(node, CM_DRP_DEVICEDESC))
            .unwrap_or_else(|| instance_id.clone());
        let class_name = device_property(node, CM_DRP_CLASS).unwrap_or_default();
        let enabled = problem != CM_PROB_DISABLED;
        let has_problem = status.contains(DN_HAS_PROBLEM) || problem.0 != 0;
        let status_text = if !enabled {
            "Disabled".into()
        } else if has_problem {
            format!("Problem code {}", problem.0)
        } else if status.contains(DN_STARTED) {
            "Started".into()
        } else {
            "Not started".into()
        };
        devices.push(DeviceNodeInfo {
            is_critical: is_critical_device(&instance_id, &class_name),
            instance_id,
            name,
            class_name,
            manufacturer: device_property(node, CM_DRP_MFG).unwrap_or_default(),
            status_text,
            has_problem,
            problem_code: problem.0,
            enabled,
        });
    }
    devices.sort_by_cached_key(|device| {
        (device.class_name.to_lowercase(), device.name.to_lowercase())
    });
    Ok(devices)
}

fn device_property(node: u32, property: u32) -> Option<String> {
    let mut buffer = vec![0u16; 256];
    loop {
        let mut bytes = (buffer.len() * size_of::<u16>()) as u32;
        match unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                node,
                property,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut bytes,
                0,
            )
        } {
            CR_SUCCESS => return Some(decode_wide(&buffer)).filter(|value| !value.is_empty()),
            CR_BUFFER_SMALL => buffer.resize((bytes as usize).div_ceil(size_of::<u16>()), 0),
            _ => return None,
        }
    }
}

fn get_parameter<T: Default>(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Result<T, String> {
    let mut value = T::default();
    unsafe {
        SystemParametersInfoW(
            action,
            0,
            Some((&mut value as *mut T).cast()),
            Default::default(),
        )
    }
    .map_err(|error| format!("Reading system parameter {:#x}: {error}", action.0))?;
    Ok(value)
}

pub(crate) fn get_input_settings() -> Result<InputSettings, String> {
    let mouse = get_parameter(SPI_GETMOUSE)?;
    read_input_settings(mouse)
}

const TOUCHPAD: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchpad";
const AUTOPLAY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers";

fn read_input_settings(mouse: [i32; 3]) -> Result<InputSettings, String> {
    Ok(InputSettings {
        mouse_speed: get_parameter(SPI_GETMOUSESPEED)?,
        mouse_enhance_precision: mouse[2] != 0,
        wheel_scroll_lines: get_parameter(SPI_GETWHEELSCROLLLINES)?,
        keyboard_delay: get_parameter(SPI_GETKEYBOARDDELAY)?,
        keyboard_speed: get_parameter(SPI_GETKEYBOARDSPEED)?,
        touchpad_tap_to_click: crate::reg::read_user_dword(TOUCHPAD, "TapsEnabled").unwrap_or(1)
            != 0,
        touchpad_natural_scroll: crate::reg::read_user_dword(TOUCHPAD, "ScrollDirection")
            .unwrap_or(0)
            == 0,
        autoplay_enabled: crate::reg::read_user_dword(AUTOPLAY, "DisableAutoplay").unwrap_or(0)
            == 0,
    })
}

pub(crate) fn set_input_settings(settings: &InputSettings) -> Result<(), String> {
    let old_mouse: [i32; 3] = get_parameter(SPI_GETMOUSE)?;
    let old = read_input_settings(old_mouse)?;
    let mut new_mouse = old_mouse;
    if settings.mouse_enhance_precision != old.mouse_enhance_precision {
        new_mouse[2] = i32::from(settings.mouse_enhance_precision);
        if settings.mouse_enhance_precision && new_mouse[..2] == [0, 0] {
            new_mouse[..2].copy_from_slice(&[6, 10]);
        }
    }
    let changes = [
        (
            SPI_SETMOUSESPEED,
            0,
            0,
            old.mouse_speed as usize as *mut c_void,
            settings.mouse_speed.clamp(1, 20) as usize as *mut c_void,
        ),
        (
            SPI_SETWHEELSCROLLLINES,
            old.wheel_scroll_lines,
            if settings.wheel_scroll_lines == u32::MAX {
                u32::MAX
            } else {
                settings.wheel_scroll_lines.clamp(1, 12)
            },
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ),
        (
            SPI_SETKEYBOARDDELAY,
            old.keyboard_delay,
            settings.keyboard_delay.min(3),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ),
        (
            SPI_SETKEYBOARDSPEED,
            old.keyboard_speed,
            settings.keyboard_speed.min(31),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ),
    ];
    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    let set = |action, value, data: *mut c_void| unsafe {
        SystemParametersInfoW(action, value, Some(data), flags)
    };
    let mut applied = Vec::new();
    let result = (|| {
        for (action, old_value, new_value, old_data, new_data) in changes {
            if old_value != new_value || old_data != new_data {
                set(action, new_value, new_data)?;
                applied.push((action, old_value, old_data));
            }
        }
        if old_mouse != new_mouse {
            set(SPI_SETMOUSE, 0, new_mouse.as_mut_ptr().cast())?;
        }
        Ok::<(), Error>(())
    })();
    if let Err(error) = result {
        let mut message = format!("Could not set input settings: {error}");
        for (action, value, data) in applied.into_iter().rev() {
            if let Err(error) = set(action, value, data) {
                message.push_str(&format!(
                    ". Restoring system parameter {:#x} failed: {error}",
                    action.0
                ));
            }
        }
        return Err(message);
    }
    for (path, name, before, after) in [
        (
            TOUCHPAD,
            "TapsEnabled",
            old.touchpad_tap_to_click,
            settings.touchpad_tap_to_click,
        ),
        (
            TOUCHPAD,
            "ScrollDirection",
            !old.touchpad_natural_scroll,
            !settings.touchpad_natural_scroll,
        ),
        (
            AUTOPLAY,
            "DisableAutoplay",
            !old.autoplay_enabled,
            !settings.autoplay_enabled,
        ),
    ] {
        if before != after {
            crate::reg::write_user_dword(path, name, after.into())?;
        }
    }
    Ok(())
}

pub(crate) fn list_printers() -> Result<Vec<PrinterInfo>, String> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut bytes = 0;
    let mut count = 0;
    let mut buffer = Vec::<usize>::new();
    loop {
        // Level 2 returns a native structure array followed by pointed-to data.
        let data = unsafe {
            std::slice::from_raw_parts_mut(
                buffer.as_mut_ptr().cast::<u8>(),
                buffer.len() * size_of::<usize>(),
            )
        };
        match unsafe { EnumPrintersW(flags, PCWSTR::null(), 2, Some(data), &mut bytes, &mut count) }
        {
            Ok(()) => break,
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                buffer.resize((bytes as usize).div_ceil(size_of::<usize>()), 0);
            }
            Err(error) => return Err(format!("Could not list printers: {error}")),
        }
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    if count as usize > buffer.len() * size_of::<usize>() / size_of::<PRINTER_INFO_2W>() {
        return Err("Windows returned an invalid printer list".into());
    }
    let default = default_printer()?;
    let entries = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<PRINTER_INFO_2W>(), count as usize)
    };
    let mut printers = Vec::with_capacity(entries.len());
    for entry in entries {
        let read = |value: PWSTR| {
            if value.is_null() {
                String::new()
            } else {
                String::from_utf16_lossy(unsafe { value.as_wide() })
            }
        };
        let name = read(entry.pPrinterName);
        let status = match entry.Status {
            0 => "Ready".into(),
            status if status & PRINTER_STATUS_OFFLINE != 0 => "Offline".into(),
            status if status & PRINTER_STATUS_ERROR != 0 => "Error".into(),
            status if status & PRINTER_STATUS_PRINTING != 0 => "Printing".into(),
            status if status & PRINTER_STATUS_PAUSED != 0 => "Paused".into(),
            status => format!("Status {status:#x}"),
        };
        printers.push(PrinterInfo {
            is_default: default
                .as_ref()
                .is_some_and(|default| default.to_lowercase() == name.to_lowercase()),
            name,
            driver_name: read(entry.pDriverName),
            port_name: read(entry.pPortName),
            status,
            jobs: entry.cJobs,
        });
    }
    printers.sort_by_cached_key(|printer| printer.name.to_lowercase());
    Ok(printers)
}

fn default_printer() -> Result<Option<String>, String> {
    let mut len = 0;
    let mut buffer = Vec::<u16>::new();
    loop {
        let ptr = (!buffer.is_empty()).then(|| PWSTR(buffer.as_mut_ptr()));
        if unsafe { GetDefaultPrinterW(ptr, &mut len) }.as_bool() {
            return Ok(Some(decode_wide(&buffer)));
        }
        let error = Error::from_thread();
        if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
            return Ok(None);
        }
        if error.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult() {
            return Err(format!("Could not read the default printer: {error}"));
        }
        buffer.resize(len as usize, 0);
    }
}

pub(crate) fn set_default_printer(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.contains('\0') {
        return Err("Invalid printer name".into());
    }
    unsafe { SetDefaultPrinterW(PCWSTR(wide(name).as_ptr())) }
        .ok()
        .map_err(|error| format!("Could not set {name} as the default printer: {error}"))
}
