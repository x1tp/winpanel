use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StreamlineTweakId {
    // Safe (HKCU per-user — included in Recommended & PrivacyFocused)
    AdvertisingId,
    TailoredExperiences,
    StartRecommendations,
    FeedbackFrequencyNever,
    LockScreenFunFacts,
    SettingsSuggestedContent,
    WelcomeExperienceTips,
    WebsiteLanguageOptOut,
    // Feature Tradeoff / Edition-aware (added by PrivacyFocused)
    DiagnosticDataRequired,
    SearchHighlights,
    WidgetsPolicy,
    CeipConsolidatorTask,
    CeipUsbTask,
    // Unused Legacy Features (explicit opt-in only — never in Recommended)
    DisablePrintSpooler,
    DisableWmpNetworkSharing,
    ManualOfflineMaps,
    DisableRetailDemo,
    DisableFaxService,
}

impl StreamlineTweakId {
    pub const ALL: &'static [Self] = &[
        Self::AdvertisingId,
        Self::TailoredExperiences,
        Self::StartRecommendations,
        Self::FeedbackFrequencyNever,
        Self::LockScreenFunFacts,
        Self::SettingsSuggestedContent,
        Self::WelcomeExperienceTips,
        Self::WebsiteLanguageOptOut,
        Self::DiagnosticDataRequired,
        Self::SearchHighlights,
        Self::WidgetsPolicy,
        Self::CeipConsolidatorTask,
        Self::CeipUsbTask,
        Self::DisablePrintSpooler,
        Self::DisableWmpNetworkSharing,
        Self::ManualOfflineMaps,
        Self::DisableRetailDemo,
        Self::DisableFaxService,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::AdvertisingId => "advertising_id",
            Self::TailoredExperiences => "tailored_experiences",
            Self::StartRecommendations => "start_recommendations",
            Self::FeedbackFrequencyNever => "feedback_never",
            Self::LockScreenFunFacts => "lock_screen_fun_facts",
            Self::SettingsSuggestedContent => "settings_suggested_content",
            Self::WelcomeExperienceTips => "welcome_experience_tips",
            Self::WebsiteLanguageOptOut => "website_language_opt_out",
            Self::DiagnosticDataRequired => "diagnostic_data_required",
            Self::SearchHighlights => "search_highlights",
            Self::WidgetsPolicy => "widgets_policy",
            Self::CeipConsolidatorTask => "ceip_consolidator_task",
            Self::CeipUsbTask => "ceip_usb_task",
            Self::DisablePrintSpooler => "disable_print_spooler",
            Self::DisableWmpNetworkSharing => "disable_wmp_network_sharing",
            Self::ManualOfflineMaps => "manual_offline_maps",
            Self::DisableRetailDemo => "disable_retail_demo",
            Self::DisableFaxService => "disable_fax_service",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamlineCategory {
    AdsAndSuggestions,
    DiagnosticsAndFeedback,
    SearchAndWidgets,
    UnusedFeatures,
}

impl StreamlineCategory {
    pub const ALL: &'static [Self] = &[
        Self::AdsAndSuggestions,
        Self::DiagnosticsAndFeedback,
        Self::SearchAndWidgets,
        Self::UnusedFeatures,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AdsAndSuggestions => "Ads & suggestions",
            Self::DiagnosticsAndFeedback => "Diagnostics & feedback",
            Self::SearchAndWidgets => "Search & Widgets",
            Self::UnusedFeatures => "Unused background features",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamlineRisk {
    Safe,
    Tradeoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamlinePreset {
    Recommended,
    PrivacyFocused,
    UnusedFeatures,
}

impl StreamlinePreset {
    pub const ALL: &'static [Self] = &[
        Self::Recommended,
        Self::PrivacyFocused,
        Self::UnusedFeatures,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Recommended => "Recommended",
            Self::PrivacyFocused => "Privacy-focused",
            Self::UnusedFeatures => "Unused legacy services",
        }
    }

    pub fn promise(self) -> &'static str {
        match self {
            Self::Recommended => "No features removed. Fewer ads, suggestions and prompts.",
            Self::PrivacyFocused => "Adds diagnostic limits, legacy CEIP tasks and policy controls where your Windows edition supports them.",
            Self::UnusedFeatures => "Trims legacy optional services (MapsBroker, RetailDemo, WMP sharing). Never touches printing unless you opt in.",
        }
    }

    pub fn tweaks(self) -> &'static [StreamlineTweakId] {
        match self {
            Self::Recommended => &[
                StreamlineTweakId::AdvertisingId,
                StreamlineTweakId::TailoredExperiences,
                StreamlineTweakId::StartRecommendations,
                StreamlineTweakId::FeedbackFrequencyNever,
                StreamlineTweakId::LockScreenFunFacts,
                StreamlineTweakId::SettingsSuggestedContent,
                StreamlineTweakId::WelcomeExperienceTips,
                StreamlineTweakId::WebsiteLanguageOptOut,
            ],
            Self::PrivacyFocused => &[
                StreamlineTweakId::AdvertisingId,
                StreamlineTweakId::TailoredExperiences,
                StreamlineTweakId::StartRecommendations,
                StreamlineTweakId::FeedbackFrequencyNever,
                StreamlineTweakId::LockScreenFunFacts,
                StreamlineTweakId::SettingsSuggestedContent,
                StreamlineTweakId::WelcomeExperienceTips,
                StreamlineTweakId::WebsiteLanguageOptOut,
                StreamlineTweakId::DiagnosticDataRequired,
                StreamlineTweakId::SearchHighlights,
                StreamlineTweakId::WidgetsPolicy,
                StreamlineTweakId::CeipConsolidatorTask,
                StreamlineTweakId::CeipUsbTask,
            ],
            Self::UnusedFeatures => &[
                StreamlineTweakId::DisableWmpNetworkSharing,
                StreamlineTweakId::ManualOfflineMaps,
                StreamlineTweakId::DisableRetailDemo,
                StreamlineTweakId::DisableFaxService,
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamlineCatalogEntry {
    pub id: StreamlineTweakId,
    pub category: StreamlineCategory,
    pub title: &'static str,
    pub what_changes: &'static str,
    pub what_you_lose: &'static str,
    pub risk: StreamlineRisk,
    pub requires_admin: bool,
    pub requires_signout: bool,
    pub requires_restart: bool,
    pub pro_plus_only: bool,
    pub technical_target: &'static str,
    pub settings_fallback_uri: Option<&'static str>,
}

pub fn catalog_entry(id: StreamlineTweakId) -> StreamlineCatalogEntry {
    catalog()
        .into_iter()
        .find(|e| e.id == id)
        .expect("every StreamlineTweakId exists in catalog()")
}

pub fn catalog() -> Vec<StreamlineCatalogEntry> {
    vec![
        StreamlineCatalogEntry {
            id: StreamlineTweakId::AdvertisingId,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Prevent apps from using Windows advertising ID",
            what_changes: "Stops Windows apps from using your per-user advertising ID for cross-app ad personalization.",
            what_you_lose: "Nothing functional. Re-enabling generates a new ID; does not block browser cookies or web ads.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo\Enabled = 0",
            settings_fallback_uri: Some("ms-settings:privacy-general"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::TailoredExperiences,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Turn off tailored experiences with diagnostic data",
            what_changes: "Stops Windows from using diagnostic data to show personalized tips, ads and product recommendations.",
            what_you_lose: "Nothing. Windows tips will be generic instead of personalized.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy\TailoredExperiencesWithDiagnosticDataEnabled = 0",
            settings_fallback_uri: Some("ms-settings:privacy-feedback"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::StartRecommendations,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Hide Start menu tips, shortcuts & app promotions",
            what_changes: "Turns off promoted app tips and recommendations in the Start menu.",
            what_you_lose: "Nothing. Your pinned apps and recent files remain unaffected.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Start_IrisRecommendations = 0",
            settings_fallback_uri: Some("ms-settings:personalization-start"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::SettingsSuggestedContent,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Hide suggested content inside Windows Settings",
            what_changes: "Turns off promotional cards and suggested content banners in the Settings app.",
            what_you_lose: "Nothing. All Settings controls remain unchanged.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-338393Enabled = 0",
            settings_fallback_uri: Some("ms-settings:privacy-general"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::WelcomeExperienceTips,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Turn off post-update welcome & 'finish setting up' prompts",
            what_changes: "Suppresses the Windows Welcome Experience and post-update 'finish setting up your device' nag screens.",
            what_you_lose: "Nothing. You won't see full-screen prompts after updates.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-310093Enabled = 0",
            settings_fallback_uri: Some("ms-settings:notifications"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::LockScreenFunFacts,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Hide lock screen tips & fun facts",
            what_changes: "Removes text tips, trivia and promotional overlays from the lock screen.",
            what_you_lose: "Nothing. Your lock screen image stays untouched.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager\SubscribedContent-338387Enabled = 0",
            settings_fallback_uri: Some("ms-settings:lockscreen"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::WebsiteLanguageOptOut,
            category: StreamlineCategory::AdsAndSuggestions,
            title: "Stop websites from reading local language list",
            what_changes: "Opts out of letting websites inspect your Windows language list to serve targeted regional content.",
            what_you_lose: "Some sites may fall back to default English instead of your secondary Windows languages.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Control Panel\International\User Profile\HttpAcceptLanguageOptOut = 1",
            settings_fallback_uri: Some("ms-settings:privacy-general"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::FeedbackFrequencyNever,
            category: StreamlineCategory::DiagnosticsAndFeedback,
            title: "Set Windows feedback prompts to Never",
            what_changes: "Stops Windows from popping up 'How likely are you to recommend Windows?' feedback surveys.",
            what_you_lose: "Nothing. You can still open Feedback Hub manually.",
            risk: StreamlineRisk::Safe,
            requires_admin: false,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"HKCU\Software\Microsoft\Siuf\Rules\NumberOfSIUFInPeriod = 0",
            settings_fallback_uri: Some("ms-settings:privacy-feedback"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::DiagnosticDataRequired,
            category: StreamlineCategory::DiagnosticsAndFeedback,
            title: "Limit Windows diagnostic data to Required (Level 1)",
            what_changes: "Sets device diagnostic policy to Required only (no optional browsing/app-usage telemetry).",
            what_you_lose: "Lowest supported level on Home & Pro is Required (1); Off (0) is Enterprise/Education only.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: true,
            technical_target: r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection\AllowTelemetry = 1",
            settings_fallback_uri: Some("ms-settings:privacy-feedback"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::CeipConsolidatorTask,
            category: StreamlineCategory::DiagnosticsAndFeedback,
            title: "Disable legacy CEIP Consolidator scheduled task",
            what_changes: "Disables the Windows Customer Experience Improvement Program consolidation job.",
            what_you_lose: "No impact on normal desktop features; only affects legacy CEIP reporting.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"Task \Microsoft\Windows\Customer Experience Improvement Program\Consolidator -> Disabled",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::CeipUsbTask,
            category: StreamlineCategory::DiagnosticsAndFeedback,
            title: "Disable legacy USB CEIP scheduled task",
            what_changes: "Disables the USB Customer Experience Improvement Program reporting job.",
            what_you_lose: "No impact on USB devices; only stops legacy USB CEIP reporting.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: r"Task \Microsoft\Windows\Customer Experience Improvement Program\UsbCeip -> Disabled",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::SearchHighlights,
            category: StreamlineCategory::SearchAndWidgets,
            title: "Disable Search Highlights illustrations (Pro+ policy)",
            what_changes: "Turns off daily Search Highlights artwork and featured web cards in the taskbar search box.",
            what_you_lose: "Search box stays plain; note this does not guarantee Start queries stay offline.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: true,
            requires_restart: false,
            pro_plus_only: true,
            technical_target: r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search\EnableDynamicContentInWSB = 0",
            settings_fallback_uri: Some("ms-settings:search-permissions"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::WidgetsPolicy,
            category: StreamlineCategory::SearchAndWidgets,
            title: "Disable Widgets board via policy (Pro+ policy)",
            what_changes: "Applies the Windows News & Interests / Widgets machine policy.",
            what_you_lose: "Removes the taskbar Widgets news & weather feed. On Home, hide Widgets in Taskbar settings.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: true,
            requires_restart: false,
            pro_plus_only: true,
            technical_target: r"HKLM\SOFTWARE\Policies\Microsoft\Dsh\AllowNewsAndInterests = 0",
            settings_fallback_uri: Some("ms-settings:taskbar"),
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::ManualOfflineMaps,
            category: StreamlineCategory::UnusedFeatures,
            title: "Set Downloaded Maps Manager (MapsBroker) to Manual",
            what_changes: "Changes MapsBroker from Automatic to Manual so it only runs if an app requests offline maps.",
            what_you_lose: "Background updates for downloaded offline maps stop unless started on demand.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: "Service MapsBroker -> Manual",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::DisableWmpNetworkSharing,
            category: StreamlineCategory::UnusedFeatures,
            title: "Disable Windows Media Player Network Sharing",
            what_changes: "Disables legacy DLNA media library sharing (WMPNetworkSvc).",
            what_you_lose: "Other devices on your LAN can't stream from legacy Windows Media Player. Local playback still works.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: "Service WMPNetworkSvc -> Disabled",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::DisableRetailDemo,
            category: StreamlineCategory::UnusedFeatures,
            title: "Disable Retail Demo Service",
            what_changes: "Prevents store-display Retail Demo mode (RetailDemo) from ever activating on a personal PC.",
            what_you_lose: "Nothing on a personal PC (only used by retail store display units).",
            risk: StreamlineRisk::Safe,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: "Service RetailDemo -> Disabled",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::DisableFaxService,
            category: StreamlineCategory::UnusedFeatures,
            title: "Disable legacy Windows Fax Service",
            what_changes: "Disables the legacy Fax service when present on this machine.",
            what_you_lose: "Cannot send or receive analog faxes through Windows Fax and Scan.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: "Service Fax -> Disabled",
            settings_fallback_uri: None,
        },
        StreamlineCatalogEntry {
            id: StreamlineTweakId::DisablePrintSpooler,
            category: StreamlineCategory::UnusedFeatures,
            title: "Disable Print Spooler (only if you never print)",
            what_changes: "Disables the Print Spooler service (refuses if any print jobs are currently queued).",
            what_you_lose: "Breaks ALL local/network printing AND Microsoft Print to PDF / XPS virtual printers.",
            risk: StreamlineRisk::Tradeoff,
            requires_admin: true,
            requires_signout: false,
            requires_restart: false,
            pro_plus_only: false,
            technical_target: "Service Spooler -> Disabled",
            settings_fallback_uri: None,
        },
    ]
}

#[derive(Debug, Clone, Serialize)]
pub struct CuratedConsumerApp {
    pub family_name: &'static str,
    pub display_name: &'static str,
    pub warning: &'static str,
    pub store_url: &'static str,
}

/// Verified safe-to-remove current-user consumer packages (explicitly separate from reversible presets).
pub fn curated_consumer_apps() -> Vec<CuratedConsumerApp> {
    vec![
        CuratedConsumerApp {
            family_name: "Microsoft.BingNews_8wekyb3d8bbwe",
            display_name: "Microsoft News",
            warning: "Removes the standalone News app. Widgets and Start feeds have separate components.",
            store_url: "ms-windows-store://pdp/?ProductId=9WZDNCRFHVFW",
        },
        CuratedConsumerApp {
            family_name: "Microsoft.BingWeather_8wekyb3d8bbwe",
            display_name: "MSN Weather",
            warning: "Removes the standalone Weather app and its saved cities.",
            store_url: "ms-windows-store://pdp/?ProductId=9WZDNCRFJ3Q2",
        },
        CuratedConsumerApp {
            family_name: "Microsoft.MicrosoftSolitaireCollection_8wekyb3d8bbwe",
            display_name: "Microsoft Solitaire Collection",
            warning: "Removes the preinstalled Solitaire game. Local unsynced progress may be lost.",
            store_url: "ms-windows-store://pdp/?ProductId=9WZDNCRFHWD2",
        },
        CuratedConsumerApp {
            family_name: "Clipchamp.Clipchamp_yxz26nhyzhsrt",
            display_name: "Microsoft Clipchamp",
            warning: "Removes the video editor. Check that local projects or cached media are backed up first.",
            store_url: "ms-windows-store://pdp/?ProductId=9P1J8S7CCWWT",
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsumerAppStatus {
    pub family_name: String,
    pub display_name: String,
    pub warning: String,
    pub store_url: String,
    pub installed: bool,
    pub full_name: Option<String>,
}

/// Captured original OS value before Streamline first modified a tweak.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaselineValue {
    /// Registry value did not exist prior to Streamline (revert deletes the value).
    RegAbsent,
    /// Original REG_DWORD value.
    RegDword(u32),
    /// Original SCM dwStartType (2=Auto, 3=Manual, 4=Disabled).
    ServiceStartType(u32),
    /// Original Scheduled Task Enabled bool.
    TaskEnabled(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamlineBaselineRecord {
    pub tweak_id: StreamlineTweakId,
    pub applied_unix: u64,
    pub original: BaselineValue,
    pub applied_label: String,
    pub original_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamlineRevertItem {
    pub tweak_id: StreamlineTweakId,
    pub original: BaselineValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TweakLiveStatus {
    DefaultOrUnchanged,
    Streamlined,
    ResetByWindows,
    NotPresent,
    NotSupportedOnEdition,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlineItemState {
    pub id: StreamlineTweakId,
    pub status: TweakLiveStatus,
    pub current_value_label: String,
    pub baseline: Option<StreamlineBaselineRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamlineOverview {
    pub is_home: bool,
    pub items: Vec<StreamlineItemState>,
    pub consumer_apps: Vec<ConsumerAppStatus>,
    pub active_changes_count: usize,
    pub reset_by_windows_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StreamlineBaselineStore {
    pub records: BTreeMap<StreamlineTweakId, StreamlineBaselineRecord>,
}

impl StreamlineBaselineStore {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("WinPanel").join("streamline_baseline.json")
    }

    pub fn load_or_default(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create baseline dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize streamline baseline: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json).map_err(|e| format!("write baseline temp: {e}"))?;
        std::fs::rename(&tmp, path)
            .or_else(|_| {
                std::fs::copy(&tmp, path)?;
                let _ = std::fs::remove_file(&tmp);
                Ok(())
            })
            .map_err(|e: std::io::Error| format!("commit streamline baseline: {e}"))
    }

    /// Exports a standard Windows Registry Editor (.reg) file to revert all saved registry tweaks even without this app.
    pub fn export_undo_reg(&self) -> String {
        let mut out = String::from("Windows Registry Editor Version 5.00\r\n; WinPanel Streamline Undo Export\r\n\r\n");
        for record in self.records.values() {
            let Some((hive_key, value_name)) = reg_location(record.tweak_id) else {
                continue;
            };
            out.push_str(&format!("[{hive_key}]\r\n"));
            match record.original {
                BaselineValue::RegAbsent => {
                    out.push_str(&format!("\"{value_name}\"=-\r\n\r\n"));
                }
                BaselineValue::RegDword(v) => {
                    out.push_str(&format!("\"{value_name}\"=dword:{v:08x}\r\n\r\n"));
                }
                _ => {}
            }
        }
        out
    }
}

fn reg_location(id: StreamlineTweakId) -> Option<(&'static str, &'static str)> {
    Some(match id {
        StreamlineTweakId::AdvertisingId => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            "Enabled",
        ),
        StreamlineTweakId::TailoredExperiences => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Privacy",
            "TailoredExperiencesWithDiagnosticDataEnabled",
        ),
        StreamlineTweakId::StartRecommendations => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "Start_IrisRecommendations",
        ),
        StreamlineTweakId::FeedbackFrequencyNever => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Siuf\Rules",
            "NumberOfSIUFInPeriod",
        ),
        StreamlineTweakId::LockScreenFunFacts => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "SubscribedContent-338387Enabled",
        ),
        StreamlineTweakId::SettingsSuggestedContent => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "SubscribedContent-338393Enabled",
        ),
        StreamlineTweakId::WelcomeExperienceTips => (
            r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "SubscribedContent-310093Enabled",
        ),
        StreamlineTweakId::WebsiteLanguageOptOut => (
            r"HKEY_CURRENT_USER\Control Panel\International\User Profile",
            "HttpAcceptLanguageOptOut",
        ),
        StreamlineTweakId::DiagnosticDataRequired => (
            r"HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            "AllowTelemetry",
        ),
        StreamlineTweakId::SearchHighlights => (
            r"HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Microsoft\Windows\Windows Search",
            "EnableDynamicContentInWSB",
        ),
        StreamlineTweakId::WidgetsPolicy => (
            r"HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Microsoft\Dsh",
            "AllowNewsAndInterests",
        ),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessGroupKind {
    WindowsCore,
    WindowsServices,
    BackgroundStartup,
    ActiveApps,
}

impl ProcessGroupKind {
    pub const ALL: &'static [Self] = &[
        Self::ActiveApps,
        Self::BackgroundStartup,
        Self::WindowsServices,
        Self::WindowsCore,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsCore => "Windows core",
            Self::WindowsServices => "Windows services",
            Self::BackgroundStartup => "Background & startup apps",
            Self::ActiveApps => "Apps you're using",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningProcessItem {
    pub pid: u32,
    pub name: String,
    pub display_label: String,
    pub exe_path: String,
    pub private_mb: Option<f32>,
    pub group: ProcessGroupKind,
    pub hosted_services: Vec<String>,
    pub matched_startup_id: Option<String>,
    pub matched_startup_name: Option<String>,
    pub is_protected_core: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessInventory {
    pub total_processes: usize,
    pub svchost_count: usize,
    pub total_ram_gb: f32,
    pub core_private_mb: f32,
    pub services_private_mb: f32,
    pub background_private_mb: f32,
    pub active_apps_private_mb: f32,
    pub items: Vec<RunningProcessItem>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_store_persists_and_exports_valid_undo_reg() {
        let dir = std::env::temp_dir().join(format!("winpanel_streamline_test_{}", std::process::id()));
        let path = dir.join("baseline.json");
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = StreamlineBaselineStore::default();
        store.records.insert(
            StreamlineTweakId::AdvertisingId,
            StreamlineBaselineRecord {
                tweak_id: StreamlineTweakId::AdvertisingId,
                applied_unix: 1000,
                original: BaselineValue::RegDword(1),
                applied_label: "Off (0)".into(),
                original_label: "On (1)".into(),
            },
        );
        store.records.insert(
            StreamlineTweakId::FeedbackFrequencyNever,
            StreamlineBaselineRecord {
                tweak_id: StreamlineTweakId::FeedbackFrequencyNever,
                applied_unix: 1001,
                original: BaselineValue::RegAbsent,
                applied_label: "Never (0)".into(),
                original_label: "Windows default (unset)".into(),
            },
        );
        store.save(&path).unwrap();

        let loaded = StreamlineBaselineStore::load_or_default(&path);
        assert_eq!(loaded.records.len(), 2);
        let reg = loaded.export_undo_reg();
        assert!(reg.contains("Windows Registry Editor Version 5.00"));
        assert!(reg.contains("\"Enabled\"=dword:00000001"));
        assert!(reg.contains("\"NumberOfSIUFInPeriod\"=-"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
