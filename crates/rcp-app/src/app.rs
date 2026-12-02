use crate::{
    backend::{self, Change, Data, Outcome, Preference},
    countdown::Countdown,
    disk_cleanup_state::{DiskCleanupState, DiskCleanupTab, PAGE_SIZE, display_path},
    theme,
};
#[path = "global_search.rs"]
mod global_search;
use core_model::{
    ControllerDeadzoneConfig, DisplayInfo, Domain, FirewallRuleInfo, GameControllerInfo,
    GpuPreference, InputSettings, InstalledAppInfo, PersonalizeChange, ProxyConfig, StartupEntry,
    SystemBackend, UpdateSummary, WallpaperStyle,
    disk_cleanup::RecycleReport,
    rpc::{AdminCommand, AdminEvent, FirewallRuleSelector},
    search,
    streamline::{ProcessGroupKind, StreamlineOverview, StreamlinePreset, StreamlineTweakId},
    undo::DeadzoneStore,
};
use iced::{
    Element, Subscription, Task, Theme, keyboard,
    widget::{image, operation},
    window,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use win_api::{WinBackend, disk_cleanup};

fn panel_routes() -> iced::futures::channel::mpsc::UnboundedReceiver<Message> {
    let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
    win_api::panel_route::listen(move |id| sender.unbounded_send(Message::LauncherRoute(id.into())).is_ok());
    receiver
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OverviewTab {
    #[default]
    Specs,
    Storage,
    Environment,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BehaviorTab {
    #[default]
    Gaming,
    Notifications,
    Clipboard,
    Developer,
}

#[derive(Debug, Clone, Default)]
pub struct Ipv4Draft {
    pub address: String,
    pub prefix: Option<u8>,
    pub gateway: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UpdatePolicyDraft {
    pub start: Option<u32>,
    pub end: Option<u32>,
    pub pause: Option<u32>,
    pub p2p: Option<bool>,
}

#[derive(Clone)]
pub struct WifiPassword(pub String);

impl std::fmt::Debug for WifiPassword {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("[redacted]")
    }
}

pub const SEARCH_ID: &str = "global-search";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkTab {
    Wifi,
    Adapters,
    Vpn,
    Proxy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DevicesTab {
    Bluetooth,
    Manager,
    Input,
    Printers,
    Controllers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirewallTab {
    Firewall,
    Tasks,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalizeTab {
    Appearance,
    Taskbar,
    Fonts,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StreamlineTab {
    #[default]
    TuneUp,
    Running,
    Changes,
}

#[derive(Debug, Clone, Copy)]
pub struct StagedPreset {
    pub preset: StreamlinePreset,
    pub exact_details: bool,
    pub restore_point: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadKey {
    Domain(Domain),
    Network(NetworkTab),
    Devices(DevicesTab),
    Firewall(FirewallTab),
    Fonts,
    Overview(OverviewTab),
    Behavior(BehaviorTab),
    Streamline(StreamlineTab),
}

impl LoadKey {
    // Both tabs display the same settings snapshot and baseline records.
    fn cache_key(self) -> Self {
        match self {
            Self::Streamline(StreamlineTab::Changes) => Self::Streamline(StreamlineTab::TuneUp),
            _ => self,
        }
    }

    fn domain(self) -> Domain {
        match self {
            Self::Domain(domain) => domain,
            Self::Network(_) => Domain::Network,
            Self::Devices(_) => Domain::Devices,
            Self::Firewall(_) => Domain::FirewallTasks,
            Self::Overview(_) => Domain::Overview,
            Self::Behavior(_) => Domain::Behavior,
            Self::Streamline(_) => Domain::Streamline,
            Self::Fonts => Domain::Personalize,
        }
    }
}

pub struct UpdateJob {
    pub progress: Option<AdminEvent>,
}

#[derive(Debug, Clone, Copy)]
pub enum DeadzoneField {
    Left,
    Right,
    Outer,
    Trigger,
}

pub struct DriftSample {
    until: Instant,
    pub peak_left_drift: f32,
    pub peak_right_drift: f32,
}

impl DriftSample {
    pub fn is_sampling(&self) -> bool {
        Instant::now() < self.until
    }
}

pub fn firewall_selector(rule: &FirewallRuleInfo) -> FirewallRuleSelector {
    FirewallRuleSelector {
        name: rule.name.clone(),
        direction: rule.direction.clone(),
        protocol: rule.protocol.clone(),
        local_ports: rule.local_ports.clone(),
        application: rule.application.clone(),
    }
}

pub fn request_uninstall(pending: &mut Option<InstalledAppInfo>, app: InstalledAppInfo) -> bool {
    if app.is_protected || app.uninstall_command.is_none() {
        return false;
    }
    *pending = Some(app);
    true
}

pub fn cancel_uninstall(pending: &mut Option<InstalledAppInfo>) {
    *pending = None;
}

pub fn request_firewall_delete(
    pending: &mut Option<FirewallRuleSelector>,
    selector: FirewallRuleSelector,
) {
    *pending = Some(selector);
}

pub fn cancel_firewall_delete(pending: &mut Option<FirewallRuleSelector>) {
    *pending = None;
}

#[derive(Debug, Clone, Default)]
pub struct RestartConfirmation {
    pending: bool,
}

impl RestartConfirmation {
    pub fn pending(&self) -> bool {
        self.pending
    }
    pub fn request(&mut self) {
        self.pending = true;
    }
    pub fn cancel(&mut self) {
        self.pending = false;
    }
}

#[derive(Debug, Default)]
pub struct PowerDraft {
    pub name: String,
    pub source: Option<String>,
    pub activate: bool,
    pub edit: Option<String>,
    pub settings: PowerSettingsDraft,
    pub pending_delete: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PowerSettingsDraft {
    pub ac_display: Option<u32>,
    pub dc_display: Option<u32>,
    pub ac_sleep: Option<u32>,
    pub dc_sleep: Option<u32>,
    pub ac_cpu: Option<u32>,
    pub dc_cpu: Option<u32>,
    pub ac_lid: Option<u32>,
    pub dc_lid: Option<u32>,
    pub ac_button: Option<u32>,
    pub dc_button: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct FirewallDraft {
    pub name: String,
    pub direction: &'static str,
    pub action: &'static str,
    pub protocol: &'static str,
    pub local_ports: String,
    pub application: String,
    pub description: String,
}

impl Default for FirewallDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            direction: "Inbound",
            action: "Allow",
            protocol: "TCP",
            local_ports: String::new(),
            application: String::new(),
            description: String::new(),
        }
    }
}

impl FirewallDraft {
    pub fn command(&self) -> AdminCommand {
        AdminCommand::CreateFirewallRule {
            name: self.name.trim().into(),
            direction: self.direction.into(),
            action: self.action.into(),
            protocol: self.protocol.into(),
            local_ports: if self.protocol == "Any" {
                String::new()
            } else {
                self.local_ports.trim().into()
            },
            application: self.application.trim().into(),
            description: self.description.trim().into(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Navigate(Domain),
    OpenStreamlineService(String),
    StreamlineTab(StreamlineTab),
    StreamlineTick,
    RefreshProcesses,
    StageStreamlinePreset(StreamlinePreset),
    CancelStreamlinePreset,
    ToggleStreamlineExactDetails,
    StreamlineRestorePoint(bool),
    ApplyStreamlinePreset,
    ToggleStreamlineDetails(StreamlineTweakId),
    ToggleProcessGroup(ProcessGroupKind),
    ShowAllProcesses(ProcessGroupKind),
    Search(String),
    SubmitSearch,
    ClearSearch,
    SearchResult(search::SearchEntry),
    LauncherRoute(String),
    ConfigureLauncher(bool),
    LauncherConfigured(Result<(), String>),
    NetworkTab(NetworkTab),
    OverviewTab(OverviewTab),
    DiskTarget(String),
    DiskChooseFolder,
    DiskFolderChosen(Result<Option<PathBuf>, String>),
    DiskStartScan(Option<PathBuf>),
    DiskCancelScan,
    DiskScanPoll,
    DiskTab(DiskCleanupTab),
    DiskFilter(String),
    DiskShowMore,
    DiskToggleSelect(PathBuf),
    DiskClearSelection,
    DiskOpenReview,
    DiskCancelReview,
    DiskConfirmRecycle,
    DiskRecycled(Result<RecycleReport, String>),
    DiskExportReport,
    DiskReportExported(Result<Option<PathBuf>, String>),
    DiskReveal(PathBuf),
    DiskCopyPath(PathBuf),
    DiskOpenRecycleBin,
    DiskActionDone(Result<Option<&'static str>, String>),
    BehaviorTab(BehaviorTab),
    ComputerName(String),
    SystemEnvName(String),
    SystemEnvValue(String),
    Ipv4Draft(u32, Ipv4Draft),
    EditHosts(iced::widget::text_editor::Action),
    AccessibilityDraft(core_model::AccessibilityState),
    UpdatePolicyDraft(UpdatePolicyDraft),
    RequestConfirmation(String, Change),
    ConfirmChange,
    CancelConfirmation,
    DismissWifiPassword,
    ScanWifi,
    FocusSearch,
    PreviewTheme,
    DismissToast,
    Refresh,
    Loaded(LoadKey, u64, Result<Arc<Data>, String>),
    Change(Change),
    Changed {
        domain: Option<Domain>,
        changed_key: Option<LoadKey>,
        saved_proxy: bool,
        saved_wallpaper: bool,
        saved_solid_color: bool,
        changed_app_theme: bool,
        records_history: bool,
        saved_input: bool,
        saved_accessibility: bool,
        saved_policy: bool,
        saved_hosts: bool,
        created_firewall_rule: bool,
        result: Result<Outcome, String>,
    },
    PowerName(String),
    PowerSource(String),
    PowerActivate(bool),
    EditPowerPlan(String),
    PowerSettings(PowerSettingsDraft),
    RequestPowerDelete(String),
    CancelPowerDelete,
    ConfirmPowerDelete,
    Timezone(String),
    RequestRestart,
    CancelRestart,
    ConfirmRestart,
    DisplayScale(u32),
    DisplayRotation(u32),
    DisplayBrightness(u32),
    GpuPath(String),
    GpuDraft(GpuPreference),
    EnvName(String),
    EnvValue(String),
    CustomDns(u32, String),
    Wallpaper(String),
    SolidColor([u8; 3]),
    ThumbnailsLoaded(Vec<String>, Result<Vec<Option<image::Handle>>, String>),
    PersonalizeTab(PersonalizeTab),
    ServiceStartDraft(String, &'static str),
    DeadzoneDraft(String, DeadzoneField, u8),
    SaveDeadzones,
    ResetDrift(String),
    UpdateEvent(Result<AdminEvent, String>),
    WallpaperMonitor(Option<String>),
    WallpaperStyle(WallpaperStyle),
    BrowseWallpaper,
    WallpaperPicked(Result<Option<String>, String>),
    SelectMonitor(String),
    HoverMonitor(Option<String>),
    SelectMode(crate::views::Mode),
    Tick,
    AudioTick,
    AudioPolled(u64, Result<Arc<Data>, String>),
    ControllerTick,
    ControllersPolled(u64, Result<Vec<GameControllerInfo>, String>),
    Keep,
    Revert,
    Reverted(Vec<u8>, Result<(), String>),
    DisplayCommitted(Vec<u8>, Result<(), String>),
    Close(window::Id),
    Filter(String),
    FilterKind(&'static str),
    Page(usize),
    StartupTab(bool),
    SelectApp(String),
    SelectStartup(String),
    RequestUninstall(InstalledAppInfo),
    ConfirmUninstall,
    CancelUninstall,
    RequestStartupRemove(StartupEntry),
    ConfirmStartupRemove,
    CancelStartupRemove,
    DevicesTab(DevicesTab),
    FirewallTab(FirewallTab),
    FirewallDraft(FirewallDraft),
    RequestFirewallDelete(FirewallRuleSelector),
    CancelFirewallDelete,
    ConfirmFirewallDelete,
    InputDraft(InputSettings),
    CheckUpdates,
    UpdatesChecked(Result<UpdateSummary, String>),
    ProxyEnabled(bool),
    ProxyServer(String),
    ProxyBypass(String),
    VolumeDraft(String, bool, u32),
    VolumeCommit(String, bool),
    WindowResized(f32),
    ToggleFirewallCreate,
}

pub struct App {
    backend: Arc<WinBackend>,
    pub domain: Domain,
    data: HashMap<LoadKey, Arc<Data>>,
    loading: HashMap<LoadKey, u64>,
    next_load: u64,
    audio_revision: u64,
    audio_polling: bool,
    controllers_revision: u64,
    controllers_polling: bool,
    pub live_controllers: Option<Result<Vec<GameControllerInfo>, String>>,
    pub busy: bool,
    pub toast: Option<(bool, String)>,
    pub query: String,
    search_index: Vec<search::SearchEntry>,
    pub network_tab: NetworkTab,
    pub overview_tab: OverviewTab,
    pub disk_cleanup: DiskCleanupState,
    pub behavior_tab: BehaviorTab,
    pub streamline_tab: StreamlineTab,
    pub streamline_preset: Option<StagedPreset>,
    pub streamline_details: HashSet<StreamlineTweakId>,
    pub collapsed_process_groups: Vec<ProcessGroupKind>,
    pub full_process_groups: Vec<ProcessGroupKind>,
    pub computer_name: Option<String>,
    pub system_env_name: String,
    pub system_env_value: String,
    pub ipv4_drafts: HashMap<u32, Ipv4Draft>,
    pub hosts: iced::widget::text_editor::Content,
    hosts_dirty: bool,
    pub accessibility_draft: Option<core_model::AccessibilityState>,
    pub update_policy: UpdatePolicyDraft,
    pub pending_change: Option<(LoadKey, String, Change)>,
    pub wifi_password: Option<(String, WifiPassword)>,
    wifi_reveal_pending: bool,
    pub preview_light: Option<bool>,
    pub monitor: Option<String>,
    pub hovered_monitor: Option<String>,
    pub mode: Option<crate::views::Mode>,
    pub countdown: Countdown,
    retry_snapshot: Option<Vec<u8>>,
    closing: Option<window::Id>,
    pub filter: String,
    pub filter_kind: &'static str,
    pub page: usize,
    pub startup_tab: bool,
    pub selected_app_id: Option<String>,
    pub selected_startup_id: Option<String>,
    pub pending_uninstall: Option<InstalledAppInfo>,
    pub pending_startup_remove: Option<StartupEntry>,
    pub devices_tab: DevicesTab,
    pub firewall_tab: FirewallTab,
    pub firewall_draft: FirewallDraft,
    pub pending_firewall_delete: Option<FirewallRuleSelector>,
    pub input_draft: Option<InputSettings>,
    pub power: PowerDraft,
    pub timezone: Option<String>,
    pub update_job: Option<UpdateJob>,
    pub personalize_tab: PersonalizeTab,
    pub service_start_drafts: HashMap<String, &'static str>,
    pub thumbnails: HashMap<String, Option<image::Handle>>,
    thumbnails_loading: bool,
    pub solid_color: Option<[u8; 3]>,
    pub deadzones: DeadzoneStore,
    pub drift: HashMap<String, DriftSample>,
    deadzones_dirty: bool,
    pub restart_required: bool,
    pub restart_confirmation: RestartConfirmation,
    pub display_scale: Option<u32>,
    pub display_rotation: Option<u32>,
    pub display_brightness: Option<u32>,
    pub gpu_path: String,
    pub gpu_draft: GpuPreference,
    pub env_name: String,
    pub env_value: String,
    pub custom_dns: HashMap<u32, String>,
    pub wallpaper: Option<String>,
    pub wallpaper_monitor: Option<String>,
    pub wallpaper_style: Option<WallpaperStyle>,
    pub picking_wallpaper: bool,
    pub checking_updates: bool,
    pub update_check: Option<Result<UpdateSummary, String>>,
    pub proxy: Option<ProxyConfig>,
    proxy_dirty: bool,
    pub volumes: HashMap<(String, bool), u32>,
    pub window_width: f32,
    pub firewall_create_open: bool,
}

impl App {
    #[cfg(test)]
    pub fn boot() -> (Self, Task<Message>) {
        Self::boot_route(None)
    }

    pub fn boot_route(route: Option<&str>) -> (Self, Task<Message>) {
        let mut app = Self::new(DeadzoneStore::load_or_default(
            &DeadzoneStore::default_path(),
        ));
        let load = Task::batch([
            app.load(Domain::Overview),
            app.load_data(LoadKey::Streamline(StreamlineTab::TuneUp), false),
        ]);
        let open = route.map(|id| app.launcher_route(id)).unwrap_or_else(Task::none);
        (app, Task::batch([load, open]))
    }

    fn launcher_route(&mut self, id: &str) -> Task<Message> {
        if self.busy || self.countdown.remaining().is_some() {
            self.toast = Some((true, "Finish the current change before opening another setting.".into()));
            return Task::none();
        }
        match self.search_index.iter().find(|entry| entry.id == id).cloned() {
            Some(entry) => self.open_search_result(entry),
            None => {
                self.toast = Some((true, "This setting is unavailable in this version of WinPanel.".into()));
                Task::none()
            }
        }
    }

    pub(crate) fn new(deadzones: DeadzoneStore) -> Self {
        let search_index = win_api::panel_search_catalog();
        Self {
            backend: Arc::new(WinBackend::default()),
            domain: Domain::Overview,
            data: HashMap::new(),
            loading: HashMap::new(),
            next_load: 0,
            audio_revision: 0,
            audio_polling: false,
            controllers_revision: 0,
            controllers_polling: false,
            live_controllers: None,
            busy: false,
            toast: None,
            query: String::new(),
            search_index,
            network_tab: NetworkTab::Wifi,
            overview_tab: OverviewTab::Specs,
            disk_cleanup: DiskCleanupState::default(),
            streamline_tab: StreamlineTab::default(),
            streamline_preset: None,
            streamline_details: HashSet::new(),
            collapsed_process_groups: vec![ProcessGroupKind::WindowsCore],
            full_process_groups: Vec::new(),
            behavior_tab: BehaviorTab::Gaming,
            computer_name: None,
            system_env_name: String::new(),
            system_env_value: String::new(),
            ipv4_drafts: HashMap::new(),
            hosts: iced::widget::text_editor::Content::new(),
            hosts_dirty: false,
            accessibility_draft: None,
            update_policy: UpdatePolicyDraft::default(),
            pending_change: None,
            wifi_password: None,
            wifi_reveal_pending: false,
            preview_light: None,
            monitor: None,
            hovered_monitor: None,
            mode: None,
            countdown: Countdown::default(),
            retry_snapshot: None,
            closing: None,
            filter: String::new(),
            filter_kind: "All",
            page: 0,
            startup_tab: false,
            selected_app_id: None,
            selected_startup_id: None,
            pending_uninstall: None,
            pending_startup_remove: None,
            devices_tab: DevicesTab::Bluetooth,
            firewall_tab: FirewallTab::Firewall,
            firewall_draft: FirewallDraft::default(),
            pending_firewall_delete: None,
            input_draft: None,
            power: PowerDraft::default(),
            timezone: None,
            update_job: None,
            personalize_tab: PersonalizeTab::Appearance,
            service_start_drafts: HashMap::new(),
            thumbnails: HashMap::new(),
            thumbnails_loading: false,
            solid_color: None,
            deadzones,
            drift: HashMap::new(),
            deadzones_dirty: false,
            restart_required: false,
            restart_confirmation: RestartConfirmation::default(),
            display_scale: None,
            display_rotation: None,
            display_brightness: None,
            gpu_path: String::new(),
            gpu_draft: GpuPreference::Auto,
            env_name: String::new(),
            env_value: String::new(),
            custom_dns: HashMap::new(),
            wallpaper: None,
            wallpaper_monitor: None,
            wallpaper_style: None,
            picking_wallpaper: false,
            checking_updates: false,
            update_check: None,
            proxy: None,
            proxy_dirty: false,
            volumes: HashMap::new(),
            window_width: 1160.0,
            firewall_create_open: false,
        }
    }

    pub fn title(&self) -> String {
        format!("{} · Control Panel", self.domain.label())
    }

    pub fn is_light(&self) -> bool {
        self.preview_light.unwrap_or_else(|| {
            self.specs_data()
                .and_then(|data| data.summary.as_ref())
                .is_some_and(|summary| summary.apps_use_light_theme)
        })
    }

    pub fn theme(&self) -> Theme {
        theme::make(self.is_light())
    }

    pub fn view(&self) -> Element<'_, Message> {
        crate::views::shell(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let clock = if self.countdown.remaining().is_some() {
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        let audio = if self.domain == Domain::Audio {
            iced::time::every(Duration::from_millis(650)).map(|_| Message::AudioTick)
        } else {
            Subscription::none()
        };
        let controllers = if self.showing_controllers() {
            iced::time::every(Duration::from_millis(150)).map(|_| Message::ControllerTick)
        } else {
            Subscription::none()
        };
        let save_deadzones = if self.deadzones_dirty {
            iced::time::every(Duration::from_millis(400)).map(|_| Message::SaveDeadzones)
        } else {
            Subscription::none()
        };
        let processes = if self.polling_processes() {
            iced::time::every(Duration::from_secs(3)).map(|_| Message::StreamlineTick)
        } else {
            Subscription::none()
        };
        let disk_scan = if self.disk_cleanup.active_scan.is_some() {
            iced::time::every(Duration::from_millis(120)).map(|_| Message::DiskScanPoll)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            Subscription::run(panel_routes),
            processes,
            disk_scan,
            clock,
            audio,
            controllers,
            save_deadzones,
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Character(key),
                    modifiers,
                    ..
                }) if modifiers.control() && key.eq_ignore_ascii_case("k") => {
                    Some(Message::FocusSearch)
                }
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::ClearSearch),
                _ => None,
            }),
            window::close_requests().map(Message::Close),
            window::resize_events().map(|(_, size)| Message::WindowResized(size.width)),
        ])
    }

    pub fn deadzone(&self, id: &str) -> ControllerDeadzoneConfig {
        self.deadzones
            .controllers
            .get(id)
            .copied()
            .unwrap_or_default()
    }

    fn showing_controllers(&self) -> bool {
        self.domain == Domain::Devices && self.devices_tab == DevicesTab::Controllers
    }

    pub fn hosts_dirty(&self) -> bool {
        self.hosts_dirty
    }

    pub fn specs_data(&self) -> Option<&Data> {
        self.data
            .get(&LoadKey::Domain(Domain::Overview))
            .map(Arc::as_ref)
    }

    pub fn data(&self, domain: Domain) -> Option<&Data> {
        self.data
            .get(&self.load_key(domain).cache_key())
            .map(Arc::as_ref)
    }

    pub fn streamline_overview(&self) -> Option<&StreamlineOverview> {
        self.data
            .get(&LoadKey::Streamline(StreamlineTab::TuneUp))
            .map(|data| &data.streamline)
    }

    fn polling_processes(&self) -> bool {
        self.domain == Domain::Streamline
            && self.streamline_tab == StreamlineTab::Running
            && !self.busy
            && self.countdown.remaining().is_none()
    }

    pub fn loading(&self) -> bool {
        self.loading
            .contains_key(&self.load_key(self.domain).cache_key())
    }

    pub fn can_change(&self, domain: Domain) -> bool {
        !self.busy
            && !self
                .loading
                .contains_key(&self.load_key(domain).cache_key())
            && self.countdown.remaining().is_none()
            && (!matches!(
                domain,
                Domain::Apps
                    | Domain::Devices
                    | Domain::Personalize
                    | Domain::Privacy
                    | Domain::Power
            ) || !self.loading.contains_key(&LoadKey::Domain(Domain::History)))
            && (domain != Domain::Display || self.retry_snapshot.is_none())
    }

    pub fn can_retry_revert(&self) -> bool {
        self.retry_snapshot.is_some()
    }

    pub fn selected_display(&self) -> Option<&DisplayInfo> {
        let displays = &self.data(Domain::Display)?.displays;
        displays
            .iter()
            .find(|item| Some(&item.id) == self.monitor.as_ref())
            .or_else(|| displays.iter().find(|item| item.is_primary))
            .or_else(|| displays.first())
    }

    fn load_key(&self, domain: Domain) -> LoadKey {
        match domain {
            Domain::Overview if self.overview_tab != OverviewTab::Specs => {
                LoadKey::Overview(self.overview_tab)
            }
            Domain::Behavior => LoadKey::Behavior(self.behavior_tab),
            Domain::Streamline => LoadKey::Streamline(self.streamline_tab),
            Domain::Network => LoadKey::Network(self.network_tab),
            Domain::Devices => LoadKey::Devices(self.devices_tab),
            Domain::FirewallTasks => LoadKey::Firewall(self.firewall_tab),
            Domain::Personalize if self.personalize_tab == PersonalizeTab::Fonts => LoadKey::Fonts,
            _ => LoadKey::Domain(domain),
        }
    }

    fn reload_specs(&mut self) -> Task<Message> {
        let key = LoadKey::Domain(Domain::Overview);
        self.loading.remove(&key);
        self.load_data(key, false)
    }

    fn reload(&mut self, domain: Domain) -> Task<Message> {
        self.loading.remove(&self.load_key(domain));
        self.load(domain)
    }

    fn load(&mut self, domain: Domain) -> Task<Message> {
        self.load_data(self.load_key(domain), false)
    }

    fn load_data(&mut self, requested_key: LoadKey, scan_wifi: bool) -> Task<Message> {
        let key = requested_key.cache_key();
        if self.loading.contains_key(&key) {
            return Task::none();
        }
        self.next_load += 1;
        let load_id = self.next_load;
        self.loading.insert(key, load_id);
        if key.domain() == Domain::Audio {
            self.audio_revision += 1;
        }
        if key == LoadKey::Devices(DevicesTab::Controllers) {
            self.controllers_revision += 1;
            self.live_controllers = None;
        }
        let backend = self.backend.clone();
        backend::background(
            move || {
                let data = if scan_wifi {
                    Data::scan_wifi(backend.as_ref())
                } else {
                    Data::load_key(requested_key, backend.as_ref())
                };
                Arc::new(data)
            },
            move |result| Message::Loaded(key, load_id, result),
        )
    }

    fn load_tab(&mut self) -> Task<Message> {
        if self.domain == Domain::Streamline || self.data(self.domain).is_none() {
            self.load(self.domain)
        } else {
            self.load_thumbnails()
        }
    }

    pub fn thumbnails_loading(&self) -> bool {
        self.thumbnails_loading
    }

    fn load_thumbnails(&mut self) -> Task<Message> {
        if self.thumbnails_loading
            || self.domain != Domain::Personalize
            || self.personalize_tab != PersonalizeTab::Appearance
        {
            return Task::none();
        }
        let Some(state) = self
            .data(Domain::Personalize)
            .and_then(|data| data.personalize.as_ref())
        else {
            return Task::none();
        };
        let mut paths = Vec::new();
        for path in self
            .wallpaper
            .iter()
            .chain(std::iter::once(&state.wallpaper_path))
            .chain(
                state
                    .monitor_wallpapers
                    .iter()
                    .map(|monitor| &monitor.wallpaper_path),
            )
            .chain(&state.available_wallpapers)
        {
            let path = path.trim();
            if !path.is_empty()
                && !self.thumbnails.contains_key(path)
                && !paths.iter().any(|queued| queued == path)
            {
                paths.push(path.to_owned());
                if paths.len() == 4 {
                    break;
                }
            }
        }
        if paths.is_empty() {
            return Task::none();
        }
        self.thumbnails_loading = true;
        let backend = self.backend.clone();
        let batch = paths.clone();
        backend::background(
            move || {
                batch
                    .iter()
                    .map(|path| {
                        backend
                            .decode_image_thumbnail(path, 220, 124)
                            .ok()
                            .map(|rgba| {
                                image::Handle::from_rgba(rgba.width, rgba.height, rgba.pixels)
                            })
                    })
                    .collect()
            },
            move |result| Message::ThumbnailsLoaded(paths.clone(), result),
        )
    }

    fn install_updates(&mut self, command: AdminCommand) -> Task<Message> {
        self.update_job = Some(UpdateJob { progress: None });
        self.restart_confirmation.cancel();
        let backend = self.backend.clone();
        let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
        let worker = sender.clone();
        let spawned = std::thread::Builder::new()
            .name("windows-update".into())
            .spawn(move || {
                let result = backend.execute_admin_command_stream(command, &mut |event| {
                    if let AdminEvent::Progress { .. } = event {
                        let _ = worker.unbounded_send(Ok(event));
                    }
                });
                let _ = worker.unbounded_send(result.map(AdminEvent::Done));
            });
        if let Err(error) = spawned {
            let _ = sender.unbounded_send(Err(format!("Could not start Windows Update · {error}")));
        }
        Task::run(receiver, Message::UpdateEvent)
    }

    pub fn edited_power_plan<'a>(&self, data: &'a Data) -> Option<&'a core_model::PowerPlanInfo> {
        data.plans
            .iter()
            .find(|plan| Some(&plan.guid) == self.power.edit.as_ref())
            .or_else(|| data.plans.iter().find(|plan| plan.active))
            .or_else(|| data.plans.first())
    }

    fn navigate(&mut self, domain: Domain) -> Task<Message> {
        self.query.clear();
        let changed = domain != self.domain;
        if changed {
            self.clear_tab_transients();
            self.domain = domain;
            self.hovered_monitor = None;
            self.reset_filters();
            cancel_uninstall(&mut self.pending_uninstall);
            self.pending_startup_remove = None;
            self.pending_firewall_delete = None;
            self.restart_confirmation.cancel();
            self.power.pending_delete = None;
        }
        let load = if self.busy && domain == Domain::History {
            Task::none()
        } else {
            self.load_tab()
        };
        if changed {
            Task::batch([load, Self::scroll_to_top()])
        } else {
            load
        }
    }

    fn clear_tab_transients(&mut self) {
        self.pending_change = None;
        self.streamline_preset = None;
        self.wifi_password = None;
        self.wifi_reveal_pending = false;
    }

    fn reset_filters(&mut self) {
        self.filter.clear();
        self.filter_kind = "All";
        self.page = 0;
    }

    fn scroll_to_top() -> Task<Message> {
        operation::scroll_to(
            crate::views::CONTENT_ID,
            operation::AbsoluteOffset::<f32>::default(),
        )
    }

    fn clear_display_draft(&mut self) {
        self.mode = None;
        self.display_scale = None;
        self.display_rotation = None;
        self.display_brightness = None;
    }

    fn begin_update_check(&mut self) -> Task<Message> {
        self.checking_updates = true;
        let backend = self.backend.clone();
        backend::background(
            move || backend.check_windows_updates(),
            |result| Message::UpdatesChecked(result.and_then(|result| result)),
        )
    }

    fn change(&mut self, change: Change) -> Task<Message> {
        let domain = change.domain();
        if self.busy || domain.is_some_and(|domain| !self.can_change(domain)) {
            return Task::none();
        }

        // Reserve the worker for rollback while a display change is awaiting confirmation.
        if self.countdown.remaining().is_some() {
            return Task::none();
        }

        match &change {
            Change::Admin(AdminCommand::RestartComputer) => {
                if self.domain != Domain::TimeUpdates
                    || !self.restart_confirmation.pending()
                    || self.checking_updates
                    || self.update_job.is_some()
                {
                    return Task::none();
                }
                self.restart_confirmation.cancel();
            }
            Change::Admin(AdminCommand::DeleteFirewallRule { selector }) => {
                if self.domain != Domain::FirewallTasks
                    || self.firewall_tab != FirewallTab::Firewall
                    || self.pending_firewall_delete.as_ref() != Some(selector)
                {
                    return Task::none();
                }
                cancel_firewall_delete(&mut self.pending_firewall_delete);
            }
            Change::Admin(AdminCommand::CreateFirewallRule { name, .. }) => {
                if self.data(Domain::FirewallTasks).is_some_and(|data| {
                    data.firewall_rules
                        .iter()
                        .any(|rule| rule.name.eq_ignore_ascii_case(name))
                }) {
                    self.toast = Some((true, "A firewall rule already uses that name.".into()));
                    return Task::none();
                }
            }
            Change::Admin(AdminCommand::DeletePowerPlan { guid }) => {
                if self.domain != Domain::Power || self.power.pending_delete.as_ref() != Some(guid)
                {
                    return Task::none();
                }
                self.power.pending_delete = None;
            }
            Change::Admin(AdminCommand::InstallWindowsUpdates { .. }) => {
                if self.checking_updates || self.update_job.is_some() {
                    return Task::none();
                }
                if let Change::Admin(command) = change {
                    return self.install_updates(command);
                }
            }
            _ => {}
        }
        self.busy = true;
        if matches!(
            change,
            Change::Admin(AdminCommand::RevealWifiPassword { .. })
        ) {
            self.wifi_password = None;
            self.wifi_reveal_pending = true;
        }
        if domain == Some(Domain::Audio) {
            self.audio_revision += 1;
        }
        let changed_key = match &change {
            Change::WifiConnect(..) | Change::WifiDisconnect(_) | Change::ForgetWifi(..) => {
                Some(LoadKey::Network(NetworkTab::Wifi))
            }
            Change::Proxy(_) => Some(LoadKey::Network(NetworkTab::Proxy)),
            Change::StreamlineApply { .. }
            | Change::StreamlineRevert(_)
            | Change::StreamlineDismissBaseline(_)
            | Change::StreamlineRemoveConsumerApp(_) => {
                Some(LoadKey::Streamline(StreamlineTab::TuneUp))
            }
            Change::Admin(AdminCommand::RevealWifiPassword { .. }) => None,
            Change::Admin(
                AdminCommand::SetDnsServers { .. } | AdminCommand::SetAdapterEnabled { .. },
            ) => Some(LoadKey::Network(NetworkTab::Adapters)),
            _ => domain.map(|domain| self.load_key(domain)),
        };
        let backend = self.backend.clone();
        let saved_wallpaper = matches!(change, Change::Wallpaper { .. });
        let saved_solid_color = matches!(
            change,
            Change::Personalize(PersonalizeChange::SolidBackgroundColor(_))
        );
        let saved_proxy = matches!(change, Change::Proxy(_));
        let records_history = change.records_history();
        let saved_input = matches!(change, Change::Input(_));
        let saved_accessibility = matches!(change, Change::Accessibility(_));
        let saved_policy = matches!(change, Change::Admin(AdminCommand::SetUpdatePolicy { .. }));
        let saved_hosts = matches!(change, Change::Admin(AdminCommand::WriteHostsFile { .. }));
        let created_firewall_rule = matches!(
            change,
            Change::Admin(AdminCommand::CreateFirewallRule { .. })
        );
        let changed_app_theme = matches!(change, Change::Preference(Preference::AppTheme, _));
        backend::background(
            move || change.apply(backend.as_ref()),
            move |result| Message::Changed {
                domain,
                changed_key,
                saved_proxy,
                saved_wallpaper,
                saved_solid_color,
                changed_app_theme,
                records_history,
                saved_input,
                saved_accessibility,
                saved_policy,
                saved_hosts,
                created_firewall_rule,
                result: result.and_then(|result| result),
            },
        )
    }

    fn revert(&mut self, snapshot: Vec<u8>) -> Task<Message> {
        self.busy = true;
        self.clear_display_draft();
        let backend = self.backend.clone();
        let rollback = snapshot.clone();
        backend::background(
            move || backend.revert_display_snapshot(&rollback),
            move |result| Message::Reverted(snapshot.clone(), result.and_then(|result| result)),
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::DiskTarget(target) => self.disk_cleanup.target = target,
            Message::DiskChooseFolder => {
                let disk = &mut self.disk_cleanup;
                if disk.can_start_scan() {
                    disk.dialog_open = true;
                    return backend::background(disk_cleanup::pick_scan_folder, |result| {
                        Message::DiskFolderChosen(result.and_then(|path| path))
                    });
                }
            }
            Message::DiskFolderChosen(result) => {
                let disk = &mut self.disk_cleanup;
                disk.dialog_open = false;
                match result {
                    Ok(Some(path)) => disk.start_scan(Some(path)),
                    Ok(None) => {}
                    Err(error) => disk.notice = Some((true, error)),
                }
            }
            Message::DiskStartScan(root) => self.disk_cleanup.start_scan(root),
            Message::DiskCancelScan => self.disk_cleanup.cancel_scan(),
            Message::DiskScanPoll => self.disk_cleanup.poll_scan(),
            Message::DiskTab(tab) => {
                self.disk_cleanup.tab = tab;
                self.disk_cleanup.visible_limit = PAGE_SIZE;
            }
            Message::DiskFilter(filter) => {
                self.disk_cleanup.filter = filter;
                self.disk_cleanup.visible_limit = PAGE_SIZE;
            }
            Message::DiskShowMore => {
                self.disk_cleanup.visible_limit =
                    self.disk_cleanup.visible_limit.saturating_add(PAGE_SIZE);
            }
            Message::DiskToggleSelect(path) => self.disk_cleanup.toggle_selection(path),
            Message::DiskClearSelection => {
                if !self.disk_cleanup.recycling {
                    self.disk_cleanup.selected.clear();
                    self.disk_cleanup.review_open = false;
                }
            }
            Message::DiskOpenReview => {
                let disk = &mut self.disk_cleanup;
                if disk.can_select() && !disk.selected.is_empty() {
                    disk.review_open = true;
                }
            }
            Message::DiskCancelReview => {
                if !self.disk_cleanup.recycling {
                    self.disk_cleanup.review_open = false;
                }
            }
            Message::DiskConfirmRecycle => {
                let disk = &mut self.disk_cleanup;
                if disk.review_open
                    && disk.can_start_scan()
                    && disk.active_scan.is_none()
                    && let Some(result) = &disk.result
                {
                    let entries: Vec<_> = disk.selected_entries().cloned().collect();
                    if !entries.is_empty() {
                        let root = result.root.clone();
                        disk.recycling = true;
                        disk.last_report = None;
                        disk.notice = None;
                        return backend::background(
                            move || disk_cleanup::recycle_files(&root, &entries),
                            Message::DiskRecycled,
                        );
                    }
                }
            }
            Message::DiskRecycled(result) => {
                let disk = &mut self.disk_cleanup;
                match result {
                    Ok(report) => disk.apply_report(report),
                    Err(error) => {
                        disk.recycling = false;
                        disk.review_open = false;
                        disk.notice = Some((true, error));
                    }
                }
                let key = LoadKey::Overview(OverviewTab::Storage);
                self.loading.remove(&key);
                return self.load_data(key, false);
            }
            Message::DiskExportReport => {
                let disk = &mut self.disk_cleanup;
                if disk.can_start_scan() && let Some(result) = disk.result.clone() {
                    disk.dialog_open = true;
                    return backend::background(
                        move || disk_cleanup::export_report_dialog(&result),
                        |result| Message::DiskReportExported(result.and_then(|path| path)),
                    );
                }
            }
            Message::DiskReportExported(result) => {
                self.disk_cleanup.dialog_open = false;
                self.disk_cleanup.notice = Some(match result {
                    Ok(Some(path)) => (false, format!("Report saved to {}", display_path(&path))),
                    Ok(None) => (false, "Export cancelled.".into()),
                    Err(error) => (true, error),
                });
            }
            Message::DiskReveal(path) => {
                return backend::background(
                    move || disk_cleanup::reveal_in_explorer(&path).map(|()| None),
                    |result| Message::DiskActionDone(result.and_then(|notice| notice)),
                );
            }
            Message::DiskCopyPath(path) => {
                return backend::background(
                    move || {
                        disk_cleanup::copy_text_to_clipboard(&display_path(&path))
                            .map(|()| Some("Path copied to clipboard."))
                    },
                    |result| Message::DiskActionDone(result.and_then(|notice| notice)),
                );
            }
            Message::DiskOpenRecycleBin => {
                return backend::background(
                    || disk_cleanup::open_recycle_bin().map(|()| None),
                    |result| Message::DiskActionDone(result.and_then(|notice| notice)),
                );
            }
            Message::DiskActionDone(result) => match result {
                Ok(Some(notice)) => self.disk_cleanup.notice = Some((false, notice.into())),
                Ok(None) => {}
                Err(error) => self.disk_cleanup.notice = Some((true, error)),
            },
            Message::Navigate(domain) => return self.navigate(domain),
            Message::OpenStreamlineService(name) => {
                self.reset_filters();
                let navigation = self.navigate(Domain::Services);
                self.filter = name;
                return Task::batch([navigation, self.load(Domain::Services)]);
            }
            Message::StreamlineTab(tab) => {
                self.clear_tab_transients();
                self.reset_filters();
                self.streamline_tab = tab;
                return Task::batch([self.load(Domain::Streamline), Self::scroll_to_top()]);
            }
            Message::StreamlineTick | Message::RefreshProcesses => {
                if self.polling_processes() {
                    return self.load_data(LoadKey::Streamline(StreamlineTab::Running), false);
                }
            }
            Message::StageStreamlinePreset(preset) => {
                if let Some(overview) = self.streamline_overview() {
                    let preview = crate::views::streamline::compute_streamline_preview(
                        overview,
                        preset.tweaks(),
                    );
                    self.streamline_preset = Some(StagedPreset {
                        preset,
                        exact_details: false,
                        restore_point: preview.requires_admin,
                    });
                }
            }
            Message::CancelStreamlinePreset => self.streamline_preset = None,
            Message::ToggleStreamlineExactDetails => {
                if let Some(staged) = &mut self.streamline_preset {
                    staged.exact_details = !staged.exact_details;
                }
            }
            Message::StreamlineRestorePoint(value) => {
                if let Some(staged) = &mut self.streamline_preset {
                    staged.restore_point = value;
                }
            }
            Message::ApplyStreamlinePreset => {
                if self.domain == Domain::Streamline
                    && self.streamline_tab == StreamlineTab::TuneUp
                    && self.can_change(Domain::Streamline)
                    && let Some(staged) = self.streamline_preset.take()
                    && let Some(overview) = self.streamline_overview()
                {
                    let preview = crate::views::streamline::compute_streamline_preview(
                        overview,
                        staged.preset.tweaks(),
                    );
                    if !preview.to_apply.is_empty() {
                        return self.change(Change::StreamlineApply {
                            tweaks: preview.to_apply,
                            create_restore_point: staged.restore_point,
                        });
                    }
                }
            }
            Message::ToggleStreamlineDetails(id) => {
                if !self.streamline_details.remove(&id) {
                    self.streamline_details.insert(id);
                }
            }
            Message::ToggleProcessGroup(group) => {
                if self.collapsed_process_groups.contains(&group) {
                    self.collapsed_process_groups.retain(|item| *item != group);
                } else {
                    self.collapsed_process_groups.push(group);
                }
            }
            Message::ShowAllProcesses(group) => {
                if !self.full_process_groups.contains(&group) {
                    self.full_process_groups.push(group);
                }
            }
            Message::Search(query) => self.query = query,
            Message::ClearSearch => self.query.clear(),
            Message::SubmitSearch => {
                if let Some(top) = self.search_matches().into_iter().next() {
                    return self.open_search_result(top.entry);
                }
            }
            Message::SearchResult(entry) => return self.open_search_result(entry),
            Message::OverviewTab(tab) => {
                self.clear_tab_transients();
                self.overview_tab = tab;
                self.reset_filters();
                return Task::batch([self.load_tab(), Self::scroll_to_top()]);
            }
            Message::BehaviorTab(tab) => {
                self.clear_tab_transients();
                self.behavior_tab = tab;
                self.reset_filters();
                return Task::batch([self.load_tab(), Self::scroll_to_top()]);
            }
            Message::ComputerName(name) => self.computer_name = Some(name),
            Message::SystemEnvName(name) => self.system_env_name = name,
            Message::SystemEnvValue(value) => self.system_env_value = value,
            Message::Ipv4Draft(index, draft) => {
                self.ipv4_drafts.insert(index, draft);
            }
            Message::EditHosts(action) => {
                if action.is_edit() {
                    if !self.can_change(Domain::FirewallTasks) {
                        return Task::none();
                    }
                    if self.pending_change.as_ref().is_some_and(|(_, _, change)| {
                        matches!(change, Change::Admin(AdminCommand::WriteHostsFile { .. }))
                    }) {
                        self.pending_change = None;
                    }
                    self.hosts_dirty = true;
                }
                self.hosts.perform(action);
            }
            Message::AccessibilityDraft(draft) => {
                if self.can_change(Domain::Accessibility) {
                    self.accessibility_draft = Some(draft);
                }
            }
            Message::UpdatePolicyDraft(draft) => {
                if self.can_change(Domain::TimeUpdates) {
                    self.update_policy = draft;
                }
            }
            Message::RequestConfirmation(prompt, change) => {
                if self.can_change(self.domain)
                    && change.domain() == Some(self.domain)
                    && (change.requires_confirmation()
                        || matches!(change, Change::StreamlineRevert(_)))
                {
                    self.pending_change = Some((self.load_key(self.domain), prompt, change));
                }
            }
            Message::ConfirmChange => {
                if self.can_change(self.domain)
                    && let Some((key, _, change)) = self.pending_change.take()
                    && key == self.load_key(self.domain)
                {
                    return self.change(change);
                }
            }
            Message::CancelConfirmation => self.pending_change = None,
            Message::DismissWifiPassword => self.wifi_password = None,
            Message::NetworkTab(tab) => {
                self.clear_tab_transients();
                self.network_tab = tab;
                let load = self.load_tab();
                return Task::batch([load, Self::scroll_to_top()]);
            }
            Message::ScanWifi
                if self.domain == Domain::Network
                    && self.network_tab == NetworkTab::Wifi
                    && self.can_change(Domain::Network) =>
            {
                return self.load_data(LoadKey::Network(NetworkTab::Wifi), true);
            }
            Message::ScanWifi => {}
            Message::FocusSearch => return operation::focus(SEARCH_ID),
            Message::PreviewTheme => self.preview_light = Some(!self.is_light()),
            Message::DismissToast => self.toast = None,
            Message::LauncherRoute(id) => {
                let focus = window::oldest().and_then(|id| window::minimize(id, false).chain(window::gain_focus(id)));
                return Task::batch([self.launcher_route(&id), focus]);
            }
            Message::ConfigureLauncher(enabled) if !self.busy => {
                self.busy = true;
                return backend::background(
                    move || {
                        let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("rcp-launcher.exe");
                        let result = std::process::Command::new(exe)
                            .arg(if enabled { "--install" } else { "--uninstall" })
                            .output().map_err(|e| format!("Start WinPanel Search: {e}"))?;
                        if result.status.success() { Ok(()) } else {
                            let error = String::from_utf8_lossy(&result.stderr).trim().to_owned();
                            Err(if error.is_empty() { format!("Search configuration failed ({})", result.status) } else { error })
                        }
                    },
                    |result| Message::LauncherConfigured(result.flatten()),
                );
            }
            Message::ConfigureLauncher(_) => {}
            Message::LauncherConfigured(result) => {
                self.busy = false;
                self.toast = Some(match result {
                    Ok(()) => (false, "Search preferences updated.".into()),
                    Err(e) => (true, e),
                });
                return self.load(Domain::Personalize);
            }
            Message::Refresh if !self.busy => {
                self.clear_tab_transients();
                return Task::batch([
                    self.load(self.domain),
                    if self.load_key(self.domain) != LoadKey::Domain(Domain::Overview) {
                        self.reload_specs()
                    } else {
                        Task::none()
                    },
                ]);
            }
            Message::Refresh => {}
            Message::Loaded(key, load_id, result) => {
                let domain = key.domain();
                if self.loading.get(&key) != Some(&load_id) {
                    return Task::none();
                }
                self.loading.remove(&key);
                match result {
                    Ok(data) => {
                        if let Some(diagnostics) = &data.diagnostics
                            && !self.hosts_dirty
                        {
                            self.hosts = iced::widget::text_editor::Content::with_text(
                                &diagnostics.hosts_content,
                            );
                        }
                        if key == LoadKey::Network(NetworkTab::Proxy) && !self.proxy_dirty {
                            self.proxy = data.proxy.clone();
                        }
                        if !data.errors.is_empty() && self.load_key(self.domain).cache_key() == key
                        {
                            self.toast = Some((true, data.errors.join("\n")));
                        }
                        match domain {
                            Domain::Services => {
                                for service in &data.services {
                                    if self.service_start_drafts.get(&service.name).is_some_and(
                                        |draft| {
                                            let current = match service.start_type.as_str() {
                                                value if value.starts_with("Automatic") => "auto",
                                                "Manual" => "manual",
                                                "Disabled" => "disabled",
                                                _ => "",
                                            };
                                            *draft == current
                                        },
                                    ) {
                                        self.service_start_drafts.remove(&service.name);
                                    }
                                }
                            }
                            Domain::Power => {
                                let previous = self
                                    .data(domain)
                                    .and_then(|old| self.edited_power_plan(old));
                                let current = self.edited_power_plan(&data);
                                if previous.map(|plan| &plan.guid) != current.map(|plan| &plan.guid)
                                {
                                    self.power.settings = PowerSettingsDraft::default();
                                }
                            }
                            Domain::Display => {
                                let previous =
                                    self.selected_display().map(|display| display.id.clone());
                                self.data.insert(key, data);
                                if self.selected_display().map(|display| &display.id)
                                    != previous.as_ref()
                                {
                                    self.clear_display_draft();
                                }
                                return Task::none();
                            }
                            _ => {}
                        }
                        self.data.insert(key, data);
                        return self.load_thumbnails();
                    }
                    Err(error) => self.toast = Some((true, error)),
                }
            }
            Message::Change(change) if !change.requires_confirmation() => {
                return self.change(change);
            }
            Message::Change(_) => {}
            Message::Changed {
                domain,
                changed_key,
                saved_proxy,
                saved_wallpaper,
                saved_solid_color,
                changed_app_theme,
                records_history,
                saved_input,
                saved_accessibility,
                saved_policy,
                saved_hosts,
                created_firewall_rule,
                result,
            } => {
                self.busy = false;
                let restored = match &result {
                    Ok(Outcome::Undone(domain, _)) => Some(*domain),
                    _ => None,
                };
                let reveal_pending = std::mem::take(&mut self.wifi_reveal_pending);
                let saved = result.is_ok();
                if saved {
                    if created_firewall_rule {
                        self.firewall_draft = FirewallDraft::default();
                    }
                    if domain == Some(Domain::Display) {
                        self.clear_display_draft();
                    }
                    if domain == Some(Domain::Power) {
                        self.power.settings = PowerSettingsDraft::default();
                    }
                    if saved_accessibility {
                        self.accessibility_draft = None;
                    }
                    if saved_policy {
                        self.update_policy = UpdatePolicyDraft::default();
                    }
                    if saved_hosts {
                        self.hosts_dirty = false;
                    }
                    if saved_input {
                        self.input_draft = None;
                    }
                    if saved_wallpaper || restored == Some(Domain::Personalize) {
                        self.wallpaper = None;
                        self.wallpaper_style = None;
                    }
                    if saved_solid_color || restored == Some(Domain::Personalize) {
                        self.solid_color = None;
                    }
                    if saved_proxy {
                        self.proxy_dirty = false;
                    }
                    if changed_app_theme {
                        self.preview_light = None;
                    }
                }
                self.toast = match result {
                    Ok(Outcome::DisplaySnapshot(snapshot)) => {
                        if self.closing.is_some() {
                            return self.revert(snapshot);
                        }
                        self.countdown.start_at(snapshot, Instant::now());
                        None
                    }
                    Ok(Outcome::Undone(_, Some(error))) => Some((
                        true,
                        format!("Setting restored. History could not be saved · {error}"),
                    )),
                    Ok(Outcome::Undone(_, None)) => Some((false, "Latest change undone".into())),
                    Ok(Outcome::Saved) => Some((false, "Changes saved".into())),
                    Ok(Outcome::Notice(message)) => Some((false, message)),
                    Ok(Outcome::WifiPassword(ssid, password)) => {
                        if reveal_pending {
                            self.wifi_password = Some((ssid, password));
                        }
                        None
                    }
                    Err(error) => Some((true, error)),
                };

                if let Some(id) = self.closing.take() {
                    if let Some(snapshot) = self.retry_snapshot.take() {
                        self.closing = Some(id);
                        return self.revert(snapshot);
                    }
                    return window::close(id);
                }
                if domain == Some(Domain::Audio) {
                    self.volumes.clear();
                }
                let mut refresh = Vec::new();
                if let Some(restored) = restored {
                    if restored == Domain::Personalize {
                        self.preview_light = None;
                        refresh.push(self.reload_specs());
                    }
                    refresh.push(self.reload(restored));
                }
                if let Some(domain) = domain {
                    if saved || domain != Domain::Network {
                        if let Some(key) = changed_key {
                            self.loading.remove(&key);
                            if key == LoadKey::Streamline(StreamlineTab::TuneUp) {
                                refresh.push(self.load_data(key, false));
                            } else if key == self.load_key(domain) {
                                refresh.push(self.load(domain));
                            } else {
                                self.data.remove(&key);
                            }
                        }
                    }
                    if saved && records_history {
                        self.data.remove(&LoadKey::Domain(Domain::History));
                    }
                    if domain == Domain::Personalize {
                        refresh.push(self.reload_specs());
                    }
                }
                if self.domain == Domain::History
                    && !self.data.contains_key(&LoadKey::Domain(Domain::History))
                {
                    refresh.push(self.load(Domain::History));
                }
                return Task::batch(refresh);
            }
            Message::PowerName(value) => self.power.name = value,
            Message::PowerSource(value) => self.power.source = Some(value),
            Message::PowerActivate(value) => self.power.activate = value,
            Message::EditPowerPlan(value) => {
                self.power.edit = Some(value);
                self.power.settings = PowerSettingsDraft::default();
            }
            Message::PowerSettings(value) => self.power.settings = value,
            Message::RequestPowerDelete(guid) => {
                if self.can_change(Domain::Power)
                    && self.data(Domain::Power).is_some_and(|data| {
                        data.plans
                            .iter()
                            .any(|plan| plan.guid == guid && !plan.is_builtin && !plan.active)
                    })
                {
                    self.power.pending_delete = Some(guid);
                    return Self::scroll_to_top();
                }
            }
            Message::CancelPowerDelete => self.power.pending_delete = None,
            Message::ConfirmPowerDelete => {
                if let Some(guid) = self.power.pending_delete.clone() {
                    return self.change(Change::Admin(AdminCommand::DeletePowerPlan { guid }));
                }
            }
            Message::Timezone(value) => self.timezone = Some(value),
            Message::RequestRestart => {
                if self.domain == Domain::TimeUpdates
                    && self.can_change(Domain::TimeUpdates)
                    && !self.checking_updates
                    && self.update_job.is_none()
                {
                    self.restart_confirmation.request();
                }
            }
            Message::CancelRestart => self.restart_confirmation.cancel(),
            Message::ConfirmRestart => {
                return self.change(Change::Admin(AdminCommand::RestartComputer));
            }
            Message::DisplayScale(value) => self.display_scale = Some(value),
            Message::DisplayRotation(value) => self.display_rotation = Some(value),
            Message::DisplayBrightness(value) => self.display_brightness = Some(value),
            Message::GpuPath(value) => self.gpu_path = value,
            Message::GpuDraft(value) => self.gpu_draft = value,
            Message::EnvName(value) => self.env_name = value,
            Message::EnvValue(value) => self.env_value = value,
            Message::CustomDns(index, value) => {
                self.custom_dns.insert(index, value);
            }
            Message::Wallpaper(value) => self.wallpaper = Some(value),
            Message::WallpaperMonitor(monitor) => self.wallpaper_monitor = monitor,
            Message::WallpaperStyle(style) => self.wallpaper_style = Some(style),
            Message::BrowseWallpaper
                if !self.picking_wallpaper && self.can_change(Domain::Personalize) =>
            {
                self.picking_wallpaper = true;
                let backend = self.backend.clone();
                return backend::background(
                    move || backend.pick_wallpaper_file(),
                    |result| Message::WallpaperPicked(result.and_then(|result| result)),
                );
            }
            Message::BrowseWallpaper => {}
            Message::WallpaperPicked(result) => {
                self.picking_wallpaper = false;
                match result {
                    Ok(Some(path)) => {
                        self.wallpaper = Some(path);
                        return self.load_thumbnails();
                    }
                    Ok(None) => {}
                    Err(error) => self.toast = Some((true, error)),
                }
            }
            Message::SelectMonitor(id) => {
                self.monitor = Some(id);
                self.clear_display_draft();
            }
            Message::HoverMonitor(id) => self.hovered_monitor = id,
            Message::SelectMode(mode) => self.mode = Some(mode),
            Message::Tick => {
                if let Some(snapshot) = self.countdown.tick_at(Instant::now()) {
                    return self.revert(snapshot);
                }
            }
            Message::AudioTick
                if self.domain == Domain::Audio
                    && self.can_change(Domain::Audio)
                    && !self.audio_polling =>
            {
                self.audio_polling = true;
                let revision = self.audio_revision;
                let backend = self.backend.clone();
                return backend::background(
                    move || Arc::new(Data::load(Domain::Audio, backend.as_ref())),
                    move |result| Message::AudioPolled(revision, result),
                );
            }
            Message::AudioTick => {}
            Message::AudioPolled(revision, result) => {
                self.audio_polling = false;
                if self.domain == Domain::Audio
                    && revision == self.audio_revision
                    && let Ok(data) = result
                    && data.errors.is_empty()
                {
                    self.data.insert(LoadKey::Domain(Domain::Audio), data);
                }
            }
            Message::ControllerTick
                if self.showing_controllers() && !self.loading() && !self.controllers_polling =>
            {
                self.controllers_polling = true;
                let revision = self.controllers_revision;
                let backend = self.backend.clone();
                return backend::background(
                    move || backend.list_game_controllers(),
                    move |result| {
                        Message::ControllersPolled(revision, result.and_then(|result| result))
                    },
                );
            }
            Message::ControllerTick => {}
            Message::ControllersPolled(revision, result) => {
                self.controllers_polling = false;
                if self.showing_controllers() && revision == self.controllers_revision {
                    if let Ok(controllers) = &result {
                        let now = Instant::now();
                        for controller in
                            controllers.iter().filter(|controller| controller.connected)
                        {
                            if let Some(sample) = self.drift.get_mut(&controller.id)
                                && now < sample.until
                            {
                                sample.peak_left_drift = sample
                                    .peak_left_drift
                                    .max(controller.left_x.hypot(controller.left_y).min(1.0));
                                sample.peak_right_drift = sample
                                    .peak_right_drift
                                    .max(controller.right_x.hypot(controller.right_y).min(1.0));
                            }
                        }
                    }
                    self.live_controllers = Some(result);
                }
            }
            Message::Keep => {
                if let Some(snapshot) = self.countdown.tick_at(Instant::now()) {
                    return self.revert(snapshot);
                }
                if let Some(snapshot) = self.countdown.keep() {
                    self.busy = true;
                    let backend = self.backend.clone();
                    let trial = snapshot.clone();
                    return backend::background(
                        move || backend.commit_display_snapshot(&trial),
                        move |result| {
                            Message::DisplayCommitted(
                                snapshot.clone(),
                                result.and_then(|result| result),
                            )
                        },
                    );
                }
            }
            Message::DisplayCommitted(snapshot, result) => {
                self.busy = false;
                match result {
                    Ok(()) => {
                        self.toast = Some((false, "Display changes kept".into()));
                        if let Some(id) = self.closing.take() {
                            return window::close(id);
                        }
                        return self.reload(Domain::Display);
                    }
                    Err(error) => {
                        self.toast =
                            Some((true, format!("Could not keep display changes · {error}")));
                        self.retry_snapshot = Some(snapshot);
                        if let Some(snapshot) =
                            self.retry_snapshot.take_if(|_| self.closing.is_some())
                        {
                            return self.revert(snapshot);
                        }
                    }
                }
            }
            Message::Revert if !self.busy => {
                if let Some(snapshot) = self.countdown.take().or_else(|| self.retry_snapshot.take())
                {
                    return self.revert(snapshot);
                }
            }
            Message::Revert => {}
            Message::Reverted(snapshot, result) => {
                self.busy = false;
                let closing = self.closing.take();
                match result {
                    Ok(()) => {
                        self.toast = Some((false, "Display settings restored".into()));
                        if let Some(id) = closing {
                            return window::close(id);
                        }
                        // A display read started before rollback may return stale state.
                        self.data.remove(&LoadKey::Domain(Domain::Display));
                        self.loading.remove(&LoadKey::Domain(Domain::Display));
                        return self.load(Domain::Display);
                    }
                    Err(error) => {
                        self.retry_snapshot = Some(snapshot);
                        self.toast = Some((
                            true,
                            format!("Display settings could not be restored · {error}"),
                        ));
                    }
                }
            }
            Message::Close(id) => {
                if self.deadzones_dirty {
                    let _ = self.deadzones.save(&DeadzoneStore::default_path());
                }
                self.deadzones_dirty = false;
                self.closing = Some(id);
                if self.busy {
                    return Task::none();
                }
                if let Some(snapshot) = self.countdown.take().or_else(|| self.retry_snapshot.take())
                {
                    return self.revert(snapshot);
                }
                return window::close(id);
            }
            Message::WindowResized(width) => self.window_width = width,
            Message::ToggleFirewallCreate => {
                self.firewall_create_open = !self.firewall_create_open;
            }
            Message::Filter(filter) => {
                self.filter = filter;
                self.page = 0;
            }
            Message::FilterKind(kind) => {
                self.filter_kind = kind;
                self.page = 0;
            }
            Message::Page(page) => {
                self.page = page;
                return Self::scroll_to_top();
            }
            Message::StartupTab(startup) => {
                self.startup_tab = startup;
                self.reset_filters();
                cancel_uninstall(&mut self.pending_uninstall);
                self.pending_startup_remove = None;
                return Self::scroll_to_top();
            }
            Message::SelectApp(id) => {
                self.selected_app_id = (self.selected_app_id.as_ref() != Some(&id)).then_some(id);
            }
            Message::SelectStartup(id) => {
                self.selected_startup_id =
                    (self.selected_startup_id.as_ref() != Some(&id)).then_some(id);
            }
            Message::RequestUninstall(app) => {
                if self.domain == Domain::Apps
                    && !self.startup_tab
                    && self.can_change(Domain::Apps)
                    && request_uninstall(&mut self.pending_uninstall, app)
                {
                    return Self::scroll_to_top();
                }
            }
            Message::ConfirmUninstall => {
                if self.domain == Domain::Apps
                    && !self.startup_tab
                    && self.can_change(Domain::Apps)
                    && let Some(app) = self.pending_uninstall.take()
                {
                    return self.change(Change::Uninstall(app));
                }
            }
            Message::CancelUninstall => cancel_uninstall(&mut self.pending_uninstall),
            Message::RequestStartupRemove(entry) => {
                if self.domain == Domain::Apps && self.startup_tab && self.can_change(Domain::Apps)
                {
                    self.pending_startup_remove = Some(entry);
                    return Self::scroll_to_top();
                }
            }
            Message::ConfirmStartupRemove => {
                if self.domain == Domain::Apps
                    && self.startup_tab
                    && self.can_change(Domain::Apps)
                    && let Some(entry) = self.pending_startup_remove.take()
                {
                    return self.change(Change::RemoveStartup(entry));
                }
            }
            Message::CancelStartupRemove => self.pending_startup_remove = None,
            Message::DevicesTab(tab) => {
                self.clear_tab_transients();
                self.devices_tab = tab;
                self.reset_filters();
                let load = self.load_tab();
                return Task::batch([load, Self::scroll_to_top()]);
            }
            Message::FirewallTab(tab) => {
                self.clear_tab_transients();
                self.firewall_tab = tab;
                cancel_firewall_delete(&mut self.pending_firewall_delete);
                self.reset_filters();
                let load = self.load_tab();
                return Task::batch([load, Self::scroll_to_top()]);
            }
            Message::PersonalizeTab(tab) => {
                self.personalize_tab = tab;
                self.reset_filters();
                let load = self.load_tab();
                return Task::batch([load, Self::scroll_to_top()]);
            }
            Message::FirewallDraft(draft) => {
                if self.can_change(Domain::FirewallTasks) {
                    self.firewall_draft = draft;
                }
            }
            Message::RequestFirewallDelete(selector) => {
                if self.domain == Domain::FirewallTasks
                    && self.firewall_tab == FirewallTab::Firewall
                    && self.can_change(Domain::FirewallTasks)
                    && self.data(Domain::FirewallTasks).is_some_and(|data| {
                        data.firewall_rules
                            .iter()
                            .any(|rule| firewall_selector(rule) == selector)
                    })
                {
                    request_firewall_delete(&mut self.pending_firewall_delete, selector);
                    return Self::scroll_to_top();
                }
            }
            Message::CancelFirewallDelete => {
                cancel_firewall_delete(&mut self.pending_firewall_delete)
            }
            Message::ConfirmFirewallDelete => {
                if let Some(selector) = self.pending_firewall_delete.clone() {
                    return self
                        .change(Change::Admin(AdminCommand::DeleteFirewallRule { selector }));
                }
            }
            Message::InputDraft(settings) => {
                if self.can_change(Domain::Devices) {
                    self.input_draft = Some(settings);
                }
            }
            Message::CheckUpdates => {
                if !self.checking_updates
                    && self.update_job.is_none()
                    && self.can_change(Domain::TimeUpdates)
                {
                    return self.begin_update_check();
                }
            }
            Message::UpdatesChecked(result) => {
                self.checking_updates = false;
                self.update_check = Some(result);
            }
            Message::UpdateEvent(event) => match event {
                Ok(progress @ AdminEvent::Progress { .. }) => {
                    if let Some(job) = &mut self.update_job {
                        job.progress = Some(progress);
                    }
                }
                Ok(AdminEvent::Done(response)) => {
                    self.update_job = None;
                    self.restart_required = response.reboot_required;
                    self.toast = Some((!response.ok, response.message));
                    self.update_check = None;
                    return self.reload(Domain::TimeUpdates);
                }
                Err(error) => {
                    self.update_job = None;
                    self.toast = Some((true, error));
                    return self.reload(Domain::TimeUpdates);
                }
                Ok(AdminEvent::Heartbeat) => {}
            },
            Message::SolidColor(color) if self.can_change(Domain::Personalize) => {
                self.solid_color = Some(color);
            }
            Message::SolidColor(_) => {}
            Message::ThumbnailsLoaded(paths, result) => {
                self.thumbnails_loading = false;
                let mut handles = result.unwrap_or_default().into_iter();
                for path in paths {
                    self.thumbnails.insert(path, handles.next().flatten());
                }
                return self.load_thumbnails();
            }
            Message::ServiceStartDraft(name, value) => {
                self.service_start_drafts.insert(name, value);
            }
            Message::DeadzoneDraft(id, field, percent) => {
                self.deadzones_dirty = true;
                let config = self.deadzones.controllers.entry(id).or_default();
                let fraction = f32::from(percent) / 100.0;
                match field {
                    DeadzoneField::Left => config.left_inner = fraction.clamp(0.0, 0.45),
                    DeadzoneField::Right => config.right_inner = fraction.clamp(0.0, 0.45),
                    DeadzoneField::Outer => {
                        config.left_outer = fraction.clamp(0.6, 1.0);
                        config.right_outer = config.left_outer;
                    }
                    DeadzoneField::Trigger => config.trigger_threshold = fraction.clamp(0.0, 0.45),
                }
            }
            Message::SaveDeadzones if std::mem::take(&mut self.deadzones_dirty) => {
                if let Err(error) = self.deadzones.save(&DeadzoneStore::default_path()) {
                    self.toast = Some((true, error));
                }
            }
            Message::SaveDeadzones => {}
            Message::ResetDrift(id) => {
                self.drift.insert(
                    id,
                    DriftSample {
                        until: Instant::now() + Duration::from_secs(2),
                        peak_left_drift: 0.0,
                        peak_right_drift: 0.0,
                    },
                );
            }
            Message::ProxyEnabled(value) => {
                if let Some(proxy) = self.proxy.as_mut() {
                    proxy.enabled = value;
                    self.proxy_dirty = true;
                }
            }
            Message::ProxyServer(server) => {
                if let Some(proxy) = self.proxy.as_mut() {
                    proxy.server = server;
                    self.proxy_dirty = true;
                }
            }
            Message::ProxyBypass(bypass) => {
                if let Some(proxy) = self.proxy.as_mut() {
                    proxy.bypass = bypass;
                    self.proxy_dirty = true;
                }
            }
            Message::VolumeDraft(id, session, percent) => {
                self.volumes.insert((id, session), percent);
            }
            Message::VolumeCommit(id, session) => {
                if let Some(percent) = self.volumes.get(&(id.clone(), session)).copied() {
                    return self.change(Change::Volume {
                        id,
                        session,
                        percent,
                    });
                }
            }
        }
        Task::none()
    }
}
