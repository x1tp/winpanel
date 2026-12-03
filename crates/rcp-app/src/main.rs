#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod backend;
mod controller_canvas;
mod countdown;
mod disk_cleanup_state;
mod display_canvas;
mod font_preview;
mod theme;
mod views;

fn main() -> iced::Result {
    win_api::harden_dll_search_path();
    let mut args = std::env::args().skip(1);
    let route = (args.next().as_deref() == Some("--open-setting"))
        .then(|| args.next()).flatten();
    if route.as_ref().is_some_and(|id| win_api::panel_route::forward(id)) {
        return Ok(());
    }
    iced::application(move || app::App::boot_route(route.as_deref()), app::App::update, app::App::view)
        .title(app::App::title)
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        .settings(iced::Settings {
            default_font: theme::FONT,
            default_text_size: iced::Pixels(14.0),
            ..Default::default()
        })
        .executor::<backend::AppExecutor>()
        .window(iced::window::Settings {
            size: iced::Size::new(1160.0, 820.0),
            min_size: Some(iced::Size::new(840.0, 610.0)),
            icon: iced::window::icon::from_rgba(
                include_bytes!("../../../assets/winpanel-64.rgba").to_vec(),
                64,
                64,
            )
            .ok(),
            exit_on_close_request: false,
            ..Default::default()
        })
        .run()
}

#[cfg(test)]
mod tests {
    use super::{
        app::{
            App, Message, NetworkTab, cancel_firewall_delete, cancel_uninstall,
            request_firewall_delete, request_uninstall,
        },
        countdown::Countdown,
    };
    use core_model::{
        AppKind, Domain, InstalledAppInfo,
        rpc::{AdminEvent, AdminResponse, FirewallRuleSelector},
    };
    use std::time::{Duration, Instant};

    #[test]
    fn search_routes_wifi_and_prefill_filter() {
        let mut app = App::new(Default::default());
        app.network_tab = NetworkTab::Proxy;
        let _ = app.update(Message::Search("WiFi".into()));
        let _ = app.update(Message::SubmitSearch);
        assert_eq!(app.domain, Domain::Network);
        assert_eq!(app.network_tab, NetworkTab::Wifi);
        assert!(app.query.is_empty());

        let _ = app.update(Message::Search("activity".into()));
        let _ = app.update(Message::SubmitSearch);
        assert_eq!(app.domain, Domain::Privacy);
        assert_eq!(app.filter, "activity");
    }

    #[test]
    fn launcher_setting_ids_navigate_without_changing_settings() {
        let (mut app, _) = App::boot_route(Some("network.wifi"));
        assert_eq!((app.domain, app.network_tab), (Domain::Network, NetworkTab::Wifi));
        let _ = app.update(Message::LauncherRoute("privacy.activity".into()));
        assert_eq!((app.domain, app.filter.as_str()), (Domain::Privacy, "activity"));
        let _ = app.update(Message::LauncherRoute(r"..\example.exe".into()));
        assert_eq!(app.domain, Domain::Privacy);
        assert!(app.toast.as_ref().is_some_and(|(error, _)| *error));
    }

    #[test]
    fn firewall_rule_delete_confirmation_roundtrip() {
        let mut pending = None;
        let selector = FirewallRuleSelector {
            name: "Example rule".into(),
            direction: "Inbound".into(),
            protocol: "TCP".into(),
            local_ports: "443".into(),
            application: String::new(),
        };
        request_firewall_delete(&mut pending, selector.clone());
        assert_eq!(pending, Some(selector));
        cancel_firewall_delete(&mut pending);
        assert!(pending.is_none());
    }

    #[test]
    fn uninstall_confirmation_guard_blocks_protected_apps() {
        let mut app = InstalledAppInfo {
            id: "example".into(),
            name: "Example app".into(),
            publisher: String::new(),
            version: String::new(),
            kind: AppKind::Win32,
            size_kb: None,
            install_date: None,
            install_location: None,
            info_url: None,
            modify_command: None,
            uninstall_command: Some("uninstall.exe".into()),
            is_protected: true,
        };
        let mut pending = None;
        assert!(!request_uninstall(&mut pending, app.clone()));
        assert!(pending.is_none());

        app.is_protected = false;
        assert!(request_uninstall(&mut pending, app.clone()));
        let queued = pending.as_ref().unwrap();
        assert_eq!(queued.id, app.id);
        assert_eq!(queued.uninstall_command, app.uninstall_command);
        cancel_uninstall(&mut pending);
        assert!(pending.is_none());
    }

    #[test]
    fn update_reboot_detection_and_restart_confirmation() {
        let (mut app, _) = App::boot();
        let _ = app.update(Message::Navigate(Domain::TimeUpdates));
        for reboot_required in [true, false] {
            let _ = app.update(Message::UpdateEvent(Ok(AdminEvent::Done(AdminResponse {
                ok: true,
                message: "Installed updates".into(),
                reboot_required,
            }))));
            assert_eq!(app.restart_required, reboot_required);
        }
        let (mut app, _) = App::boot();
        app.domain = Domain::TimeUpdates;
        let _ = app.update(Message::ConfirmRestart);
        assert!(!app.busy);
        assert!(!app.restart_confirmation.pending());
        let _ = app.update(Message::RequestRestart);
        assert!(app.restart_confirmation.pending());
        let _ = app.update(Message::CancelRestart);
        assert!(!app.restart_confirmation.pending());
    }

    #[test]
    fn display_revert_countdown_state_transitions() {
        let snapshot = vec![4, 2, 7];
        let mut countdown = Countdown::default();
        let now = Instant::now();
        countdown.start_at(snapshot.clone(), now);
        assert_eq!(countdown.remaining_at(now), Some(15));
        let before_deadline = now + Duration::from_millis(14_999);
        assert_eq!(countdown.tick_at(before_deadline), None);
        assert_eq!(countdown.remaining_at(before_deadline), Some(1));
        let deadline = now + Duration::from_secs(15);
        assert_eq!(countdown.tick_at(deadline), Some(snapshot.clone()));
        assert_eq!(countdown.remaining_at(deadline), None);

        countdown.start_at(snapshot.clone(), now);
        assert_eq!(countdown.keep(), Some(snapshot));
        assert_eq!(countdown.remaining_at(now), None);
        assert_eq!(countdown.tick_at(deadline), None);
        assert_eq!(countdown.take(), None);
    }
}
