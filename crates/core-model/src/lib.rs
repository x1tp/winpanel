pub mod disk_cleanup;
pub mod rpc;
pub mod search;
pub mod streamline;
pub mod undo;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Domain {
    Overview,
    Display,
    Audio,
    Network,
    Devices,
    Apps,
    Power,
    Services,
    FirewallTasks,
    Behavior,
    Accessibility,
    Privacy,
    Streamline,
    Personalize,
    TimeUpdates,
    WindowsLinks,
    History,
}

impl Domain {
    pub const ALL: &'static [Domain] = &[
        Domain::Overview,
        Domain::Display,
        Domain::Audio,
        Domain::Network,
        Domain::Devices,
        Domain::Apps,
        Domain::Power,
        Domain::Services,
        Domain::FirewallTasks,
        Domain::Behavior,
        Domain::Accessibility,
        Domain::Privacy,
        Domain::Streamline,
        Domain::Personalize,
        Domain::TimeUpdates,
        Domain::WindowsLinks,
        Domain::History,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Domain::Overview => "Overview",
            Domain::Display => "Display",
            Domain::Audio => "Sound",
            Domain::Network => "Network",
            Domain::Devices => "Devices",
            Domain::Apps => "Apps & Startup",
            Domain::Power => "Power",
            Domain::Services => "Services",
            Domain::FirewallTasks => "Firewall & Admin",
            Domain::Behavior => "System & Gaming",
            Domain::Accessibility => "Accessibility",
            Domain::Privacy => "Privacy",
            Domain::Streamline => "Streamline",
            Domain::Personalize => "Personalize",
            Domain::TimeUpdates => "Time & Updates",
            Domain::WindowsLinks => "Windows Links",
            Domain::History => "Undo History",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Domain::Overview => "Hardware specs, storage cleanup, rename PC, environment variables, and Credential Manager",
            Domain::Display => "Monitors, resolution, refresh rate, DPI scaling, rotation, primary, topology, brightness, HDR, and per-app GPU preferences",
            Domain::Audio => "Default & communications audio devices, enable/disable endpoints, live peak meters, and per-app mixer",
            Domain::Network => "Wi-Fi scan/connect/passwords/forget, Adapters & Static IP/DNS, VPN connections, and System Proxy",
            Domain::Devices => "Bluetooth, Device Manager, mouse/touchpad/keyboard/AutoPlay, printers, and game controller deadzone/drift tester",
            Domain::Apps => "Inspect, modify, or uninstall Win32 & MSIX apps and manage Registry & Startup folder programs",
            Domain::Power => "Power plans, create/delete/tune timers, lid & button actions, Hibernate, CPU limits, and battery wear health",
            Domain::Services => "Inspect, start, stop, and change startup type for Windows background services",
            Domain::FirewallTasks => "Windows Firewall profiles/rules, Scheduled Tasks, Hosts file, Search Indexing, Event Logs, and Remote Desktop",
            Domain::Behavior => "Gaming (Game Mode/Game Bar/DVR/HAGS), Notifications & Do Not Disturb, Clipboard & Snap, Developer & Optional Features",
            Domain::Accessibility => "Text size, mouse pointer size, always-visible scrollbars, mono audio, Sticky/Filter/Toggle keys, and vision tools",
            Domain::Privacy => "All Windows app permissions with plain-English descriptions and recent access history",
            Domain::Streamline => "Turn down ads, suggestions and background activity; inspect live processes and revert any change",
            Domain::Personalize => "Wallpaper thumbnails, solid background, accent, taskbar, Start menu, Lock screen, animations, and fonts",
            Domain::TimeUpdates => "Clock, timezone picker, language/keyboards, NTP sync, active hours/pause, live-progress Windows Update, and restart",
            Domain::WindowsLinks => "Direct links to OS-locked settings and Windows specialist tools",
            Domain::History => "Review and roll back recorded changes made through this control panel",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditionInfo {
    pub edition_id: String,
    pub product_name: String,
    pub display_version: String,
    pub build_number: u32,
    pub ubr: u32,
    pub is_home: bool,
    pub is_24h2_or_newer: bool,
    pub ucpd_active: Option<bool>,
    pub defender_tamper_protected: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub root: String,
    pub label: String,
    pub file_system: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageCleanupInfo {
    pub user_temp_mb: u64,
    pub windows_temp_mb: u64,
    pub recycle_bin_mb: u64,
    pub recycle_bin_items: u64,
    pub delivery_opt_mb: u64,
    pub storage_sense_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVarEntry {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialEntry {
    pub target_name: String,
    pub user_name: String,
    pub kind: String,
    pub persistence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSummary {
    pub computer_name: String,
    pub user_name: String,
    pub cpu_name: String,
    pub logical_cores: u32,
    pub total_ram_mb: u64,
    pub used_ram_mb: u64,
    pub uptime_seconds: u64,
    pub apps_use_light_theme: bool,
    pub system_uses_light_theme: bool,
    pub edition: EditionInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayTopology {
    Extend,
    Clone,
    InternalOnly,
    ExternalOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuPreference {
    Auto,
    PowerSaving,
    HighPerformance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppGpuPreference {
    pub exe_path: String,
    pub preference: GpuPreference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: String,
    pub adapter_luid_low: u32,
    pub adapter_luid_high: i32,
    pub target_id: u32,
    pub source_id: u32,
    pub friendly_name: String,
    pub gdi_device_name: String,
    pub is_primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub rotation_deg: u32,
    pub dpi_scale_percent: u32,
    pub available_scales: Vec<u32>,
    pub dpi_change_supported: bool,
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    pub hdr_active: bool,
    pub brightness_percent: Option<u32>,
    pub available_modes: Vec<DisplayMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioFlow {
    Render,
    Capture,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEndpoint {
    pub id: String,
    pub name: String,
    pub flow: AudioFlow,
    pub enabled: bool,
    pub is_default: bool,
    pub is_default_comms: bool,
    pub volume_percent: u32,
    pub muted: bool,
    pub peak_level: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSessionInfo {
    pub session_id: String,
    pub process_id: u32,
    pub display_name: String,
    pub volume_percent: u32,
    pub muted: bool,
    pub peak_level: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAdapterInfo {
    pub id: String,
    pub interface_index: u32,
    pub name: String,
    pub description: String,
    pub mac_address: String,
    pub is_up: bool,
    pub is_wireless: bool,
    pub dhcp_enabled: bool,
    pub link_speed_mbps: u64,
    pub ipv4_addresses: Vec<String>,
    pub ipv4_prefix_len: u8,
    pub dns_servers: Vec<String>,
    pub gateway: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiNetworkInfo {
    pub ssid: String,
    pub signal_percent: u32,
    pub secured: bool,
    pub security_type: String,
    pub connected: bool,
    pub has_profile: bool,
    pub interface_name: String,
    pub interface_guid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VpnEntryInfo {
    pub name: String,
    pub connected: bool,
    pub server: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub server: String,
    pub bypass: String,
    pub auto_config_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothDeviceInfo {
    pub address: u64,
    pub address_formatted: String,
    pub name: String,
    pub connected: bool,
    pub remembered: bool,
    pub authenticated: bool,
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothState {
    pub radio_available: bool,
    pub radio_on: bool,
    pub devices: Vec<BluetoothDeviceInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceNodeInfo {
    pub instance_id: String,
    pub name: String,
    pub class_name: String,
    pub manufacturer: String,
    pub status_text: String,
    pub has_problem: bool,
    pub problem_code: u32,
    pub enabled: bool,
    pub is_critical: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSettings {
    /// 1..=20 (default 10)
    pub mouse_speed: u32,
    pub mouse_enhance_precision: bool,
    /// Lines scrolled per notch (1..=12, or u32::MAX for "One screen at a time")
    pub wheel_scroll_lines: u32,
    /// 0 (shortest) ..= 3 (longest)
    pub keyboard_delay: u32,
    /// 0 (slowest) ..= 31 (fastest)
    pub keyboard_speed: u32,
    pub touchpad_tap_to_click: bool,
    pub touchpad_natural_scroll: bool,
    pub autoplay_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub driver_name: String,
    pub port_name: String,
    pub status: String,
    pub jobs: u32,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameControllerInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub slot: u32,
    pub xinput_index: Option<u32>,
    pub connected: bool,
    pub battery_level: Option<String>,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub pressed_buttons: Vec<String>,
    pub pov_degrees: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControllerDeadzoneConfig {
    pub left_inner: f32,
    pub left_outer: f32,
    pub right_inner: f32,
    pub right_outer: f32,
    pub trigger_threshold: f32,
}

impl Default for ControllerDeadzoneConfig {
    fn default() -> Self {
        Self {
            left_inner: 0.24,
            left_outer: 0.98,
            right_inner: 0.26,
            right_outer: 0.98,
            trigger_threshold: 0.12,
        }
    }
}

pub fn apply_radial_deadzone(x: f32, y: f32, inner: f32, outer: f32) -> (f32, f32) {
    let inner = inner.clamp(0.0, 0.49);
    let outer = outer.clamp(inner + 0.05, 1.0);
    let mag = (x * x + y * y).sqrt();
    if mag <= inner || mag == 0.0 {
        return (0.0, 0.0);
    }
    let scaled = ((mag - inner) / (outer - inner)).clamp(0.0, 1.0);
    let factor = scaled / mag;
    (x * factor, y * factor)
}

pub fn apply_trigger_deadzone(value: f32, threshold: f32) -> f32 {
    let t = threshold.clamp(0.0, 0.49);
    if value <= t {
        0.0
    } else {
        ((value - t) / (1.0 - t)).clamp(0.0, 1.0)
    }
}

/// Power button / lid close action values matching Windows PowrProf indices.
/// 0 = Do nothing, 1 = Sleep, 2 = Hibernate, 3 = Shut down.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerPlanInfo {
    pub guid: String,
    pub name: String,
    pub active: bool,
    pub is_builtin: bool,
    pub ac_display_timeout_sec: Option<u32>,
    pub dc_display_timeout_sec: Option<u32>,
    pub ac_sleep_timeout_sec: Option<u32>,
    pub dc_sleep_timeout_sec: Option<u32>,
    pub ac_max_cpu_percent: Option<u32>,
    pub dc_max_cpu_percent: Option<u32>,
    pub ac_lid_action: Option<u32>,
    pub dc_lid_action: Option<u32>,
    pub ac_power_button_action: Option<u32>,
    pub dc_power_button_action: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryStatus {
    pub present: bool,
    pub ac_online: bool,
    pub charge_percent: Option<u8>,
    pub remaining_seconds: Option<u32>,
    pub design_capacity_mwh: Option<u32>,
    pub full_charge_capacity_mwh: Option<u32>,
    pub health_percent: Option<u8>,
    pub hibernate_enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppKind {
    Win32,
    Msix,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledAppInfo {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub kind: AppKind,
    pub size_kb: Option<u64>,
    pub install_date: Option<String>,
    pub install_location: Option<String>,
    pub info_url: Option<String>,
    pub modify_command: Option<String>,
    pub uninstall_command: Option<String>,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub location: String,
    pub enabled: bool,
    pub requires_admin: bool,
    pub target_path: Option<String>,
    pub target_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceInfo {
    pub name: String,
    pub display_name: String,
    pub status: String,
    pub start_type: String,
    pub is_critical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallProfileInfo {
    pub profile_id: String,
    pub name: String,
    pub enabled: bool,
    pub default_inbound_block: bool,
    pub default_outbound_allow: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallRuleInfo {
    pub name: String,
    pub description: String,
    pub direction: String,
    pub action: String,
    pub enabled: bool,
    pub application: String,
    pub protocol: String,
    pub local_ports: String,
    pub remote_ports: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskInfo {
    pub path: String,
    pub name: String,
    pub state: String,
    pub enabled: bool,
    pub last_run: String,
    pub next_run: String,
    pub author: String,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventLogEntry {
    pub time_created: String,
    pub level: String,
    pub provider: String,
    pub event_id: u32,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsState {
    pub hosts_content: String,
    pub search_service_status: String,
    pub remote_desktop_enabled: bool,
    pub remote_desktop_supported: bool,
    pub recent_events: Vec<EventLogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamingState {
    pub game_mode_enabled: bool,
    pub game_bar_enabled: bool,
    pub game_dvr_enabled: bool,
    pub hags_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppNotificationSetting {
    pub app_id: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationsState {
    pub toast_enabled: bool,
    pub lock_screen_notifications: bool,
    pub do_not_disturb: bool,
    pub apps: Vec<AppNotificationSetting>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardSnapState {
    pub clipboard_history_enabled: bool,
    pub snap_windows_enabled: bool,
    pub snap_assist_enabled: bool,
    pub snap_layouts_flyout: bool,
    /// 0 = All browser tabs, 1 = 5 most recent, 2 = 3 most recent, 3 = Don't show tabs
    pub alt_tab_browser_tabs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionalFeatureInfo {
    pub name: String,
    pub caption: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeveloperState {
    pub developer_mode: bool,
    pub long_paths_enabled: bool,
    /// 0 = disabled, 1 = force new window, 2 = disable input, 3 = inline
    pub sudo_mode: u32,
    pub optional_features: Vec<OptionalFeatureInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityState {
    /// 100..=225
    pub text_scale_percent: u32,
    /// 1..=15
    pub cursor_size: u32,
    pub always_show_scrollbars: bool,
    pub mono_audio: bool,
    pub sticky_keys: bool,
    pub filter_keys: bool,
    pub toggle_keys: bool,
    pub color_filter_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsentState {
    ExplicitAllow,
    ExplicitDeny,
    Inherited,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyCapabilityInfo {
    pub key: String,
    pub label: String,
    pub description: String,
    pub allowed: bool,
    pub state: ConsentState,
    pub recent_apps: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperStyle {
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}

impl WallpaperStyle {
    pub const ALL: &'static [WallpaperStyle] = &[
        WallpaperStyle::Fill,
        WallpaperStyle::Fit,
        WallpaperStyle::Stretch,
        WallpaperStyle::Tile,
        WallpaperStyle::Center,
        WallpaperStyle::Span,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WallpaperStyle::Fill => "Fill",
            WallpaperStyle::Fit => "Fit",
            WallpaperStyle::Stretch => "Stretch",
            WallpaperStyle::Tile => "Tile",
            WallpaperStyle::Center => "Center",
            WallpaperStyle::Span => "Span",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskbarSearchMode {
    Hidden,
    IconOnly,
    SearchBox,
    IconAndLabel,
}

impl TaskbarSearchMode {
    pub const ALL: &'static [TaskbarSearchMode] = &[
        TaskbarSearchMode::Hidden,
        TaskbarSearchMode::IconOnly,
        TaskbarSearchMode::IconAndLabel,
        TaskbarSearchMode::SearchBox,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TaskbarSearchMode::Hidden => "Hidden",
            TaskbarSearchMode::IconOnly => "Search icon only",
            TaskbarSearchMode::IconAndLabel => "Search icon and label",
            TaskbarSearchMode::SearchBox => "Search box",
        }
    }

    pub fn to_reg_value(self) -> u32 {
        match self {
            TaskbarSearchMode::Hidden => 0,
            TaskbarSearchMode::IconOnly => 1,
            TaskbarSearchMode::SearchBox => 2,
            TaskbarSearchMode::IconAndLabel => 3,
        }
    }

    pub fn from_reg_value(v: u32) -> Self {
        match v {
            0 => TaskbarSearchMode::Hidden,
            1 => TaskbarSearchMode::IconOnly,
            2 => TaskbarSearchMode::SearchBox,
            3 => TaskbarSearchMode::IconAndLabel,
            _ => TaskbarSearchMode::IconAndLabel,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartLayoutMode {
    Default,
    MorePins,
    MoreRecommendations,
}

impl StartLayoutMode {
    pub const ALL: &'static [StartLayoutMode] = &[
        StartLayoutMode::MorePins,
        StartLayoutMode::Default,
        StartLayoutMode::MoreRecommendations,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StartLayoutMode::Default => "Default",
            StartLayoutMode::MorePins => "More pins",
            StartLayoutMode::MoreRecommendations => "More recommendations",
        }
    }

    pub fn to_reg_value(self) -> u32 {
        match self {
            StartLayoutMode::Default => 0,
            StartLayoutMode::MorePins => 1,
            StartLayoutMode::MoreRecommendations => 2,
        }
    }

    pub fn from_reg_value(v: u32) -> Self {
        match v {
            1 => StartLayoutMode::MorePins,
            2 => StartLayoutMode::MoreRecommendations,
            _ => StartLayoutMode::Default,
        }
    }
}

/// Targeted Personalize mutations — avoids rewriting unrelated keys or deleting CLSID subtrees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersonalizeChange {
    AppsLightTheme(bool),
    SystemLightTheme(bool),
    Transparency(bool),
    TaskbarCentered(bool),
    TaskbarAutoHide(bool),
    TaskbarEndTask(bool),
    TaskbarClockSeconds(bool),
    TaskbarSearchMode(TaskbarSearchMode),
    StartLayout(StartLayoutMode),
    StartRecommendations(bool),
    LockScreenFunFacts(bool),
    ShowFileExtensions(bool),
    ShowHiddenFiles(bool),
    ClassicContextMenu(bool),
    ClientAnimations(bool),
    AccentOnTitleBars(bool),
    AccentOnStartTaskbar(bool),
    SolidBackgroundColor([u8; 3]),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperMonitorInfo {
    pub device_path: String,
    pub label: String,
    pub wallpaper_path: String,
}

#[derive(Debug, Clone)]
pub struct ThumbnailRgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontEntry {
    pub name: String,
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonalizeState {
    pub apps_use_light_theme: bool,
    pub system_uses_light_theme: bool,
    pub transparency_enabled: bool,
    pub taskbar_centered: bool,
    pub taskbar_auto_hide: bool,
    pub taskbar_end_task: bool,
    pub taskbar_clock_seconds: bool,
    pub taskbar_search_mode: TaskbarSearchMode,
    pub start_layout: StartLayoutMode,
    pub start_recommendations: bool,
    pub lock_screen_fun_facts: bool,
    pub show_file_extensions: bool,
    pub show_hidden_files: bool,
    pub classic_context_menu: bool,
    pub client_animations: bool,
    pub accent_rgb: [u8; 3],
    pub accent_on_title_bars: bool,
    pub accent_on_start_taskbar: bool,
    pub wallpaper_path: String,
    pub wallpaper_style: WallpaperStyle,
    pub wallpaper_background_rgb: [u8; 3],
    pub available_wallpapers: Vec<String>,
    pub monitor_wallpapers: Vec<WallpaperMonitorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimezoneOption {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageRegionSettings {
    pub locale_name: String,
    pub short_date_format: String,
    pub time_format: String,
    pub keyboard_layouts: Vec<String>,
    pub autocorrect_enabled: bool,
    pub highlight_misspelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePolicyState {
    pub active_hours_start: u32,
    pub active_hours_end: u32,
    pub paused_until: Option<String>,
    pub delivery_opt_p2p: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeRegionInfo {
    pub local_time_display: String,
    pub timezone_id: String,
    pub timezone_name: String,
    pub utc_offset_minutes: i32,
    pub dst_active: bool,
    pub locale_name: String,
    pub ntp_server: String,
    pub available_timezones: Vec<TimezoneOption>,
    pub language: LanguageRegionSettings,
    pub update_policy: UpdatePolicyState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsUpdateItem {
    pub id: String,
    pub title: String,
    pub kb_ids: Vec<String>,
    pub size_mb: u64,
    pub is_mandatory: bool,
    pub is_installed: bool,
    pub date: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateSummary {
    pub pending: Vec<WindowsUpdateItem>,
    pub history: Vec<WindowsUpdateItem>,
    pub last_checked: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeepLinkItem {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub reason: &'static str,
    pub target: &'static str,
    pub keywords: &'static [&'static str],
}

/// Plain-English explanation for Windows 11 `CapabilityAccessManager\ConsentStore` capability keys.
pub fn privacy_capability_description(key: &str) -> &'static str {
    match key.trim().to_ascii_lowercase().as_str() {
        "activity" => "Allows apps to access your activity and motion/fitness data (steps, movement, and Windows activity timeline).",
        "appdiagnostics" => "Allows apps to view diagnostic info about other running apps, such as package names and resource usage.",
        "appointments" => "Allows apps to read, create, and update events in your Windows Calendar.",
        "bluetooth" => "Allows apps to discover and communicate with paired Bluetooth devices.",
        "bluetoothsync" => "Allows apps to automatically share and sync data with paired wireless devices in the background.",
        "broadfilesystemaccess" => "Lets packaged Windows apps access all files and folders you have permission to read across your drives, outside their sandbox.",
        "cellulardata" => "Allows apps to use mobile broadband / cellular data connections when available.",
        "chat" => "Allows apps to read and send SMS/MMS text messages.",
        "contacts" => "Allows apps to read and modify your Contacts / People address book.",
        "documentslibrary" => "Allows packaged apps to read and write files inside your Documents folder.",
        "email" => "Allows apps to read, compose, and send messages through your Windows Mail accounts.",
        "gazeinput" => "Allows apps to receive eye-tracking hardware input for hands-free control.",
        "graphicscaptureprogrammatic" => "Allows apps to capture screenshots or record windows programmatically without showing a system picker.",
        "graphicscapturewithoutborder" => "Allows screen-recording apps to hide the yellow Windows capture border around captured windows.",
        "humaninterfacedevice" => "Allows apps to communicate directly with USB/Bluetooth HID peripherals (controllers, custom keypads, sensors).",
        "location" => "Allows Windows and apps to determine your geographic location using GPS, Wi-Fi, or IP.",
        "microphone" => "Allows apps to record audio from your microphones and audio input devices.",
        "musiclibrary" => "Allows packaged apps to read and organize files in your Music library.",
        "passkeys" => "Allows apps to create and sign in with hardware-backed passkeys / WebAuthn credentials.",
        "passkeysenumeration" => "Allows apps and password managers to list available passkeys stored on this device.",
        "phonecall" => "Allows apps to place and manage phone calls through linked phone devices.",
        "phonecallhistory" => "Allows apps to view your recent incoming, outgoing, and missed call log.",
        "pictureslibrary" => "Allows packaged apps to read and save images in your Pictures folder.",
        "radios" => "Allows apps to turn wireless radios (such as Bluetooth or Wi-Fi) on or off.",
        "sensors.custom" => "Allows apps to read data from custom hardware sensors attached to your PC.",
        "serialcommunication" => "Allows apps to communicate over serial COM ports and USB-to-serial adapters.",
        "systemaimodels" => "Allows apps to invoke on-device Windows AI / local generative models.",
        "usb" => "Allows packaged apps to communicate directly with custom USB devices.",
        "useraccountinformation" => "Allows apps to read your account name, profile picture, and basic user info.",
        "userdatatasks" => "Allows apps to read and manage your Windows To-Do / task lists.",
        "usernotificationlistener" => "Allows apps (such as companion or wearable apps) to read incoming Windows notifications.",
        "videoslibrary" => "Allows packaged apps to read and save files in your Videos library.",
        "webcam" => "Allows apps to capture video and photos using your cameras.",
        "wifidata" => "Allows apps to scan nearby Wi-Fi networks and read connection metadata.",
        "wifidirect" => "Allows apps to connect directly to nearby devices over Wi-Fi Direct without a router.",
        _ => "Controls whether Windows apps are allowed to access this system capability for your user account.",
    }
}

pub fn is_builtin_power_plan(guid: &str) -> bool {
    let clean = guid
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_ascii_lowercase();
    matches!(
        clean.as_str(),
        "381b4222-f694-41f0-9685-ff5bb260df2e"
            | "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
            | "a1841308-3541-4fab-bc81-f71556f20b4a"
            | "e9a42b02-d5df-448d-aa00-03f14749eb61"
    )
}

pub fn is_protected_app(name: &str, kind: AppKind) -> bool {
    if kind != AppKind::Msix {
        return false;
    }
    let lower = name.trim().to_ascii_lowercase();
    const PROTECTED_PREFIXES: &[&str] = &[
        "windows.",
        "microsoft.windows.",
        "microsoft.ui.xaml",
        "microsoft.vclibs",
        "microsoft.net.",
        "microsoft.windowsappruntime",
        "microsoft.desktopappinstaller",
        "microsoft.storepurchaseapp",
        "microsoft.windowsstore",
        "microsoft.aad.brokerplugin",
        "microsoft.accountscontrol",
        "microsoft.bioenrollment",
        "microsoft.creddialoghost",
        "microsoft.lockapp",
        "microsoft.sechealthui",
        "microsoftwindows.",
    ];
    PROTECTED_PREFIXES.iter().any(|p| lower.starts_with(p))
}

pub fn parse_uninstall_command(raw: &str) -> Result<(String, Vec<String>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty uninstall command".into());
    }

    let (exe, rest) = if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote
            .find('"')
            .ok_or("Unclosed quote in uninstall command")?;
        (&after_quote[..end], after_quote[end + 1..].trim())
    } else if let Some(idx) = trimmed.to_ascii_lowercase().find(".exe") {
        let split_at = idx + 4;
        (&trimmed[..split_at], trimmed[split_at..].trim())
    } else {
        match trimmed.split_once(char::is_whitespace) {
            Some((a, b)) => (a, b.trim()),
            None => (trimmed, ""),
        }
    };

    if exe.is_empty() {
        return Err("Missing executable in uninstall command".into());
    }

    let mut args = split_windows_args(rest);
    if exe.to_ascii_lowercase().ends_with("msiexec.exe")
        || exe.eq_ignore_ascii_case("msiexec")
    {
        for arg in &mut args {
            if let Some(rest_guid) = arg.strip_prefix("/I").or_else(|| arg.strip_prefix("/i")) {
                *arg = format!("/X{rest_guid}");
            }
        }
    }

    Ok((exe.to_string(), args))
}

fn split_windows_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Canonical locked Windows 11 surfaces & Tier 3 specialist legacy tools.
pub fn locked_deep_links() -> Vec<DeepLinkItem> {
    vec![
        DeepLinkItem {
            id: "link.defender",
            title: "Windows Security & Virus Protection",
            category: "Security (Tamper Protected)",
            reason: "Tamper Protection blocks third-party writes to Defender settings.",
            target: "windowsdefender://threat/",
            keywords: &["defender", "antivirus", "security", "tamper", "malware"],
        },
        DeepLinkItem {
            id: "link.core_isolation",
            title: "Device Security & Core Isolation",
            category: "Security (Tamper Protected)",
            reason: "HVCI / Memory Integrity requires Microsoft-signed inbox security UI.",
            target: "windowsdefender://coreisolation/",
            keywords: &["hvci", "memory integrity", "core isolation", "tpm", "secure boot"],
        },
        DeepLinkItem {
            id: "link.hello",
            title: "Windows Hello (PIN, Face & Fingerprint)",
            category: "Identity (TPM / NGC Protected)",
            reason: "Biometrics and PIN enrollment are bound to TPM/NGC protected processes.",
            target: "ms-settings:signinoptions",
            keywords: &["hello", "pin", "fingerprint", "face", "password", "sign in", "biometric"],
        },
        DeepLinkItem {
            id: "link.passkeys",
            title: "Passkeys Management",
            category: "Identity (TPM / NGC Protected)",
            reason: "Passkey vaults are mediated by inbox WebAuthn credential providers.",
            target: "ms-settings:passkeys",
            keywords: &["passkey", "fido", "webauthn", "security key"],
        },
        DeepLinkItem {
            id: "link.default_apps",
            title: "Default Apps & File Associations",
            category: "Shell (UCPD Kernel Driver Protected)",
            reason: "Windows 11 enforces per-user UserChoice hashes via the UCPD driver.",
            target: "ms-settings:defaultapps",
            keywords: &["default", "browser", "association", "file type", "protocol", "ucpd"],
        },
        DeepLinkItem {
            id: "link.account",
            title: "Microsoft Account & Email Accounts",
            category: "Account & Licensing",
            reason: "OAuth/WAM system brokers are private to Microsoft inbox Settings.",
            target: "ms-settings:yourinfo",
            keywords: &["microsoft account", "profile", "sign in", "email", "sync"],
        },
        DeepLinkItem {
            id: "link.activation",
            title: "Windows Activation & License",
            category: "Account & Licensing",
            reason: "Licensing flows use private Windows activation endpoints.",
            target: "ms-settings:activation",
            keywords: &["license", "product key", "activate", "edition", "upgrade"],
        },
        DeepLinkItem {
            id: "link.encryption",
            title: "Device Encryption / BitLocker",
            category: "Security & Recovery",
            reason: "TPM recovery key escrow and encryption wizards run inside inbox UI.",
            target: "ms-settings:deviceencryption",
            keywords: &["bitlocker", "encrypt", "recovery key", "drive encryption"],
        },
        DeepLinkItem {
            id: "link.recovery",
            title: "Windows Recovery & Reset PC",
            category: "Security & Recovery",
            reason: "WinRE and Reset this PC orchestrate OS boot transitions.",
            target: "ms-settings:recovery",
            keywords: &["reset", "recovery", "safe mode", "uefi", "rollback"],
        },
        DeepLinkItem {
            id: "link.windows_update",
            title: "Windows Update (Full Page)",
            category: "Servicing",
            reason: "Full Windows Update / Insider / Optional driver UI.",
            target: "ms-settings:windowsupdate",
            keywords: &["update", "patch", "kb", "insider", "restart"],
        },
        DeepLinkItem {
            id: "link.colors",
            title: "Windows Colors & Custom Accent Picker",
            category: "Personalization (System Managed)",
            reason: "Full Windows DWM accent palette & auto-colorization picker.",
            target: "ms-settings:colors",
            keywords: &["accent", "color", "theme color", "dwm"],
        },
        DeepLinkItem {
            id: "link.nightlight",
            title: "Night Light & Blue Light Schedule",
            category: "Display (System Managed)",
            reason: "Night Light color temperature curve is managed by Windows Shell Display.",
            target: "ms-settings:nightlight",
            keywords: &["night light", "blue light", "warm", "color temperature"],
        },
        DeepLinkItem {
            id: "link.bluetooth_pair",
            title: "Bluetooth Pairing Wizard (Windows Settings)",
            category: "Devices & Wireless",
            reason: "Full Windows Bluetooth pairing & Swift Pair dialog.",
            target: "ms-settings:bluetooth",
            keywords: &["pair bluetooth", "add bluetooth", "bluetooth wizard"],
        },
        DeepLinkItem {
            id: "link.mobile_hotspot",
            title: "Mobile Hotspot (Windows Settings)",
            category: "Devices & Wireless",
            reason: "Share internet connection via Windows Mobile Hotspot.",
            target: "ms-settings:network-mobilehotspot",
            keywords: &["hotspot", "mobile hotspot", "tether", "share wifi"],
        },
        DeepLinkItem {
            id: "link.uac",
            title: "User Account Control Settings (UAC)",
            category: "Legacy Specialist Tool",
            reason: "Configure UAC prompt security level slider.",
            target: "UserAccountControlSettings.exe",
            keywords: &["uac", "user account control", "admin prompt", "elevation"],
        },
        DeepLinkItem {
            id: "link.sysrestore",
            title: "System Protection & Restore Points",
            category: "Legacy Specialist Tool",
            reason: "Create or restore Windows System Restore points.",
            target: "SystemPropertiesProtection.exe",
            keywords: &["restore point", "system restore", "system protection"],
        },
        DeepLinkItem {
            id: "link.sysperf",
            title: "Performance Options & Virtual Memory (Pagefile)",
            category: "Legacy Specialist Tool",
            reason: "Configure Windows pagefile size and advanced visual performance options.",
            target: "SystemPropertiesPerformance.exe",
            keywords: &["pagefile", "virtual memory", "paging file", "performance options"],
        },
        DeepLinkItem {
            id: "link.optional_features",
            title: "Turn Windows Features On or Off",
            category: "Legacy Specialist Tool",
            reason: "Classic Windows optional features dialog (WSL, Hyper-V, Sandbox, etc.).",
            target: "OptionalFeatures.exe",
            keywords: &["windows features", "wsl", "hyper-v", "sandbox", "optional features"],
        },
        DeepLinkItem {
            id: "link.eventvwr",
            title: "Event Viewer (MMC)",
            category: "Legacy Specialist Tool",
            reason: "Full Windows Application, Security, and System event logs.",
            target: "eventvwr.msc",
            keywords: &["event viewer", "event logs", "crash log", "system log"],
        },
        DeepLinkItem {
            id: "link.certmgr",
            title: "Certificates Manager (User)",
            category: "Legacy Specialist Tool",
            reason: "Inspect and manage personal and trusted root certificates.",
            target: "certmgr.msc",
            keywords: &["certificate", "certificates", "ssl", "tls", "root ca"],
        },
        DeepLinkItem {
            id: "link.tpm",
            title: "Trusted Platform Module (TPM) Management",
            category: "Legacy Specialist Tool",
            reason: "Inspect TPM 2.0 specification version and hardware readiness.",
            target: "tpm.msc",
            keywords: &["tpm", "trusted platform module", "tpm 2.0"],
        },
        DeepLinkItem {
            id: "link.resmon",
            title: "Resource Monitor",
            category: "Legacy Specialist Tool",
            reason: "Real-time CPU, memory, disk I/O, and network handle monitor.",
            target: "resmon.exe",
            keywords: &["resource monitor", "resmon", "disk io", "network monitor"],
        },
        DeepLinkItem {
            id: "link.joycpl",
            title: "Game Controllers Calibration (joy.cpl)",
            category: "Legacy Specialist Tool",
            reason: "Legacy DirectInput axis calibration wizard.",
            target: "joy.cpl",
            keywords: &["gamepad", "joystick", "controller", "calibrate", "joy.cpl"],
        },
        DeepLinkItem {
            id: "link.diskmgmt",
            title: "Disk Management (Legacy MMC)",
            category: "Legacy Specialist Tool",
            reason: "Partition shrinking, drive letters, and disk initialization.",
            target: "diskmgmt.msc",
            keywords: &["disk", "partition", "volume", "format", "drive letter"],
        },
        DeepLinkItem {
            id: "link.colorcpl",
            title: "Color Management (ICC Profiles)",
            category: "Legacy Specialist Tool",
            reason: "Hardware ICC profile assignment and display calibration.",
            target: "colorcpl.exe",
            keywords: &["icc", "color profile", "calibration", "srgb"],
        },
        DeepLinkItem {
            id: "link.devmgmt",
            title: "Device Manager (Legacy MMC)",
            category: "Legacy Specialist Tool",
            reason: "Full hardware driver tree and driver rollback wizard.",
            target: "devmgmt.msc",
            keywords: &["device manager", "driver", "hardware", "usb", "pci"],
        },
    ]
}

/// Abstract OS backend implemented by `win-api::WinBackend`.
pub trait SystemBackend: Send + Sync {
    fn get_system_summary(&self) -> Result<SystemSummary, String>;
    fn list_drives(&self) -> Result<Vec<DriveInfo>, String>;
    fn get_storage_cleanup_info(&self) -> Result<StorageCleanupInfo, String>;
    fn clean_user_temp(&self) -> Result<String, String>;
    fn empty_recycle_bin(&self) -> Result<String, String>;
    fn set_storage_sense_enabled(&self, enabled: bool) -> Result<(), String>;
    fn list_user_env_vars(&self) -> Result<Vec<EnvVarEntry>, String>;
    fn list_system_env_vars(&self) -> Result<Vec<EnvVarEntry>, String>;
    fn set_user_env_var(&self, name: &str, value: Option<&str>) -> Result<(), String>;
    fn list_credentials(&self) -> Result<Vec<CredentialEntry>, String>;
    fn delete_credential(&self, target_name: &str) -> Result<(), String>;

    fn list_displays(&self) -> Result<Vec<DisplayInfo>, String>;
    fn apply_display_mode(
        &self,
        gdi_device_name: &str,
        mode: &DisplayMode,
    ) -> Result<Vec<u8>, String>;
    fn apply_display_rotation(
        &self,
        gdi_device_name: &str,
        rotation_deg: u32,
    ) -> Result<Vec<u8>, String>;
    fn apply_display_topology(&self, topology: DisplayTopology) -> Result<Vec<u8>, String>;
    fn commit_display_snapshot(&self, snapshot: &[u8]) -> Result<(), String>;
    fn revert_display_snapshot(&self, snapshot: &[u8]) -> Result<(), String>;
    fn set_display_primary(&self, gdi_device_name: &str) -> Result<(), String>;
    fn set_display_dpi_scale(
        &self,
        adapter_luid_low: u32,
        adapter_luid_high: i32,
        source_id: u32,
        scale_percent: u32,
    ) -> Result<(), String>;
    fn set_display_brightness(&self, gdi_device_name: &str, percent: u32) -> Result<(), String>;
    fn set_display_hdr(
        &self,
        adapter_luid_low: u32,
        adapter_luid_high: i32,
        target_id: u32,
        enable: bool,
    ) -> Result<(), String>;
    fn list_app_gpu_preferences(&self) -> Result<Vec<AppGpuPreference>, String>;
    fn set_app_gpu_preference(
        &self,
        exe_path: &str,
        preference: Option<GpuPreference>,
    ) -> Result<(), String>;

    fn list_audio_endpoints(&self) -> Result<Vec<AudioEndpoint>, String>;
    fn set_audio_endpoint_volume(&self, endpoint_id: &str, volume_percent: u32) -> Result<(), String>;
    fn set_audio_endpoint_mute(&self, endpoint_id: &str, muted: bool) -> Result<(), String>;
    fn set_default_audio_endpoint(&self, endpoint_id: &str) -> Result<(), String>;
    fn set_default_comms_audio_endpoint(&self, endpoint_id: &str) -> Result<(), String>;
    fn set_audio_endpoint_enabled(&self, endpoint_id: &str, enabled: bool) -> Result<(), String>;
    fn list_audio_sessions(&self) -> Result<Vec<AudioSessionInfo>, String>;
    fn set_audio_session_volume(&self, session_id: &str, volume_percent: u32) -> Result<(), String>;
    fn set_audio_session_mute(&self, session_id: &str, muted: bool) -> Result<(), String>;

    fn list_network_adapters(&self) -> Result<Vec<NetworkAdapterInfo>, String>;
    fn list_wifi_networks(&self) -> Result<Vec<WifiNetworkInfo>, String>;
    fn scan_wifi_networks(&self) -> Result<(), String>;
    fn connect_wifi(&self, interface_guid: &str, ssid: &str) -> Result<(), String>;
    fn disconnect_wifi(&self, interface_guid: &str) -> Result<(), String>;
    fn forget_wifi_profile(&self, interface_guid: &str, ssid: &str) -> Result<(), String>;
    fn list_vpn_entries(&self) -> Result<Vec<VpnEntryInfo>, String>;
    fn connect_vpn(&self, name: &str) -> Result<String, String>;
    fn disconnect_vpn(&self, name: &str) -> Result<String, String>;
    fn get_proxy_config(&self) -> Result<ProxyConfig, String>;
    fn set_proxy_config(&self, config: &ProxyConfig) -> Result<(), String>;

    fn get_bluetooth_state(&self) -> Result<BluetoothState, String>;
    fn set_bluetooth_radio(&self, enable: bool) -> Result<(), String>;
    fn remove_bluetooth_device(&self, address: u64) -> Result<(), String>;
    fn list_devices(&self) -> Result<Vec<DeviceNodeInfo>, String>;
    fn get_input_settings(&self) -> Result<InputSettings, String>;
    fn set_input_settings(&self, settings: &InputSettings) -> Result<(), String>;
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, String>;
    fn set_default_printer(&self, name: &str) -> Result<(), String>;
    fn list_game_controllers(&self) -> Result<Vec<GameControllerInfo>, String>;
    fn test_controller_rumble(&self, xinput_index: u32) -> Result<(), String>;

    fn list_installed_apps(&self) -> Result<Vec<InstalledAppInfo>, String>;
    fn uninstall_app(&self, app: &InstalledAppInfo) -> Result<String, String>;
    fn modify_app(&self, app: &InstalledAppInfo) -> Result<String, String>;
    fn open_in_explorer(&self, path: &str) -> Result<(), String>;
    fn list_startup_entries(&self) -> Result<Vec<StartupEntry>, String>;
    fn set_startup_enabled(&self, entry_id: &str, enabled: bool) -> Result<(), String>;
    fn remove_startup_entry(&self, entry_id: &str) -> Result<(), String>;

    fn list_power_plans(&self) -> Result<Vec<PowerPlanInfo>, String>;
    fn set_active_power_plan(&self, guid: &str) -> Result<(), String>;
    fn get_battery_status(&self) -> Result<BatteryStatus, String>;

    fn list_services(&self) -> Result<Vec<ServiceInfo>, String>;

    fn list_firewall_profiles(&self) -> Result<Vec<FirewallProfileInfo>, String>;
    fn list_firewall_rules(&self) -> Result<Vec<FirewallRuleInfo>, String>;
    fn list_scheduled_tasks(&self) -> Result<Vec<ScheduledTaskInfo>, String>;
    fn get_diagnostics_state(&self) -> Result<DiagnosticsState, String>;

    fn get_gaming_state(&self) -> Result<GamingState, String>;
    fn set_gaming_user_toggles(
        &self,
        game_mode: bool,
        game_bar: bool,
        game_dvr: bool,
    ) -> Result<(), String>;
    fn get_notifications_state(&self) -> Result<NotificationsState, String>;
    fn set_notifications_global(
        &self,
        toast_enabled: bool,
        lock_screen: bool,
        do_not_disturb: bool,
    ) -> Result<(), String>;
    fn set_app_notification_enabled(&self, app_id: &str, enabled: bool) -> Result<(), String>;
    fn get_clipboard_snap_state(&self) -> Result<ClipboardSnapState, String>;
    fn set_clipboard_snap_state(&self, state: &ClipboardSnapState) -> Result<(), String>;
    fn clear_clipboard(&self) -> Result<(), String>;
    fn get_developer_state(&self) -> Result<DeveloperState, String>;

    fn get_accessibility_state(&self) -> Result<AccessibilityState, String>;
    fn set_accessibility_state(&self, state: &AccessibilityState) -> Result<(), String>;

    fn list_privacy_capabilities(&self) -> Result<Vec<PrivacyCapabilityInfo>, String>;
    fn set_privacy_capability(&self, key: &str, allowed: bool) -> Result<(), String>;

    fn get_streamline_overview(&self) -> Result<streamline::StreamlineOverview, String>;
    fn apply_streamline_tweaks(
        &self,
        tweaks: &[streamline::StreamlineTweakId],
        create_restore_point: bool,
    ) -> Result<String, String>;
    fn revert_streamline_tweaks(
        &self,
        tweaks: &[streamline::StreamlineTweakId],
    ) -> Result<String, String>;
    fn remove_curated_consumer_app(&self, family_name: &str) -> Result<String, String>;
    fn export_streamline_undo_reg(&self) -> Result<String, String>;
    fn get_process_inventory(&self) -> Result<streamline::ProcessInventory, String>;

    fn get_personalize_state(&self) -> Result<PersonalizeState, String>;
    fn apply_personalize_change(&self, change: &PersonalizeChange) -> Result<(), String>;
    fn list_installed_fonts(&self) -> Result<Vec<FontEntry>, String>;
    fn decode_image_thumbnail(
        &self,
        path: &str,
        max_width: u32,
        max_height: u32,
    ) -> Result<ThumbnailRgba, String>;
    fn pick_wallpaper_file(&self) -> Result<Option<String>, String>;
    fn set_monitor_wallpaper(
        &self,
        monitor_device_path: Option<&str>,
        image_path: &str,
        style: WallpaperStyle,
    ) -> Result<(), String>;

    fn get_time_region_info(&self) -> Result<TimeRegionInfo, String>;
    fn set_language_typing_toggles(
        &self,
        autocorrect: bool,
        highlight_misspelled: bool,
    ) -> Result<(), String>;
    fn get_update_history(&self) -> Result<Vec<WindowsUpdateItem>, String>;
    fn check_windows_updates(&self) -> Result<UpdateSummary, String>;

    fn execute_admin_command(&self, cmd: rpc::AdminCommand) -> Result<rpc::AdminResponse, String>;
    fn execute_admin_command_stream(
        &self,
        cmd: rpc::AdminCommand,
        on_event: &mut dyn FnMut(rpc::AdminEvent),
    ) -> Result<rpc::AdminResponse, String>;
    fn launch_deep_link(&self, target: &str) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_command_parser_and_deadzone_math() {
        let (exe, args) = parse_uninstall_command(r#""C:\Program Files\My App\unins000.exe" /SILENT"#).unwrap();
        assert_eq!(exe, r"C:\Program Files\My App\unins000.exe");
        assert_eq!(args, vec!["/SILENT"]);

        let (msi, msi_args) = parse_uninstall_command("MsiExec.exe /I{12345678-ABCD-1234-ABCD-1234567890AB}").unwrap();
        assert_eq!(msi, "MsiExec.exe");
        assert_eq!(msi_args, vec!["/X{12345678-ABCD-1234-ABCD-1234567890AB}"]);

        assert!(is_protected_app("windows.immersivecontrolpanel", AppKind::Msix));
        assert!(!is_protected_app("SpotifyAB.SpotifyMusic", AppKind::Msix));
        assert!(privacy_capability_description("activity").contains("activity"));

        assert_eq!(apply_radial_deadzone(0.10, 0.10, 0.25, 1.0), (0.0, 0.0));
        let (fx, fy) = apply_radial_deadzone(0.625, 0.0, 0.25, 1.0);
        assert!((fx - 0.5).abs() < 1e-4 && fy.abs() < 1e-4);
        assert_eq!(apply_trigger_deadzone(0.10, 0.12), 0.0);
        assert!((apply_trigger_deadzone(0.56, 0.12) - 0.5).abs() < 1e-4);
    }
}
