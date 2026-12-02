use crate::decode_wide;
use core_model::{BatteryStatus, PowerPlanInfo};
use windows::{
    Win32::{Foundation::*, System::Power::*},
    core::GUID,
};

const VIDEO: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const VIDEO_TIMEOUT: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const SLEEP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
const SLEEP_TIMEOUT: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);

const PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const BUTTONS: GUID = GUID::from_u128(0x4f971e89_eebd_4455_a8de_9e59040e7347);
const LID: GUID = GUID::from_u128(0x5ca83367_6e45_459f_a27b_476b1d01c936);
const POWER_BUTTON: GUID = GUID::from_u128(0x7648efa3_dd9c_4e3e_b566_50f929386280);
const MAX_CPU: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);

fn friendly_name(guid: &GUID) -> Option<String> {
    let mut size = 0;
    unsafe { PowerReadFriendlyName(None, Some(guid), None, None, None, &mut size) }
        .ok()
        .ok()?;
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    unsafe {
        PowerReadFriendlyName(
            None,
            Some(guid),
            None,
            None,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
        )
    }
    .ok()
    .ok()?;
    Some(decode_wide(&buffer))
}

pub(crate) fn list_power_plans() -> Result<Vec<PowerPlanInfo>, String> {
    let mut active = std::ptr::null_mut();
    unsafe { PowerGetActiveScheme(None, &mut active) }
        .ok()
        .map_err(|e| e.to_string())?;
    if active.is_null() {
        return Err("Windows returned no active power scheme".into());
    }
    let active_guid = unsafe { *active };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(active.cast())));
    }
    let mut plans = Vec::new();
    for index in 0.. {
        let mut guid = GUID::zeroed();
        let mut size = size_of::<GUID>() as u32;
        let status = unsafe {
            PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some((&mut guid as *mut GUID).cast()),
                &mut size,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status.ok().map_err(|e| e.to_string())?;
        let timeout = |ac, group: &GUID, setting: &GUID| {
            let mut value = 0;
            let result = unsafe {
                if ac {
                    PowerReadACValueIndex(None, Some(&guid), Some(group), Some(setting), &mut value)
                } else {
                    WIN32_ERROR(PowerReadDCValueIndex(
                        None,
                        Some(&guid),
                        Some(group),
                        Some(setting),
                        &mut value,
                    ))
                }
            };
            (result == ERROR_SUCCESS).then_some(value)
        };
        let id = format!("{guid:?}");
        plans.push(PowerPlanInfo {
            name: friendly_name(&guid).unwrap_or_else(|| id.clone()),
            is_builtin: core_model::is_builtin_power_plan(&id),
            guid: id,
            ac_max_cpu_percent: timeout(true, &PROCESSOR, &MAX_CPU),
            dc_max_cpu_percent: timeout(false, &PROCESSOR, &MAX_CPU),
            ac_lid_action: timeout(true, &BUTTONS, &LID),
            dc_lid_action: timeout(false, &BUTTONS, &LID),
            ac_power_button_action: timeout(true, &BUTTONS, &POWER_BUTTON),
            dc_power_button_action: timeout(false, &BUTTONS, &POWER_BUTTON),
            active: guid == active_guid,
            ac_display_timeout_sec: timeout(true, &VIDEO, &VIDEO_TIMEOUT),
            dc_display_timeout_sec: timeout(false, &VIDEO, &VIDEO_TIMEOUT),
            ac_sleep_timeout_sec: timeout(true, &SLEEP, &SLEEP_TIMEOUT),
            dc_sleep_timeout_sec: timeout(false, &SLEEP, &SLEEP_TIMEOUT),
        });
    }
    Ok(plans)
}

pub(crate) fn set_active_power_plan(guid: &str) -> Result<(), String> {
    let guid = guid.trim();
    let guid = guid
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(guid);
    if guid.len() != 36
        || !guid.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err("Invalid power plan GUID".into());
    }
    let value = u128::from_str_radix(&guid.replace('-', ""), 16).map_err(|e| e.to_string())?;
    let status = unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(value))) };
    if status == ERROR_ACCESS_DENIED {
        let response = crate::elevated_client::execute_admin_command(
            core_model::rpc::AdminCommand::SetActivePowerPlan { guid: guid.into() },
        )?;
        return if response.ok {
            Ok(())
        } else {
            Err(response.message)
        };
    }
    status.ok().map_err(|e| e.to_string())
}

pub(crate) fn get_battery_status() -> Result<BatteryStatus, String> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.map_err(|e| e.to_string())?;
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let present = status.BatteryFlag != 255 && status.BatteryFlag & 128 == 0;
    let (design, full) = if present {
        battery_capacities()
    } else {
        (None, None)
    };
    Ok(BatteryStatus {
        present,
        design_capacity_mwh: design,
        full_charge_capacity_mwh: full,
        health_percent: design.zip(full).map(|(design, full)| {
            ((u64::from(full) * 100 + u64::from(design) / 2) / u64::from(design)).min(100) as u8
        }),
        hibernate_enabled: crate::reg::read_dword(
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Power",
            "HibernateEnabled",
        )
        .map(|v| v != 0),
        ac_online: status.ACLineStatus == 1,
        charge_percent: (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
        remaining_seconds: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime),
    })
}

fn battery_capacities() -> (Option<u32>, Option<u32>) {
    use windows::{Win32::Devices::DeviceAndDriverInstallation::*, core::PCWSTR};
    struct DeviceSet(HDEVINFO);
    impl Drop for DeviceSet {
        fn drop(&mut self) {
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
    let Ok(set) = (unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_BATTERY),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }) else {
        return (None, None);
    };
    let set = DeviceSet(set);
    let (mut design, mut full) = (0u32, 0u32);
    for index in 0..100 {
        let mut interface = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe {
            SetupDiEnumDeviceInterfaces(set.0, None, &GUID_DEVICE_BATTERY, index, &mut interface)
        }
        .is_err()
        {
            break;
        }
        if let Some(info) = read_battery(set.0, &interface) {
            if info.Capabilities & BATTERY_SYSTEM_BATTERY == 0
                || info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0
            {
                continue;
            }
            if info.DesignedCapacity != u32::MAX
                && info.FullChargedCapacity != u32::MAX
                && info.DesignedCapacity != 0
                && info.FullChargedCapacity != 0
            {
                design = design.saturating_add(info.DesignedCapacity);
                full = full.saturating_add(info.FullChargedCapacity);
            }
        }
    }
    ((design != 0).then_some(design), (full != 0).then_some(full))
}

fn read_battery(
    set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    interface: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVICE_INTERFACE_DATA,
) -> Option<BATTERY_INFORMATION> {
    use windows::{
        Win32::{
            Devices::DeviceAndDriverInstallation::*, Storage::FileSystem::*,
            System::IO::DeviceIoControl,
        },
        core::PCWSTR,
    };
    let mut required = 0;
    let _ = unsafe {
        SetupDiGetDeviceInterfaceDetailW(set, interface, None, 0, Some(&mut required), None)
    };
    if required < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
        return None;
    }
    let mut buffer = vec![0usize; (required as usize).div_ceil(size_of::<usize>())];
    let detail = buffer
        .as_mut_ptr()
        .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    unsafe {
        (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        SetupDiGetDeviceInterfaceDetailW(set, interface, Some(detail), required, None, None)
            .ok()?;
    }
    let path = unsafe { std::ptr::addr_of!((*detail).DevicePath).cast::<u16>() };
    let battery = unsafe {
        CreateFileW(
            PCWSTR(path),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()?;
    struct Battery(HANDLE);
    impl Drop for Battery {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    let battery = Battery(battery);
    let (wait, mut tag, mut bytes) = (0u32, 0u32, 0);
    unsafe {
        DeviceIoControl(
            battery.0,
            IOCTL_BATTERY_QUERY_TAG,
            Some((&wait as *const u32).cast()),
            4,
            Some((&mut tag as *mut u32).cast()),
            4,
            Some(&mut bytes),
            None,
        )
        .ok()?;
    }
    if tag == 0 || bytes != 4 {
        return None;
    }
    let query = BATTERY_QUERY_INFORMATION {
        BatteryTag: tag,
        InformationLevel: BatteryInformation,
        AtRate: 0,
    };
    let mut info = BATTERY_INFORMATION::default();
    unsafe {
        DeviceIoControl(
            battery.0,
            IOCTL_BATTERY_QUERY_INFORMATION,
            Some((&query as *const BATTERY_QUERY_INFORMATION).cast()),
            size_of::<BATTERY_QUERY_INFORMATION>() as u32,
            Some((&mut info as *mut BATTERY_INFORMATION).cast()),
            size_of::<BATTERY_INFORMATION>() as u32,
            Some(&mut bytes),
            None,
        )
        .ok()?;
    }
    (bytes as usize >= size_of::<BATTERY_INFORMATION>()).then_some(info)
}
