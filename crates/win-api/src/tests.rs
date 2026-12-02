use super::*;
use windows::{Win32::System::Registry::*, core::PCWSTR};

#[test]
fn live_read_smoke_tests() {
    let backend = WinBackend::new();
    let summary = backend.get_system_summary().expect("system summary");
    assert!(summary.edition.build_number >= 22000);
    assert!(summary.total_ram_mb > 1024);
    assert!(summary.logical_cores >= 1);
    let drives = backend.list_drives().expect("drives");
    assert!(!drives.is_empty());
    assert!(drives[0].total_gb > 0.0);
    backend
        .list_user_env_vars()
        .expect("user environment variables");
    backend
        .get_storage_cleanup_info()
        .expect("storage cleanup information");
    assert!(
        !backend
            .list_system_env_vars()
            .expect("system environment variables")
            .is_empty()
    );
    backend.list_credentials().expect("credentials");
    backend.list_vpn_entries().expect("VPN entries");
    backend.get_bluetooth_state().expect("Bluetooth state");
    assert!(
        !backend
            .get_diagnostics_state()
            .expect("diagnostics state")
            .hosts_content
            .is_empty()
    );
    backend.get_gaming_state().expect("gaming state");
    backend
        .get_notifications_state()
        .expect("notifications state");
    backend
        .get_clipboard_snap_state()
        .expect("clipboard and Snap settings");
    backend.get_developer_state().expect("developer options");
    backend
        .get_accessibility_state()
        .expect("accessibility settings");
    backend
        .list_app_gpu_preferences()
        .expect("app GPU preferences");
    let displays = backend.list_displays().expect("displays");
    assert!(!displays.is_empty());
    assert!(!displays[0].available_scales.is_empty());
    assert!(displays[0].width > 0 && displays[0].height > 0);
    assert!(
        !backend
            .list_audio_endpoints()
            .expect("audio endpoints")
            .is_empty()
    );
    assert!(
        !backend
            .list_network_adapters()
            .expect("network adapters")
            .is_empty()
    );
    assert!(backend.list_installed_apps().expect("installed apps").len() >= 20);
    let plans = backend.list_power_plans().expect("power plans");
    assert!(!plans.is_empty());
    assert_eq!(plans.iter().filter(|plan| plan.active).count(), 1);
    assert!(backend.list_services().expect("services").len() >= 50);
    let privacy = backend
        .list_privacy_capabilities()
        .expect("privacy capabilities");
    assert!(privacy.len() >= 10);
    assert!(!privacy.is_empty());
    let ov = backend
        .get_streamline_overview()
        .expect("Streamline overview");
    assert_eq!(ov.items.len(), 18);
    assert_eq!(ov.consumer_apps.len(), 4);
    let inv = backend.get_process_inventory().expect("process inventory");
    assert!(inv.total_processes >= 20);
    assert!(inv.svchost_count >= 1);
    assert!(!inv.items.is_empty());
    assert!(privacy.iter().all(|item| !item.description.is_empty()));
    assert!(
        backend
            .list_installed_fonts()
            .expect("installed fonts")
            .len()
            >= 10
    );
    let personalize = backend.get_personalize_state().expect("personalization");
    assert!(!personalize.available_wallpapers.is_empty());
    let thumbnail = backend
        .decode_image_thumbnail(&personalize.available_wallpapers[0], 160, 90)
        .expect("wallpaper thumbnail");
    assert!(thumbnail.width > 0 && thumbnail.width <= 160);
    assert!(thumbnail.height > 0 && thumbnail.height <= 90);
    assert_eq!(
        thumbnail.pixels.len(),
        (thumbnail.width * thumbnail.height * 4) as usize
    );
    backend.get_proxy_config().expect("proxy configuration");
    assert!(backend.list_devices().expect("devices").len() >= 10);
    let input = backend.get_input_settings().expect("input settings");
    assert!((1..=20).contains(&input.mouse_speed));
    backend.list_printers().expect("printers");
    backend.list_game_controllers().expect("game controllers");
    assert_eq!(
        backend
            .list_firewall_profiles()
            .expect("firewall profiles")
            .len(),
        3
    );
    assert!(backend.list_firewall_rules().expect("firewall rules").len() >= 10);
    assert!(
        backend
            .list_scheduled_tasks()
            .expect("scheduled tasks")
            .len()
            >= 10
    );
    let time = backend.get_time_region_info().expect("time and region");
    assert!(!time.timezone_name.is_empty());
    assert!(!time.timezone_id.is_empty());
    assert!(time.available_timezones.len() >= 10);
    assert!(!time.locale_name.is_empty());
    backend
        .get_update_history()
        .expect("Windows Update history");
}

#[test]
fn isolated_registry_roundtrip_test() {
    const PATH: &str = r"Software\WinPanel_UnitTest_Temp";
    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            unsafe {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide(PATH).as_ptr()));
            }
        }
    }

    let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
    let key =
        reg::Key::create_with_disposition(HKEY_CURRENT_USER, PATH, Some(&mut disposition)).unwrap();
    assert_eq!(
        disposition, REG_CREATED_NEW_KEY,
        "the temp key already exists"
    );
    let cleanup = Cleanup;
    key.set_string("SampleString", "Windows registry ✓")
        .unwrap();
    key.set_dword("SampleDword", 42).unwrap();
    assert_eq!(
        key.string("SampleString").as_deref(),
        Some("Windows registry ✓")
    );
    assert_eq!(key.dword("SampleDword"), Some(42));
    key.delete_value("SampleString").unwrap();
    key.delete_value("SampleDword").unwrap();
    assert_eq!(key.string("SampleString"), None);
    assert_eq!(key.dword("SampleDword"), None);
    drop(key);
    drop(cleanup);
    assert!(reg::Key::open(HKEY_CURRENT_USER, PATH, KEY_READ).is_err());
}
