mod accessibility;
mod behavior;
mod bluetooth;
mod devices;
mod diagnostics;
mod disk_cleanup;
mod network;
mod overview;
mod settings;
pub(crate) mod streamline;
mod system;
mod time_policy;

use crate::{
    app::{App, Message, SEARCH_ID},
    backend::{Change, Data},
    theme::{self, SEMIBOLD, Tone},
};
use core_model::{Domain, search::SearchEntry};
pub use devices::Mode;
use iced::{
    Alignment, Element, Fill, FillPortion, Padding, Theme,
    widget::{column, *},
};

pub const CONTENT_ID: &str = "domain-content";
const PAGE_SIZE: usize = 60;
const RAIL_WIDTH: f32 = 232.0;
const PAGE_PAD_X: f32 = 24.0;
/// Gap between cards and sections.
const GAP: f32 = 14.0;
type View<'a> = Element<'a, Message>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice<T> {
    value: T,
    label: String,
}

impl<T> Choice<T> {
    fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.label)
    }
}

const NAV_GROUPS: [(&str, &[Domain]); 4] = [
    (
        "Core",
        &[
            Domain::Overview,
            Domain::Display,
            Domain::Audio,
            Domain::Network,
            Domain::Devices,
        ],
    ),
    (
        "Apps & Power",
        &[
            Domain::Apps,
            Domain::Power,
            Domain::Personalize,
            Domain::TimeUpdates,
        ],
    ),
    (
        "System & Tuning",
        &[
            Domain::Behavior,
            Domain::Accessibility,
            Domain::Privacy,
            Domain::Streamline,
        ],
    ),
    (
        "Admin & Tools",
        &[
            Domain::Services,
            Domain::FirewallTasks,
            Domain::WindowsLinks,
            Domain::History,
        ],
    ),
];

fn subtitle(domain: Domain) -> &'static str {
    match domain {
        Domain::Overview => "Your PC at a glance: hardware, storage and identity",
        Domain::Display => "Monitors, resolution, scaling, HDR and graphics",
        Domain::Audio => "Default devices, volume and the per-app mixer",
        Domain::Network => "Wi-Fi, adapters, DNS, VPN and proxy",
        Domain::Devices => "Bluetooth, input, printers and game controllers",
        Domain::Apps => "Installed apps and programs that start at sign-in",
        Domain::Power => "Power plans, battery health and sleep behavior",
        Domain::Services => "Background Windows services and startup types",
        Domain::FirewallTasks => "Firewall, scheduled tasks, hosts file and diagnostics",
        Domain::Behavior => "Gaming, notifications, clipboard and developer options",
        Domain::Accessibility => "Vision, hearing and keyboard assistance",
        Domain::Streamline => {
            "Turn down ads, suggestions and background activity. Every change is explained and reversible."
        }
        Domain::Privacy => "App permissions and recent access",
        Domain::Personalize => "Wallpaper, colors, taskbar, Start and fonts",
        Domain::TimeUpdates => "Windows Update, clock, language and update policy",
        Domain::WindowsLinks => "Shortcuts to protected and classic Windows tools",
        Domain::History => "Review and roll back changes made in this app",
    }
}

// ── Responsive layout ───────────────────────────────────────────────────────

/// Approximate width available to page content, excluding rail, padding and scrollbar.
fn content_width(app: &App) -> f32 {
    (app.window_width - RAIL_WIDTH - 1.0 - PAGE_PAD_X * 2.0 - 16.0).max(320.0)
}

/// Whether the page has room for side-by-side cards.
fn wide(app: &App) -> bool {
    content_width(app) >= 700.0
}

/// Number of columns that fit when each needs at least `min` pixels,
/// after removing `inset` pixels of surrounding padding.
fn fit_columns(app: &App, min: f32, inset: f32, max: usize) -> usize {
    (((content_width(app) - inset + GAP) / (min + GAP)).floor() as usize).clamp(1, max)
}

/// Lays out items in `count` equal columns, top-aligned, padding the last row.
fn columns<'a>(count: usize, items: Vec<View<'a>>, spacing: f32) -> View<'a> {
    let count = count.max(1);
    if count == 1 {
        return Column::with_children(items)
            .spacing(spacing)
            .width(Fill)
            .into();
    }
    let mut rows = Column::new().spacing(spacing).width(Fill);
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let mut row = Row::new().spacing(spacing).width(Fill);
        for _ in 0..count {
            row = row.push(match items.next() {
                Some(item) => container(item).width(FillPortion(1)),
                None => container(Space::new()).width(FillPortion(1)),
            });
        }
        rows = rows.push(row);
    }
    rows.into()
}

/// Paired surfaces share the intrinsic height of their content row.
fn matched_cards<'a>(
    app: &App,
    left: impl Into<View<'a>>,
    right: impl Into<View<'a>>,
    featured: [bool; 2],
) -> View<'a> {
    let [left, right] = [left.into(), right.into()];
    if !wide(app) {
        return split(
            app,
            card_surface(left, featured[0]),
            card_surface(right, featured[1]),
        );
    }

    let contents = row![
        container(left)
            .padding(card_padding(featured[0]))
            .width(FillPortion(1)),
        container(right)
            .padding(card_padding(featured[1]))
            .width(FillPortion(1)),
    ]
    .spacing(GAP)
    .width(Fill)
    .height(iced::Length::Shrink);
    let surfaces = row![
        card_surface(Space::new(), featured[0]).height(Fill),
        card_surface(Space::new(), featured[1]).height(Fill),
    ]
    .spacing(GAP)
    .width(Fill)
    .height(Fill);
    // The stack measures the content first, giving the surface row finite limits.
    Stack::new().push(contents).push_under(surfaces).into()
}

/// Two cards side by side when there is room, stacked otherwise.
fn split<'a>(app: &App, left: impl Into<View<'a>>, right: impl Into<View<'a>>) -> View<'a> {
    columns(
        if wide(app) { 2 } else { 1 },
        vec![left.into(), right.into()],
        GAP,
    )
}

// ── Shell ───────────────────────────────────────────────────────────────────

pub fn shell(app: &App) -> View<'_> {
    // The single-row chrome needs room for the title, a 300px search box and two buttons.
    let compact = content_width(app) < 820.0;
    let chrome_height = if compact { 104.0 } else { 56.0 };
    let mut page = column![container(chrome(app, compact)).height(chrome_height)].spacing(12);

    if let Some((error, message)) = &app.toast {
        let tone = if *error { Tone::Danger } else { Tone::Success };
        page = page.push(banner(
            tone,
            row![
                text(if *error { "!" } else { "✓" })
                    .font(SEMIBOLD)
                    .style(move |theme| theme::tone_text(theme, tone)),
                text(message).width(Fill),
                tip(
                    subtle("Dismiss", Some(Message::DismissToast)),
                    "Close this status message."
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    if let Some(seconds) = app.countdown.remaining() {
        page = page.push(banner(
            Tone::Warning,
            row![
                column![
                    text("Keep these display settings?").font(SEMIBOLD),
                    muted(format!("Windows reverts automatically in {seconds}s")),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    primary("Keep changes", Some(Message::Keep)),
                    "Save the trial display settings in Windows."
                ),
                tip(
                    action("Revert now", Some(Message::Revert)),
                    "Restore the previous display mode now."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ));
    } else if app.can_retry_revert() {
        page = page.push(banner(
            Tone::Warning,
            row![
                text("Display rollback available").width(Fill),
                tip(
                    primary("Retry rollback", (!app.busy).then_some(Message::Revert)),
                    "Try again to restore the saved display mode."
                )
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ));
    }
    if app.domain != Domain::Streamline
        && let Some((_, prompt, _)) = &app.pending_change
    {
        page = page.push(banner(
            Tone::Warning,
            row![
                text(prompt)
                    .width(Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
                tip(
                    danger(
                        "Confirm",
                        app.can_change(app.domain).then_some(Message::ConfirmChange)
                    ),
                    "Carry out this operation."
                ),
                tip(
                    action("Cancel", Some(Message::CancelConfirmation)),
                    "Keep the current Windows settings."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ));
    }

    static EMPTY_DATA: std::sync::LazyLock<Data> = std::sync::LazyLock::new(Data::default);
    let content = match (app.domain, app.data(app.domain)) {
        (Domain::WindowsLinks, _) => settings::links(app),
        (Domain::Overview, data) => overview::view(app, data),
        (Domain::Behavior, data) => behavior::view(app, data),
        (Domain::Accessibility, Some(data)) => accessibility::view(app, data),
        (Domain::Network, data) => network::view(app, data),
        (Domain::Streamline, data) => streamline::view(app, data),
        (Domain::Devices, None) => system::devices(app, &EMPTY_DATA),
        (Domain::FirewallTasks, None) => system::firewall_tasks(app, &EMPTY_DATA),
        (Domain::Personalize, None) => settings::personalize(app, &EMPTY_DATA),
        (_, None) if app.loading() => placeholder("Reading Windows settings…"),
        (_, None) => placeholder("Settings unavailable. Select Refresh to try again."),
        (Domain::Display, Some(data)) => devices::display(app, data),
        (Domain::Audio, Some(data)) => devices::audio(app, data),
        (Domain::Apps, Some(data)) => settings::apps(app, data),
        (Domain::Power, Some(data)) => settings::power(app, data),
        (Domain::Services, Some(data)) => settings::services(app, data),
        (Domain::Privacy, Some(data)) => settings::privacy(app, data),
        (Domain::Personalize, Some(data)) => settings::personalize(app, data),
        (Domain::History, Some(data)) => settings::history(app, data),
        (Domain::Devices, Some(data)) => system::devices(app, data),
        (Domain::FirewallTasks, Some(data)) => system::firewall_tasks(app, data),
        (Domain::TimeUpdates, Some(data)) => system::time_updates(app, data),
    };
    page = page.push(
        scrollable(container(content).padding(Padding {
            bottom: 24.0,
            ..Padding::ZERO
        }))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .spacing(10),
        ))
        .id(CONTENT_ID)
        .height(Fill)
        .width(Fill),
    );

    // The stack keeps the same shape whether or not results are showing so the
    // search input keeps its focus and the page keeps its scroll position.
    let overlay: View<'_> = if app.query.trim().is_empty() {
        Space::new().into()
    } else if compact {
        search_results(app)
    } else {
        row![
            Space::new().width(Fill),
            container(search_results(app)).width(460)
        ]
        .into()
    };
    let main = stack![
        page,
        column![Space::new().height(chrome_height + 4.0), overlay].width(Fill)
    ];

    row![
        rail(app),
        rule::vertical(1).style(theme::divider),
        container(main)
            .padding(Padding {
                top: 18.0,
                bottom: 0.0,
                left: PAGE_PAD_X,
                right: PAGE_PAD_X - 8.0,
            })
            .width(Fill)
            .height(Fill),
    ]
    .height(Fill)
    .into()
}

fn rail(app: &App) -> View<'_> {
    let mut nav = Column::new().spacing(2).width(Fill);
    for (index, (label, domains)) in NAV_GROUPS.iter().enumerate() {
        nav = nav.push(
            container(
                text(label.to_uppercase())
                    .size(11)
                    .font(SEMIBOLD)
                    .style(theme::faint_text),
            )
            .padding(Padding {
                top: if index == 0 { 4.0 } else { 14.0 },
                bottom: 4.0,
                left: 12.0,
                right: 0.0,
            }),
        );
        for &domain in *domains {
            let active = domain == app.domain;
            let label = text(domain.label()).size(14);
            nav = nav.push(tip_pos(
                button(
                    row![
                        container(Space::new().width(3).height(16))
                            .style(move |theme| theme::indicator(theme, active)),
                        if active { label.font(SEMIBOLD) } else { label },
                        (domain == Domain::Streamline)
                            .then(|| app.streamline_overview())
                            .flatten()
                            .filter(|overview| overview.active_changes_count > 0)
                            .map(|overview| pill(
                                overview.active_changes_count.to_string(),
                                if overview.reset_by_windows_count > 0 {
                                    Tone::Warning
                                } else {
                                    Tone::Accent
                                }
                            )),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .style(theme::nav_button(active))
                .padding([7, 6])
                .width(Fill)
                .on_press(Message::Navigate(domain)),
                domain.tooltip(),
                tooltip::Position::Right,
            ));
        }
    }

    let summary = app.specs_data().and_then(|data| data.summary.as_ref());
    let edition = summary.map_or_else(
        || "Windows 11".into(),
        |summary| {
            let edition = &summary.edition;
            let name = if edition.is_home {
                "Home"
            } else {
                &edition.edition_id
            };
            format!("Win11 {} {name}", edition.display_version)
        },
    );
    let (status, tone) = if app.busy {
        ("Applying changes…", Tone::Warning)
    } else if app.loading() {
        ("Reading Windows…", Tone::Accent)
    } else {
        ("Ready", Tone::Success)
    };

    static APP_ICON: std::sync::LazyLock<image::Handle> = std::sync::LazyLock::new(|| {
        image::Handle::from_rgba(
            64,
            64,
            include_bytes!("../../../../assets/winpanel-64.rgba").to_vec(),
        )
    });

    container(
        column![
            row![
                image(APP_ICON.clone()).width(32).height(32),
                column![
                    text("Control Panel").size(18).font(SEMIBOLD),
                    muted("Windows 11 system settings"),
                ]
                .spacing(1),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding([0, 10]),
            scrollable(container(nav).padding(Padding {
                bottom: 8.0,
                ..Padding::ZERO
            }))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(4)
                    .scroller_width(4)
                    .spacing(4),
            ))
            .height(Fill),
            divider(),
            column![
                tip_pos(
                    pill(edition, Tone::Neutral),
                    "Windows release and installed edition.",
                    tooltip::Position::Top,
                ),
                row![
                    container(Space::new().width(7).height(7)).style(move |theme: &Theme| {
                        container::Style {
                            background: Some(theme::tokens(theme).tone(tone).into()),
                            border: iced::border::rounded(4),
                            ..Default::default()
                        }
                    }),
                    muted(status),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                text("\u{00a9} 2026 windows-apps.co.uk")
                    .size(11)
                    .style(theme::faint_text),
            ]
            .spacing(8)
            .padding([0, 12]),
        ]
        .spacing(16)
        .padding([20, 8]),
    )
    .style(theme::rail)
    .height(Fill)
    .width(RAIL_WIDTH)
    .into()
}

fn chrome(app: &App, compact: bool) -> View<'_> {
    let titles = container(
        column![
            text(app.domain.label())
                .size(24)
                .font(SEMIBOLD)
                .wrapping(text::Wrapping::None),
            muted(subtitle(app.domain)).wrapping(text::Wrapping::None),
        ]
        .spacing(1),
    )
    .width(Fill)
    .clip(true);
    let search_box = text_input("Search settings   Ctrl+K", &app.query)
        .id(SEARCH_ID)
        .padding([8, 12])
        .size(14)
        .on_input(Message::Search)
        .on_submit(Message::SubmitSearch);
    let search = row![
        tip_pos(
            search_box,
            "Search settings and Windows shortcuts. Press Ctrl+K to focus or Enter to open the first result.",
            if compact {
                tooltip::Position::Top
            } else {
                tooltip::Position::Left
            },
        ),
        (!app.query.is_empty()).then(|| tip_pos(
            subtle("×", Some(Message::ClearSearch)),
            "Clear search (Esc).",
            tooltip::Position::Bottom,
        )),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let actions = row![
        tip_pos(
            action(
                "Refresh",
                (!app.busy && !app.loading()).then_some(Message::Refresh)
            ),
            "Read the current settings for this page and refresh the system summary.",
            tooltip::Position::Bottom,
        ),
        tip_pos(
            action(
                if app.is_light() {
                    "Dark theme"
                } else {
                    "Light theme"
                },
                Some(Message::PreviewTheme)
            ),
            "Preview the other theme in this window without changing the Windows theme.",
            tooltip::Position::Bottom,
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if compact {
        column![
            row![titles, actions].spacing(12).align_y(Alignment::Center),
            container(search).width(Fill),
        ]
        .spacing(10)
        .into()
    } else {
        row![titles, container(search).width(300), actions]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    }
}

fn search_results(app: &App) -> View<'_> {
    let matches = app.search_matches();
    let header = row![
        muted(if matches.is_empty() {
            "No matching settings".to_owned()
        } else {
            format!(
                "{} result{}",
                matches.len(),
                if matches.len() == 1 { "" } else { "s" }
            )
        })
        .width(Fill),
        (!matches.is_empty()).then(|| pill("Enter to open", Tone::Neutral)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut results = Column::new().spacing(2);
    for (index, item) in matches.into_iter().enumerate() {
        let entry = item.entry;
        let opens_in_windows = entry.deep_link_target.is_some();
        let target = search_destination(&entry);
        let first = index == 0;
        let result = button(
            row![
                column![
                    text(entry.title.clone()).font(if first { SEMIBOLD } else { theme::FONT }),
                    (!entry.subtitle.is_empty()).then(|| muted(entry.subtitle.clone())),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    pill(
                        target.clone(),
                        if opens_in_windows {
                            Tone::Neutral
                        } else {
                            Tone::Accent
                        }
                    ),
                    "Open this setting at the displayed destination."
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .style(if first {
            theme::nav_button(true)
        } else {
            theme::nav_button(false)
        })
        .padding([7, 10])
        .on_press_maybe(
            (!opens_in_windows || (!app.busy && app.countdown.remaining().is_none()))
                .then_some(Message::SearchResult(entry)),
        );
        let tooltip = if opens_in_windows {
            "Open this setting in Windows".into()
        } else {
            format!("Open {target}")
        };
        results = results.push(tip_pos(result, tooltip, tooltip::Position::Left));
    }
    container(
        column![
            header,
            container(scrollable(results).spacing(4)).max_height(340)
        ]
        .spacing(8),
    )
    .padding(10)
    .width(Fill)
    .style(theme::floating)
    .into()
}

fn search_destination(entry: &SearchEntry) -> String {
    if entry.deep_link_target.is_some() {
        return "Opens in Windows ↗".into();
    }
    let tab = match (entry.domain, entry.subtab.as_deref()) {
        (Domain::Overview, Some("specs")) => "Specs & Drives",
        (Domain::Overview, Some("storage")) => "Storage Cleanup",
        (Domain::Overview, Some("env")) => "Environment & Credentials",
        (Domain::Streamline, Some("tuneup")) => "Tune-up",
        (Domain::Streamline, Some("running")) => "What's running",
        (Domain::Streamline, Some("changes")) => "Changes",
        (Domain::Network, Some("vpn")) => "VPN",
        (Domain::Devices, Some("bluetooth")) => "Bluetooth",
        (Domain::FirewallTasks, Some("diagnostics")) => "Diagnostics & Hosts",
        (Domain::Behavior, Some("gaming")) => "Gaming",
        (Domain::Behavior, Some("notifications")) => "Notifications & Focus",
        (Domain::Behavior, Some("clipboard")) => "Clipboard & Snap",
        (Domain::Behavior, Some("developer")) => "Developer & Features",
        (Domain::Network, Some("wifi")) => "Wi-Fi",
        (Domain::Network, Some("adapters")) => "Adapters & DNS",
        (Domain::Network, Some("proxy")) => "Proxy",
        (Domain::Apps, Some("apps")) => "Installed Apps",
        (Domain::Apps, Some("startup")) => "Startup",
        (Domain::Devices, Some("manager")) => "Device Manager",
        (Domain::Devices, Some("input")) => "Mouse & Touchpad",
        (Domain::Devices, Some("printers")) => "Printers",
        (Domain::Devices, Some("controllers")) => "Game Controllers",
        (Domain::FirewallTasks, Some("firewall")) => "Firewall",
        (Domain::FirewallTasks, Some("tasks")) => "Scheduled Tasks",
        (Domain::Personalize, Some("appearance")) => "Appearance",
        (Domain::Personalize, Some("taskbar")) => "Taskbar",
        (Domain::Personalize, Some("fonts")) => "Fonts",
        _ => return entry.domain.label().into(),
    };
    format!("{} · {tab}", entry.domain.label())
}

// ── Tooltips ────────────────────────────────────────────────────────────────

/// Tooltip shown above its target so it never covers a dropdown menu or the
/// text being typed into an input.
fn tip<'a>(
    content: impl Into<View<'a>>,
    label: impl iced::widget::text::IntoFragment<'a>,
) -> View<'a> {
    tip_pos(content, label, tooltip::Position::Top)
}

fn tip_pos<'a>(
    content: impl Into<View<'a>>,
    label: impl iced::widget::text::IntoFragment<'a>,
    position: tooltip::Position,
) -> View<'a> {
    tooltip(
        content,
        container(text(label).size(13)).max_width(300),
        position,
    )
    .gap(6)
    .padding(9)
    .delay(std::time::Duration::from_millis(400))
    .snap_within_viewport(true)
    .style(theme::tooltip)
    .into()
}

fn ucpd_badge(active: Option<bool>) -> View<'static> {
    tip(
        match active {
            Some(true) => pill("UCPD · Active", Tone::Success),
            Some(false) => pill("UCPD · Inactive", Tone::Warning),
            None => pill("UCPD · Unavailable", Tone::Neutral),
        },
        "User Choice Protection Driver guards per-user default app associations. Use Windows Settings to change them.",
    )
}

fn tamper_badge(active: Option<bool>) -> View<'static> {
    tip(
        match active {
            Some(true) => pill("Tamper Protection · Active", Tone::Success),
            Some(false) => pill("Tamper Protection · Inactive", Tone::Warning),
            None => pill("Tamper Protection · Unavailable", Tone::Neutral),
        },
        "Microsoft Defender Tamper Protection prevents other apps from changing protected security settings.",
    )
}

// ── Navigation controls ─────────────────────────────────────────────────────

/// Filter chip.
fn tab<'a>(label: &'a str, active: bool, message: Message, description: &'a str) -> View<'a> {
    tip(
        button(text(label).size(13))
            .style(theme::chip_button(active))
            .padding([5, 12])
            .on_press(message),
        description,
    )
}

/// Segmented sub-tab selector.
fn segmented<'a, Label: iced::widget::text::IntoFragment<'a>>(
    items: Vec<(Label, bool, Message, &'a str)>,
) -> View<'a> {
    let segments = Row::with_children(items.into_iter().map(
        |(label, active, message, description)| {
            let label = text(label).size(14);
            tip_pos(
                button(if active { label.font(SEMIBOLD) } else { label })
                    .style(theme::segment_button(active))
                    .padding([6, 14])
                    .on_press(message),
                description,
                tooltip::Position::Bottom,
            )
        },
    ))
    .spacing(2)
    .wrap();
    row![container(segments).padding(3).style(theme::segmented)].into()
}

// ── Typography ──────────────────────────────────────────────────────────────

fn muted<'a>(label: impl iced::widget::text::IntoFragment<'a>) -> Text<'a> {
    text(label).size(12).style(theme::muted_text)
}

/// Card and section title.
fn heading<'a>(label: impl iced::widget::text::IntoFragment<'a>) -> Text<'a> {
    text(label).size(16).font(SEMIBOLD)
}

/// Small uppercase label above a group of controls.
fn eyebrow<'a>(label: &str) -> Text<'a> {
    text(label.to_uppercase())
        .size(11)
        .font(SEMIBOLD)
        .style(theme::faint_text)
}

/// Section title with an optional one-line description.
fn section<'a>(title: &'a str, description: &'a str) -> View<'a> {
    column![
        text(title).size(15).font(SEMIBOLD),
        (!description.is_empty()).then(|| muted(description)),
    ]
    .spacing(2)
    .into()
}

/// Card header row: title plus trailing content.
fn card_header<'a>(title: impl Into<View<'a>>, trailing: impl Into<View<'a>>) -> View<'a> {
    row![container(title).width(Fill), trailing.into()]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

// ── Surfaces ────────────────────────────────────────────────────────────────

fn card_padding(featured: bool) -> [u16; 2] {
    if featured { [18, 20] } else { [16, 18] }
}

fn card_surface<'a>(content: impl Into<View<'a>>, featured: bool) -> Container<'a, Message> {
    container(content)
        .padding(card_padding(featured))
        .width(Fill)
        .style(move |theme| {
            if featured {
                theme::hero(theme)
            } else {
                theme::card(theme)
            }
        })
}

fn card<'a>(content: impl Into<View<'a>>) -> View<'a> {
    card_surface(content, false).into()
}

fn hero<'a>(content: impl Into<View<'a>>) -> View<'a> {
    card_surface(content, true).into()
}

fn well<'a>(content: impl Into<View<'a>>) -> View<'a> {
    container(content)
        .padding([10, 12])
        .width(Fill)
        .style(theme::well)
        .into()
}

fn banner<'a>(tone: Tone, content: impl Into<View<'a>>) -> View<'a> {
    container(content)
        .padding([10, 14])
        .width(Fill)
        .style(move |theme| theme::banner(theme, tone))
        .into()
}

fn placeholder<'a>(label: impl iced::widget::text::IntoFragment<'a>) -> View<'a> {
    container(muted(label))
        .padding([18, 18])
        .width(Fill)
        .style(theme::well)
        .into()
}

fn divider<'a>() -> View<'a> {
    rule::horizontal(1).style(theme::divider).into()
}

fn page<'a>(items: Vec<View<'a>>) -> View<'a> {
    Column::with_children(items).spacing(GAP).width(Fill).into()
}

// ── Pills ───────────────────────────────────────────────────────────────────

fn pill<'a>(label: impl iced::widget::text::IntoFragment<'a>, tone: Tone) -> View<'a> {
    container(text(label).size(12))
        .padding([3, 10])
        .style(move |theme| theme::pill(theme, tone))
        .into()
}

/// Accent pill.
fn badge<'a>(label: impl iced::widget::text::IntoFragment<'a>) -> View<'a> {
    pill(label, Tone::Accent)
}

/// Picks a tone for common Windows status words.
fn status_tone(status: &str) -> Tone {
    let status = status.to_ascii_lowercase();
    if [
        "running",
        "ok",
        "up",
        "on",
        "ready",
        "connected",
        "enabled",
        "idle",
        "normal",
    ]
    .iter()
    .any(|word| status == *word || status.starts_with(word))
    {
        Tone::Success
    } else if ["stopped", "error", "down", "off", "failed", "offline"]
        .iter()
        .any(|word| status.starts_with(word))
    {
        Tone::Danger
    } else if [
        "pending", "paused", "disabled", "queued", "starting", "stopping",
    ]
    .iter()
    .any(|word| status.starts_with(word))
    {
        Tone::Warning
    } else {
        Tone::Neutral
    }
}

// ── Buttons ─────────────────────────────────────────────────────────────────

fn action<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Option<Message>,
) -> Button<'a, Message> {
    button(text(label).size(14))
        .style(theme::secondary_button)
        .padding([6, 12])
        .on_press_maybe(message)
}

fn primary<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Option<Message>,
) -> Button<'a, Message> {
    action(label, message).style(theme::primary_button)
}

fn danger<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Option<Message>,
) -> Button<'a, Message> {
    action(label, message).style(theme::danger_button)
}

fn subtle<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Option<Message>,
) -> Button<'a, Message> {
    action(label, message).style(theme::subtle_button)
}

fn destructive<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    message: Option<Message>,
) -> Button<'a, Message> {
    action(label, message).style(theme::destructive_button)
}

fn toggle<'a>(
    label: &'a str,
    value: bool,
    enabled: bool,
    change: impl Fn(bool) -> Message + 'a,
) -> Toggler<'a, Message> {
    toggler(value)
        .label(label)
        .text_size(14)
        .spacing(12)
        .on_toggle_maybe(enabled.then_some(change))
}

/// A label with optional caption on the left and a control on the right.
fn setting_row<'a>(
    label: impl iced::widget::text::IntoFragment<'a>,
    caption: Option<String>,
    control: impl Into<View<'a>>,
) -> View<'a> {
    row![
        column![text(label), caption.map(muted)]
            .spacing(2)
            .width(Fill),
        control.into(),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

/// Labelled meter used for capacity, signal and level read-outs.
fn meter<'a>(value: f32, range: std::ops::RangeInclusive<f32>, tone: Tone) -> ProgressBar<'a> {
    progress_bar(range, value)
        .girth(6)
        .style(move |theme| theme::meter(theme, tone))
}

/// Small key/value metadata stack.
fn kv<'a>(label: &'a str, value: impl iced::widget::text::IntoFragment<'a>) -> View<'a> {
    column![
        muted(label),
        text(value).wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(2)
    .into()
}

fn command(app: &App, change: Change) -> Option<Message> {
    (!app.busy
        && app.countdown.remaining().is_none()
        && change.domain().is_none_or(|domain| app.can_change(domain)))
    .then_some(Message::Change(change))
}

fn confirmation(app: &App, prompt: String, change: Change) -> Option<Message> {
    app.can_change(app.domain)
        .then_some(Message::RequestConfirmation(prompt, change))
}

fn windows_link<'a>(app: &App, label: &'a str, target: &str, description: &'a str) -> View<'a> {
    tip(
        action(label, command(app, Change::Link(target.into()))),
        description,
    )
}

/// Pick list (or read-only value when disabled) without a label.
fn picker<'a, T: Copy + Eq + 'a>(
    options: Vec<Choice<T>>,
    current: Option<T>,
    enabled: bool,
    change: impl Fn(T) -> Message + 'a,
    description: &'a str,
) -> View<'a> {
    let selected = options
        .iter()
        .find(|option| Some(option.value) == current)
        .cloned();
    if enabled {
        tip(
            pick_list(options, selected, move |choice| change(choice.value))
                .placeholder("Select an option")
                .width(Fill)
                .padding([6, 10]),
            description,
        )
    } else {
        tip(
            container(muted(
                selected.map_or_else(|| "—".into(), |choice| choice.label),
            ))
            .padding([7, 10])
            .width(Fill)
            .style(theme::well),
            description,
        )
    }
}

/// Labelled picker stacked vertically so it fits narrow columns.
fn choice_picker<'a, T: Copy + Eq + 'a>(
    label: &'a str,
    options: Vec<Choice<T>>,
    current: Option<T>,
    enabled: bool,
    change: impl Fn(T) -> Message + 'a,
    description: &'a str,
) -> View<'a> {
    column![
        muted(label),
        picker(options, current, enabled, change, description)
    ]
    .spacing(4)
    .width(Fill)
    .into()
}

fn choices(labels: &[&str]) -> Vec<Choice<u32>> {
    labels
        .iter()
        .enumerate()
        .map(|(index, label)| Choice::new(index as u32, *label))
        .collect()
}

fn search_filter<'a>(app: &'a App, placeholder: &'a str, description: &'a str) -> View<'a> {
    tip(
        text_input(placeholder, &app.filter)
            .on_input(Message::Filter)
            .padding([7, 12]),
        description,
    )
}

fn filtered(query: &str, value: &str) -> bool {
    query.is_empty() || value.to_lowercase().contains(query)
}

fn filter_bar<'a>(app: &'a App, placeholder: &str, options: &'static [&'static str]) -> View<'a> {
    let input = tip(
        text_input(placeholder, &app.filter)
            .on_input(Message::Filter)
            .padding([7, 12]),
        "Search this list. Typing resets the results to the first page.",
    );
    if options.is_empty() {
        return input;
    }
    let mut chips = Row::new().spacing(6);
    for &option in options {
        let description = match option {
            "All" => "Show every matching entry.",
            "Win32" => "Show traditional desktop programs registered with a Windows uninstaller.",
            "MSIX" => "Show Windows packages, including Microsoft Store apps.",
            "Problems" => "Show devices with a Windows device problem code.",
            "Disabled" => "Show entries that are disabled.",
            "Inbound" => "Show rules for traffic coming into this PC.",
            "Outbound" => "Show rules for traffic leaving this PC.",
            "Ready" => "Show tasks that are ready to run when triggered.",
            "Running" => "Show entries Windows reports as running.",
            "Stopped" => "Show services that are stopped.",
            "Allowed" => "Show permissions that apps are currently allowed to use.",
            "Denied" => "Show permissions that are currently turned off.",
            "Recently Used" => "Show permissions that apps have used recently.",
            _ => "Filter the list by this status.",
        };
        chips = chips.push(tab(
            option,
            option == app.filter_kind,
            Message::FilterKind(option),
            description,
        ));
    }
    if wide(app) {
        row![container(input).width(Fill), chips]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    } else {
        column![input, chips.wrap()].spacing(8).into()
    }
}

fn paginate(app: &App, count: usize) -> (usize, View<'static>, View<'static>) {
    let pages = count.div_ceil(PAGE_SIZE).max(1);
    let page = app.page.min(pages - 1);
    let pager = || {
        row![
            muted(format!(
                "{count} result{} · Page {} of {pages}",
                if count == 1 { "" } else { "s" },
                page + 1
            )),
            Space::new().width(Fill),
            tip(
                action("‹ Previous", page.checked_sub(1).map(Message::Page)),
                "Show the previous page of results."
            ),
            tip(
                action(
                    "Next ›",
                    (page + 1 < pages).then_some(Message::Page(page + 1))
                ),
                "Show the next page of results."
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    (page * PAGE_SIZE, pager(), pager())
}

/// Compact list row container used by scannable lists.
fn list_row<'a>(content: impl Into<View<'a>>) -> View<'a> {
    container(content)
        .padding([10, 14])
        .width(Fill)
        .style(theme::card)
        .into()
}
