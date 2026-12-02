use crate::app::{
    BehaviorTab, DevicesTab, FirewallTab, LoadKey, NetworkTab, OverviewTab, StreamlineTab,
    WifiPassword,
};
use core_model::{
    rpc::AdminCommand,
    streamline::{
        ProcessInventory, StreamlineBaselineStore, StreamlineOverview, StreamlineTweakId,
    },
    undo::{UndoEntry, UndoJournal},
    *,
};
use iced::{Task, executor};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{future::Future, io, sync::OnceLock};

static RUNTIME: OnceLock<executor::Default> = OnceLock::new();

/// Shares Iced's Tokio runtime and its blocking pool without a separate Tokio dependency.
pub struct AppExecutor;

impl executor::Executor for AppExecutor {
    fn new() -> io::Result<Self> {
        if RUNTIME.get().is_none() {
            let _ = RUNTIME.set(executor::Default::new()?);
        }
        Ok(Self)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        let _ = Self::runtime().spawn(future);
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        Self::runtime().block_on(future)
    }

    fn enter<T>(&self, work: impl FnOnce() -> T) -> T {
        let _guard = Self::runtime().enter();
        work()
    }
}

impl AppExecutor {
    fn runtime() -> &'static executor::Default {
        RUNTIME
            .get()
            .expect("Iced initializes the runtime before starting its tasks")
    }
}

pub fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl Fn(Result<T, String>) -> crate::app::Message + Send + 'static,
) -> Task<crate::app::Message> {
    Task::perform(
        async move {
            AppExecutor::runtime()
                .spawn_blocking(work)
                .await
                .map_err(|error| format!("The Windows worker exited unexpectedly · {error}"))
        },
        done,
    )
}

#[derive(Debug)]
pub struct Data {
    pub summary: Option<SystemSummary>,
    pub drives: Vec<DriveInfo>,
    pub env_vars: Vec<EnvVarEntry>,
    pub system_env: Vec<EnvVarEntry>,
    pub credentials: Vec<CredentialEntry>,
    pub storage: Option<StorageCleanupInfo>,
    pub vpn: Vec<VpnEntryInfo>,
    pub bluetooth: Option<BluetoothState>,
    pub diagnostics: Option<DiagnosticsState>,
    pub gaming: Option<GamingState>,
    pub notifications: Option<NotificationsState>,
    pub clipboard_snap: Option<ClipboardSnapState>,
    pub developer: Option<DeveloperState>,
    pub accessibility: Option<AccessibilityState>,
    pub gpu_preferences: Vec<AppGpuPreference>,
    pub displays: Vec<DisplayInfo>,
    pub endpoints: Vec<AudioEndpoint>,
    pub sessions: Vec<AudioSessionInfo>,
    pub adapters: Vec<NetworkAdapterInfo>,
    pub wifi: Vec<WifiNetworkInfo>,
    pub wifi_error: Option<String>,
    pub proxy: Option<ProxyConfig>,
    pub apps: Vec<InstalledAppInfo>,
    pub startup: Vec<StartupEntry>,
    pub plans: Vec<PowerPlanInfo>,
    pub battery: Option<BatteryStatus>,
    pub services: Vec<ServiceInfo>,
    pub streamline: StreamlineOverview,
    pub processes: ProcessInventory,
    pub privacy: Vec<PrivacyCapabilityInfo>,
    pub personalize: Option<PersonalizeState>,
    pub launcher_enabled: bool,
    pub fonts: Vec<FontEntry>,
    pub font_previews: Vec<Option<iced::Font>>,
    pub devices: Vec<DeviceNodeInfo>,
    pub input: Option<InputSettings>,
    pub printers: Vec<PrinterInfo>,
    pub controllers: Vec<GameControllerInfo>,
    pub firewall_profiles: Vec<FirewallProfileInfo>,
    pub firewall_rules: Vec<FirewallRuleInfo>,
    pub scheduled_tasks: Vec<ScheduledTaskInfo>,
    pub time: Option<TimeRegionInfo>,
    pub updates: Vec<WindowsUpdateItem>,
    pub journal: UndoJournal,
    pub errors: Vec<String>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            streamline: StreamlineOverview {
                is_home: false,
                items: Vec::new(),
                consumer_apps: Vec::new(),
                active_changes_count: 0,
                reset_by_windows_count: 0,
            },
            summary: Default::default(),
            drives: Default::default(),
            env_vars: Default::default(),
            system_env: Default::default(),
            credentials: Default::default(),
            storage: Default::default(),
            vpn: Default::default(),
            bluetooth: Default::default(),
            diagnostics: Default::default(),
            gaming: Default::default(),
            notifications: Default::default(),
            clipboard_snap: Default::default(),
            developer: Default::default(),
            accessibility: Default::default(),
            gpu_preferences: Default::default(),
            displays: Default::default(),
            endpoints: Default::default(),
            sessions: Default::default(),
            adapters: Default::default(),
            wifi: Default::default(),
            wifi_error: Default::default(),
            proxy: Default::default(),
            apps: Default::default(),
            startup: Default::default(),
            plans: Default::default(),
            battery: Default::default(),
            services: Default::default(),
            processes: Default::default(),
            privacy: Default::default(),
            personalize: Default::default(),
            launcher_enabled: false,
            fonts: Default::default(),
            font_previews: Default::default(),
            devices: Default::default(),
            input: Default::default(),
            printers: Default::default(),
            controllers: Default::default(),
            firewall_profiles: Default::default(),
            firewall_rules: Default::default(),
            scheduled_tasks: Default::default(),
            time: Default::default(),
            updates: Default::default(),
            journal: Default::default(),
            errors: Default::default(),
        }
    }
}

impl Data {
    pub fn scan_wifi(backend: &dyn SystemBackend) -> Self {
        let scan = backend.scan_wifi_networks();
        if scan.is_ok() {
            std::thread::sleep(Duration::from_millis(1200));
        }
        let mut data = Self::load_key(LoadKey::Network(NetworkTab::Wifi), backend);
        if let Err(error) = scan {
            if data.wifi_error.is_none() {
                data.errors.push(format!("Wi-Fi scan · {error}"));
            }
        }
        data
    }

    pub fn load(domain: Domain, backend: &dyn SystemBackend) -> Self {
        Self::load_key(LoadKey::Domain(domain), backend)
    }

    pub fn load_key(key: LoadKey, backend: &dyn SystemBackend) -> Self {
        let mut data = Self::default();
        macro_rules! read {
            ($field:ident, $method:ident, $label:literal $(, $wrap:ident)?) => {
                match backend.$method() {
                    Ok(value) => data.$field = $($wrap)?(value),
                    Err(error) => data.errors.push(format!("{} · {error}", $label)),
                }
            };
        }
        match key {
            LoadKey::Domain(Domain::Overview) => {
                read!(summary, get_system_summary, "System summary", Some);
                read!(drives, list_drives, "Storage drives");
            }
            LoadKey::Overview(OverviewTab::Storage) => {
                read!(storage, get_storage_cleanup_info, "Storage cleanup", Some)
            }
            LoadKey::Overview(OverviewTab::Environment) => {
                read!(env_vars, list_user_env_vars, "User environment variables");
                read!(
                    system_env,
                    list_system_env_vars,
                    "System environment variables"
                );
                read!(credentials, list_credentials, "Credential Manager");
            }
            LoadKey::Network(NetworkTab::Vpn) => read!(vpn, list_vpn_entries, "VPN"),
            LoadKey::Devices(DevicesTab::Bluetooth) => {
                read!(bluetooth, get_bluetooth_state, "Bluetooth", Some)
            }
            LoadKey::Firewall(FirewallTab::Diagnostics) => {
                read!(diagnostics, get_diagnostics_state, "Diagnostics", Some)
            }
            LoadKey::Behavior(BehaviorTab::Gaming) => {
                read!(gaming, get_gaming_state, "Gaming", Some)
            }
            LoadKey::Behavior(BehaviorTab::Notifications) => read!(
                notifications,
                get_notifications_state,
                "Notifications",
                Some
            ),
            LoadKey::Behavior(BehaviorTab::Clipboard) => read!(
                clipboard_snap,
                get_clipboard_snap_state,
                "Clipboard and Snap",
                Some
            ),
            LoadKey::Behavior(BehaviorTab::Developer) => {
                read!(developer, get_developer_state, "Developer settings", Some)
            }
            LoadKey::Domain(Domain::Accessibility) => {
                read!(
                    accessibility,
                    get_accessibility_state,
                    "Accessibility",
                    Some
                );
            }
            LoadKey::Domain(Domain::Display) => {
                read!(displays, list_displays, "Monitors");
                read!(
                    gpu_preferences,
                    list_app_gpu_preferences,
                    "App GPU preferences"
                );
            }
            LoadKey::Domain(Domain::Audio) => {
                read!(endpoints, list_audio_endpoints, "Audio devices");
                read!(sessions, list_audio_sessions, "Audio sessions");
            }
            LoadKey::Network(NetworkTab::Wifi) => match backend.list_wifi_networks() {
                Ok(networks) => data.wifi = networks,
                Err(error) => data.wifi_error = Some(error),
            },
            LoadKey::Network(NetworkTab::Adapters) => {
                read!(adapters, list_network_adapters, "Adapters");
            }
            LoadKey::Network(NetworkTab::Proxy) => read!(proxy, get_proxy_config, "Proxy", Some),
            LoadKey::Domain(Domain::Apps) => {
                read!(apps, list_installed_apps, "Installed apps");
                read!(startup, list_startup_entries, "Startup entries");
            }
            LoadKey::Domain(Domain::Power) => {
                read!(battery, get_battery_status, "Battery", Some);
                #[cfg(windows)]
                if let Some(battery) = &mut data.battery {
                    battery
                        .hibernate_enabled
                        .get_or_insert_with(hibernate_available);
                }
                read!(plans, list_power_plans, "Power plans");
            }
            LoadKey::Streamline(StreamlineTab::TuneUp | StreamlineTab::Changes)
            | LoadKey::Domain(Domain::Streamline) => {
                read!(streamline, get_streamline_overview, "Streamline")
            }
            LoadKey::Streamline(StreamlineTab::Running) => {
                read!(processes, get_process_inventory, "Process inventory")
            }
            LoadKey::Domain(Domain::Services) => read!(services, list_services, "Services"),
            LoadKey::Domain(Domain::Privacy) => {
                read!(privacy, list_privacy_capabilities, "Privacy")
            }
            LoadKey::Domain(Domain::Personalize) => {
                data.launcher_enabled = win_api::launcher_setup::enabled();
                read!(personalize, get_personalize_state, "Personalization", Some)
            }
            LoadKey::Domain(Domain::History) => {
                data.journal = UndoJournal::load_or_default(&UndoJournal::default_path())
            }
            LoadKey::Domain(Domain::TimeUpdates) => {
                read!(time, get_time_region_info, "Time and region", Some);
                read!(updates, get_update_history, "Update history");
            }
            LoadKey::Devices(DevicesTab::Manager) => {
                read!(devices, list_devices, "Devices");
            }
            LoadKey::Devices(DevicesTab::Input) => {
                read!(input, get_input_settings, "Input settings", Some);
            }
            LoadKey::Devices(DevicesTab::Printers) => {
                read!(printers, list_printers, "Printers");
            }
            LoadKey::Devices(DevicesTab::Controllers) => {
                read!(controllers, list_game_controllers, "Game controllers");
            }
            LoadKey::Firewall(FirewallTab::Firewall) => {
                read!(
                    firewall_profiles,
                    list_firewall_profiles,
                    "Firewall profiles"
                );
                read!(firewall_rules, list_firewall_rules, "Firewall rules");
            }
            LoadKey::Firewall(FirewallTab::Tasks) => {
                read!(scheduled_tasks, list_scheduled_tasks, "Scheduled tasks");
            }
            LoadKey::Fonts => {
                read!(fonts, list_installed_fonts, "Fonts");
                data.font_previews = crate::font_preview::resolve(&data.fonts);
            }
            LoadKey::Domain(
                Domain::WindowsLinks
                | Domain::Devices
                | Domain::FirewallTasks
                | Domain::Network
                | Domain::Behavior,
            )
            | LoadKey::Overview(OverviewTab::Specs) => {}
        }
        data
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Preference {
    AppTheme,
    SystemTheme,
    Transparency,
    Taskbar,
    Extensions,
    Hidden,
    ClassicContextMenu,
}

impl Preference {
    pub const ALL: [Self; 7] = [
        Self::AppTheme,
        Self::SystemTheme,
        Self::Transparency,
        Self::Taskbar,
        Self::Extensions,
        Self::Hidden,
        Self::ClassicContextMenu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AppTheme => "Light mode for apps",
            Self::SystemTheme => "Light mode for Windows",
            Self::Transparency => "Transparency effects",
            Self::Taskbar => "Centered taskbar",
            Self::Extensions => "Show file extensions",
            Self::Hidden => "Show hidden files",
            Self::ClassicContextMenu => "Classic right-click context menu",
        }
    }

    pub fn value(self, state: &PersonalizeState) -> bool {
        match self {
            Self::AppTheme => state.apps_use_light_theme,
            Self::SystemTheme => state.system_uses_light_theme,
            Self::Transparency => state.transparency_enabled,
            Self::Taskbar => state.taskbar_centered,
            Self::Extensions => state.show_file_extensions,
            Self::Hidden => state.show_hidden_files,
            Self::ClassicContextMenu => state.classic_context_menu,
        }
    }

    fn change(self, value: bool) -> PersonalizeChange {
        use PersonalizeChange::*;
        match self {
            Self::AppTheme => AppsLightTheme(value),
            Self::SystemTheme => SystemLightTheme(value),
            Self::Transparency => Transparency(value),
            Self::Taskbar => TaskbarCentered(value),
            Self::Extensions => ShowFileExtensions(value),
            Self::Hidden => ShowHiddenFiles(value),
            Self::ClassicContextMenu => ClassicContextMenu(value),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Change {
    Mode(String, DisplayMode),
    Rotation(String, u32),
    Topology(DisplayTopology),
    PrimaryDisplay(String),
    Scale(u32, i32, u32, u32),
    Brightness(String, u32),
    Gpu(String, Option<GpuPreference>),
    EnvVar(String, Option<String>),
    WifiConnect(String, String),
    WifiDisconnect(String),
    Wallpaper {
        monitor: Option<String>,
        path: String,
        style: WallpaperStyle,
    },
    TestRumble(u32),
    OpenInExplorer(String),
    OpenWebsite(String),
    ModifyApp(InstalledAppInfo),
    UndoHistory(UndoEntry),
    Hdr(u32, i32, u32, bool),
    Volume {
        id: String,
        session: bool,
        percent: u32,
    },
    Mute(String, bool, bool),
    DefaultAudio(String),
    DefaultComms(String),
    AudioEnabled(String, bool),
    StorageSense(bool),
    CleanUserTemp,
    EmptyRecycleBin,
    DeleteCredential(String),
    ForgetWifi(String, String),
    Vpn(String, bool),
    BluetoothRadio(bool),
    RemoveBluetooth(u64),
    Gaming(bool, bool, bool),
    Notifications(bool, bool, bool),
    AppNotifications(String, bool),
    ClipboardSnap(ClipboardSnapState),
    ClearClipboard,
    Accessibility(AccessibilityState),
    LanguageTyping(bool, bool),
    Admin(AdminCommand),
    Proxy(ProxyConfig),
    Startup(String, String, bool),
    Uninstall(InstalledAppInfo),
    RemoveStartup(StartupEntry),
    Input(InputSettings),
    DefaultPrinter(String),
    PowerPlan(String),
    Privacy(String, bool),
    StreamlineApply {
        tweaks: Vec<StreamlineTweakId>,
        create_restore_point: bool,
    },
    StreamlineRevert(Vec<StreamlineTweakId>),
    StreamlineDismissBaseline(StreamlineTweakId),
    StreamlineRemoveConsumerApp(String),
    StreamlineExportUndoReg,
    DeepLink(String),
    Preference(Preference, bool),
    Personalize(PersonalizeChange),
    Link(String),
    DismissHistory,
}

#[derive(Debug, Clone)]
pub enum Outcome {
    Saved,
    Undone(Domain, Option<String>),
    Notice(String),
    WifiPassword(String, WifiPassword),
    DisplaySnapshot(Vec<u8>),
}

impl Change {
    pub fn domain(&self) -> Option<Domain> {
        Some(match self {
            Self::Mode(..)
            | Self::Hdr(..)
            | Self::Rotation(..)
            | Self::Topology(_)
            | Self::PrimaryDisplay(_)
            | Self::Scale(..)
            | Self::Brightness(..)
            | Self::Gpu(..) => Domain::Display,
            Self::EnvVar(..)
            | Self::StorageSense(_)
            | Self::CleanUserTemp
            | Self::EmptyRecycleBin
            | Self::DeleteCredential(_)
            | Self::Admin(
                AdminCommand::RenameComputer { .. }
                | AdminCommand::SetSystemEnvVar { .. }
                | AdminCommand::CleanWindowsTemp,
            ) => Domain::Overview,
            Self::Volume { .. }
            | Self::Mute(..)
            | Self::DefaultAudio(_)
            | Self::DefaultComms(_)
            | Self::AudioEnabled(..) => Domain::Audio,
            Self::Gaming(..)
            | Self::Notifications(..)
            | Self::AppNotifications(..)
            | Self::ClipboardSnap(_)
            | Self::ClearClipboard
            | Self::Admin(
                AdminCommand::SetHagsEnabled { .. } | AdminCommand::SetDeveloperOptions { .. },
            ) => Domain::Behavior,
            Self::Accessibility(_) => Domain::Accessibility,
            Self::Vpn(..)
            | Self::ForgetWifi(..)
            | Self::Admin(
                AdminCommand::SetStaticIpv4 { .. } | AdminCommand::RevealWifiPassword { .. },
            ) => Domain::Network,
            Self::Admin(
                AdminCommand::SetServiceState { .. } | AdminCommand::SetServiceStartType { .. },
            ) => Domain::Services,
            Self::Admin(AdminCommand::SetDeviceEnabled { .. })
            | Self::BluetoothRadio(_)
            | Self::RemoveBluetooth(_)
            | Self::Input(_)
            | Self::DefaultPrinter(_) => Domain::Devices,
            Self::Admin(
                AdminCommand::SetFirewallProfileEnabled { .. }
                | AdminCommand::SetFirewallRuleEnabled { .. }
                | AdminCommand::CreateFirewallRule { .. }
                | AdminCommand::DeleteFirewallRule { .. }
                | AdminCommand::SetScheduledTaskEnabled { .. }
                | AdminCommand::RunScheduledTask { .. }
                | AdminCommand::SetRemoteDesktopEnabled { .. }
                | AdminCommand::WriteHostsFile { .. },
            ) => Domain::FirewallTasks,
            Self::Admin(
                AdminCommand::SyncSystemTime
                | AdminCommand::SetTimeZone { .. }
                | AdminCommand::InstallWindowsUpdates { .. }
                | AdminCommand::RestartComputer
                | AdminCommand::SetUpdatePolicy { .. },
            )
            | Self::LanguageTyping(..) => Domain::TimeUpdates,
            Self::Admin(
                AdminCommand::FlushDnsCache
                | AdminCommand::Ping
                | AdminCommand::CreateSystemRestorePoint { .. }
                | AdminCommand::StreamlineApplyBatch { .. }
                | AdminCommand::StreamlineRevertBatch { .. },
            )
            | Self::StreamlineExportUndoReg
            | Self::Link(_)
            | Self::DeepLink(_)
            | Self::OpenInExplorer(_)
            | Self::OpenWebsite(_)
            | Self::TestRumble(_) => {
                return None;
            }
            Self::Admin(
                AdminCommand::SetDnsServers { .. } | AdminCommand::SetAdapterEnabled { .. },
            )
            | Self::Proxy(_)
            | Self::WifiConnect(..)
            | Self::WifiDisconnect(_) => Domain::Network,
            Self::Startup(..)
            | Self::Uninstall(_)
            | Self::ModifyApp(_)
            | Self::RemoveStartup(_)
            | Self::Admin(
                AdminCommand::SetStartupState { .. } | AdminCommand::RemoveStartupEntry { .. },
            ) => Domain::Apps,
            Self::PowerPlan(_)
            | Self::Admin(
                AdminCommand::SetActivePowerPlan { .. }
                | AdminCommand::CreatePowerPlan { .. }
                | AdminCommand::DeletePowerPlan { .. }
                | AdminCommand::UpdatePowerPlanSettings { .. }
                | AdminCommand::SetHibernateEnabled { .. },
            ) => Domain::Power,
            Self::Privacy(..) => Domain::Privacy,
            Self::StreamlineApply { .. }
            | Self::StreamlineRevert(_)
            | Self::StreamlineDismissBaseline(_)
            | Self::StreamlineRemoveConsumerApp(_) => Domain::Streamline,
            Self::Personalize(_) | Self::Preference(..) | Self::Wallpaper { .. } => {
                Domain::Personalize
            }
            Self::DismissHistory | Self::UndoHistory(_) => Domain::History,
        })
    }

    pub fn requires_confirmation(&self) -> bool {
        matches!(
            self,
            Self::EmptyRecycleBin
                | Self::DeleteCredential(_)
                | Self::ForgetWifi(..)
                | Self::RemoveBluetooth(_)
                | Self::StreamlineRemoveConsumerApp(_)
                | Self::Admin(
                    AdminCommand::WriteHostsFile { .. }
                        | AdminCommand::SetSystemEnvVar { value: None, .. }
                )
        )
    }

    pub fn records_history(&self) -> bool {
        matches!(
            self,
            Self::Startup(..)
                | Self::Uninstall(_)
                | Self::RemoveStartup(_)
                | Self::Input(_)
                | Self::Preference(..)
                | Self::Wallpaper { .. }
                | Self::PowerPlan(_)
                | Self::Privacy(..)
                | Self::Admin(AdminCommand::CreatePowerPlan { activate: true, .. })
        )
    }

    pub fn apply(self, backend: &dyn SystemBackend) -> Result<Outcome, String> {
        match self {
            Self::Mode(device, mode) => {
                return backend
                    .apply_display_mode(&device, &mode)
                    .map(Outcome::DisplaySnapshot);
            }
            Self::Rotation(device, degrees) => {
                return backend
                    .apply_display_rotation(&device, degrees)
                    .map(Outcome::DisplaySnapshot);
            }
            Self::Topology(topology) => {
                return backend
                    .apply_display_topology(topology)
                    .map(Outcome::DisplaySnapshot);
            }
            Self::PrimaryDisplay(device) => backend.set_display_primary(&device)?,
            Self::Scale(low, high, source, percent) => {
                backend.set_display_dpi_scale(low, high, source, percent)?
            }
            Self::Brightness(device, percent) => {
                backend.set_display_brightness(&device, percent)?
            }
            Self::Gpu(path, preference) => backend.set_app_gpu_preference(&path, preference)?,
            Self::EnvVar(name, value) => backend.set_user_env_var(&name, value.as_deref())?,
            Self::WifiConnect(interface, ssid) => backend.connect_wifi(&interface, &ssid)?,
            Self::WifiDisconnect(interface) => backend.disconnect_wifi(&interface)?,
            Self::Wallpaper {
                monitor,
                path,
                style,
            } => {
                let state = backend.get_personalize_state()?;
                let (target, previous) = match monitor.as_deref() {
                    Some(device_path) => {
                        let monitor = state
                            .monitor_wallpapers
                            .iter()
                            .find(|monitor| monitor.device_path == device_path)
                            .ok_or("The selected monitor is no longer available.")?;
                        (monitor.label.as_str(), monitor.wallpaper_path.clone())
                    }
                    None if !state.monitor_wallpapers.is_empty() => (
                        "All monitors",
                        state
                            .monitor_wallpapers
                            .iter()
                            .map(|monitor| format!("{}: {}", monitor.label, monitor.wallpaper_path))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    None => ("All monitors", state.wallpaper_path.clone()),
                };
                backend.set_monitor_wallpaper(monitor.as_deref(), &path, style)?;
                return Ok(record(
                    "personalize.wallpaper".into(),
                    format!("Desktop wallpaper · {target}"),
                    format!("{} · {previous}", state.wallpaper_style.label()),
                    format!("{} · {path}", style.label()),
                    "Wallpaper applied".into(),
                ));
            }
            Self::TestRumble(index) => {
                backend.test_controller_rumble(index)?;
                return Ok(Outcome::Notice("Rumble test complete".into()));
            }
            Self::OpenInExplorer(path) => backend.open_in_explorer(&path)?,
            Self::OpenWebsite(url) => {
                if url.chars().any(char::is_control)
                    || !(url.starts_with("https://") || url.starts_with("http://"))
                {
                    return Err("The app’s information URL must be an HTTP or HTTPS link.".into());
                }
                match backend.launch_deep_link(&url) {
                    // The current backend handles Windows settings links and applets.
                    Err(error) if error == "Unsupported Windows link" => open_website(&url)?,
                    result => result?,
                }
            }
            Self::ModifyApp(app) => {
                let current = backend
                    .list_installed_apps()?
                    .into_iter()
                    .find(|item| item.id == app.id && item.modify_command == app.modify_command)
                    .ok_or(
                        "The app or its maintenance command has changed. Refresh and try again.",
                    )?;
                return backend.modify_app(&current).map(Outcome::Notice);
            }
            Self::UndoHistory(entry) => return undo_latest(backend, &entry),
            Self::Hdr(low, high, target, value) => {
                backend.set_display_hdr(low, high, target, value)?
            }
            Self::Volume {
                id,
                session: false,
                percent,
            } => backend.set_audio_endpoint_volume(&id, percent)?,
            Self::Volume {
                id,
                session: true,
                percent,
            } => backend.set_audio_session_volume(&id, percent)?,
            Self::Mute(id, false, value) => backend.set_audio_endpoint_mute(&id, value)?,
            Self::Mute(id, true, value) => backend.set_audio_session_mute(&id, value)?,
            Self::DefaultAudio(id) => backend.set_default_audio_endpoint(&id)?,
            Self::DefaultComms(id) => backend.set_default_comms_audio_endpoint(&id)?,
            Self::AudioEnabled(id, enabled) => backend.set_audio_endpoint_enabled(&id, enabled)?,
            Self::StorageSense(enabled) => backend.set_storage_sense_enabled(enabled)?,
            Self::CleanUserTemp => return backend.clean_user_temp().map(Outcome::Notice),
            Self::EmptyRecycleBin => return backend.empty_recycle_bin().map(Outcome::Notice),
            Self::DeleteCredential(target) => backend.delete_credential(&target)?,
            Self::ForgetWifi(interface, ssid) => backend.forget_wifi_profile(&interface, &ssid)?,
            Self::Vpn(name, true) => return backend.connect_vpn(&name).map(Outcome::Notice),
            Self::Vpn(name, false) => return backend.disconnect_vpn(&name).map(Outcome::Notice),
            Self::BluetoothRadio(enabled) => backend.set_bluetooth_radio(enabled)?,
            Self::RemoveBluetooth(address) => backend.remove_bluetooth_device(address)?,
            Self::Gaming(mode, bar, dvr) => backend.set_gaming_user_toggles(mode, bar, dvr)?,
            Self::Notifications(toast, lock, dnd) => {
                backend.set_notifications_global(toast, lock, dnd)?
            }
            Self::AppNotifications(app, enabled) => {
                backend.set_app_notification_enabled(&app, enabled)?
            }
            Self::ClipboardSnap(state) => backend.set_clipboard_snap_state(&state)?,
            Self::ClearClipboard => backend.clear_clipboard()?,
            Self::Accessibility(state) => backend.set_accessibility_state(&state)?,
            Self::LanguageTyping(auto, highlight) => {
                backend.set_language_typing_toggles(auto, highlight)?
            }
            Self::Admin(command @ AdminCommand::RevealWifiPassword { .. }) => {
                let AdminCommand::RevealWifiPassword { ssid, .. } = &command else {
                    unreachable!()
                };
                let ssid = ssid.clone();
                let response = backend.execute_admin_command(command)?;
                return if response.ok {
                    Ok(Outcome::WifiPassword(ssid, WifiPassword(response.message)))
                } else {
                    Err(response.message)
                };
            }
            Self::Admin(command) => {
                let previous = if matches!(
                    command,
                    AdminCommand::CreatePowerPlan { activate: true, .. }
                ) {
                    active_plan(backend).ok()
                } else {
                    None
                };
                let response = backend.execute_admin_command(command)?;
                if response.ok
                    && let Some(previous) = previous
                    && let Ok(current) = active_plan(backend)
                    && !current.guid.eq_ignore_ascii_case(&previous.guid)
                {
                    return Ok(record(
                        "power.active".into(),
                        format!("Activated {}", current.name),
                        previous.guid,
                        current.guid,
                        response.message,
                    ));
                }
                return if !response.ok {
                    Err(response.message)
                } else if response.reboot_required {
                    Ok(Outcome::Notice(format!(
                        "{}. Restart required.",
                        response.message
                    )))
                } else {
                    Ok(Outcome::Notice(response.message))
                };
            }
            Self::Proxy(config) => backend.set_proxy_config(&config)?,
            Self::Startup(id, name, value) => {
                let previous = backend
                    .list_startup_entries()?
                    .into_iter()
                    .find(|entry| entry.id == id)
                    .ok_or("The startup entry is no longer available.")?
                    .enabled;
                if previous != value {
                    backend.set_startup_enabled(&id, value)?;
                    return Ok(record(
                        format!("startup.{id}"),
                        name,
                        on_off(previous),
                        on_off(value),
                        "Startup setting saved".into(),
                    ));
                }
            }
            Self::Uninstall(app) => {
                if app.is_protected || app.uninstall_command.is_none() {
                    return Err("This app is unavailable for uninstall.".into());
                }
                let current = backend
                    .list_installed_apps()?
                    .into_iter()
                    .find(|item| {
                        item.id == app.id
                            && item.kind == app.kind
                            && item.name == app.name
                            && item.uninstall_command == app.uninstall_command
                            && !item.is_protected
                    })
                    .ok_or("The app changed. Review the refreshed app before uninstalling it.")?;
                let notice = backend.uninstall_app(&current)?;
                let state = match app.kind {
                    AppKind::Win32 => "Uninstall requested",
                    AppKind::Msix => "Removed",
                };
                return Ok(record(
                    format!("apps.uninstall.{}", app.id),
                    format!("{state} · {}", app.name),
                    "Installed",
                    state,
                    notice,
                ));
            }
            Self::RemoveStartup(entry) => {
                let unchanged = backend
                    .list_startup_entries()?
                    .into_iter()
                    .any(|item| item.id == entry.id && item.command == entry.command);
                if !unchanged {
                    return Err(
                        "The startup entry changed. Review the refreshed entry before removing it."
                            .into(),
                    );
                }
                backend.remove_startup_entry(&entry.id)?;
                return Ok(record(
                    format!("startup.{}", entry.id),
                    format!("Removed startup entry {}", entry.name),
                    entry.command,
                    "Removed",
                    "Startup entry removed".into(),
                ));
            }
            Self::Input(settings) => {
                let previous = backend.get_input_settings()?;
                if previous != settings {
                    backend.set_input_settings(&settings)?;
                    return Ok(record(
                        "devices.input".into(),
                        "Mouse and keyboard settings".into(),
                        describe_input(&previous),
                        describe_input(&settings),
                        "Input settings applied".into(),
                    ));
                }
            }
            Self::DefaultPrinter(name) => backend.set_default_printer(&name)?,
            Self::PowerPlan(id) => {
                let previous = active_plan(backend)?;
                if !previous.guid.eq_ignore_ascii_case(&id) {
                    backend.set_active_power_plan(&id)?;
                    return Ok(record(
                        "power.active".into(),
                        "Active power plan".into(),
                        previous.guid,
                        id,
                        "Power plan activated".into(),
                    ));
                }
            }
            Self::Privacy(key, value) => {
                let previous = privacy_value(backend, &key)?;
                if previous != value {
                    backend.set_privacy_capability(&key, value)?;
                    return Ok(record(
                        format!("privacy.{key}"),
                        "Privacy permission".into(),
                        on_off(previous),
                        on_off(value),
                        "Privacy permission saved".into(),
                    ));
                }
            }
            Self::StreamlineApply {
                tweaks,
                create_restore_point,
            } => {
                return backend
                    .apply_streamline_tweaks(&tweaks, create_restore_point)
                    .map(Outcome::Notice);
            }
            Self::StreamlineRevert(tweaks) => {
                return backend
                    .revert_streamline_tweaks(&tweaks)
                    .map(Outcome::Notice);
            }
            Self::StreamlineDismissBaseline(id) => {
                dismiss_streamline_baseline(id)?;
                return Ok(Outcome::Notice("Kept the current Windows value.".into()));
            }
            Self::StreamlineRemoveConsumerApp(family_name) => {
                return backend
                    .remove_curated_consumer_app(&family_name)
                    .map(Outcome::Notice);
            }
            Self::StreamlineExportUndoReg => {
                return backend.export_streamline_undo_reg().map(Outcome::Notice);
            }
            Self::Preference(preference, value) => {
                let state = backend.get_personalize_state()?;
                let previous = preference.value(&state);
                if previous != value {
                    backend.apply_personalize_change(&preference.change(value))?;
                    return Ok(record(
                        format!("personalize.{preference:?}"),
                        preference.label().into(),
                        on_off(previous),
                        on_off(value),
                        "Personalization saved".into(),
                    ));
                }
            }
            Self::Personalize(change) => backend.apply_personalize_change(&change)?,
            Self::Link(target) | Self::DeepLink(target) => {
                backend.launch_deep_link(&target)?;
                return Ok(Outcome::Notice("Opened in Windows".into()));
            }
            Self::DismissHistory => {
                let path = UndoJournal::default_path();
                UndoJournal::load_or_default(&path).pop_latest(&path)?;
                return Ok(Outcome::Notice("History entry dismissed".into()));
            }
        }
        Ok(Outcome::Saved)
    }
}

fn dismiss_streamline_baseline(id: StreamlineTweakId) -> Result<(), String> {
    use std::{fs, io::Write};

    let path = StreamlineBaselineStore::default_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Creating baseline directory: {error}"))?;
    }
    // Use the same sidecar lock as the Windows backend's apply and revert operations.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|error| format!("Opening baseline lock: {error}"))?;
    lock.lock()
        .map_err(|error| format!("Locking baseline store: {error}"))?;

    let mut store = StreamlineBaselineStore::load_or_default(&path);
    if store.records.remove(&id).is_none() {
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(&store).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    let save = || -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &path)
    };
    if let Err(error) = save() {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not save Streamline tracking: {error}"));
    }
    Ok(())
}

#[cfg(windows)]
fn open_website(url: &str) -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }

    let url: Vec<_> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let null = std::ptr::null();
    // The URL is null-terminated and stays alive for the call. Null arguments use Shell defaults.
    let result = unsafe { ShellExecuteW(std::ptr::null_mut(), null, url.as_ptr(), null, null, 1) };
    if result <= 32 {
        return Err(format!(
            "Could not open the website (ShellExecuteW code {result})."
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_website(_url: &str) -> Result<(), String> {
    Err("Opening app websites requires Windows.".into())
}

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn describe_input(settings: &InputSettings) -> String {
    format!(
        "Mouse speed {} · Precision {} · Wheel lines {} · Keyboard delay {} · Keyboard speed {} · Touchpad tap {} · Natural scroll {} · AutoPlay {}",
        settings.mouse_speed,
        on_off(settings.mouse_enhance_precision),
        settings.wheel_scroll_lines,
        settings.keyboard_delay,
        settings.keyboard_speed,
        on_off(settings.touchpad_tap_to_click),
        on_off(settings.touchpad_natural_scroll),
        on_off(settings.autoplay_enabled)
    )
}

fn record(
    setting_id: String,
    description: String,
    previous: impl Into<String>,
    current: impl Into<String>,
    notice: String,
) -> Outcome {
    let path = UndoJournal::default_path();
    let entry = UndoEntry {
        timestamp_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        setting_id,
        description,
        previous_value: previous.into(),
        new_value: current.into(),
    };
    match UndoJournal::load_or_default(&path).record_and_save(&path, entry) {
        Ok(()) => Outcome::Notice(notice),
        Err(error) => Outcome::Notice(format!("{notice}. History could not be saved · {error}")),
    }
}

fn active_plan(backend: &dyn SystemBackend) -> Result<PowerPlanInfo, String> {
    backend
        .list_power_plans()?
        .into_iter()
        .find(|plan| plan.active)
        .ok_or_else(|| "Windows did not report an active power plan.".into())
}

fn privacy_value(backend: &dyn SystemBackend, key: &str) -> Result<bool, String> {
    backend
        .list_privacy_capabilities()?
        .into_iter()
        .find(|item| item.key == key)
        .map(|item| item.allowed)
        .ok_or_else(|| "This permission is no longer available.".into())
}

enum UndoAction<'a> {
    Preference(Preference, bool, bool),
    Privacy(&'a str, bool, bool),
    Power(&'a str, &'a str),
    Startup(&'a str, bool, bool),
}

impl<'a> UndoAction<'a> {
    fn from_entry(entry: &'a UndoEntry) -> Option<Self> {
        let id = entry.setting_id.as_str();
        if id == "power.active" {
            return Some(Self::Power(&entry.previous_value, &entry.new_value));
        }
        let parse = |value: &str| match value {
            "On" => Some(true),
            "Off" => Some(false),
            _ => None,
        };
        let previous = parse(&entry.previous_value)?;
        let current = parse(&entry.new_value)?;
        if let Some(key) = id.strip_prefix("personalize.") {
            let pref = Preference::ALL
                .into_iter()
                .find(|pref| format!("{pref:?}") == key)?;
            Some(Self::Preference(pref, previous, current))
        } else if let Some(key) = id.strip_prefix("privacy.") {
            Some(Self::Privacy(key, previous, current))
        } else {
            id.strip_prefix("startup.")
                .map(|key| Self::Startup(key, previous, current))
        }
    }
}

pub fn can_undo(entry: &UndoEntry) -> bool {
    UndoAction::from_entry(entry).is_some()
}

fn undo_latest(backend: &dyn SystemBackend, entry: &UndoEntry) -> Result<Outcome, String> {
    let path = UndoJournal::default_path();
    let mut journal = UndoJournal::load_or_default(&path);
    if journal.entries.last() != Some(entry) {
        return Err("History changed. Review the latest entry and try again.".into());
    }
    let action = UndoAction::from_entry(entry).ok_or("This entry cannot be undone.")?;
    let changed = "The current Windows setting differs from the recorded change.";
    // A previous undo may already have restored Windows if saving the journal failed.
    let domain = match action {
        UndoAction::Preference(pref, previous, current) => {
            let state = backend.get_personalize_state()?;
            let actual = pref.value(&state);
            if actual != previous {
                if actual != current {
                    return Err(changed.into());
                }
                backend.apply_personalize_change(&pref.change(previous))?;
            }
            Domain::Personalize
        }
        UndoAction::Privacy(key, previous, current) => {
            let actual = privacy_value(backend, key)?;
            if actual != previous {
                if actual != current {
                    return Err(changed.into());
                }
                backend.set_privacy_capability(key, previous)?;
            }
            Domain::Privacy
        }
        UndoAction::Power(previous, current) => {
            let actual = active_plan(backend)?.guid;
            if !actual.eq_ignore_ascii_case(previous) {
                if !actual.eq_ignore_ascii_case(current) {
                    return Err(changed.into());
                }
                backend.set_active_power_plan(previous)?;
            }
            Domain::Power
        }
        UndoAction::Startup(id, previous, current) => {
            let actual = backend
                .list_startup_entries()?
                .into_iter()
                .find(|entry| entry.id == id)
                .ok_or("The startup entry is no longer available.")?
                .enabled;
            if actual != previous {
                if actual != current {
                    return Err(changed.into());
                }
                backend.set_startup_enabled(id, previous)?;
            }
            Domain::Apps
        }
    };
    Ok(Outcome::Undone(domain, journal.pop_latest(&path).err()))
}

#[cfg(windows)]
fn hibernate_available() -> bool {
    #[link(name = "PowrProf")]
    unsafe extern "system" {
        fn IsPwrHibernateAllowed() -> u8;
    }

    // Queries whether Windows has S4 support and a hibernation file.
    unsafe { IsPwrHibernateAllowed() != 0 }
}
