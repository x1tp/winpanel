mod settings;
mod streamline;

use core_model::{
    rpc::{AdminCommand, AdminEvent, AdminResponse, FirewallRuleSelector, is_critical_device},
    undo::encode_startup_approved,
};
use std::{
    ffi::OsString,
    net::IpAddr,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::PathBuf,
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::*,
        NetworkManagement::{IpHelper::*, Ndis::NET_LUID_LH, WindowsFirewall::*},
        Security::*,
        System::{
            Com::*,
            Ole::IEnumVARIANT,
            Power::*,
            Registry::*,
            Services::*,
            Shutdown::*,
            SystemInformation::GetSystemDirectoryW,
            TaskScheduler::*,
            Threading::{CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken},
            Time::*,
            UpdateAgent::*,
            Variant::*,
        },
    },
    core::{BOOL, BSTR, Error, GUID, Interface, PCWSTR, PWSTR, Ref, implement, w},
};

#[link(name = "dnsapi")]
unsafe extern "system" {
    fn DnsFlushResolverCache() -> BOOL;
}

pub(super) fn execute(
    command: AdminCommand,
    emit: &mut dyn FnMut(AdminEvent),
) -> Result<AdminResponse, String> {
    let mut reboot_required = false;
    let message = match command {
        AdminCommand::StreamlineApplyBatch { tweaks } => return Ok(streamline::apply(tweaks)),
        AdminCommand::StreamlineRevertBatch { items } => return Ok(streamline::revert(items)),
        AdminCommand::CreateSystemRestorePoint { description } => {
            return Ok(streamline::restore_point(&description));
        }
        AdminCommand::Ping => "Pong",
        AdminCommand::FlushDnsCache => {
            unsafe { DnsFlushResolverCache() }
                .ok()
                .map_err(|e| e.to_string())?;
            "DNS resolver cache flushed"
        }
        AdminCommand::SetServiceState {
            service_name,
            running,
        } => {
            set_service_state(service_name.trim(), running)?;
            if running {
                "Service started"
            } else {
                "Service stopped"
            }
        }
        AdminCommand::SetServiceStartType {
            service_name,
            start_type,
        } => {
            let start_type = match start_type.as_str() {
                "auto" => SERVICE_AUTO_START,
                "manual" => SERVICE_DEMAND_START,
                "disabled" => SERVICE_DISABLED,
                _ => return Err("Invalid service start type".into()),
            };
            let service = service(service_name.trim(), SERVICE_CHANGE_CONFIG)?;
            let keep = PCWSTR::null();
            unsafe {
                ChangeServiceConfigW(
                    service.0,
                    ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                    start_type,
                    SERVICE_ERROR(SERVICE_NO_CHANGE),
                    keep,
                    keep,
                    None,
                    keep,
                    keep,
                    keep,
                    keep,
                )
            }
            .map_err(|e| e.to_string())?;
            "Service start type updated"
        }
        AdminCommand::SetDnsServers {
            interface_index,
            servers,
        } => {
            set_dns(interface_index, servers)?;
            "DNS servers updated"
        }
        AdminCommand::SetAdapterEnabled {
            interface_index,
            enabled,
        } => {
            set_adapter_enabled(interface_index, enabled)?;
            if enabled {
                "Adapter enabled"
            } else {
                "Adapter disabled"
            }
        }
        AdminCommand::SetStartupState {
            location,
            name,
            enabled,
        } => {
            update_startup_entry(&location, &name, Some(enabled))?;
            "Startup entry state updated"
        }
        AdminCommand::RemoveStartupEntry { location, name } => {
            update_startup_entry(&location, &name, None)?;
            "Startup entry removed"
        }
        AdminCommand::SetDeviceEnabled {
            instance_id,
            enabled,
        } => {
            set_device_enabled(instance_id.trim(), enabled)?;
            if enabled {
                "Device enabled"
            } else {
                "Device disabled"
            }
        }
        AdminCommand::SetFirewallProfileEnabled { profile, enabled } => {
            set_firewall_profile_enabled(&profile, enabled)?;
            "Firewall profile updated"
        }
        AdminCommand::SetFirewallRuleEnabled { selector, enabled } => {
            mutate_firewall_rule(&selector, Some(enabled))?;
            "Firewall rule updated"
        }
        AdminCommand::CreateFirewallRule {
            name,
            direction,
            action,
            protocol,
            local_ports,
            application,
            description,
        } => {
            let direction = if direction == "Inbound" {
                NET_FW_RULE_DIR_IN
            } else {
                NET_FW_RULE_DIR_OUT
            };
            let action = if action == "Allow" {
                NET_FW_ACTION_ALLOW
            } else {
                NET_FW_ACTION_BLOCK
            };
            let protocol = match protocol.as_str() {
                "TCP" => NET_FW_IP_PROTOCOL_TCP,
                "UDP" => NET_FW_IP_PROTOCOL_UDP,
                _ => NET_FW_IP_PROTOCOL_ANY,
            };
            with_com_instance(&NetFwPolicy2, |policy: INetFwPolicy2| unsafe {
                let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                rule.SetName(&BSTR::from(name.as_str()))?;
                rule.SetDescription(&BSTR::from(description.as_str()))?;
                rule.SetDirection(direction)?;
                rule.SetAction(action)?;
                rule.SetProtocol(protocol.0)?;
                if !local_ports.trim().is_empty() {
                    rule.SetLocalPorts(&BSTR::from(local_ports.trim()))?;
                }
                if !application.trim().is_empty() {
                    rule.SetApplicationName(&BSTR::from(application.as_str()))?;
                }
                rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                rule.SetEnabled(true.into())?;
                policy.Rules()?.Add(&rule)
            })?;
            "Firewall rule created"
        }
        AdminCommand::DeleteFirewallRule { selector } => {
            mutate_firewall_rule(&selector, None)?;
            "Firewall rule deleted"
        }
        AdminCommand::SetScheduledTaskEnabled { task_path, enabled } => {
            set_scheduled_task_enabled(&task_path, enabled)?;
            "Scheduled task updated"
        }
        AdminCommand::RunScheduledTask { task_path } => {
            with_scheduled_task(&task_path, |task| unsafe {
                task.Run(&VARIANT::default()).map(|_| ())
            })?;
            "Scheduled task start requested"
        }
        AdminCommand::SetActivePowerPlan { guid } => {
            activate_power_plan(&power_guid(&guid)?)?;
            "Power plan activated"
        }
        AdminCommand::CreatePowerPlan {
            source_guid,
            name,
            activate,
        } => {
            let message = create_power_plan(&power_guid(&source_guid)?, name.trim(), activate)?;
            return Ok(AdminResponse {
                ok: true,
                message,
                reboot_required: false,
            });
        }
        AdminCommand::DeletePowerPlan { guid } => {
            if core_model::is_builtin_power_plan(&guid) {
                return Err("Refusing to delete a built-in Windows power plan".into());
            }
            let guid = power_guid(&guid)?;
            if active_power_plan()? == guid {
                return Err("Refusing to delete the active power plan".into());
            }
            unsafe { PowerDeleteScheme(None, &guid) }
                .ok()
                .map_err(|e| e.to_string())?;
            "Power plan deleted"
        }
        AdminCommand::UpdatePowerPlanSettings {
            guid,
            ac_display_timeout_sec,
            dc_display_timeout_sec,
            ac_sleep_timeout_sec,
            dc_sleep_timeout_sec,
            ac_max_cpu_percent,
            dc_max_cpu_percent,
            ac_lid_action,
            dc_lid_action,
            ac_power_button_action,
            dc_power_button_action,
        } => {
            update_power_plan(
                &power_guid(&guid)?,
                [
                    (
                        VIDEO,
                        VIDEO_TIMEOUT,
                        ac_display_timeout_sec,
                        dc_display_timeout_sec,
                    ),
                    (
                        SLEEP,
                        SLEEP_TIMEOUT,
                        ac_sleep_timeout_sec,
                        dc_sleep_timeout_sec,
                    ),
                    (PROCESSOR, MAX_CPU, ac_max_cpu_percent, dc_max_cpu_percent),
                    (BUTTONS, LID, ac_lid_action, dc_lid_action),
                    (
                        BUTTONS,
                        POWER_BUTTON,
                        ac_power_button_action,
                        dc_power_button_action,
                    ),
                ],
            )?;
            "Power plan settings updated"
        }
        AdminCommand::SetStaticIpv4 {
            interface_index,
            address,
            prefix_length,
            gateway,
        } => {
            settings::set_static_ipv4(
                interface_index,
                address.as_deref(),
                prefix_length,
                gateway.as_deref(),
            )?;
            "IPv4 settings updated"
        }
        AdminCommand::RevealWifiPassword {
            interface_guid,
            ssid,
        } => {
            return Ok(AdminResponse {
                ok: true,
                message: settings::reveal_wifi_password(&interface_guid, &ssid)?,
                reboot_required: false,
            });
        }
        AdminCommand::SetHibernateEnabled { enabled } => {
            settings::set_hibernate(enabled)?;
            if enabled {
                "Hibernation enabled"
            } else {
                "Hibernation disabled"
            }
        }
        AdminCommand::RenameComputer { new_name } => {
            settings::rename(new_name.trim())?;
            reboot_required = true;
            "Computer name updated"
        }
        AdminCommand::SetSystemEnvVar { name, value } => {
            settings::set_system_environment(name.trim(), value.as_deref())?;
            "System environment updated"
        }
        AdminCommand::CleanWindowsTemp => {
            return Ok(AdminResponse {
                ok: true,
                message: settings::clean_windows_temp()?,
                reboot_required: false,
            });
        }
        AdminCommand::SetHagsEnabled { enabled } => {
            settings::set_hags(enabled)?;
            reboot_required = true;
            "Hardware-accelerated GPU scheduling updated"
        }
        AdminCommand::SetDeveloperOptions {
            developer_mode,
            long_paths,
            sudo_mode,
        } => {
            settings::set_developer_options(developer_mode, long_paths, sudo_mode)?;
            "Developer options updated"
        }
        AdminCommand::SetRemoteDesktopEnabled { enabled } => {
            settings::set_remote_desktop(enabled)?;
            if enabled {
                "Remote Desktop enabled"
            } else {
                "Remote Desktop disabled"
            }
        }
        AdminCommand::WriteHostsFile { content } => {
            settings::write_hosts(&content)?;
            "Hosts file updated"
        }
        AdminCommand::SetUpdatePolicy {
            active_hours_start,
            active_hours_end,
            pause_days,
            delivery_opt_p2p,
        } => {
            settings::set_update_policy(
                active_hours_start,
                active_hours_end,
                pause_days,
                delivery_opt_p2p,
            )?;
            "Windows Update settings updated"
        }
        AdminCommand::SetTimeZone { timezone_id } => {
            set_time_zone(timezone_id.trim())?;
            "Time zone updated"
        }
        AdminCommand::InstallWindowsUpdates { update_ids } => {
            return install_updates(&update_ids, emit);
        }
        AdminCommand::RestartComputer => {
            restart_computer()?;
            "Restart scheduled in 5 seconds"
        }
        AdminCommand::SyncSystemTime => {
            sync_system_time()?;
            "System time synchronized"
        }
    };
    Ok(AdminResponse {
        ok: true,
        message: message.into(),
        reboot_required,
    })
}

struct RegistryKey(HKEY);

impl RegistryKey {
    fn open(path: PCWSTR, access: REG_SAM_FLAGS) -> Result<Self, String> {
        let mut key = HKEY::default();
        unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, None, access, &mut key) }
            .ok()
            .map_err(|error| error.to_string())?;
        Ok(Self(key))
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn update_startup_entry(location: &str, name: &str, enabled: Option<bool>) -> Result<(), String> {
    if location == "CommonStartup" {
        return settings::update_common_startup(name, enabled);
    }
    const RUN: PCWSTR = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let (view, approval_path) = match location {
        "HKLM" => (
            KEY_WOW64_64KEY,
            windows::core::w!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
            ),
        ),
        "HKLM32" => (
            KEY_WOW64_32KEY,
            windows::core::w!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
            ),
        ),
        _ => return Err("Invalid machine startup location".into()),
    };
    let value = super::wide(name);
    let value = PCWSTR(value.as_ptr());
    if let Some(enabled) = enabled {
        let run = RegistryKey::open(RUN, KEY_QUERY_VALUE | view)?;
        let mut bytes = 0;
        unsafe {
            RegGetValueW(
                run.0,
                PCWSTR::null(),
                value,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                None,
                None,
                Some(&mut bytes),
            )
        }
        .ok()
        .map_err(|error| format!("Reading startup entry {name}: {error}"))?;
        let mut key = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                approval_path,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_WOW64_64KEY,
                None,
                &mut key,
                None,
            )
        }
        .ok()
        .map_err(|error| format!("Opening StartupApproved: {error}"))?;
        let approved = RegistryKey(key);
        unsafe {
            RegSetValueExW(
                approved.0,
                value,
                None,
                REG_BINARY,
                Some(&encode_startup_approved(enabled)),
            )
        }
        .ok()
        .map_err(|error| format!("Updating startup entry {name}: {error}"))
    } else {
        let run = RegistryKey::open(RUN, KEY_SET_VALUE | view)?;
        unsafe { RegDeleteValueW(run.0, value) }
            .ok()
            .map_err(|error| format!("Removing startup entry {name}: {error}"))?;
        if let Ok(approved) = RegistryKey::open(approval_path, KEY_SET_VALUE | KEY_WOW64_64KEY) {
            unsafe {
                let _ = RegDeleteValueW(approved.0, value);
            }
        }
        Ok(())
    }
}

fn set_device_enabled(instance_id: &str, enabled: bool) -> Result<(), String> {
    let id = super::wide(instance_id);
    let mut node = 0;
    let status =
        unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) };
    if status != CR_SUCCESS {
        return Err(format!(
            "Could not locate device {instance_id} (CONFIGRET {})",
            status.0
        ));
    }
    if !enabled {
        let mut class = [0u16; 256];
        let mut bytes = size_of_val(&class) as u32;
        let status = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                node,
                CM_DRP_CLASS,
                None,
                Some(class.as_mut_ptr().cast()),
                &mut bytes,
                0,
            )
        };
        if status != CR_SUCCESS {
            return Err(format!(
                "Could not verify the class of device {instance_id} (CONFIGRET {})",
                status.0
            ));
        }
        let end = class.iter().position(|&ch| ch == 0).unwrap_or(class.len());
        let class = String::from_utf16_lossy(&class[..end]);
        if class.trim().is_empty() || is_critical_device(instance_id, &class) {
            return Err(format!(
                "Refusing to disable device '{instance_id}' (class '{class}')"
            ));
        }
    }
    let status = if enabled {
        unsafe { CM_Enable_DevNode(node, 0) }
    } else {
        unsafe { CM_Disable_DevNode(node, CM_DISABLE_PERSIST) }
    };
    if status != CR_SUCCESS {
        return Err(format!(
            "Could not change device {instance_id} (CONFIGRET {})",
            status.0
        ));
    }
    Ok(())
}

struct RuleVariant(VARIANT);

impl Drop for RuleVariant {
    fn drop(&mut self) {
        let _ = unsafe { VariantClear(&mut self.0) };
    }
}

fn mutate_firewall_rule(
    selector: &FirewallRuleSelector,
    enabled: Option<bool>,
) -> Result<(), String> {
    with_com_instance(&NetFwPolicy2, |policy: INetFwPolicy2| unsafe {
        let rules = policy.Rules()?;
        let enumerator: IEnumVARIANT = rules._NewEnum()?.cast()?;
        let equal = |left: &str, right: &str| left.to_lowercase() == right.to_lowercase();
        let mut matched = None;
        let mut matching_names = 0;
        loop {
            let mut item = RuleVariant(VARIANT::default());
            let mut fetched = 0;
            enumerator
                .Next(std::slice::from_mut(&mut item.0), &mut fetched)
                .ok()?;
            if fetched == 0 {
                break;
            }
            let data = &*item.0.Anonymous.Anonymous;
            let rule: INetFwRule = match data.vt {
                VT_DISPATCH => data.Anonymous.pdispVal.as_ref().map(|value| value.cast()),
                VT_UNKNOWN => data.Anonymous.punkVal.as_ref().map(|value| value.cast()),
                _ => None,
            }
            .ok_or_else(|| Error::from_hresult(E_UNEXPECTED))??;
            let name = rule.Name()?;
            if !equal(&name.display().to_string(), &selector.name) {
                continue;
            }
            matching_names += 1;
            let direction = match rule.Direction()? {
                NET_FW_RULE_DIR_IN => "Inbound".into(),
                NET_FW_RULE_DIR_OUT => "Outbound".into(),
                other => format!("Direction {}", other.0),
            };
            let protocol_id = rule.Protocol()?;
            let protocol = match protocol_id {
                1 => "ICMPv4".into(),
                6 => "TCP".into(),
                17 => "UDP".into(),
                58 => "ICMPv6".into(),
                256 => "Any".into(),
                other => other.to_string(),
            };
            let ports = match protocol_id {
                6 | 17 => rule.LocalPorts()?,
                _ => rule.LocalPorts().unwrap_or_default(),
            };
            let application = rule.ApplicationName()?;
            if equal(&direction, &selector.direction)
                && equal(&protocol, &selector.protocol)
                && equal(&ports.display().to_string(), &selector.local_ports)
                && equal(&application.display().to_string(), &selector.application)
            {
                if matched.is_some() {
                    return Ok(Err(
                        "Multiple firewall rules match that selector; refusing ambiguous change"
                            .into(),
                    ));
                }
                matched = Some((rule, name));
            }
        }
        let Some((rule, name)) = matched else {
            return Ok(Err("Firewall rule not found".into()));
        };
        if let Some(enabled) = enabled {
            rule.SetEnabled(enabled.into())?;
        } else if matching_names == 1 {
            rules.Remove(&name)?;
        } else {
            return Ok(Err("Another firewall rule shares this name. Windows removes firewall rules by name, so deletion would be ambiguous.".into()));
        }
        Ok(Ok(()))
    })?
}

fn with_com_instance<I: Interface, T>(
    class: &GUID,
    run: impl FnOnce(I) -> windows::core::Result<T>,
) -> Result<T, String> {
    com_instance(class, run).map_err(|error| error.to_string())
}

fn com_instance<I: Interface, T>(
    class: &GUID,
    run: impl FnOnce(I) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _apartment = if status == RPC_E_CHANGED_MODE {
        None
    } else {
        status.ok()?;
        Some(Apartment)
    };
    run(unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }?)
}

fn set_firewall_profile_enabled(profile: &str, enabled: bool) -> Result<(), String> {
    let profile = match profile {
        "domain" => NET_FW_PROFILE2_DOMAIN,
        "private" => NET_FW_PROFILE2_PRIVATE,
        "public" => NET_FW_PROFILE2_PUBLIC,
        _ => return Err("Invalid firewall profile".into()),
    };
    with_com_instance(&NetFwPolicy2, |policy: INetFwPolicy2| unsafe {
        policy.put_FirewallEnabled(profile, enabled.into())
    })
}

fn set_scheduled_task_enabled(path: &str, enabled: bool) -> Result<(), String> {
    with_scheduled_task(path, |task| unsafe { task.SetEnabled(enabled.into()) })
}

fn with_scheduled_task(
    path: &str,
    action: impl FnOnce(IRegisteredTask) -> windows::core::Result<()>,
) -> Result<(), String> {
    scheduled_task(path, action).map_err(|error| error.to_string())
}

fn scheduled_task<T>(
    path: &str,
    action: impl FnOnce(IRegisteredTask) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    let (folder, name) = path
        .rsplit_once('\\')
        .filter(|(_, name)| !name.is_empty())
        .ok_or_else(|| Error::new(E_INVALIDARG, "Invalid scheduled task path"))?;
    let folder = if folder.is_empty() { "\\" } else { folder };
    com_instance(&TaskScheduler, |service: ITaskService| unsafe {
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let task = service
            .GetFolder(&BSTR::from(folder))?
            .GetTask(&BSTR::from(name))?;
        action(task)
    })
}

fn sync_system_time() -> Result<(), String> {
    let system = system_directory()?;
    let result = Command::new(system.join("w32tm.exe"))
        .arg("/resync")
        .current_dir(system)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|error| format!("Could not run w32tm: {error}"))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let stdout = String::from_utf8_lossy(&result.stdout);
        return Err(format!(
            "w32tm exited with {}: {} {}",
            result.status,
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(())
}

struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn service(name: &str, access: u32) -> Result<Service, String> {
    let manager = Service(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|e| e.to_string())?,
    );
    unsafe { OpenServiceW(manager.0, PCWSTR(super::wide(name).as_ptr()), access) }
        .map(Service)
        .map_err(|e| e.to_string())
}

fn set_service_state(name: &str, running: bool) -> Result<(), String> {
    let service = service(
        name,
        SERVICE_QUERY_STATUS | if running { SERVICE_START } else { SERVICE_STOP },
    )?;
    let mut status = SERVICE_STATUS::default();
    let desired = if running {
        SERVICE_RUNNING
    } else {
        SERVICE_STOPPED
    };
    let pending = if running {
        SERVICE_START_PENDING
    } else {
        SERVICE_STOP_PENDING
    };
    unsafe { QueryServiceStatus(service.0, &mut status) }.map_err(|e| e.to_string())?;
    if status.dwCurrentState == desired {
        return Ok(());
    }
    if status.dwCurrentState != pending {
        let change = if running {
            unsafe { StartServiceW(service.0, None) }
        } else {
            unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }
        };
        if let Err(error) = change {
            let already_there = if running {
                ERROR_SERVICE_ALREADY_RUNNING
            } else {
                ERROR_SERVICE_NOT_ACTIVE
            };
            if error.code() != already_there.to_hresult() {
                return Err(error.to_string());
            }
        }
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        unsafe { QueryServiceStatus(service.0, &mut status) }.map_err(|e| e.to_string())?;
        if status.dwCurrentState == desired {
            return Ok(());
        }
        if status.dwCurrentState != pending {
            return Err(format!(
                "Service reported state {} and exit code {}",
                status.dwCurrentState.0, status.dwWin32ExitCode
            ));
        }
        if Instant::now() >= deadline {
            return Err("Timed out waiting for the service to change state".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn interface_luid(index: u32) -> Result<NET_LUID_LH, String> {
    let mut luid = NET_LUID_LH::default();
    unsafe { ConvertInterfaceIndexToLuid(index, &mut luid) }
        .ok()
        .map_err(|e| e.to_string())?;
    Ok(luid)
}

fn set_dns(index: u32, servers: Vec<String>) -> Result<(), String> {
    let luid = interface_luid(index)?;
    let mut guid = GUID::zeroed();
    unsafe { ConvertInterfaceLuidToGuid(&luid, &mut guid) }
        .ok()
        .map_err(|e| e.to_string())?;
    let mut ipv4 = Vec::new();
    let mut ipv6 = Vec::new();
    for server in servers {
        let address = server.parse::<IpAddr>().map_err(|e| e.to_string())?;
        if address.is_ipv4() {
            ipv4.push(address.to_string());
        } else {
            ipv6.push(address.to_string());
        }
    }
    let version = DNS_INTERFACE_SETTINGS_VERSION1;
    let mut old = DNS_INTERFACE_SETTINGS {
        Version: version,
        ..Default::default()
    };
    unsafe { GetInterfaceDnsSettings(guid, &mut old) }
        .ok()
        .map_err(|e| e.to_string())?;
    let old_ipv4 = unsafe {
        let old_servers = if old.NameServer.is_null() {
            Ok(String::new())
        } else {
            old.NameServer.to_string()
        };
        FreeInterfaceDnsSettings(&mut old);
        old_servers.map_err(|e| e.to_string())?
    };
    let set_servers = |ipv6: bool, servers: &str| {
        let mut servers = super::wide(servers);
        let flags = DNS_SETTING_NAMESERVER | if ipv6 { DNS_SETTING_IPV6 } else { 0 };
        let settings = DNS_INTERFACE_SETTINGS {
            Version: version,
            Flags: u64::from(flags),
            NameServer: PWSTR(servers.as_mut_ptr()),
            ..Default::default()
        };
        unsafe { SetInterfaceDnsSettings(guid, &settings) }.ok()
    };
    set_servers(false, &ipv4.join(",")).map_err(|e| format!("IPv4 DNS settings: {e}"))?;
    if let Err(error) = set_servers(true, &ipv6.join(",")) {
        if let Err(rollback) = set_servers(false, &old_ipv4) {
            return Err(format!(
                "IPv6 DNS settings: {error}. Restoring IPv4 DNS failed: {rollback}"
            ));
        }
        return Err(format!("IPv6 DNS settings: {error}"));
    }
    Ok(())
}

fn set_adapter_enabled(index: u32, enabled: bool) -> Result<(), String> {
    let luid = interface_luid(index)?;
    let mut alias = [0u16; 257];
    unsafe { ConvertInterfaceLuidToAlias(&luid, &mut alias) }
        .ok()
        .map_err(|e| e.to_string())?;
    let end = alias.iter().position(|&c| c == 0).unwrap_or(alias.len());
    let alias = String::from_utf16(&alias[..end]).map_err(|e| e.to_string())?;
    if alias.is_empty()
        || !alias
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
    {
        return Err("Adapter name contains characters unsupported by the admin helper".into());
    }
    let system = system_directory()?;
    let netsh = system.join("netsh.exe");
    let result = Command::new(netsh)
        .args(["interface", "set", "interface"])
        .arg(format!("name={alias}"))
        .arg(if enabled {
            "admin=enabled"
        } else {
            "admin=disabled"
        })
        .current_dir(system)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let stdout = String::from_utf8_lossy(&result.stdout);
        return Err(format!(
            "netsh exited with {}: {} {}",
            result.status,
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(())
}

fn system_directory() -> Result<PathBuf, String> {
    let mut system = [0u16; 32768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut system)) } as usize;
    if length == 0 || length >= system.len() {
        return Err("Could not locate the Windows system directory".into());
    }
    Ok(PathBuf::from(OsString::from_wide(&system[..length])))
}

const VIDEO: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const VIDEO_TIMEOUT: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const SLEEP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
const SLEEP_TIMEOUT: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);
const PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);
const BUTTONS: GUID = GUID::from_u128(0x4f971e89_eebd_4455_a8de_9e59040e7347);
const LID: GUID = GUID::from_u128(0x5ca83367_6e45_459f_a27b_476b1d01c936);
const POWER_BUTTON: GUID = GUID::from_u128(0x7648efa3_dd9c_4e3e_b566_50f929386280);
const MAX_CPU: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);

fn power_guid(guid: &str) -> Result<GUID, String> {
    GUID::try_from(guid.trim().trim_start_matches('{').trim_end_matches('}'))
        .map_err(|_| "Invalid power plan GUID".into())
}

fn owned_power_guid(get: impl FnOnce(&mut *mut GUID) -> WIN32_ERROR) -> Result<GUID, String> {
    let mut raw = std::ptr::null_mut();
    get(&mut raw).ok().map_err(|e| e.to_string())?;
    if raw.is_null() {
        return Err("Windows returned no power scheme GUID".into());
    }
    let guid = unsafe { *raw };
    let _ = unsafe { LocalFree(Some(HLOCAL(raw.cast()))) };
    Ok(guid)
}

fn active_power_plan() -> Result<GUID, String> {
    owned_power_guid(|dest| unsafe { PowerGetActiveScheme(None, dest) })
}

fn activate_power_plan(guid: &GUID) -> Result<(), String> {
    unsafe { PowerSetActiveScheme(None, Some(guid)) }
        .ok()
        .map_err(|e| e.to_string())
}

fn create_power_plan(source: &GUID, name: &str, activate: bool) -> Result<String, String> {
    let guid = owned_power_guid(|dest| unsafe { PowerDuplicateScheme(None, source, dest) })?;
    let friendly: Vec<_> = super::wide(name)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let result = unsafe { PowerWriteFriendlyName(None, &guid, None, None, &friendly) }
        .ok()
        .map_err(|e| e.to_string())
        .and_then(|()| {
            if activate {
                activate_power_plan(&guid)
            } else {
                Ok(())
            }
        });
    if let Err(error) = result {
        if let Err(cleanup) = unsafe { PowerDeleteScheme(None, &guid) }.ok() {
            return Err(format!(
                "{error}. Could not remove the new power plan {guid:?}: {cleanup}"
            ));
        }
        return Err(error);
    }
    Ok(format!("Created power plan {name} ({guid:?})"))
}

fn update_power_plan(
    guid: &GUID,
    settings: [(GUID, GUID, Option<u32>, Option<u32>); 5],
) -> Result<(), String> {
    let write = |group: &GUID, setting: &GUID, ac, value| unsafe {
        if ac {
            PowerWriteACValueIndex(None, guid, Some(group), Some(setting), value)
        } else {
            WIN32_ERROR(PowerWriteDCValueIndex(
                None,
                guid,
                Some(group),
                Some(setting),
                value,
            ))
        }
    };
    let mut changes = Vec::new();
    for (group, setting, ac, dc) in settings {
        for (on_ac, value) in [(true, ac), (false, dc)] {
            let Some(value) = value else { continue };
            let mut previous = 0;
            unsafe {
                if on_ac {
                    PowerReadACValueIndex(
                        None,
                        Some(guid),
                        Some(&group),
                        Some(&setting),
                        &mut previous,
                    )
                } else {
                    WIN32_ERROR(PowerReadDCValueIndex(
                        None,
                        Some(guid),
                        Some(&group),
                        Some(&setting),
                        &mut previous,
                    ))
                }
            }
            .ok()
            .map_err(|e| e.to_string())?;
            changes.push((group, setting, on_ac, previous, value));
        }
    }
    if changes.is_empty() {
        return Ok(());
    }
    let mut written = 0;
    let result = (|| {
        for (group, setting, ac, _, value) in &changes {
            write(group, setting, *ac, *value)
                .ok()
                .map_err(|e| e.to_string())?;
            written += 1;
        }
        if active_power_plan()? == *guid {
            activate_power_plan(guid)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut restored = true;
        for (group, setting, ac, previous, _) in changes[..written].iter().rev() {
            restored &= write(group, setting, *ac, *previous) == ERROR_SUCCESS;
        }
        return Err(if restored {
            error
        } else {
            format!("{error}. Restoring power settings also failed")
        });
    }
    Ok(())
}

fn enable_privilege(name: PCWSTR) -> windows::core::Result<()> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    }?;
    let token = super::Handle(token);
    let mut luid = LUID::default();
    unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &mut luid) }?;
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    unsafe { AdjustTokenPrivileges(token.0, false, Some(&privileges), 0, None, None) }?;
    unsafe { GetLastError() }.ok()
}

fn set_time_zone(id: &str) -> Result<(), String> {
    for index in 0.. {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let status = WIN32_ERROR(unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) });
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        status.ok().map_err(|e| e.to_string())?;
        let key = zone
            .TimeZoneKeyName
            .split(|&ch| ch == 0)
            .next()
            .unwrap_or_default();
        if String::from_utf16_lossy(key).eq_ignore_ascii_case(id) {
            enable_privilege(SE_TIME_ZONE_NAME).map_err(|e| e.to_string())?;
            return unsafe { SetDynamicTimeZoneInformation(&zone) }.map_err(|e| e.to_string());
        }
    }
    Err(format!("Unknown Windows time zone {id}"))
}

fn restart_computer() -> Result<(), String> {
    enable_privilege(SE_SHUTDOWN_NAME).map_err(|e| e.to_string())?;
    unsafe {
        InitiateSystemShutdownExW(
            PCWSTR::null(),
            w!("Restarting to finish Windows Control Panel updates"),
            5,
            false,
            true,
            SHTDN_REASON_MAJOR_OPERATINGSYSTEM
                | SHTDN_REASON_MINOR_INSTALLATION
                | SHTDN_REASON_FLAG_PLANNED,
        )
    }
    .map_err(|e| e.to_string())
}

#[derive(Clone, Copy)]
struct UpdateProgress {
    index: i32,
    percent: i32,
    bytes_done: u64,
    bytes_total: u64,
}

#[implement(IDownloadProgressChangedCallback, IInstallationProgressChangedCallback)]
struct UpdateProgressCallback(mpsc::Sender<Option<UpdateProgress>>);

fn decimal_bytes(value: DECIMAL) -> u64 {
    let sign = unsafe { value.Anonymous1.Anonymous };
    if sign.sign != 0 {
        return 0;
    }
    let integer = (u128::from(value.Hi32) << 64) | u128::from(unsafe { value.Anonymous2.Lo64 });
    let scale = 10u128.checked_pow(sign.scale.into()).unwrap_or(u128::MAX);
    u64::try_from(integer / scale).unwrap_or(u64::MAX)
}

impl IDownloadProgressChangedCallback_Impl for UpdateProgressCallback_Impl {
    fn Invoke(
        &self,
        _: Ref<IDownloadJob>,
        args: Ref<IDownloadProgressChangedCallbackArgs>,
    ) -> windows::core::Result<()> {
        unsafe {
            let progress = args.ok()?.Progress()?;
            let _ = self.0.send(Some(UpdateProgress {
                index: progress.CurrentUpdateIndex()?,
                percent: progress.PercentComplete()?,
                bytes_done: progress
                    .TotalBytesDownloaded()
                    .map(decimal_bytes)
                    .unwrap_or(0),
                bytes_total: progress
                    .TotalBytesToDownload()
                    .map(decimal_bytes)
                    .unwrap_or(0),
            }));
        }
        Ok(())
    }
}

impl IInstallationProgressChangedCallback_Impl for UpdateProgressCallback_Impl {
    fn Invoke(
        &self,
        _: Ref<IInstallationJob>,
        args: Ref<IInstallationProgressChangedCallbackArgs>,
    ) -> windows::core::Result<()> {
        unsafe {
            let progress = args.ok()?.Progress()?;
            let _ = self.0.send(Some(UpdateProgress {
                index: progress.CurrentUpdateIndex()?,
                percent: progress.PercentComplete()?,
                bytes_done: 0,
                bytes_total: 0,
            }));
        }
        Ok(())
    }
}

#[implement(
    IDownloadCompletedCallback,
    IInstallationCompletedCallback,
    ISearchCompletedCallback
)]
struct UpdateCompleted(mpsc::Sender<Option<UpdateProgress>>);

impl IDownloadCompletedCallback_Impl for UpdateCompleted_Impl {
    fn Invoke(
        &self,
        _: Ref<IDownloadJob>,
        _: Ref<IDownloadCompletedCallbackArgs>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(None);
        Ok(())
    }
}

impl IInstallationCompletedCallback_Impl for UpdateCompleted_Impl {
    fn Invoke(
        &self,
        _: Ref<IInstallationJob>,
        _: Ref<IInstallationCompletedCallbackArgs>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(None);
        Ok(())
    }
}

impl ISearchCompletedCallback_Impl for UpdateCompleted_Impl {
    fn Invoke(
        &self,
        _: Ref<ISearchJob>,
        _: Ref<ISearchCompletedCallbackArgs>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(None);
        Ok(())
    }
}

fn update_event(phase: &str, titles: &[String], progress: UpdateProgress) -> AdminEvent {
    let title = usize::try_from(progress.index)
        .ok()
        .and_then(|index| titles.get(index));
    AdminEvent::Progress {
        phase: phase.into(),
        percent: progress.percent.clamp(0, 100) as u8,
        current_index: title.map_or(0, |_| progress.index as u32 + 1),
        total_count: titles.len() as u32,
        current_title: title.map_or_else(String::new, |value| value.chars().take(512).collect()),
        bytes_done: progress.bytes_done,
        bytes_total: progress.bytes_total,
    }
}

fn wait_for_update(
    events: mpsc::Receiver<Option<UpdateProgress>>,
    phase: &str,
    titles: &[String],
    emit: &mut dyn FnMut(AdminEvent),
) {
    let interval = Duration::from_millis(200);
    let heartbeat = Duration::from_secs(5);
    let mut last_frame = Instant::now();
    let mut last_progress = last_frame;
    let mut pending = None;
    loop {
        match events.recv_timeout(interval) {
            Ok(Some(progress)) => pending = Some(progress),
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if now.duration_since(last_progress) >= interval
            && let Some(progress) = pending.take()
        {
            emit(update_event(phase, titles, progress));
            last_progress = now;
            last_frame = now;
        } else if now.duration_since(last_frame) >= heartbeat {
            emit(AdminEvent::Heartbeat);
            last_frame = now;
        }
    }
}

fn install_updates(
    ids: &[String],
    emit: &mut dyn FnMut(AdminEvent),
) -> Result<AdminResponse, String> {
    let initial_progress = UpdateProgress {
        index: -1,
        percent: 0,
        bytes_done: 0,
        bytes_total: 0,
    };
    emit(update_event("Searching", &[], initial_progress));
    let (message, ok, reboot_required) = with_com_instance(
        &UpdateSession,
        |session: IUpdateSession| unsafe {
            let criteria = if ids.is_empty() {
                "IsInstalled=0 and IsHidden=0 and BrowseOnly=0 and Type='Software'"
            } else {
                "IsInstalled=0 and Type='Software'"
            };
            let searcher = session.CreateUpdateSearcher()?;
            let (send, receive) = mpsc::channel();
            let completed: ISearchCompletedCallback = UpdateCompleted(send).into();
            let job =
                searcher.BeginSearch(&BSTR::from(criteria), &completed, &VARIANT::default())?;
            wait_for_update(receive, "Searching", &[], emit);
            let result = searcher.EndSearch(&job);
            let cleanup = job.CleanUp();
            let search = result?;
            cleanup?;
            let search_code = search.ResultCode()?;
            if search_code != orcSucceeded && search_code != orcSucceededWithErrors {
                return Err(Error::new(
                    E_FAIL,
                    format!("Windows Update search failed (result {})", search_code.0),
                ));
            }
            let pending = search.Updates()?;
            let selected: IUpdateCollection =
                CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER)?;
            for index in 0..pending.Count()? {
                let update = pending.get_Item(index)?;
                let id = update.Identity()?.UpdateID()?.display().to_string();
                if ids.is_empty()
                    || ids
                        .iter()
                        .any(|requested| requested.trim().eq_ignore_ascii_case(&id))
                {
                    selected.Add(&update)?;
                }
            }
            let selected_count = selected.Count()?;
            if selected_count == 0 {
                let message = if ids.is_empty() {
                    "Installed 0 updates. No pending software updates"
                } else {
                    "Installed 0 updates. None of the requested updates are pending"
                };
                return Ok((message.to_owned(), ids.is_empty(), false));
            }
            let mut selected_titles = Vec::new();
            for index in 0..selected_count {
                let update = selected.get_Item(index)?;
                selected_titles.push(update.Title().unwrap_or_default().display().to_string());
                if !update.EulaAccepted()?.as_bool() {
                    update.AcceptEula()?;
                }
            }
            let downloader = session.CreateUpdateDownloader()?;
            downloader.SetUpdates(&selected)?;
            emit(update_event(
                "Downloading",
                &selected_titles,
                initial_progress,
            ));
            let (send, receive) = mpsc::channel();
            let progress: IDownloadProgressChangedCallback =
                UpdateProgressCallback(send.clone()).into();
            let completed: IDownloadCompletedCallback = UpdateCompleted(send).into();
            let job = downloader.BeginDownload(&progress, &completed, &VARIANT::default())?;
            wait_for_update(receive, "Downloading", &selected_titles, emit);
            let result = downloader.EndDownload(&job);
            let cleanup = job.CleanUp();
            let download = result?;
            cleanup?;
            let mut ready_titles = Vec::new();
            let ready: IUpdateCollection =
                CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER)?;
            for index in 0..selected_count {
                let update = selected.get_Item(index)?;
                if update.IsDownloaded()?.as_bool() {
                    ready.Add(&update)?;
                    ready_titles.push(selected_titles[index as usize].clone());
                }
            }
            let ready_count = ready.Count()?;
            if ready_count == 0 {
                return Ok((
                    format!(
                        "Installed 0 updates. Download failed for {selected_count} update(s) (result {})",
                        download.ResultCode()?.0
                    ),
                    false,
                    false,
                ));
            }
            let installer = session.CreateUpdateInstaller()?;
            installer.SetAllowSourcePrompts(false.into())?;
            installer
                .cast::<IUpdateInstaller2>()?
                .SetForceQuiet(true.into())?;
            installer.SetUpdates(&ready)?;
            if installer.RebootRequiredBeforeInstallation()?.as_bool() {
                return Ok((
                    "Installed 0 updates. Restart required before installation".to_owned(),
                    false,
                    true,
                ));
            }
            emit(update_event("Installing", &ready_titles, initial_progress));
            let (send, receive) = mpsc::channel();
            let progress: IInstallationProgressChangedCallback =
                UpdateProgressCallback(send.clone()).into();
            let completed: IInstallationCompletedCallback = UpdateCompleted(send).into();
            let job = installer.BeginInstall(&progress, &completed, &VARIANT::default())?;
            wait_for_update(receive, "Installing", &ready_titles, emit);
            let result = installer.EndInstall(&job);
            let _ = job.CleanUp();
            let result = result?;
            let reboot = result.RebootRequired()?.as_bool();
            let mut installed = 0;
            for index in 0..ready_count {
                if let Ok(status) = result.GetUpdateResult(index)
                    && let Ok(code) = status.ResultCode()
                    && (code == orcSucceeded
                        || (code == orcSucceededWithErrors
                            && status.HResult().is_ok_and(|hr| hr >= 0)))
                {
                    installed += 1;
                }
            }
            let mut message =
                format!("Installed {installed} of {selected_count} selected update(s)");
            if ready_count < selected_count {
                message.push_str(&format!(
                    ". {} did not download",
                    selected_count - ready_count
                ));
            }
            if installed < ready_count {
                message.push_str(&format!(
                    ". {} failed to install (result {})",
                    ready_count - installed,
                    result.ResultCode().unwrap_or(orcFailed).0
                ));
            }
            if reboot {
                message.push_str(". Restart required");
            }
            Ok((message, installed == selected_count, reboot))
        },
    )?;
    Ok(AdminResponse {
        ok,
        message,
        reboot_required,
    })
}
