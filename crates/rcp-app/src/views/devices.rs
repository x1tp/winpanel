use super::*;
use crate::display_canvas::MonitorLayout;
use core_model::{
    AudioEndpoint, AudioFlow, DisplayInfo, DisplayMode, DisplayTopology, GpuPreference,
};
use iced::widget::column;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode(pub DisplayMode);

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} × {}  ·  {} Hz",
            self.0.width, self.0.height, self.0.refresh_hz
        )
    }
}

/// A titled control group inside a hero or settings card.
fn tile<'a>(title: &'a str, caption: Option<String>, body: impl Into<View<'a>>) -> View<'a> {
    well(
        column![
            column![text(title).font(SEMIBOLD), caption.map(muted)].spacing(2),
            body.into(),
        ]
        .spacing(10),
    )
}

pub fn display<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(selected) = app.selected_display() else {
        return page(vec![
            placeholder("No display information available."),
            gpu_preferences(app, data),
        ]);
    };
    let diagram = canvas(MonitorLayout {
        displays: &data.displays,
        selected: &selected.id,
        hovered: app.hovered_monitor.as_deref(),
    })
    .width(Fill)
    .height(210);
    let monitor_tip = data.displays.iter()
        .find(|monitor| Some(&monitor.id) == app.hovered_monitor.as_ref())
        .map(|monitor| format!("{} · {} × {} at {} Hz. Click to select this monitor.",
            monitor.friendly_name, monitor.width, monitor.height, monitor.refresh_hz))
        .unwrap_or_else(|| "Select a numbered monitor to review its display settings. The diagram follows the Windows desktop layout.".into());
    let monitors = Row::with_children(data.displays.iter().enumerate().map(|(index, monitor)| {
        tip(
            button(
                column![
                    text(format!(
                        "Display {}{}",
                        index + 1,
                        if monitor.is_primary { "  ★" } else { "" }
                    ))
                    .font(SEMIBOLD),
                    muted(format!(
                        "{} × {} · {} Hz",
                        monitor.width, monitor.height, monitor.refresh_hz
                    )),
                ]
                .spacing(1),
            )
            .style(theme::tile_button(monitor.id == selected.id))
            .padding([7, 14])
            .on_press(Message::SelectMonitor(monitor.id.clone())),
            format!(
                "Select {} · {} × {} at {} Hz.",
                monitor.friendly_name, monitor.width, monitor.height, monitor.refresh_hz
            ),
        )
    }))
    .spacing(8)
    .wrap();
    let arrangement = card(
        column![
            card_header(
                section(
                    "Monitor arrangement",
                    "Select a monitor to change its settings"
                ),
                pill(
                    format!(
                        "{} display{}",
                        data.displays.len(),
                        if data.displays.len() == 1 { "" } else { "s" }
                    ),
                    Tone::Neutral
                )
            ),
            container(tip_pos(
                diagram,
                monitor_tip,
                tooltip::Position::FollowCursor
            ))
            .padding(4)
            .style(theme::well),
            monitors,
        ]
        .spacing(12),
    );

    let mut modes: Vec<_> = selected.available_modes.iter().cloned().map(Mode).collect();
    modes.sort_by_key(|mode| (mode.0.width, mode.0.height, mode.0.refresh_hz));
    modes.dedup();
    let current = Mode(DisplayMode {
        width: selected.width,
        height: selected.height,
        refresh_hz: selected.refresh_hz,
    });
    let chosen = app.mode.as_ref().filter(|mode| modes.contains(mode));
    let apply = chosen.filter(|mode| **mode != current).and_then(|mode| {
        command(
            app,
            Change::Mode(selected.gdi_device_name.clone(), mode.0.clone()),
        )
    });
    let resolution = tile(
        "Resolution & refresh rate",
        Some(format!("Current · {current}")),
        row![
            tip(
                pick_list(
                    modes,
                    Some(chosen.unwrap_or(&current).clone()),
                    Message::SelectMode
                )
                .placeholder("Resolution and refresh rate")
                .width(Fill)
                .padding([6, 10]),
                "Select a supported resolution and refresh-rate combination for this monitor."
            ),
            tip(
                primary("Apply mode", apply),
                "Try this resolution and refresh rate. The previous mode returns after 15 seconds unless you keep the change."
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    let hdr = if selected.hdr_supported {
        tile(
            "HDR",
            None,
            column![
                tip(toggle(
                    "Use HDR",
                    selected.hdr_enabled,
                    app.can_change(Domain::Display),
                    move |value| {
                        Message::Change(Change::Hdr(
                            selected.adapter_luid_low,
                            selected.adapter_luid_high,
                            selected.target_id,
                            value,
                        ))
                    },
                ),
                "Switch High Dynamic Range for this display. Windows 11 24H2 and later, including 26H2, can report HDR separately from wide color gamut (WCG)."),
                row![
                    pill(
                        if selected.hdr_enabled { "Enabled" } else { "Not enabled" },
                        if selected.hdr_enabled { Tone::Success } else { Tone::Neutral }
                    ),
                    pill(
                        if selected.hdr_active { "Active" } else { "Inactive" },
                        if selected.hdr_active { Tone::Success } else { Tone::Neutral }
                    ),
                ]
                .spacing(6),
            ]
            .spacing(10),
        )
    } else {
        tile(
            "HDR",
            None,
            tip(
                muted("HDR is unavailable on this display."),
                "Windows must report HDR support for this display and connection.",
            ),
        )
    };
    let controls = vec![
        resolution,
        display_scale(app, selected),
        hdr,
        display_brightness(app, selected),
    ];
    let primary_card = hero(
        column![
            row![
                column![
                    eyebrow("Selected display"),
                    text(&selected.friendly_name).size(19).font(SEMIBOLD),
                    muted(format!(
                        "{current}   ·   Scale {}%   ·   Rotation {}°",
                        selected.dpi_scale_percent, selected.rotation_deg
                    )),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    if selected.is_primary {
                        pill("★ Primary", Tone::Accent)
                    } else {
                        pill("Extended display", Tone::Neutral)
                    },
                    "The primary display anchors the Windows desktop. Extended displays provide additional desktop space."
                ),
                (!selected.is_primary).then(|| tip(
                    primary(
                        "Set as primary",
                        command(app, Change::PrimaryDisplay(selected.gdi_device_name.clone()))
                    ),
                    "Make this monitor the primary display for the Windows desktop."
                )),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            columns(fit_columns(app, 330.0, 40.0, 2), controls, 12.0),
        ]
        .spacing(16),
    );

    let advanced = card(
        column![
            section(
                "Advanced",
                "Orientation, multi-monitor mode and color tools"
            ),
            columns(
                fit_columns(app, 330.0, 36.0, 2),
                vec![display_rotation(app, selected), topology(app)],
                12.0
            ),
            row![
                tip(action("Night Light ↗", command(app, Change::Link("ms-settings:nightlight".into()))),
                    "Open Night Light in Windows Settings to change its schedule and colour temperature."),
                tip(action("Color Management ↗", command(app, Change::Link("colorcpl.exe".into()))),
                    "Open Windows Color Management to review and assign colour profiles."),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(12),
    );
    page(vec![
        arrangement,
        primary_card,
        advanced,
        gpu_preferences(app, data),
    ])
}

fn topology(app: &App) -> View<'_> {
    let buttons = [
        (
            "Extend",
            DisplayTopology::Extend,
            "Spread the desktop across connected monitors.",
        ),
        (
            "Duplicate",
            DisplayTopology::Clone,
            "Show the same desktop on multiple monitors.",
        ),
        (
            "PC screen only",
            DisplayTopology::InternalOnly,
            "Show the desktop on the PC screen only.",
        ),
        (
            "Second screen only",
            DisplayTopology::ExternalOnly,
            "Show the desktop on the external screen only.",
        ),
    ];
    tile(
        "Multiple displays",
        Some("Choose how the desktop spans monitors".into()),
        Row::with_children(buttons.map(|(label, topology, description)| {
            tip(
                action(label, command(app, Change::Topology(topology))),
                description,
            )
        }))
        .spacing(6)
        .wrap(),
    )
}

fn display_scale<'a>(app: &'a App, display: &'a DisplayInfo) -> View<'a> {
    let to_choice = |value| Choice::new(value, format!("{value}%"));
    let choices: Vec<_> = display
        .available_scales
        .iter()
        .copied()
        .map(to_choice)
        .collect();
    if choices.is_empty() {
        return tile(
            "Scale (DPI)",
            None,
            tip(
                muted("Display scale options unavailable."),
                "Windows did not report supported DPI scales for this monitor.",
            ),
        );
    }
    let selection = app
        .display_scale
        .filter(|value| display.available_scales.contains(value))
        .unwrap_or(display.dpi_scale_percent);
    let apply = (display.dpi_change_supported && selection != display.dpi_scale_percent)
        .then(|| {
            command(
                app,
                Change::Scale(
                    display.adapter_luid_low,
                    display.adapter_luid_high,
                    display.source_id,
                    selection,
                ),
            )
        })
        .flatten();
    tile(
        "Scale (DPI)",
        Some(format!("Current · {}%", display.dpi_scale_percent)),
        row![
            tip(
                pick_list(choices, Some(to_choice(selection)), |choice| {
                    Message::DisplayScale(choice.value)
                })
                .width(Fill)
                .padding([6, 10]),
                "Choose a supported scale for text, apps, and other items on this monitor."
            ),
            tip(
                primary("Apply scale", apply),
                if display.dpi_change_supported {
                    "Set the chosen Windows scale on this monitor."
                } else {
                    "Windows does not support changing scale through this interface for this display."
                }
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

fn display_rotation<'a>(app: &'a App, display: &'a DisplayInfo) -> View<'a> {
    let values = [
        Choice::new(0, "Landscape (0°)"),
        Choice::new(90, "Portrait (90°)"),
        Choice::new(180, "Landscape flipped (180°)"),
        Choice::new(270, "Portrait flipped (270°)"),
    ];
    let rotation = app.display_rotation.unwrap_or(display.rotation_deg);
    let selected = values
        .iter()
        .find(|choice| choice.value == rotation)
        .cloned();
    let apply = (rotation != display.rotation_deg)
        .then(|| {
            command(
                app,
                Change::Rotation(display.gdi_device_name.clone(), rotation),
            )
        })
        .flatten();
    tile(
        "Orientation",
        Some(format!("Current · {}°", display.rotation_deg)),
        row![
            tip(pick_list(values, selected, |choice| Message::DisplayRotation(choice.value)).width(Fill).padding([6, 10]),
                "Choose the desktop orientation for this monitor."),
            tip(primary("Apply rotation", apply), "Try this orientation. Windows restores the previous orientation after 15 seconds unless you keep it."),
        ].spacing(8).align_y(Alignment::Center),
    )
}

fn display_brightness<'a>(app: &'a App, display: &'a DisplayInfo) -> View<'a> {
    let Some(current) = display.brightness_percent else {
        return tile(
            "Brightness",
            None,
            tip(
                muted("Monitor brightness control unavailable."),
                "The monitor and connection must expose a readable DDC/CI brightness control. Some monitors allow DDC/CI in their own settings.",
            ),
        );
    };
    let value = app.display_brightness.unwrap_or(current).min(100);
    let apply = (value != current)
        .then(|| {
            command(
                app,
                Change::Brightness(display.gdi_device_name.clone(), value),
            )
        })
        .flatten();
    tile(
        "Brightness",
        Some(format!("Monitor reports {current}%")),
        row![
            tip(slider(0..=100, value, Message::DisplayBrightness).width(Fill),
                "Adjust the target brightness between 0% and 100%. Apply commits the level to the monitor."),
            text(format!("{value}%")).font(SEMIBOLD).width(44),
            tip(primary("Apply brightness", apply), "Send the brightness level to this monitor using DDC/CI."),
        ].spacing(10).align_y(Alignment::Center),
    )
}

fn gpu_preferences<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let choices = [
        Choice::new(GpuPreference::Auto, "Auto"),
        Choice::new(GpuPreference::PowerSaving, "Power saving"),
        Choice::new(GpuPreference::HighPerformance, "High performance"),
    ];
    let selected = |preference| {
        choices
            .iter()
            .find(|choice| choice.value == preference)
            .cloned()
    };
    let path = app.gpu_path.trim();
    let save = (!path.is_empty())
        .then(|| command(app, Change::Gpu(path.into(), Some(app.gpu_draft))))
        .flatten();
    let mut body = column![
        section(
            "Per-app GPU preferences",
            "Choose which graphics processor an app uses. Restart the app to apply."
        ),
        well(
            row![
                tip(
                    text_input("Executable path", &app.gpu_path)
                        .on_input(Message::GpuPath)
                        .padding([7, 10]),
                    "Enter the full path to the app’s executable file."
                ),
                tip(
                    pick_list(choices.clone(), selected(app.gpu_draft), |choice| {
                        Message::GpuDraft(choice.value)
                    })
                    .padding([6, 10]),
                    "Select automatic GPU assignment, power saving, or high performance."
                ),
                tip(
                    primary("Add / Set", save),
                    "Save the selected GPU preference for this executable."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
    ]
    .spacing(10);
    if data.gpu_preferences.is_empty() {
        body = body.push(muted("No per-app GPU preferences saved."));
    }
    for entry in &data.gpu_preferences {
        let path = &entry.exe_path;
        body = body.push(divider()).push(row![
            text(path).width(Fill).wrapping(text::Wrapping::WordOrGlyph),
            tip(pick_list(choices.clone(), selected(entry.preference), move |choice|
                Message::Change(Change::Gpu(path.clone(), Some(choice.value)))).padding([6, 10]),
                "Set the preferred GPU for this executable. Restart the app to use the new preference."),
            tip(destructive("Remove", command(app, Change::Gpu(path.clone(), None))),
                "Remove the override and let Windows choose a GPU for this app."),
        ].spacing(8).align_y(Alignment::Center));
    }
    card(body)
}

// ── Sound ───────────────────────────────────────────────────────────────────

fn default_badges(app: &App, device: &AudioEndpoint) -> (View<'static>, View<'static>) {
    let default: View<'static> = if device.is_default {
        tip(
            pill("Default", Tone::Success),
            "Windows reports this as the default endpoint for this direction.",
        )
    } else {
        tip(
            action(
                "Set Default",
                device
                    .enabled
                    .then(|| command(app, Change::DefaultAudio(device.id.clone())))
                    .flatten(),
            ),
            "Set this endpoint for the Console and Multimedia roles. Apps with their own device choice may retain it.",
        )
    };
    let comms: View<'static> = if device.is_default_comms {
        tip(
            pill("Default Comms", Tone::Accent),
            "Windows uses this endpoint for the Communications role.",
        )
    } else {
        tip(
            action(
                "Set Comms",
                device
                    .enabled
                    .then(|| command(app, Change::DefaultComms(device.id.clone())))
                    .flatten(),
            ),
            "Set this endpoint for the Windows Communications role.",
        )
    };
    (default, comms)
}

fn enable_button(app: &App, device: &AudioEndpoint) -> View<'static> {
    let button = if device.enabled { destructive } else { subtle };
    tip(
        button(
            if device.enabled { "Disable" } else { "Enable" },
            command(
                app,
                Change::AudioEnabled(device.id.clone(), !device.enabled),
            ),
        ),
        "Change whether this sound device is available to Windows.",
    )
}

fn device_hero<'a>(app: &'a App, data: &'a Data, flow: AudioFlow, label: &'a str) -> View<'a> {
    let Some(device) = data
        .endpoints
        .iter()
        .find(|device| device.flow == flow && device.is_default)
    else {
        return column![
            eyebrow(label),
            heading(format!("No default {} device", label.to_lowercase())),
            muted("Choose a device below to make it the default."),
        ]
        .spacing(6)
        .into();
    };
    let (default, comms) = default_badges(app, device);
    column![
        row![
            column![
                eyebrow(label),
                text(&device.name)
                    .size(17)
                    .font(SEMIBOLD)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(3)
            .width(Fill),
            enable_button(app, device),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![default, comms].spacing(6).wrap(),
        device.enabled.then(|| volume(
            app,
            &device.id,
            false,
            device.volume_percent,
            device.muted,
            device.peak_level,
            true,
        )),
    ]
    .spacing(12)
    .into()
}

pub fn audio<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let heroes = matched_cards(
        app,
        device_hero(app, data, AudioFlow::Render, "Output"),
        device_hero(app, data, AudioFlow::Capture, "Input"),
        [true, true],
    );

    let mut mixer = column![section(
        "Volume mixer",
        "Adjust each app independently of the device volume"
    )]
    .spacing(10);
    if data.sessions.is_empty() {
        mixer = mixer.push(muted("No audio sessions available"));
    }
    for session in &data.sessions {
        let name = if session.display_name.is_empty() {
            format!("Process {}", session.process_id)
        } else {
            session.display_name.clone()
        };
        mixer = mixer.push(divider()).push(mixer_row(
            app,
            name,
            &session.session_id,
            session.volume_percent,
            session.muted,
            session.peak_level,
        ));
    }

    let mut others: Vec<View<'a>> = Vec::new();
    for (flow, label) in [(AudioFlow::Render, "Output"), (AudioFlow::Capture, "Input")] {
        for device in data
            .endpoints
            .iter()
            .filter(|device| device.flow == flow && !device.is_default)
        {
            let (default, comms) = default_badges(app, device);
            others.push(card(
                column![
                    row![
                        column![
                            text(&device.name)
                                .font(SEMIBOLD)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            row![
                                pill(label, Tone::Neutral),
                                (!device.enabled).then(|| tip(
                                    pill("Disabled", Tone::Danger),
                                    "Enable this endpoint to use it for sound."
                                )),
                            ]
                            .spacing(6),
                        ]
                        .spacing(4)
                        .width(Fill),
                        default,
                        comms,
                        enable_button(app, device),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .wrap(),
                    device.enabled.then(|| volume(
                        app,
                        &device.id,
                        false,
                        device.volume_percent,
                        device.muted,
                        device.peak_level,
                        false,
                    )),
                ]
                .spacing(10),
            ));
        }
    }
    let mut items = vec![heroes, card(mixer)];
    items.push(section(
        "Other & disabled devices",
        "Switch defaults or turn devices on and off",
    ));
    if others.is_empty() {
        items.push(placeholder("No other sound devices available"));
    } else {
        items.extend(others);
    }
    page(items)
}

/// Single-line mixer row: name, volume slider with a thin live level bar, mute and apply.
fn mixer_row<'a>(
    app: &'a App,
    name: String,
    id: &'a str,
    base: u32,
    muted_now: bool,
    peak: f32,
) -> View<'a> {
    let draft = app.volumes.get(&(id.to_owned(), true)).copied();
    let percent = draft.unwrap_or(base).min(100);
    let enabled = app.can_change(Domain::Audio) && app.countdown.remaining().is_none();
    let control: View<'_> = if enabled {
        slider(0..=100, percent, move |value| {
            Message::VolumeDraft(id.into(), true, value)
        })
        .on_release(Message::VolumeCommit(id.into(), true))
        .into()
    } else {
        meter(percent as f32, 0.0..=100.0, Tone::Accent).into()
    };
    let level = if peak.is_finite() {
        peak.clamp(0.0, 1.0)
    } else {
        0.0
    };
    row![
        container(tip(
            text(name)
                .font(SEMIBOLD)
                .wrapping(text::Wrapping::WordOrGlyph),
            "Control this application’s current audio session independently of the device volume."
        ))
        .width(FillPortion(2)),
        column![
            tip(
                control,
                "Adjust volume. Release the slider or select Apply to save the value."
            ),
            tip(
                meter(
                    level,
                    0.0..=1.0,
                    if level > 0.9 {
                        Tone::Warning
                    } else {
                        Tone::Success
                    }
                )
                .girth(3),
                "Live peak signal level for this audio stream."
            ),
        ]
        .spacing(4)
        .width(FillPortion(4)),
        text(format!("{percent}%")).font(SEMIBOLD).width(42),
        tip(
            toggle("Mute", muted_now, enabled, move |value| Message::Change(
                Change::Mute(id.into(), true, value)
            )),
            "Silence or restore this audio stream while retaining its volume."
        ),
        tip(
            subtle(
                "Apply",
                (enabled && draft.is_some()).then(|| Message::VolumeCommit(id.into(), true))
            ),
            "Save the volume currently shown."
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn volume<'a>(
    app: &'a App,
    id: &'a str,
    session: bool,
    base: u32,
    muted_now: bool,
    peak: f32,
    large: bool,
) -> View<'a> {
    let draft = app.volumes.get(&(id.to_owned(), session)).copied();
    let percent = draft.unwrap_or(base).min(100);
    let enabled = app.can_change(Domain::Audio) && app.countdown.remaining().is_none();
    let control: View<'_> = if enabled {
        slider(0..=100, percent, move |value| {
            Message::VolumeDraft(id.into(), session, value)
        })
        .on_release(Message::VolumeCommit(id.into(), session))
        .into()
    } else {
        meter(percent as f32, 0.0..=100.0, Tone::Accent).into()
    };
    let level = if peak.is_finite() {
        peak.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let readout = if large {
        text(format!("{percent}%"))
            .size(20)
            .font(SEMIBOLD)
            .width(56)
    } else {
        text(format!("{percent}%")).font(SEMIBOLD).width(44)
    };
    column![
        row![
            readout,
            tip(
                control,
                "Adjust volume. Release the slider or select Apply to save the value."
            ),
            tip(
                toggle("Mute", muted_now, enabled, move |value| Message::Change(
                    Change::Mute(id.into(), session, value)
                )),
                "Silence or restore this audio stream while retaining its volume."
            ),
            tip(
                subtle(
                    "Apply",
                    (enabled && draft.is_some()).then(|| Message::VolumeCommit(id.into(), session))
                ),
                "Save the volume currently shown."
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        row![
            muted("Level").width(if large { 56 } else { 44 }),
            tip(
                meter(
                    level,
                    0.0..=1.0,
                    if level > 0.9 {
                        Tone::Warning
                    } else {
                        Tone::Success
                    }
                )
                .girth(if large { 6 } else { 4 }),
                "Live peak signal level for this audio stream."
            )
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(6)
    .into()
}
