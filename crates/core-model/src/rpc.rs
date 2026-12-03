use crate::streamline::{catalog_entry, BaselineValue, StreamlineRevertItem, StreamlineTweakId};
use serde::{Deserialize, Serialize};

/// Exact tuple identifying a Windows Firewall rule to avoid ambiguous name-only mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallRuleSelector {
    pub name: String,
    pub direction: String,
    pub protocol: String,
    pub local_ports: String,
    pub application: String,
}

/// Strict, allowlisted privileged operations accepted by `rcp-helper.exe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminCommand {
    SetDnsServers {
        interface_index: u32,
        servers: Vec<String>,
    },
    SetStaticIpv4 {
        interface_index: u32,
        /// When None, switches interface back to DHCP.
        address: Option<String>,
        prefix_length: u8,
        gateway: Option<String>,
    },
    RevealWifiPassword {
        interface_guid: String,
        ssid: String,
    },
    SetAdapterEnabled {
        interface_index: u32,
        enabled: bool,
    },
    SetServiceState {
        service_name: String,
        running: bool,
    },
    SetServiceStartType {
        service_name: String,
        start_type: String,
    },
    SetStartupState {
        location: String,
        name: String,
        enabled: bool,
    },
    RemoveStartupEntry {
        location: String,
        name: String,
    },
    SetDeviceEnabled {
        instance_id: String,
        enabled: bool,
    },
    SetFirewallProfileEnabled {
        profile: String,
        enabled: bool,
    },
    SetFirewallRuleEnabled {
        selector: FirewallRuleSelector,
        enabled: bool,
    },
    CreateFirewallRule {
        name: String,
        direction: String,
        action: String,
        protocol: String,
        local_ports: String,
        application: String,
        description: String,
    },
    DeleteFirewallRule {
        selector: FirewallRuleSelector,
    },
    SetScheduledTaskEnabled {
        task_path: String,
        enabled: bool,
    },
    RunScheduledTask {
        task_path: String,
    },
    SetActivePowerPlan {
        guid: String,
    },
    CreatePowerPlan {
        source_guid: String,
        name: String,
        activate: bool,
    },
    DeletePowerPlan {
        guid: String,
    },
    UpdatePowerPlanSettings {
        guid: String,
        ac_display_timeout_sec: Option<u32>,
        dc_display_timeout_sec: Option<u32>,
        ac_sleep_timeout_sec: Option<u32>,
        dc_sleep_timeout_sec: Option<u32>,
        ac_max_cpu_percent: Option<u32>,
        dc_max_cpu_percent: Option<u32>,
        ac_lid_action: Option<u32>,
        dc_lid_action: Option<u32>,
        ac_power_button_action: Option<u32>,
        dc_power_button_action: Option<u32>,
    },
    SetHibernateEnabled {
        enabled: bool,
    },
    RenameComputer {
        new_name: String,
    },
    SetSystemEnvVar {
        name: String,
        value: Option<String>,
    },
    CleanWindowsTemp,
    SetHagsEnabled {
        enabled: bool,
    },
    SetDeveloperOptions {
        developer_mode: Option<bool>,
        long_paths: Option<bool>,
        sudo_mode: Option<u32>,
    },
    SetRemoteDesktopEnabled {
        enabled: bool,
    },
    WriteHostsFile {
        content: String,
    },
    SetUpdatePolicy {
        active_hours_start: Option<u32>,
        active_hours_end: Option<u32>,
        pause_days: Option<u32>,
        delivery_opt_p2p: Option<bool>,
    },
    SetTimeZone {
        timezone_id: String,
    },
    InstallWindowsUpdates {
        update_ids: Vec<String>,
    },
    StreamlineApplyBatch {
        tweaks: Vec<StreamlineTweakId>,
    },
    StreamlineRevertBatch {
        items: Vec<StreamlineRevertItem>,
    },
    CreateSystemRestorePoint {
        description: String,
    },
    RestartComputer,
    SyncSystemTime,
    FlushDnsCache,
    Ping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminResponse {
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub reboot_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminEvent {
    Progress {
        phase: String,
        percent: u8,
        current_index: u32,
        total_count: u32,
        current_title: String,
        bytes_done: u64,
        bytes_total: u64,
    },
    Heartbeat,
    Done(AdminResponse),
}

const PROTECTED_SERVICES: &[&str] = &[
    "rpcss",
    "rpceptmapper",
    "dcomlaunch",
    "lsm",
    "samss",
    "windefend",
    "mpssvc",
    "bfe",
    "cryptsvc",
    "plugplay",
    "power",
    "brokerinfrastructure",
    "systemeventsbroker",
    "usermanager",
    "profsvc",
    "staterepository",
    "coremessagingregistrar",
    "eventlog",
    "winmgmt",
    "dhcp",
    "dnscache",
    "nsi",
    "tokenbroker",
    "keyiso",
    "securityhealthservice",
    "wscsvc",
];

pub fn is_protected_service(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    PROTECTED_SERVICES.iter().any(|s| *s == lower)
}

pub fn is_critical_device(instance_id: &str, class_name: &str) -> bool {
    let id = instance_id.trim().to_ascii_uppercase();
    let cls = class_name.trim().to_ascii_lowercase();
    id.starts_with(r"ACPI\")
        || id.starts_with(r"ROOT\SYSTEM")
        || id.starts_with(r"ROOT\VOLMGR")
        || id.starts_with(r"HTREE\")
        || id.starts_with(r"USB\ROOT_HUB")
        || matches!(
            cls.as_str(),
            "system"
                | "computer"
                | "processor"
                | "diskdrive"
                | "volume"
                | "hdc"
                | "scsiadapter"
                | "display"
                | "firmware"
                | "securitydevices"
                | "keyboard"
                | "mouse"
                | "hidclass"
                | "usb"
        )
}

fn validate_guid_str(raw: &str) -> Result<(), String> {
    let g = raw
        .trim()
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(raw.trim());
    if g.len() != 36
        || !g.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return Err(format!("invalid GUID: {raw}"));
    }
    Ok(())
}

fn validate_port_spec(spec: &str) -> Result<(), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed == "*" {
        return Ok(());
    }
    for part in trimmed.split(',') {
        let p = part.trim();
        if let Some((start, end)) = p.split_once('-') {
            let a: u16 = start
                .trim()
                .parse()
                .map_err(|_| format!("invalid port number: {p}"))?;
            let b: u16 = end
                .trim()
                .parse()
                .map_err(|_| format!("invalid port number: {p}"))?;
            if a == 0 || b == 0 || a > b {
                return Err(format!("invalid port range: {p}"));
            }
        } else {
            let n: u16 = p
                .parse()
                .map_err(|_| format!("invalid port number: {p}"))?;
            if n == 0 {
                return Err("port 0 is invalid".into());
            }
        }
    }
    Ok(())
}

fn validate_firewall_selector(sel: &FirewallRuleSelector) -> Result<(), String> {
    let name = sel.name.trim();
    if name.is_empty() || name.len() > 256 || name.chars().any(|c| c.is_control()) {
        return Err("invalid firewall rule name".into());
    }
    if sel.direction.len() > 32
        || sel.protocol.len() > 32
        || sel.local_ports.len() > 256
        || sel.application.len() > 260
    {
        return Err("firewall rule selector fields exceed length limit".into());
    }
    Ok(())
}

pub fn validate_admin_command(cmd: &AdminCommand) -> Result<(), String> {
    match cmd {
        AdminCommand::SetDnsServers {
            interface_index,
            servers,
        } => {
            if *interface_index == 0 {
                return Err("interface_index must be non-zero".into());
            }
            if servers.len() > 4 {
                return Err("at most 4 DNS servers allowed".into());
            }
            for s in servers {
                if s.parse::<std::net::IpAddr>().is_err() {
                    return Err(format!("invalid IP address in DNS list: {s}"));
                }
            }
            Ok(())
        }
        AdminCommand::SetStaticIpv4 {
            interface_index,
            address,
            prefix_length,
            gateway,
        } => {
            if *interface_index == 0 {
                return Err("interface_index must be non-zero".into());
            }
            if let Some(ip) = address {
                if ip.parse::<std::net::Ipv4Addr>().is_err() {
                    return Err(format!("invalid IPv4 address: {ip}"));
                }
                if !(1..=32).contains(prefix_length) {
                    return Err("IPv4 prefix length must be 1..=32".into());
                }
            }
            if let Some(gw) = gateway {
                if !gw.trim().is_empty() && gw.trim().parse::<std::net::Ipv4Addr>().is_err() {
                    return Err(format!("invalid IPv4 gateway: {gw}"));
                }
            }
            Ok(())
        }
        AdminCommand::RevealWifiPassword {
            interface_guid,
            ssid,
        } => {
            validate_guid_str(interface_guid)?;
            if ssid.is_empty() || ssid.len() > 64 || ssid.contains('\0') {
                return Err("invalid Wi-Fi SSID".into());
            }
            Ok(())
        }
        AdminCommand::SetAdapterEnabled {
            interface_index, ..
        } => {
            if *interface_index == 0 {
                return Err("interface_index must be non-zero".into());
            }
            Ok(())
        }
        AdminCommand::SetServiceState {
            service_name,
            running,
        } => {
            validate_service_name(service_name)?;
            if !*running && is_protected_service(service_name) {
                return Err(format!(
                    "refusing to stop protected Windows service '{service_name}'"
                ));
            }
            Ok(())
        }
        AdminCommand::SetServiceStartType {
            service_name,
            start_type,
        } => {
            validate_service_name(service_name)?;
            if start_type != "auto" && start_type != "manual" && start_type != "disabled" {
                return Err(format!("invalid start_type: {start_type}"));
            }
            if start_type == "disabled" && is_protected_service(service_name) {
                return Err(format!(
                    "refusing to disable protected Windows service '{service_name}'"
                ));
            }
            Ok(())
        }
        AdminCommand::SetStartupState { location, name, .. }
        | AdminCommand::RemoveStartupEntry { location, name } => {
            if !matches!(location.as_str(), "HKLM" | "HKLM32" | "CommonStartup") {
                return Err(format!("unsupported admin startup location: {location}"));
            }
            if name.trim().is_empty() || name.len() > 256 || name.contains('\0') || name.contains('\\') || name.contains('/') {
                return Err("invalid startup value name".into());
            }
            Ok(())
        }
        AdminCommand::SetDeviceEnabled {
            instance_id,
            enabled,
        } => {
            let trimmed = instance_id.trim();
            if trimmed.is_empty() || trimmed.len() > 260 || trimmed.contains('\0') {
                return Err("invalid device instance ID".into());
            }
            if !*enabled && is_critical_device(trimmed, "") {
                return Err(format!("refusing to disable critical system device '{trimmed}'"));
            }
            Ok(())
        }
        AdminCommand::SetFirewallProfileEnabled { profile, .. } => {
            if !matches!(profile.as_str(), "domain" | "private" | "public") {
                return Err(format!("invalid firewall profile: {profile}"));
            }
            Ok(())
        }
        AdminCommand::SetFirewallRuleEnabled { selector, .. }
        | AdminCommand::DeleteFirewallRule { selector } => validate_firewall_selector(selector),
        AdminCommand::CreateFirewallRule {
            name,
            direction,
            action,
            protocol,
            local_ports,
            application,
            description,
        } => {
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(|c| c.is_control()) {
                return Err("firewall rule name must be 1..=128 visible characters".into());
            }
            if !matches!(direction.as_str(), "Inbound" | "Outbound") {
                return Err(format!("invalid firewall direction: {direction}"));
            }
            if !matches!(action.as_str(), "Allow" | "Block") {
                return Err(format!("invalid firewall action: {action}"));
            }
            if !matches!(protocol.as_str(), "TCP" | "UDP" | "Any") {
                return Err(format!("invalid firewall protocol: {protocol}"));
            }
            if protocol == "Any" && !local_ports.trim().is_empty() {
                return Err("local ports can only be specified for TCP or UDP".into());
            }
            validate_port_spec(local_ports)?;
            if application.len() > 260 || application.chars().any(|c| c.is_control()) {
                return Err("invalid application path".into());
            }
            if description.len() > 256 || description.chars().any(|c| c.is_control()) {
                return Err("invalid rule description".into());
            }
            Ok(())
        }
        AdminCommand::SetScheduledTaskEnabled { task_path, .. }
        | AdminCommand::RunScheduledTask { task_path } => {
            if !task_path.starts_with('\\')
                || task_path.len() < 2
                || task_path.len() > 260
                || task_path.contains("..")
                || task_path.chars().any(|c| c.is_control())
            {
                return Err(format!("invalid scheduled task path: {task_path}"));
            }
            Ok(())
        }
        AdminCommand::SetActivePowerPlan { guid } => validate_guid_str(guid),
        AdminCommand::CreatePowerPlan {
            source_guid, name, ..
        } => {
            validate_guid_str(source_guid)?;
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.len() > 80 || trimmed.chars().any(|c| c.is_control()) {
                return Err("power plan name must be 1..=80 visible characters".into());
            }
            Ok(())
        }
        AdminCommand::DeletePowerPlan { guid } => {
            validate_guid_str(guid)?;
            if crate::is_builtin_power_plan(guid) {
                return Err("refusing to delete a built-in Windows power plan".into());
            }
            Ok(())
        }
        AdminCommand::UpdatePowerPlanSettings {
            guid,
            ac_max_cpu_percent,
            dc_max_cpu_percent,
            ac_lid_action,
            dc_lid_action,
            ac_power_button_action,
            dc_power_button_action,
            ..
        } => {
            validate_guid_str(guid)?;
            for pct in [ac_max_cpu_percent, dc_max_cpu_percent].into_iter().flatten() {
                if !(5..=100).contains(pct) {
                    return Err("CPU max state must be between 5 and 100 percent".into());
                }
            }
            for act in [
                ac_lid_action,
                dc_lid_action,
                ac_power_button_action,
                dc_power_button_action,
            ]
            .into_iter()
            .flatten()
            {
                if *act > 3 {
                    return Err("power action must be 0..=3".into());
                }
            }
            Ok(())
        }
        AdminCommand::RenameComputer { new_name } => {
            let trimmed = new_name.trim();
            if trimmed.is_empty()
                || trimmed.len() > 15
                || trimmed.starts_with('-')
                || trimmed.ends_with('-')
                || !trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                return Err("PC name must be 1..=15 ASCII letters, digits, or hyphens".into());
            }
            Ok(())
        }
        AdminCommand::SetSystemEnvVar { name, value } => {
            let trimmed = name.trim();
            if trimmed.is_empty()
                || trimmed.len() > 128
                || trimmed.contains('=')
                || trimmed.contains('\0')
                || trimmed.chars().any(|c| c.is_control())
            {
                return Err("invalid system environment variable name".into());
            }
            if is_protected_system_env_var(trimmed, value.is_none()) {
                return Err(format!(
                    "protected Windows system variable '{trimmed}' cannot be modified"
                ));
            }
            if let Some(v) = value {
                if v.len() > 2048 || v.contains('\0') {
                    return Err("system environment variable value too large".into());
                }
            }
            Ok(())
        }
        AdminCommand::SetDeveloperOptions { sudo_mode, .. } => {
            if let Some(m) = sudo_mode {
                if *m > 3 {
                    return Err("sudo_mode must be 0..=3".into());
                }
            }
            Ok(())
        }
        AdminCommand::WriteHostsFile { content } => {
            if content.len() > 65536 || content.contains('\0') {
                return Err("hosts file content exceeds 64 KB or contains null byte".into());
            }
            Ok(())
        }
        AdminCommand::SetUpdatePolicy {
            active_hours_start,
            active_hours_end,
            pause_days,
            ..
        } => {
            if let Some(h) = active_hours_start {
                if *h > 23 {
                    return Err("active_hours_start must be 0..=23".into());
                }
            }
            if let Some(h) = active_hours_end {
                if *h > 23 {
                    return Err("active_hours_end must be 0..=23".into());
                }
            }
            if let Some(d) = pause_days {
                if *d > 35 {
                    return Err("pause_days must be 0..=35".into());
                }
            }
            Ok(())
        }
        AdminCommand::SetTimeZone { timezone_id } => {
            let trimmed = timezone_id.trim();
            if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(|c| c.is_control()) {
                return Err("invalid timezone identifier".into());
            }
            Ok(())
        }
        AdminCommand::InstallWindowsUpdates { update_ids } => {
            if update_ids.len() > 64 {
                return Err("too many update IDs requested at once".into());
            }
            for id in update_ids {
                if id.trim().is_empty() || id.len() > 128 || id.chars().any(|c| c.is_control()) {
                    return Err(format!("invalid update ID: {id}"));
                }
            }
            Ok(())
        }
        AdminCommand::StreamlineApplyBatch { tweaks } => {
            if tweaks.is_empty() || tweaks.len() > 32 {
                return Err("streamline apply batch must contain 1..=32 tweaks".into());
            }
            for id in tweaks {
                if !catalog_entry(*id).requires_admin {
                    return Err(format!(
                        "tweak '{}' does not require elevated helper execution",
                        id.key()
                    ));
                }
            }
            Ok(())
        }
        AdminCommand::StreamlineRevertBatch { items } => {
            if items.is_empty() || items.len() > 32 {
                return Err("streamline revert batch must contain 1..=32 items".into());
            }
            for item in items {
                if !catalog_entry(item.tweak_id).requires_admin {
                    return Err(format!(
                        "tweak '{}' does not require elevated helper execution",
                        item.tweak_id.key()
                    ));
                }
                if let BaselineValue::ServiceStartType(st) = item.original {
                    if !matches!(st, 2 | 3 | 4) {
                        return Err(format!("invalid service start type {st} in streamline revert"));
                    }
                }
            }
            Ok(())
        }
        AdminCommand::CreateSystemRestorePoint { description } => {
            let trimmed = description.trim();
            if trimmed.is_empty() || trimmed.len() > 128 || trimmed.chars().any(|c| c.is_control()) {
                return Err("restore point description must be 1..=128 visible characters".into());
            }
            Ok(())
        }
        AdminCommand::SetHibernateEnabled { .. }
        | AdminCommand::CleanWindowsTemp
        | AdminCommand::SetHagsEnabled { .. }
        | AdminCommand::SetRemoteDesktopEnabled { .. }
        | AdminCommand::RestartComputer
        | AdminCommand::SyncSystemTime
        | AdminCommand::FlushDnsCache
        | AdminCommand::Ping => Ok(()),
    }
}

fn validate_service_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("service name length invalid".into());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(format!("invalid characters in service name: {name}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_validator_blocks_protected_services_devices_plans_and_bad_inputs() {
        assert!(validate_admin_command(&AdminCommand::SetServiceState {
            service_name: "ProfSvc".into(),
            running: false,
        })
        .is_err());

        assert!(is_critical_device("HID\\VID_046D", "Keyboard"));
        assert!(is_critical_device("USB\\ROOT_HUB30\\4&123", ""));

        assert!(validate_admin_command(&AdminCommand::DeletePowerPlan {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".into(),
        })
        .is_err());

        assert!(validate_admin_command(&AdminCommand::RenameComputer {
            new_name: "WORKSTATION-01".into(),
        })
        .is_ok());
        assert!(validate_admin_command(&AdminCommand::RenameComputer {
            new_name: "bad name!".into(),
        })
        .is_err());

        assert!(validate_admin_command(&AdminCommand::SetStaticIpv4 {
            interface_index: 5,
            address: Some("192.168.1.50".into()),
            prefix_length: 24,
            gateway: Some("192.168.1.1".into()),
        })
        .is_ok());

        assert!(validate_admin_command(&AdminCommand::SetUpdatePolicy {
            active_hours_start: Some(8),
            active_hours_end: Some(22),
            pause_days: Some(7),
            delivery_opt_p2p: Some(false),
        })
        .is_ok());

        assert!(validate_admin_command(&AdminCommand::StreamlineApplyBatch {
            tweaks: vec![StreamlineTweakId::CeipConsolidatorTask],
        })
        .is_ok());
        assert!(validate_admin_command(&AdminCommand::StreamlineApplyBatch {
            tweaks: vec![StreamlineTweakId::AdvertisingId],
        })
        .is_err());
        assert!(validate_admin_command(&AdminCommand::CreateSystemRestorePoint {
            description: "Before WinPanel Streamline".into(),
        })
        .is_ok());

        assert!(validate_admin_command(&AdminCommand::SetSystemEnvVar {
            name: "ComSpec".into(),
            value: Some(r"C:\evil.exe".into()),
        })
        .is_err());
        assert!(validate_admin_command(&AdminCommand::SetSystemEnvVar {
            name: "COR_PROFILER".into(),
            value: Some("{00000000-0000-0000-0000-000000000000}".into()),
        })
        .is_err());
        assert!(validate_admin_command(&AdminCommand::SetSystemEnvVar {
            name: "Path".into(),
            value: None,
        })
        .is_err());
        assert!(validate_admin_command(&AdminCommand::SetSystemEnvVar {
            name: "MY_CUSTOM_TOOL".into(),
            value: Some(r"C:\Tools".into()),
        })
        .is_ok());
    }
}

fn is_protected_system_env_var(name: &str, deleting: bool) -> bool {
    if deleting && name.eq_ignore_ascii_case("PATH") {
        return true;
    }
    const PROTECTED: &[&str] = &[
        "ALLUSERSPROFILE",
        "APPDATA",
        "COMMONPROGRAMFILES",
        "COMMONPROGRAMFILES(X86)",
        "COMMONPROGRAMW6432",
        "COMSPEC",
        "COR_ENABLE_PROFILING",
        "COR_PROFILER",
        "COR_PROFILER_PATH",
        "COR_PROFILER_PATH_32",
        "COR_PROFILER_PATH_64",
        "CORECLR_ENABLE_PROFILING",
        "CORECLR_PROFILER",
        "CORECLR_PROFILER_PATH",
        "DOTNET_STARTUP_HOOKS",
        "HOMEDRIVE",
        "HOMEPATH",
        "LOCALAPPDATA",
        "NUMBER_OF_PROCESSORS",
        "OS",
        "PATHEXT",
        "PROCESSOR_ARCHITECTURE",
        "PROCESSOR_IDENTIFIER",
        "PROCESSOR_LEVEL",
        "PROCESSOR_REVISION",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "PSMODULEPATH",
        "PUBLIC",
        "SYSTEMDRIVE",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "USERNAME",
        "USERPROFILE",
        "WINDIR",
    ];
    PROTECTED.iter().any(|p| name.eq_ignore_ascii_case(p))
}
