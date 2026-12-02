use super::*;
use crate::app::BehaviorTab;
use core_model::{ClipboardSnapState, rpc::AdminCommand};
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let tabs = [
        (
            BehaviorTab::Gaming,
            "Gaming",
            "Configure gaming performance and capture.",
        ),
        (
            BehaviorTab::Notifications,
            "Notifications & Focus",
            "Manage alerts, Do Not Disturb and notifications by app.",
        ),
        (
            BehaviorTab::Clipboard,
            "Clipboard & Snap",
            "Configure clipboard history and window switching.",
        ),
        (
            BehaviorTab::Developer,
            "Developer & Features",
            "Review developer options and optional Windows components.",
        ),
    ];
    let tabs = segmented(
        tabs.into_iter()
            .map(|(key, label, description)| {
                (
                    label,
                    app.behavior_tab == key,
                    Message::BehaviorTab(key),
                    description,
                )
            })
            .collect(),
    );
    let content = match (app.behavior_tab, data) {
        (BehaviorTab::Gaming, Some(data)) => gaming(app, data),
        (BehaviorTab::Notifications, Some(data)) => notifications(app, data),
        (BehaviorTab::Clipboard, Some(data)) => clipboard(app, data),
        (BehaviorTab::Developer, Some(data)) => developer(app, data),
        (_, None) if app.loading() => placeholder("Reading Windows settings…"),
        (_, None) => placeholder("Settings unavailable. Select Refresh to try again."),
    };
    page(vec![tabs, content])
}

/// Card with a title, caption and a trailing switch.
fn switch_card<'a>(
    title: &'a str,
    caption: &'a str,
    value: bool,
    enabled: bool,
    change: impl Fn(bool) -> Message + 'a,
    description: &'a str,
    footer: Option<View<'a>>,
) -> View<'a> {
    card(
        column![
            setting_row(
                title,
                Some(caption.to_owned()),
                tip(
                    toggler(value).on_toggle_maybe(enabled.then_some(change)),
                    description
                ),
            ),
            footer,
        ]
        .spacing(10),
    )
}

fn gaming<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(s) = &data.gaming else {
        return placeholder("Gaming settings unavailable.");
    };
    let enabled = app.can_change(Domain::Behavior);
    let cards = vec![
        switch_card(
            "Game Mode",
            "Prioritize the game you are playing",
            s.game_mode_enabled,
            enabled,
            |value| {
                Message::Change(Change::Gaming(
                    value,
                    s.game_bar_enabled,
                    s.game_dvr_enabled,
                ))
            },
            "Optimize Windows while a game is running.",
            None,
        ),
        switch_card(
            "Xbox Game Bar",
            "Overlay for capture, widgets and chat",
            s.game_bar_enabled,
            enabled,
            |value| {
                Message::Change(Change::Gaming(
                    s.game_mode_enabled,
                    value,
                    s.game_dvr_enabled,
                ))
            },
            "Control access to the Xbox Game Bar overlay.",
            None,
        ),
        switch_card(
            "Background Capture (Game DVR)",
            "Record recent gameplay in the background",
            s.game_dvr_enabled,
            enabled,
            |value| {
                Message::Change(Change::Gaming(
                    s.game_mode_enabled,
                    s.game_bar_enabled,
                    value,
                ))
            },
            "Allow Windows to record recent gameplay in the background.",
            None,
        ),
        switch_card(
            "Hardware-Accelerated GPU Scheduling",
            "Lets the GPU manage its own memory · Admin",
            s.hags_enabled,
            enabled,
            |enabled| Message::Change(Change::Admin(AdminCommand::SetHagsEnabled { enabled })),
            "Change GPU scheduling with administrator approval. Restart Windows to apply.",
            Some(
                row![pill(
                    "Restart required after changing GPU scheduling.",
                    Tone::Warning
                )]
                .into(),
            ),
        ),
    ];
    columns(fit_columns(app, 300.0, 0.0, 2), cards, GAP)
}

fn notifications<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(s) = &data.notifications else {
        return placeholder("Notification settings unavailable.");
    };
    let enabled = app.can_change(Domain::Behavior);
    let global = hero(
        column![
            row![
                column![
                    eyebrow("Notifications"),
                    text(if s.do_not_disturb {
                        "Do Not Disturb is on"
                    } else if s.toast_enabled {
                        "Notifications are on"
                    } else {
                        "Notifications are off"
                    })
                    .size(19)
                    .font(SEMIBOLD),
                ]
                .spacing(3)
                .width(Fill),
                pill(
                    if s.do_not_disturb { "Focus" } else { "Normal" },
                    if s.do_not_disturb {
                        Tone::Warning
                    } else {
                        Tone::Success
                    }
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            columns(
                fit_columns(app, 200.0, 40.0, 3),
                vec![
                    tip(
                        toggle("Global Notifications", s.toast_enabled, enabled, |v| {
                            Message::Change(Change::Notifications(
                                v,
                                s.lock_screen_notifications,
                                s.do_not_disturb,
                            ))
                        }),
                        "Allow Windows to show notification banners."
                    ),
                    tip(
                        toggle("Do Not Disturb", s.do_not_disturb, enabled, |v| {
                            Message::Change(Change::Notifications(
                                s.toast_enabled,
                                s.lock_screen_notifications,
                                v,
                            ))
                        }),
                        "Quiet notification banners while Do Not Disturb is on."
                    ),
                    tip(
                        toggle(
                            "Lock Screen Notifications",
                            s.lock_screen_notifications,
                            enabled,
                            |v| Message::Change(Change::Notifications(
                                s.toast_enabled,
                                v,
                                s.do_not_disturb
                            ))
                        ),
                        "Show notifications while the PC is locked."
                    ),
                ],
                12.0
            ),
        ]
        .spacing(14),
    );
    let query = app.filter.trim().to_lowercase();
    let mut matches = s
        .apps
        .iter()
        .filter(|item| filtered(&query, &item.label) || filtered(&query, &item.app_id))
        .peekable();
    let list: View<'a> = if matches.peek().is_none() {
        muted("No matching notification senders.").into()
    } else {
        let toggles = matches
            .map(|item| {
                let label = if item.label.is_empty() {
                    &item.app_id
                } else {
                    &item.label
                };
                well(tip(
                    toggle(label, item.enabled, enabled, |value| {
                        Message::Change(Change::AppNotifications(item.app_id.clone(), value))
                    }),
                    "Allow notifications from this app.",
                ))
            })
            .collect();
        columns(fit_columns(app, 280.0, 36.0, 2), toggles, 8.0)
    };
    page(vec![
        global,
        card(
            column![
                section("App notifications", "Choose which apps can notify you"),
                search_filter(
                    app,
                    "Search apps",
                    "Find Windows notification senders by name or app ID."
                ),
                list,
            ]
            .spacing(12),
        ),
    ])
}

fn clipboard<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(s) = &data.clipboard_snap else {
        return placeholder("Clipboard and Snap settings unavailable.");
    };
    let enabled = app.can_change(Domain::Behavior);
    let update = move |edit: fn(&mut ClipboardSnapState, bool), value| {
        let mut next = s.clone();
        edit(&mut next, value);
        Message::Change(Change::ClipboardSnap(next))
    };
    let clipboard = hero(
        column![
            eyebrow("Clipboard"),
            text(if s.clipboard_history_enabled {
                "History is on"
            } else {
                "History is off"
            })
            .size(19)
            .font(SEMIBOLD),
            muted("Press Windows + V to paste from recent items."),
            tip(
                toggle(
                    "Clipboard History (Win+V)",
                    s.clipboard_history_enabled,
                    enabled,
                    move |value| update(|s, v| s.clipboard_history_enabled = v, value)
                ),
                "Keep recent clipboard items available through Windows+V."
            ),
            row![tip(
                action("Clear Clipboard", command(app, Change::ClearClipboard)),
                "Remove the current clipboard contents."
            )],
        ]
        .spacing(10),
    );
    let snap = card(
        column![
            section("Window layout and switching", "Snap and Alt+Tab behavior"),
            tip(
                toggle(
                    "Snap Windows",
                    s.snap_windows_enabled,
                    enabled,
                    move |value| update(|s, v| s.snap_windows_enabled = v, value)
                ),
                "Arrange windows by snapping them to screen edges."
            ),
            tip(
                toggle(
                    "Snap Assist",
                    s.snap_assist_enabled,
                    enabled,
                    move |value| update(|s, v| s.snap_assist_enabled = v, value)
                ),
                "Suggest other windows to fill space after snapping."
            ),
            tip(
                toggle(
                    "Snap Layouts Flyout",
                    s.snap_layouts_flyout,
                    enabled,
                    move |value| update(|s, v| s.snap_layouts_flyout = v, value)
                ),
                "Show layout choices when hovering over a window’s maximize button."
            ),
            choice_picker(
                "Alt+Tab Browser Tabs",
                choices(&[
                    "All tabs",
                    "5 most recent",
                    "3 most recent",
                    "Don't show tabs"
                ]),
                Some(s.alt_tab_browser_tabs),
                enabled,
                |value| Message::Change(Change::ClipboardSnap(ClipboardSnapState {
                    alt_tab_browser_tabs: value,
                    ..s.clone()
                })),
                "Choose how many supported browser tabs appear in Alt+Tab."
            ),
        ]
        .spacing(12),
    );
    split(app, clipboard, snap)
}

fn developer<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(s) = &data.developer else {
        return placeholder("Developer settings unavailable.");
    };
    let enabled = app.can_change(Domain::Behavior);
    let options = card(
        column![
            card_header(
                section("Developer options", "Tools for building and testing apps"),
                pill("Admin", Tone::Warning)
            ),
            columns(
                fit_columns(app, 260.0, 36.0, 3),
                vec![
                    well(tip(
                        toggle(
                            "Developer Mode [Admin]",
                            s.developer_mode,
                            enabled,
                            |value| developer_change(Some(value), None, None)
                        ),
                        "Allow Windows developer mode with administrator approval."
                    )),
                    well(tip(
                        toggle(
                            "Win32 Long Paths (>260 chars) [Admin]",
                            s.long_paths_enabled,
                            enabled,
                            |value| developer_change(None, Some(value), None)
                        ),
                        "Allow longer paths in compatible Win32 applications."
                    )),
                    well(choice_picker(
                        "Sudo for Windows [Admin]",
                        choices(&["Disabled", "New window", "Disable input", "Inline"]),
                        Some(s.sudo_mode),
                        enabled,
                        |value| developer_change(None, None, Some(value)),
                        "Choose how sudo runs elevated console commands on supported Windows versions."
                    )),
                ],
                10.0
            ),
        ]
        .spacing(12),
    );
    let query = app.filter.trim().to_lowercase();
    let mut features = column![
        card_header(
            section(
                "Windows Optional Features",
                "Installed state of optional components"
            ),
            windows_link(
                app,
                "Open Windows Features ↗",
                "OptionalFeatures.exe",
                "Open Windows Features to install or remove components."
            ),
        ),
        search_filter(
            app,
            "Search optional features",
            "Filter by display name or Windows feature name."
        ),
    ]
    .spacing(10);
    let mut matches = s
        .optional_features
        .iter()
        .filter(|feature| filtered(&query, &feature.name) || filtered(&query, &feature.caption))
        .peekable();
    if matches.peek().is_none() {
        features = features.push(muted("No matching optional features."));
    }
    for feature in matches {
        features = features.push(divider()).push(
            row![
                column![
                    text(if feature.caption.is_empty() {
                        &feature.name
                    } else {
                        &feature.caption
                    }),
                    (!feature.caption.is_empty()).then(|| muted(&feature.name))
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    if feature.enabled {
                        pill("Enabled", Tone::Success)
                    } else {
                        pill("Disabled", Tone::Neutral)
                    },
                    "Current Windows optional feature state."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    page(vec![options, card(features)])
}

fn developer_change(
    developer_mode: Option<bool>,
    long_paths: Option<bool>,
    sudo_mode: Option<u32>,
) -> Message {
    Message::Change(Change::Admin(AdminCommand::SetDeveloperOptions {
        developer_mode,
        long_paths,
        sudo_mode,
    }))
}
