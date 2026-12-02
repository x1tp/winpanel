use super::*;
use search::{SearchEntry, SearchMatch};
use std::collections::HashSet;

impl App {
    pub fn search_matches(&self) -> Vec<SearchMatch> {
        if self.query.trim().is_empty() {
            return Vec::new();
        }
        let mut entries = self.search_index.clone();
        let mut add = |id, title, subtitle, domain, subtab: Option<&str>, filter, keywords| {
            entries.push(SearchEntry {
                id,
                title,
                subtitle,
                domain,
                subtab: subtab.map(str::to_owned),
                prefill_filter: filter,
                keywords,
                deep_link_target: None,
                requires_admin: false,
            });
        };
        if let Some(data) = self.data.get(&LoadKey::Network(NetworkTab::Wifi)) {
            for wifi in data.wifi.iter().filter(|wifi| !wifi.ssid.is_empty()) {
                let status = if wifi.connected {
                    "Connected"
                } else {
                    "Available Wi-Fi"
                };
                add(
                    format!("wifi.ssid.{}", wifi.ssid),
                    wifi.ssid.clone(),
                    format!("{status} · {}%", wifi.signal_percent),
                    Domain::Network,
                    Some("wifi"),
                    None,
                    vec![],
                );
            }
        }
        if let Some(data) = self.data(Domain::Privacy) {
            for cap in &data.privacy {
                add(
                    format!("privacy.{}", cap.key),
                    cap.label.clone(),
                    cap.description.clone(),
                    Domain::Privacy,
                    None,
                    Some(cap.key.clone()),
                    vec![cap.key.clone(), "privacy".into()],
                );
            }
        }
        if let Some(data) = self.data(Domain::Power) {
            for plan in &data.plans {
                add(
                    format!("power.plan.{}", plan.guid),
                    plan.name.clone(),
                    if plan.active {
                        "Active power plan"
                    } else {
                        "Power plan"
                    }
                    .into(),
                    Domain::Power,
                    None,
                    None,
                    vec![],
                );
            }
        }
        if let Some(data) = self.data(Domain::Apps) {
            for app in &data.apps {
                add(
                    format!("apps.installed.{}", app.id),
                    app.name.clone(),
                    app.publisher.clone(),
                    Domain::Apps,
                    Some("apps"),
                    Some(app.name.clone()),
                    vec![],
                );
            }
        }
        if let Some(data) = self.data(Domain::Services) {
            for service in &data.services {
                add(
                    format!("services.{}", service.name),
                    service.display_name.clone(),
                    service.status.clone(),
                    Domain::Services,
                    None,
                    Some(service.name.clone()),
                    vec![service.name.clone()],
                );
            }
        }
        let mut seen = HashSet::new();
        search::search_entries(&entries, &self.query)
            .into_iter()
            .filter(|result| seen.insert(result.entry.id.clone()))
            .take(8)
            .collect()
    }

    pub(super) fn open_search_result(&mut self, entry: SearchEntry) -> Task<Message> {
        if let Some(target) = entry.deep_link_target {
            if !self.busy && self.countdown.remaining().is_none() {
                self.query.clear();
                return self.change(Change::Link(target));
            }
            return Task::none();
        }

        self.clear_tab_transients();
        let subtab = entry.subtab.as_deref();
        match entry.domain {
            Domain::Overview => {
                self.overview_tab = match subtab {
                    Some("storage") => OverviewTab::Storage,
                    Some("env") => OverviewTab::Environment,
                    _ => OverviewTab::Specs,
                };
            }
            Domain::Streamline => {
                if let Some(key) = entry.id.strip_prefix("streamline.tweak.") {
                    if let Some(&tweak) = StreamlineTweakId::ALL.iter().find(|id| id.key() == key) {
                        self.streamline_details.insert(tweak);
                    }
                }
                self.streamline_tab = match subtab {
                    Some("running") => StreamlineTab::Running,
                    Some("changes") => StreamlineTab::Changes,
                    _ => StreamlineTab::TuneUp,
                };
            }
            Domain::Behavior => {
                self.behavior_tab = match subtab {
                    Some("notifications") => BehaviorTab::Notifications,
                    Some("clipboard") => BehaviorTab::Clipboard,
                    Some("developer") => BehaviorTab::Developer,
                    _ => BehaviorTab::Gaming,
                };
            }
            Domain::Network => {
                self.network_tab = match subtab {
                    Some("adapters") => NetworkTab::Adapters,
                    Some("vpn") => NetworkTab::Vpn,
                    Some("proxy") => NetworkTab::Proxy,
                    _ => NetworkTab::Wifi,
                };
            }
            Domain::Apps => self.startup_tab = subtab == Some("startup"),
            Domain::Devices => {
                self.devices_tab = match subtab {
                    Some("bluetooth") => DevicesTab::Bluetooth,
                    Some("input") => DevicesTab::Input,
                    Some("printers") => DevicesTab::Printers,
                    Some("controllers") => DevicesTab::Controllers,
                    _ => DevicesTab::Manager,
                };
            }
            Domain::FirewallTasks => {
                self.firewall_tab = match subtab {
                    Some("tasks") => FirewallTab::Tasks,
                    Some("diagnostics") => FirewallTab::Diagnostics,
                    _ => FirewallTab::Firewall,
                };
            }
            Domain::Personalize => {
                self.personalize_tab = match subtab {
                    Some("fonts") => PersonalizeTab::Fonts,
                    Some("taskbar") => PersonalizeTab::Taskbar,
                    _ => PersonalizeTab::Appearance,
                };
            }
            _ => {}
        }
        self.reset_filters();
        cancel_uninstall(&mut self.pending_uninstall);
        self.pending_startup_remove = None;
        cancel_firewall_delete(&mut self.pending_firewall_delete);

        let same_domain = self.domain == entry.domain;
        let task = self.navigate(entry.domain);
        self.filter = entry.prefill_filter.unwrap_or_default();
        if same_domain {
            Task::batch([task, Self::scroll_to_top()])
        } else {
            task
        }
    }
}
