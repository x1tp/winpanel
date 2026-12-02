use crate::com::with_instance;
use core_model::{FirewallProfileInfo, FirewallRuleInfo};
use windows::{
    Win32::{
        NetworkManagement::WindowsFirewall::*,
        System::{Ole::IEnumVARIANT, Variant::*},
    },
    core::Interface,
};

pub(crate) fn list_firewall_profiles() -> Result<Vec<FirewallProfileInfo>, String> {
    with_instance(&NetFwPolicy2, |policy: INetFwPolicy2| {
        [
            ("domain", "Domain", NET_FW_PROFILE2_DOMAIN),
            ("private", "Private", NET_FW_PROFILE2_PRIVATE),
            ("public", "Public", NET_FW_PROFILE2_PUBLIC),
        ]
        .into_iter()
        .map(|(id, name, profile)| unsafe {
            Ok(FirewallProfileInfo {
                profile_id: id.into(),
                name: name.into(),
                enabled: policy.get_FirewallEnabled(profile)?.as_bool(),
                default_inbound_block: policy.get_DefaultInboundAction(profile)?
                    == NET_FW_ACTION_BLOCK,
                default_outbound_allow: policy.get_DefaultOutboundAction(profile)?
                    == NET_FW_ACTION_ALLOW,
            })
        })
        .collect()
    })
}

struct RuleVariant(VARIANT);

impl Drop for RuleVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

pub(crate) fn list_firewall_rules() -> Result<Vec<FirewallRuleInfo>, String> {
    with_instance(&NetFwPolicy2, |policy: INetFwPolicy2| unsafe {
        let enumerator: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
        let mut rules = Vec::new();
        loop {
            let mut item = RuleVariant(VARIANT::default());
            let mut fetched = 0;
            enumerator
                .Next(std::slice::from_mut(&mut item.0), &mut fetched)
                .ok()?;
            if fetched == 0 {
                break;
            }
            // Keep the variant alive while borrowing its tagged COM pointer.
            let data = &*item.0.Anonymous.Anonymous;
            let rule: INetFwRule = match data.vt {
                VT_DISPATCH => data.Anonymous.pdispVal.as_ref().map(|value| value.cast()),
                VT_UNKNOWN => data.Anonymous.punkVal.as_ref().map(|value| value.cast()),
                _ => None,
            }
            .ok_or_else(|| {
                windows::core::Error::from_hresult(windows::Win32::Foundation::E_UNEXPECTED)
            })??;
            let name = rule.Name()?.display().to_string();
            let direction = rule.Direction()?;
            let action = rule.Action()?;
            let enabled = rule.Enabled()?.as_bool();
            let application = rule.ApplicationName()?.display().to_string();
            let protocol = rule.Protocol()?;
            rules.push(FirewallRuleInfo {
                name,
                description: rule.Description().unwrap_or_default().display().to_string(),
                local_ports: rule.LocalPorts().unwrap_or_default().display().to_string(),
                remote_ports: rule.RemotePorts().unwrap_or_default().display().to_string(),
                direction: match direction {
                    NET_FW_RULE_DIR_IN => "Inbound".into(),
                    NET_FW_RULE_DIR_OUT => "Outbound".into(),
                    _ => format!("Direction {}", direction.0),
                },
                action: match action {
                    NET_FW_ACTION_ALLOW => "Allow".into(),
                    NET_FW_ACTION_BLOCK => "Block".into(),
                    _ => format!("Action {}", action.0),
                },
                enabled,
                application,
                protocol: match protocol {
                    1 => "ICMPv4".into(),
                    6 => "TCP".into(),
                    17 => "UDP".into(),
                    58 => "ICMPv6".into(),
                    256 => "Any".into(),
                    _ => protocol.to_string(),
                },
            });
        }
        rules.sort_by_cached_key(|rule| {
            (
                rule.name.to_lowercase(),
                rule.direction.clone(),
                rule.application.to_lowercase(),
            )
        });
        Ok(rules)
    })
}
