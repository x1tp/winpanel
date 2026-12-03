// windows::core::implement expands against this absolute crate name.
extern crate self as windows_core;
use windows::core::{
    AsImpl, ComObject, ComObjectInner, ComObjectInterface, GUID, HRESULT, IInspectable, IUnknown,
    IUnknownImpl, Interface, InterfaceRef, StaticComObject, imp,
};

mod accessibility;
mod apps;
mod audio;
mod behavior;
mod bluetooth;
mod com;
mod deeplink;
mod devices;
mod diagnostics;
pub mod disk_cleanup;
mod display;
mod elevated_client;
mod firewall;
mod network;
mod personalize;
pub mod launcher_setup;
pub mod panel_route;
mod power;
mod privacy;
mod process_inventory;
mod reg;
mod services;
mod storage;
mod streamline;
mod system;
mod tasks;
#[cfg(test)]
mod tests;
mod time_updates;
mod vpn;

use core_model::rpc::{AdminCommand, AdminEvent, AdminResponse};
use core_model::*;

#[derive(Debug, Default, Clone)]
pub struct WinBackend;

/// The panel and its launcher route the same catalog IDs, including permissions
/// installed by this Windows build. Index just their names, without reading app history.
pub fn panel_search_catalog() -> Vec<search::SearchEntry> {
    let mut entries = search::build_base_search_index();
    for (key, label) in privacy::search_capabilities() {
        let id = format!("privacy.{key}");
        if entries.iter().any(|entry| entry.id.eq_ignore_ascii_case(&id)) { continue }
        entries.push(search::SearchEntry {
            id, title: format!("Privacy: {label}"), subtitle: privacy_capability_description(&key).into(),
            domain: Domain::Privacy, subtab: None, keywords: vec![key.clone(), "app permissions".into()],
            prefill_filter: Some(key), deep_link_target: None, requires_admin: false,
        });
    }
    entries
}

impl WinBackend {
    pub fn new() -> Self {
        Self
    }
}

impl SystemBackend for WinBackend {
    fn get_system_summary(&self) -> Result<SystemSummary, String> {
        system::get_system_summary()
    }

    fn list_drives(&self) -> Result<Vec<DriveInfo>, String> {
        system::list_drives()
    }
    fn list_user_env_vars(&self) -> Result<Vec<EnvVarEntry>, String> {
        system::list_user_env_vars()
    }
    fn set_user_env_var(&self, name: &str, value: Option<&str>) -> Result<(), String> {
        system::set_user_env_var(name, value)
    }
    fn list_displays(&self) -> Result<Vec<DisplayInfo>, String> {
        display::list_displays()
    }
    fn apply_display_mode(
        &self,
        gdi_device_name: &str,
        mode: &DisplayMode,
    ) -> Result<Vec<u8>, String> {
        display::apply_display_mode(gdi_device_name, mode)
    }

    fn apply_display_rotation(&self, device: &str, rotation_deg: u32) -> Result<Vec<u8>, String> {
        display::apply_display_rotation(device, rotation_deg)
    }
    fn set_display_primary(&self, device: &str) -> Result<(), String> {
        display::set_display_primary(device)
    }
    fn set_display_dpi_scale(
        &self,
        low: u32,
        high: i32,
        source_id: u32,
        percent: u32,
    ) -> Result<(), String> {
        display::set_display_dpi_scale(low, high, source_id, percent)
    }
    fn apply_display_topology(&self, topology: DisplayTopology) -> Result<Vec<u8>, String> {
        display::apply_display_topology(topology)
    }
    fn commit_display_snapshot(&self, snapshot: &[u8]) -> Result<(), String> {
        display::commit_display_snapshot(snapshot)
    }
    fn set_display_brightness(&self, device: &str, percent: u32) -> Result<(), String> {
        display::set_display_brightness(device, percent)
    }
    fn list_app_gpu_preferences(&self) -> Result<Vec<AppGpuPreference>, String> {
        display::list_app_gpu_preferences()
    }
    fn set_app_gpu_preference(
        &self,
        exe_path: &str,
        preference: Option<GpuPreference>,
    ) -> Result<(), String> {
        display::set_app_gpu_preference(exe_path, preference)
    }
    fn revert_display_snapshot(&self, snapshot: &[u8]) -> Result<(), String> {
        display::revert_display_snapshot(snapshot)
    }
    fn set_display_hdr(
        &self,
        low: u32,
        high: i32,
        target_id: u32,
        enable: bool,
    ) -> Result<(), String> {
        display::set_display_hdr(low, high, target_id, enable)
    }
    fn list_audio_endpoints(&self) -> Result<Vec<AudioEndpoint>, String> {
        audio::list_audio_endpoints()
    }
    fn set_audio_endpoint_volume(
        &self,
        endpoint_id: &str,
        volume_percent: u32,
    ) -> Result<(), String> {
        audio::set_audio_endpoint_volume(endpoint_id, volume_percent)
    }
    fn set_audio_endpoint_mute(&self, endpoint_id: &str, muted: bool) -> Result<(), String> {
        audio::set_audio_endpoint_mute(endpoint_id, muted)
    }
    fn set_default_audio_endpoint(&self, endpoint_id: &str) -> Result<(), String> {
        audio::set_default_audio_endpoint(endpoint_id)
    }
    fn list_audio_sessions(&self) -> Result<Vec<AudioSessionInfo>, String> {
        audio::list_audio_sessions()
    }
    fn set_audio_session_volume(
        &self,
        session_id: &str,
        volume_percent: u32,
    ) -> Result<(), String> {
        audio::set_audio_session_volume(session_id, volume_percent)
    }
    fn set_audio_session_mute(&self, session_id: &str, muted: bool) -> Result<(), String> {
        audio::set_audio_session_mute(session_id, muted)
    }
    fn list_network_adapters(&self) -> Result<Vec<NetworkAdapterInfo>, String> {
        network::list_network_adapters()
    }
    fn list_wifi_networks(&self) -> Result<Vec<WifiNetworkInfo>, String> {
        network::list_wifi_networks()
    }
    fn scan_wifi_networks(&self) -> Result<(), String> {
        network::scan_wifi_networks()
    }

    fn connect_wifi(&self, interface: &str, ssid: &str) -> Result<(), String> {
        network::connect_wifi(interface, ssid)
    }
    fn disconnect_wifi(&self, interface: &str) -> Result<(), String> {
        network::disconnect_wifi(interface)
    }
    fn get_proxy_config(&self) -> Result<ProxyConfig, String> {
        network::get_proxy_config()
    }
    fn set_proxy_config(&self, config: &ProxyConfig) -> Result<(), String> {
        network::set_proxy_config(config)
    }
    fn list_installed_apps(&self) -> Result<Vec<InstalledAppInfo>, String> {
        apps::list_installed_apps()
    }
    fn uninstall_app(&self, app: &InstalledAppInfo) -> Result<String, String> {
        apps::uninstall_app(app)
    }
    fn modify_app(&self, app: &InstalledAppInfo) -> Result<String, String> {
        apps::modify_app(app)
    }
    fn open_in_explorer(&self, path: &str) -> Result<(), String> {
        apps::open_in_explorer(path)
    }
    fn list_startup_entries(&self) -> Result<Vec<StartupEntry>, String> {
        apps::list_startup_entries()
    }
    fn set_startup_enabled(&self, entry_id: &str, enabled: bool) -> Result<(), String> {
        apps::set_startup_enabled(entry_id, enabled)
    }
    fn remove_startup_entry(&self, entry_id: &str) -> Result<(), String> {
        apps::remove_startup_entry(entry_id)
    }
    fn list_devices(&self) -> Result<Vec<DeviceNodeInfo>, String> {
        devices::list_devices()
    }
    fn get_input_settings(&self) -> Result<InputSettings, String> {
        devices::get_input_settings()
    }
    fn set_input_settings(&self, settings: &InputSettings) -> Result<(), String> {
        devices::set_input_settings(settings)
    }
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, String> {
        devices::list_printers()
    }
    fn set_default_printer(&self, name: &str) -> Result<(), String> {
        devices::set_default_printer(name)
    }
    fn list_game_controllers(&self) -> Result<Vec<GameControllerInfo>, String> {
        devices::list_game_controllers()
    }
    fn test_controller_rumble(&self, xinput_index: u32) -> Result<(), String> {
        devices::test_controller_rumble(xinput_index)
    }
    fn list_firewall_profiles(&self) -> Result<Vec<FirewallProfileInfo>, String> {
        firewall::list_firewall_profiles()
    }
    fn list_firewall_rules(&self) -> Result<Vec<FirewallRuleInfo>, String> {
        firewall::list_firewall_rules()
    }
    fn list_scheduled_tasks(&self) -> Result<Vec<ScheduledTaskInfo>, String> {
        tasks::list_scheduled_tasks()
    }
    fn get_time_region_info(&self) -> Result<TimeRegionInfo, String> {
        time_updates::get_time_region_info()
    }
    fn get_update_history(&self) -> Result<Vec<WindowsUpdateItem>, String> {
        time_updates::get_update_history()
    }
    fn check_windows_updates(&self) -> Result<UpdateSummary, String> {
        time_updates::check_windows_updates()
    }
    fn list_power_plans(&self) -> Result<Vec<PowerPlanInfo>, String> {
        power::list_power_plans()
    }
    fn set_active_power_plan(&self, guid: &str) -> Result<(), String> {
        power::set_active_power_plan(guid)
    }
    fn get_battery_status(&self) -> Result<BatteryStatus, String> {
        power::get_battery_status()
    }
    fn list_services(&self) -> Result<Vec<ServiceInfo>, String> {
        services::list_services()
    }
    fn list_privacy_capabilities(&self) -> Result<Vec<PrivacyCapabilityInfo>, String> {
        privacy::list_privacy_capabilities()
    }
    fn set_privacy_capability(&self, key: &str, allowed: bool) -> Result<(), String> {
        privacy::set_privacy_capability(key, allowed)
    }
    fn get_streamline_overview(
        &self,
    ) -> Result<core_model::streamline::StreamlineOverview, String> {
        streamline::overview()
    }

    fn apply_streamline_tweaks(
        &self,
        tweaks: &[core_model::streamline::StreamlineTweakId],
        create_restore_point: bool,
    ) -> Result<String, String> {
        streamline::apply(tweaks, create_restore_point)
    }

    fn revert_streamline_tweaks(
        &self,
        tweaks: &[core_model::streamline::StreamlineTweakId],
    ) -> Result<String, String> {
        streamline::revert(tweaks)
    }

    fn remove_curated_consumer_app(&self, family_name: &str) -> Result<String, String> {
        streamline::remove_consumer_app(family_name)
    }

    fn export_streamline_undo_reg(&self) -> Result<String, String> {
        streamline::export_undo_reg()
    }

    fn get_process_inventory(&self) -> Result<core_model::streamline::ProcessInventory, String> {
        process_inventory::get()
    }

    fn get_personalize_state(&self) -> Result<PersonalizeState, String> {
        personalize::get_personalize_state()
    }
    fn apply_personalize_change(&self, change: &PersonalizeChange) -> Result<(), String> {
        personalize::apply_personalize_change(change)
    }
    fn list_installed_fonts(&self) -> Result<Vec<FontEntry>, String> {
        personalize::list_installed_fonts()
    }
    fn decode_image_thumbnail(
        &self,
        path: &str,
        max_width: u32,
        max_height: u32,
    ) -> Result<ThumbnailRgba, String> {
        personalize::decode_image_thumbnail(path, max_width, max_height)
    }
    fn pick_wallpaper_file(&self) -> Result<Option<String>, String> {
        personalize::pick_wallpaper_file()
    }
    fn set_monitor_wallpaper(
        &self,
        monitor_device_path: Option<&str>,
        image_path: &str,
        style: WallpaperStyle,
    ) -> Result<(), String> {
        personalize::set_monitor_wallpaper(monitor_device_path, image_path, style)
    }
    fn execute_admin_command(&self, cmd: AdminCommand) -> Result<AdminResponse, String> {
        elevated_client::execute_admin_command(cmd)
    }
    fn execute_admin_command_stream(
        &self,
        cmd: AdminCommand,
        on_event: &mut dyn FnMut(AdminEvent),
    ) -> Result<AdminResponse, String> {
        elevated_client::execute_admin_command_stream(cmd, on_event)
    }
    fn get_storage_cleanup_info(&self) -> Result<StorageCleanupInfo, String> {
        storage::get_storage_cleanup_info()
    }
    fn clean_user_temp(&self) -> Result<String, String> {
        storage::clean_user_temp()
    }
    fn empty_recycle_bin(&self) -> Result<String, String> {
        storage::empty_recycle_bin()
    }
    fn set_storage_sense_enabled(&self, enabled: bool) -> Result<(), String> {
        storage::set_storage_sense_enabled(enabled)
    }
    fn list_system_env_vars(&self) -> Result<Vec<EnvVarEntry>, String> {
        system::list_system_env_vars()
    }
    fn list_credentials(&self) -> Result<Vec<CredentialEntry>, String> {
        system::list_credentials()
    }
    fn delete_credential(&self, target_name: &str) -> Result<(), String> {
        system::delete_credential(target_name)
    }
    fn set_default_comms_audio_endpoint(&self, endpoint_id: &str) -> Result<(), String> {
        audio::set_default_comms_audio_endpoint(endpoint_id)
    }
    fn set_audio_endpoint_enabled(&self, endpoint_id: &str, enabled: bool) -> Result<(), String> {
        audio::set_audio_endpoint_enabled(endpoint_id, enabled)
    }
    fn forget_wifi_profile(&self, interface_guid: &str, ssid: &str) -> Result<(), String> {
        network::forget_wifi_profile(interface_guid, ssid)
    }
    fn list_vpn_entries(&self) -> Result<Vec<VpnEntryInfo>, String> {
        vpn::list_vpn_entries()
    }
    fn connect_vpn(&self, name: &str) -> Result<String, String> {
        vpn::connect_vpn(name)
    }
    fn disconnect_vpn(&self, name: &str) -> Result<String, String> {
        vpn::disconnect_vpn(name)
    }
    fn get_bluetooth_state(&self) -> Result<BluetoothState, String> {
        bluetooth::get_bluetooth_state()
    }
    fn set_bluetooth_radio(&self, enable: bool) -> Result<(), String> {
        bluetooth::set_bluetooth_radio(enable)
    }
    fn remove_bluetooth_device(&self, address: u64) -> Result<(), String> {
        bluetooth::remove_bluetooth_device(address)
    }
    fn get_diagnostics_state(&self) -> Result<DiagnosticsState, String> {
        diagnostics::get_diagnostics_state()
    }
    fn get_gaming_state(&self) -> Result<GamingState, String> {
        behavior::get_gaming_state()
    }
    fn set_gaming_user_toggles(
        &self,
        game_mode: bool,
        game_bar: bool,
        game_dvr: bool,
    ) -> Result<(), String> {
        behavior::set_gaming_user_toggles(game_mode, game_bar, game_dvr)
    }
    fn get_notifications_state(&self) -> Result<NotificationsState, String> {
        behavior::get_notifications_state()
    }
    fn set_notifications_global(
        &self,
        toast_enabled: bool,
        lock_screen: bool,
        do_not_disturb: bool,
    ) -> Result<(), String> {
        behavior::set_notifications_global(toast_enabled, lock_screen, do_not_disturb)
    }
    fn set_app_notification_enabled(&self, app_id: &str, enabled: bool) -> Result<(), String> {
        behavior::set_app_notification_enabled(app_id, enabled)
    }
    fn get_clipboard_snap_state(&self) -> Result<ClipboardSnapState, String> {
        behavior::get_clipboard_snap_state()
    }
    fn set_clipboard_snap_state(&self, state: &ClipboardSnapState) -> Result<(), String> {
        behavior::set_clipboard_snap_state(state)
    }
    fn clear_clipboard(&self) -> Result<(), String> {
        behavior::clear_clipboard()
    }
    fn get_developer_state(&self) -> Result<DeveloperState, String> {
        behavior::get_developer_state()
    }
    fn get_accessibility_state(&self) -> Result<AccessibilityState, String> {
        accessibility::get_accessibility_state()
    }
    fn set_accessibility_state(&self, state: &AccessibilityState) -> Result<(), String> {
        accessibility::set_accessibility_state(state)
    }
    fn set_language_typing_toggles(
        &self,
        autocorrect: bool,
        highlight_misspelled: bool,
    ) -> Result<(), String> {
        time_updates::set_language_typing_toggles(autocorrect, highlight_misspelled)
    }
    fn launch_deep_link(&self, target: &str) -> Result<(), String> {
        deeplink::launch_deep_link(target)
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
fn decode_wide(value: &[u16]) -> String {
    String::from_utf16_lossy(value.split(|&c| c == 0).next().unwrap_or_default())
}

/// Restricts dynamic DLL resolution to `%SystemRoot%\System32` so portable
/// binaries extracted into user-writable folders cannot load planted DLLs.
pub fn harden_dll_search_path() {
    use windows::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

/// Returns the full path to `%SystemRoot%\explorer.exe` via `GetWindowsDirectoryW`.
pub fn windows_explorer_exe() -> Result<std::path::PathBuf, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;

    let mut buffer = [0u16; 32768];
    let len = unsafe { GetWindowsDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("Could not locate the Windows directory".into());
    }
    Ok(std::path::PathBuf::from(OsString::from_wide(&buffer[..len])).join("explorer.exe"))
}
