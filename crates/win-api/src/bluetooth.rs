use crate::decode_wide;
use core_model::{BluetoothDeviceInfo, BluetoothState};
use std::collections::HashMap;
use windows::{
    Devices::Radios::*,
    Win32::{
        Devices::{Bluetooth::*, DeviceAndDriverInstallation::*, Properties::*},
        Foundation::*,
        System::WinRT::*,
    },
    core::{BOOL, GUID, PCWSTR},
};

fn on_mta<T: Send + 'static>(
    run: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
) -> Result<T, String> {
    std::thread::Builder::new()
        .name("Bluetooth radio".into())
        .spawn(move || {
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe { RoUninitialize() };
                }
            }
            let _apartment = Apartment;
            run()
        })
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| "Bluetooth radio worker failed".to_owned())?
        .map_err(|e| e.to_string())
}

fn radio_state() -> Result<(bool, bool), String> {
    on_mta(|| {
        let radios = Radio::GetRadiosAsync()?.join()?;
        let mut available = false;
        let mut on = false;
        for index in 0..radios.Size()? {
            let radio = radios.GetAt(index)?;
            if radio.Kind()? == RadioKind::Bluetooth {
                available = true;
                on |= radio.State()? == RadioState::On;
            }
        }
        Ok((available, on))
    })
}

fn classic_radio_present() -> bool {
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let mut radio = HANDLE::default();
    if let Ok(search) = unsafe { BluetoothFindFirstRadio(&params, &mut radio) } {
        unsafe {
            let _ = CloseHandle(radio);
            let _ = BluetoothFindRadioClose(search);
        }
        true
    } else {
        false
    }
}

fn battery_levels() -> HashMap<u64, u8> {
    // This property is optional and can live on the paired device or on a Bluetooth profile node.
    const BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    const FLAGS: u32 = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut levels = HashMap::new();
    for bus in [
        windows::core::w!("BTHENUM"),
        windows::core::w!("BTHLE"),
        windows::core::w!("BTHHFENUM"),
    ] {
        let mut size = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, bus, FLAGS) } != CR_SUCCESS || size == 0
        {
            continue;
        }
        let mut ids = vec![0; size as usize];
        if unsafe { CM_Get_Device_ID_ListW(bus, &mut ids, FLAGS) } != CR_SUCCESS {
            continue;
        }
        let mut offset = 0;
        for id in ids
            .split_inclusive(|&unit| unit == 0)
            .take_while(|id| id.len() > 1)
        {
            let ptr = PCWSTR(ids[offset..].as_ptr());
            offset += id.len();
            let key = decode_wide(id).to_ascii_uppercase();
            let field = key
                .split('\\')
                .find_map(|part| part.strip_prefix("DEV_"))
                .or_else(|| {
                    key.rsplit('\\').next().and_then(|part| {
                        part.split('&').find(|field| {
                            field.len() == 12 && field.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
                    })
                });
            let Some(address) = field
                .and_then(|part| part.get(..12))
                .and_then(|part| u64::from_str_radix(part, 16).ok())
            else {
                continue;
            };
            let mut node = 0;
            if unsafe { CM_Locate_DevNodeW(&mut node, ptr, CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS
            {
                continue;
            }
            let (mut value, mut kind, mut bytes) = (0u8, DEVPROPTYPE::default(), 1);
            if unsafe {
                CM_Get_DevNode_PropertyW(node, &BATTERY, &mut kind, Some(&mut value), &mut bytes, 0)
            } == CR_SUCCESS
                && kind == DEVPROP_TYPE_BYTE
                && bytes == 1
                && value <= 100
            {
                levels.entry(address).or_insert(value);
            }
        }
    }
    levels
}

pub(crate) fn get_bluetooth_state() -> Result<BluetoothState, String> {
    let (radio_available, radio_on) = match radio_state() {
        Ok(state @ (true, _)) => state,
        _ => {
            let present = classic_radio_present();
            (present, present)
        }
    };
    let mut devices = Vec::new();
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: BOOL(1),
        fReturnRemembered: BOOL(1),
        fReturnConnected: BOOL(1),
        ..Default::default()
    };
    let mut device = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    if let Ok(search) = unsafe { BluetoothFindFirstDevice(&params, &mut device) } {
        let battery = battery_levels();
        loop {
            let address = unsafe { device.Address.Anonymous.ullLong };
            let address_formatted = address.to_be_bytes()[2..]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(":");
            devices.push(BluetoothDeviceInfo {
                address,
                address_formatted,
                name: decode_wide(&device.szName),
                connected: device.fConnected.as_bool(),
                remembered: device.fRemembered.as_bool(),
                authenticated: device.fAuthenticated.as_bool(),
                battery_percent: battery.get(&address).copied(),
            });
            if unsafe { BluetoothFindNextDevice(search, &mut device) }.is_err() {
                break;
            }
        }
        unsafe {
            let _ = BluetoothFindDeviceClose(search);
        }
    }
    Ok(BluetoothState {
        radio_available,
        radio_on,
        devices,
    })
}

pub(crate) fn set_bluetooth_radio(enable: bool) -> Result<(), String> {
    on_mta(move || {
        if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
            return Err(windows::core::Error::new(
                ERROR_ACCESS_DENIED.to_hresult(),
                "Windows denied Bluetooth radio access",
            ));
        }
        let radios = Radio::GetRadiosAsync()?.join()?;
        let mut found = false;
        for index in 0..radios.Size()? {
            let radio = radios.GetAt(index)?;
            if radio.Kind()? != RadioKind::Bluetooth {
                continue;
            }
            found = true;
            let state = if enable {
                RadioState::On
            } else {
                RadioState::Off
            };
            if radio.State()? != state
                && radio.SetStateAsync(state)?.join()? != RadioAccessStatus::Allowed
            {
                return Err(windows::core::Error::new(
                    ERROR_ACCESS_DENIED.to_hresult(),
                    "Windows denied Bluetooth radio access",
                ));
            }
        }
        if !found {
            return Err(windows::core::Error::new(
                ERROR_NOT_FOUND.to_hresult(),
                "No Bluetooth radio found",
            ));
        }
        Ok(())
    })
}

pub(crate) fn remove_bluetooth_device(address: u64) -> Result<(), String> {
    if address == 0 || address >> 48 != 0 {
        return Err("Invalid Bluetooth address".into());
    }
    let mut value = BLUETOOTH_ADDRESS::default();
    value.Anonymous.ullLong = address;
    WIN32_ERROR(unsafe { BluetoothRemoveDevice(&value) })
        .ok()
        .map_err(|e| e.to_string())
}
