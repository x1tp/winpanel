use crate::{locked_deep_links, privacy_capability_description, Domain};

#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub domain: Domain,
    pub subtab: Option<String>,
    pub prefill_filter: Option<String>,
    pub keywords: Vec<String>,
    pub deep_link_target: Option<String>,
    pub requires_admin: bool,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub entry: SearchEntry,
    pub score: i32,
}

fn entry(
    id: &str,
    title: &str,
    subtitle: &str,
    domain: Domain,
    subtab: Option<&str>,
    prefill_filter: Option<&str>,
    keywords: &[&str],
    requires_admin: bool,
) -> SearchEntry {
    SearchEntry {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        domain,
        subtab: subtab.map(Into::into),
        prefill_filter: prefill_filter.map(Into::into),
        keywords: keywords.iter().map(|k| (*k).into()).collect(),
        deep_link_target: None,
        requires_admin,
    }
}

pub fn build_base_search_index() -> Vec<SearchEntry> {
    let mut entries = vec![
        // Network
        entry(
            "network.wifi",
            "Wi-Fi, Saved Passwords & Wireless Networks",
            "View current Wi-Fi, scan, connect, disconnect, reveal password, or forget profile",
            Domain::Network,
            Some("wifi"),
            None,
            &["wifi", "wi-fi", "wireless", "wlan", "ssid", "internet", "connect", "signal", "wifi password", "forget wifi"],
            false,
        ),
        entry(
            "network.adapters",
            "Network Adapters, Static IPv4 & DNS",
            "IPv4 DHCP/Static IP, Cloudflare/Google/Custom DNS, adapter toggle, flush DNS",
            Domain::Network,
            Some("adapters"),
            None,
            &["ethernet", "adapter", "nic", "ip", "ipv4", "static ip", "dns", "dhcp", "mac", "1.1.1.1", "flush dns"],
            true,
        ),
        entry(
            "network.vpn",
            "VPN Connections",
            "Inspect, connect, and disconnect Windows RAS VPN profiles",
            Domain::Network,
            Some("vpn"),
            None,
            &["vpn", "ras", "tunnel", "remote network"],
            false,
        ),
        entry(
            "network.proxy",
            "System Proxy Settings",
            "Manual proxy server address, port, and bypass list",
            Domain::Network,
            Some("proxy"),
            None,
            &["proxy", "http proxy", "pac", "bypass"],
            false,
        ),
        // Overview
        entry(
            "overview.system",
            "System Specs, Rename PC & Storage Drives",
            "CPU, RAM, Windows build/edition, rename computer, drives",
            Domain::Overview,
            Some("specs"),
            None,
            &["specs", "cpu", "ram", "memory", "rename pc", "computer name", "drives", "disk space", "uptime", "about"],
            false,
        ),
        entry(
            "overview.cleanup",
            "Storage Cleanup, Disk Usage Explorer & Recycle Bin",
            "Scan drives or folders for largest files, folder sizes, old temp files, and safe Recycle Bin cleanup",
            Domain::Overview,
            Some("storage"),
            None,
            &[
                "storage",
                "cleanup",
                "clearspace",
                "disk usage",
                "largest files",
                "folder sizes",
                "temp",
                "recycle bin",
                "storage sense",
                "free space",
                "clean",
            ],
            false,
        ),
        entry(
            "overview.credentials",
            "Environment Variables & Credential Manager",
            "Edit User/System environment variables and manage saved Windows credentials",
            Domain::Overview,
            Some("env"),
            None,
            &["env", "environment variables", "path", "credentials", "credential manager", "vault", "passwords"],
            false,
        ),
        // Display
        entry(
            "display.resolution",
            "Display Resolution, Refresh Rate & Rotation",
            "Monitor layout, Hz, orientation, primary display, and 15-second safe revert",
            Domain::Display,
            None,
            None,
            &["monitor", "display", "screen", "hz", "refresh", "resolution", "4k", "144hz", "rotation", "portrait", "landscape", "primary"],
            false,
        ),
        entry(
            "display.scale_hdr",
            "Display Scale (DPI), HDR, Brightness & Topology",
            "DPI scaling, 24H2/26H2 HDR, DDC/CI brightness, Extend/Duplicate, per-app GPU",
            Domain::Display,
            None,
            None,
            &["dpi", "scale", "scaling", "hdr", "brightness", "extend", "duplicate", "clone", "topology", "gpu", "graphics"],
            false,
        ),
        // Audio
        entry(
            "audio.devices",
            "Sound Output, Input, Comms & Per-App Volume Mixer",
            "Default & communications audio devices, enable/disable endpoints, live VU meters",
            Domain::Audio,
            None,
            None,
            &["sound", "audio", "speaker", "speakers", "headphone", "headphones", "mic", "microphone", "volume", "mixer", "mute", "communications"],
            false,
        ),
        // Devices
        entry(
            "devices.bluetooth",
            "Bluetooth Radio & Paired Devices",
            "Toggle Bluetooth radio, view paired devices and battery, remove devices",
            Domain::Devices,
            Some("bluetooth"),
            None,
            &["bluetooth", "bt", "wireless headphones", "paired devices", "earbuds"],
            false,
        ),
        entry(
            "devices.manager",
            "Device Manager (Plug and Play)",
            "Search hardware devices, problem codes, enable/disable peripherals",
            Domain::Devices,
            Some("manager"),
            None,
            &["device", "device manager", "driver", "hardware", "usb", "pnp"],
            false,
        ),
        entry(
            "devices.input",
            "Mouse, Touchpad, Keyboard & AutoPlay",
            "Pointer speed, acceleration, touchpad tap/scroll, key repeat, AutoPlay",
            Domain::Devices,
            Some("input"),
            None,
            &["mouse", "touchpad", "keyboard", "scroll", "pointer", "sensitivity", "autoplay", "tap to click"],
            false,
        ),
        entry(
            "devices.printers",
            "Printers & Print Queues",
            "Inspect installed printers, active print jobs, and set default printer",
            Domain::Devices,
            Some("printers"),
            None,
            &["printer", "printers", "print", "spooler", "queue"],
            false,
        ),
        entry(
            "devices.controllers",
            "Game Controllers, Deadzone & Drift Tester",
            "Live XInput/HID axes, triggers, buttons, rumble, and 2D deadzone visualizer",
            Domain::Devices,
            Some("controllers"),
            None,
            &["controller", "controllers", "gamepad", "joystick", "xbox", "deadzone", "drift", "rumble", "stick"],
            false,
        ),
        // Apps & Startup
        entry(
            "apps.installed",
            "Installed Apps (Details, Modify & Uninstall)",
            "Inspect, open install folder, modify, or uninstall Win32 & MSIX apps",
            Domain::Apps,
            Some("apps"),
            None,
            &["apps", "applications", "uninstall", "remove app", "programs", "msix", "modify", "repair"],
            false,
        ),
        entry(
            "apps.startup",
            "Startup Manager (Registry & Startup Folders)",
            "Toggle, inspect executable path, or remove programs launched at sign-in",
            Domain::Apps,
            Some("startup"),
            None,
            &["startup", "boot", "autostart", "sign in", "login items", "startup folder"],
            false,
        ),
        // Power
        entry(
            "power.plans",
            "Power Plans, Lid Actions, Hibernate & Battery Health",
            "Select/create/delete plans, display/sleep timers, lid/button actions, CPU max %, wear %",
            Domain::Power,
            None,
            None,
            &["power", "power plan", "create plan", "battery", "battery health", "wear", "sleep", "hibernate", "lid", "power button", "cpu max"],
            false,
        ),
        // Services
        entry(
            "services.scm",
            "Windows Services Manager",
            "Start, stop, and change startup type for background Windows services",
            Domain::Services,
            None,
            None,
            &["service", "services", "scm", "daemon", "background", "startup type"],
            true,
        ),
        // Firewall & Admin
        entry(
            "firewall.profiles",
            "Windows Defender Firewall & Editable Rules",
            "Toggle Domain/Private/Public profiles and create, enable, disable, or delete rules",
            Domain::FirewallTasks,
            Some("firewall"),
            None,
            &["firewall", "ports", "rules", "inbound", "outbound", "block", "allow"],
            true,
        ),
        entry(
            "firewall.tasks",
            "Scheduled Tasks",
            "Browse, enable, disable, and run Windows Task Scheduler jobs",
            Domain::FirewallTasks,
            Some("tasks"),
            None,
            &["scheduled task", "scheduled tasks", "task scheduler", "cron", "run task"],
            true,
        ),
        entry(
            "firewall.diagnostics",
            "Hosts File, Search Indexing, Event Logs & Remote Desktop",
            "Edit Windows hosts file, inspect recent system errors, indexing status, and RDP",
            Domain::FirewallTasks,
            Some("diagnostics"),
            None,
            &["hosts", "hosts file", "indexing", "search index", "event log", "errors", "rdp", "remote desktop"],
            true,
        ),
        // System & Gaming (Behavior)
        entry(
            "behavior.gaming",
            "Gaming: Game Mode, Game Bar, Game DVR & HAGS",
            "Toggle Game Mode, Xbox Game Bar, background capture, and GPU scheduling",
            Domain::Behavior,
            Some("gaming"),
            None,
            &["gaming", "game mode", "game bar", "xbox", "game dvr", "hags", "gpu scheduling"],
            false,
        ),
        entry(
            "behavior.notifications",
            "Notifications & Do Not Disturb",
            "Global notifications, Do Not Disturb, lock screen notifications, per-app mute",
            Domain::Behavior,
            Some("notifications"),
            None,
            &["notifications", "do not disturb", "dnd", "focus", "quiet hours", "alerts", "toast"],
            false,
        ),
        entry(
            "behavior.clipboard",
            "Clipboard History & Window Snapping",
            "Win+V clipboard history, clear clipboard, Snap Windows, Snap Assist, Alt+Tab tabs",
            Domain::Behavior,
            Some("clipboard"),
            None,
            &["clipboard", "clipboard history", "snap", "snap assist", "multitasking", "alt tab"],
            false,
        ),
        entry(
            "behavior.developer",
            "Developer Mode, Long Paths, Sudo & Optional Features",
            "Enable Developer Mode, Win32 Long Paths (>260 chars), Sudo for Windows, Optional Features",
            Domain::Behavior,
            Some("developer"),
            None,
            &["developer", "developer mode", "long paths", "sudo", "optional features", "wsl"],
            true,
        ),
        // Accessibility
        entry(
            "accessibility.all",
            "Accessibility: Text Size, Cursor, Scrollbars, Mono Audio & Keys",
            "Text scaling, pointer size, always-visible scrollbars, mono audio, Sticky/Filter/Toggle keys",
            Domain::Accessibility,
            None,
            None,
            &["accessibility", "ease of access", "text size", "cursor size", "pointer size", "scrollbars", "mono audio", "sticky keys", "filter keys", "color filter"],
            false,
        ),
        // Privacy
        entry(
            "privacy.consent",
            "Privacy & App Permissions",
            "All Windows ConsentStore app permissions with plain-English explanations",
            Domain::Privacy,
            None,
            None,
            &["privacy", "permissions", "consent", "telemetry"],
            false,
        ),
        // Streamline
        entry(
            "streamline.tuneup",
            "Streamline: Tune-up & Privacy Presets",
            "Turn down ads, suggestions, diagnostics, and unused legacy background features",
            Domain::Streamline,
            Some("tuneup"),
            None,
            &[
                "streamline",
                "debloat",
                "telemetry",
                "ads",
                "advertising id",
                "suggestions",
                "tailored experiences",
                "ceip",
                "clipchamp",
                "solitaire",
                "widgets",
            ],
            false,
        ),
        entry(
            "streamline.running",
            "Streamline: What's Running (svchost & Processes)",
            "See what is running, why svchost splits services, and memory by group",
            Domain::Streamline,
            Some("running"),
            None,
            &[
                "svchost",
                "processes",
                "whats running",
                "what's running",
                "background processes",
                "memory usage",
                "too many processes",
                "task manager",
            ],
            false,
        ),
        entry(
            "streamline.changes",
            "Streamline: Changes, Restore Point & Undo Export",
            "Review or revert Streamline changes, detect Windows resets, and export undo .reg",
            Domain::Streamline,
            Some("changes"),
            None,
            &[
                "restore point",
                "system restore",
                "streamline changes",
                "undo reg",
                "revert streamline",
                "windows reset",
            ],
            false,
        ),
        // Personalize
        entry(
            "personalize.wallpaper",
            "Desktop Wallpaper Thumbnails, Solid Color & Dark Mode",
            "Wallpaper gallery, browse image, per-monitor fit style, solid color, dark/light mode, accent",
            Domain::Personalize,
            Some("appearance"),
            None,
            &["wallpaper", "background", "thumbnail", "thumbnails", "solid color", "dark mode", "light mode", "theme", "accent", "color"],
            false,
        ),
        entry(
            "personalize.launcher",
            "WinPanel Search",
            "Enable Win-key search or restore the Microsoft taskbar search box",
            Domain::Personalize,
            Some("taskbar"),
            None,
            &["launcher", "windows key", "local search", "restore microsoft search", "winpanel"],
            false,
        ),
        entry(
            "personalize.taskbar",
            "Taskbar, Start Menu, Lock Screen & Visual Effects",
            "Auto-hide, End Task, clock seconds, search box, Start layout, animations, classic menu",
            Domain::Personalize,
            Some("taskbar"),
            None,
            &["taskbar", "auto hide", "autohide", "end task", "seconds", "clock seconds", "search box", "start menu", "lock screen", "animations", "hidden files", "file extensions", "context menu"],
            false,
        ),
        entry(
            "personalize.fonts",
            "Installed Fonts & Typeface Previews",
            "Search and preview installed Windows system and user fonts",
            Domain::Personalize,
            Some("fonts"),
            None,
            &["font", "fonts", "typography", "typeface"],
            false,
        ),
        // Time & Updates
        entry(
            "time.region",
            "Time, Timezone, Language, Keyboards & NTP Sync",
            "System clock, timezone picker, keyboard layouts, autocorrect, NTP sync",
            Domain::TimeUpdates,
            None,
            None,
            &["time", "clock", "date", "timezone", "time zone", "ntp", "region", "locale", "language", "keyboard layout", "autocorrect", "spellcheck"],
            false,
        ),
        entry(
            "time.updates",
            "Windows Update (Check, Install Progress, Active Hours & Pause)",
            "Scan & install updates with live progress bar, active hours, pause updates, restart",
            Domain::TimeUpdates,
            None,
            None,
            &["windows update", "update", "updates", "patch", "kb", "active hours", "pause updates", "delivery optimization", "restart", "reboot"],
            false,
        ),
        // History
        entry(
            "history.undo",
            "Recent Changes & Undo Log",
            "Review and roll back setting modifications made in this panel",
            Domain::History,
            None,
            None,
            &["undo", "rollback", "history", "changes", "revert"],
            false,
        ),
    ];

    for (key, label) in [
        ("activity", "Privacy: Activity & Motion History"),
        ("webcam", "Privacy: Camera Access"),
        ("microphone", "Privacy: Microphone Access"),
        ("location", "Privacy: Location Access"),
        ("systemAIModels", "Privacy: System AI Models"),
        ("broadFileSystemAccess", "Privacy: Broad File System Access"),
        ("appDiagnostics", "Privacy: App Diagnostics"),
        ("graphicsCaptureProgrammatic", "Privacy: Screen Capture Access"),
    ] {
        entries.push(SearchEntry {
            id: format!("privacy.{key}"),
            title: label.into(),
            subtitle: privacy_capability_description(key).into(),
            domain: Domain::Privacy,
            subtab: None,
            prefill_filter: Some(key.into()),
            keywords: vec![key.to_ascii_lowercase(), label.to_ascii_lowercase(), "privacy".into()],
            deep_link_target: None,
            requires_admin: false,
        });
    }

    for &domain in Domain::ALL {
        let (title, aliases): (&str, &[&str]) = match domain {
            Domain::Overview => ("WinPanel Control Panel", &["winpanel", "control panel", "overview"]),
            _ => (domain.label(), &[]),
        };
        entries.push(entry(
            &format!("panel.{domain:?}"), title, domain.tooltip(), domain, None, None, aliases, false,
        ));
    }
    for tweak in crate::streamline::catalog() {
        entries.push(entry(&format!("streamline.tweak.{}", tweak.id.key()), tweak.title,
            tweak.what_changes, Domain::Streamline, Some("tuneup"), None,
            &[tweak.category.label(), tweak.id.key()], tweak.requires_admin));
    }

    for link in locked_deep_links() {
        entries.push(SearchEntry {
            id: link.id.into(),
            title: link.title.into(),
            subtitle: format!("Opens in Windows — {}", link.reason),
            domain: Domain::WindowsLinks,
            subtab: None,
            prefill_filter: None,
            keywords: link.keywords.iter().map(|k| (*k).into()).collect(),
            deep_link_target: Some(link.target.into()),
            requires_admin: false,
        });
    }

    entries
}

fn normalize_compact(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn search_entries(entries: &[SearchEntry], query: &str) -> Vec<SearchMatch> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let q_compact = normalize_compact(&q);
    let mut results = Vec::new();

    for entry in entries {
        let title_l = entry.title.to_ascii_lowercase();
        let title_compact = normalize_compact(&entry.title);
        let sub_l = entry.subtitle.to_ascii_lowercase();
        let sub_compact = normalize_compact(&entry.subtitle);
        let kw_list: Vec<String> = entry
            .keywords
            .iter()
            .map(|k| k.to_ascii_lowercase())
            .collect();
        let kw_compact_list: Vec<String> = entry
            .keywords
            .iter()
            .map(|k| normalize_compact(k))
            .collect();
        let kw_joined = kw_list.join(" ");

        let mut score = 0i32;

        if !q_compact.is_empty() {
            if title_compact == q_compact {
                score += 180;
            } else if kw_compact_list.iter().any(|k| k == &q_compact) {
                score += 150;
            } else if title_compact.starts_with(&q_compact) {
                score += 120;
            }
        }

        let mut all_matched = true;
        for token in &tokens {
            let t_compact = normalize_compact(token);
            if title_l == *token || (!t_compact.is_empty() && title_compact == t_compact) {
                score += 110;
            } else if kw_list.iter().any(|k| k == token)
                || (!t_compact.is_empty() && kw_compact_list.iter().any(|k| k == &t_compact))
            {
                score += 95;
            } else if title_l.starts_with(token)
                || (!t_compact.is_empty() && title_compact.starts_with(&t_compact))
            {
                score += 80;
            } else if title_l.contains(token)
                || (!t_compact.is_empty() && title_compact.contains(&t_compact))
            {
                score += 55;
            } else if kw_joined.contains(token)
                || (!t_compact.is_empty()
                    && kw_compact_list.iter().any(|k| k.contains(&t_compact)))
            {
                score += 40;
            } else if sub_l.contains(token)
                || (!t_compact.is_empty() && sub_compact.contains(&t_compact))
            {
                score += 20;
            } else if fuzzy_subsequence(&title_l, token) || fuzzy_subsequence(&kw_joined, token) {
                score += 10;
            } else {
                all_matched = false;
                break;
            }
        }

        if all_matched && score > 0 {
            results.push(SearchMatch {
                entry: entry.clone(),
                score,
            });
        }
    }

    results.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.entry.title.cmp(&b.entry.title)));
    results
}

fn fuzzy_subsequence(haystack: &str, needle: &str) -> bool {
    let mut h_chars = haystack.chars();
    for nc in needle.chars() {
        if !h_chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_wifi_bluetooth_gaming_accessibility_and_deep_links() {
        let idx = build_base_search_index();

        let wifi = search_entries(&idx, "WiFi");
        assert_eq!(wifi[0].entry.domain, Domain::Network);
        assert_eq!(wifi[0].entry.subtab.as_deref(), Some("wifi"));

        let bt = search_entries(&idx, "bluetooth");
        assert_eq!(bt[0].entry.domain, Domain::Devices);
        assert_eq!(bt[0].entry.subtab.as_deref(), Some("bluetooth"));

        let gm = search_entries(&idx, "game mode");
        assert_eq!(gm[0].entry.domain, Domain::Behavior);
        assert_eq!(gm[0].entry.subtab.as_deref(), Some("gaming"));

        let acc = search_entries(&idx, "mono audio");
        assert_eq!(acc[0].entry.domain, Domain::Accessibility);

        let hosts = search_entries(&idx, "hosts file");
        assert_eq!(hosts[0].entry.domain, Domain::FirewallTasks);
        assert_eq!(hosts[0].entry.subtab.as_deref(), Some("diagnostics"));
    }
}
