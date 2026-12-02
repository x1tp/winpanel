use super::*;
use crate::app::{DeadzoneField, DevicesTab, FirewallDraft, FirewallTab, firewall_selector};
use core_model::{
    GameControllerInfo, InputSettings, WindowsUpdateItem, apply_radial_deadzone,
    apply_trigger_deadzone,
    rpc::{AdminCommand, AdminEvent},
};
use iced::widget::column;

pub fn devices<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let tabs = [
        (
            DevicesTab::Bluetooth,
            "Bluetooth",
            "Control the Bluetooth radio and review paired devices.",
        ),
        (
            DevicesTab::Input,
            "Mouse & Touchpad",
            "Adjust Windows pointer, wheel and key-repeat settings.",
        ),
        (
            DevicesTab::Printers,
            "Printers",
            "Inspect installed print queues and choose the default printer.",
        ),
        (
            DevicesTab::Controllers,
            "Game Controllers",
            "See live stick, trigger, and button input from connected controllers.",
        ),
        (
            DevicesTab::Manager,
            "Device Manager",
            "Inspect Plug and Play devices and their Windows status.",
        ),
    ];
    let tabs = segmented(
        tabs.into_iter()
            .map(|(value, label, description)| {
                (
                    label,
                    value == app.devices_tab,
                    Message::DevicesTab(value),
                    description,
                )
            })
            .collect(),
    );
    let content = if app.loading() && app.data(Domain::Devices).is_none() {
        placeholder("Reading Windows settings…")
    } else {
        match app.devices_tab {
            DevicesTab::Bluetooth => bluetooth::view(app, data),
            DevicesTab::Manager => device_manager(app, data),
            DevicesTab::Input => input(app, data),
            DevicesTab::Printers => printers(app, data),
            DevicesTab::Controllers => controllers(app, data),
        }
    };
    page(vec![tabs, content])
}

fn controllers<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let intro = card(
        row![
            column![
                heading("Preview Deadzone & Drift Tester"),
                muted("Windows has no global OS-wide XInput deadzone. Games apply their own settings. Copy the recommended values into your game, or open joy.cpl for legacy DirectInput calibration."),
            ]
            .spacing(4)
            .width(Fill),
            tip(
                action(
                    "Open joy.cpl ↗",
                    command(app, Change::Link("joy.cpl".into()))
                ),
                "Open the Windows Game Controllers control panel."
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    let controllers = match &app.live_controllers {
        Some(Ok(controllers)) => controllers.as_slice(),
        Some(Err(error)) => {
            return page(vec![
                intro,
                placeholder(format!("Controller input unavailable · {error}")),
            ]);
        }
        None => data.controllers.as_slice(),
    };
    let mut items = vec![intro];
    let mut connected = controllers
        .iter()
        .filter(|controller| controller.connected)
        .peekable();
    if connected.peek().is_none() {
        items.push(placeholder("No game controllers connected. Connect a USB or Bluetooth controller to see its live input."));
    }
    for controller in connected {
        let buttons: View<'_> = if controller.pressed_buttons.is_empty() {
            muted("No buttons pressed").into()
        } else {
            Row::with_children(controller.pressed_buttons.iter().map(|button| {
                tip(
                    badge(button),
                    "This controller button is currently pressed.",
                )
            }))
            .spacing(6)
            .wrap()
            .into()
        };
        items.push(card(
            column![
                row![
                    column![
                        heading(&controller.name),
                        row![
                            tip(
                                pill(
                                    if controller.xinput_index.is_some() {
                                        "XInput Gamepad"
                                    } else {
                                        "HID / DirectInput"
                                    },
                                    Tone::Accent
                                ),
                                &controller.kind
                            ),
                            tip(
                                pill(format!("Slot {}", controller.slot), Tone::Neutral),
                                "Controller slot reported by Windows."
                            ),
                            controller.battery_level.as_ref().map(|level| tip(
                                pill(format!("Battery · {level}"), Tone::Success),
                                "Battery level reported by the controller."
                            )),
                        ]
                        .spacing(6)
                        .wrap(),
                    ]
                    .spacing(6)
                    .width(Fill),
                    controller.xinput_index.map(|index| tip(
                        action("Test Rumble", command(app, Change::TestRumble(index))),
                        "Briefly run the vibration motors on this XInput controller."
                    )),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                stick_tester(app, controller),
                row![
                    eyebrow("Buttons"),
                    controller
                        .pov_degrees
                        .map(|degrees| pill(format!("POV · {degrees}°"), Tone::Neutral)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                buttons,
            ]
            .spacing(14),
        ));
    }
    page(items)
}

fn stick_tester<'a>(app: &'a App, controller: &'a GameControllerInfo) -> View<'a> {
    let config = app.deadzone(&controller.id);
    let stick = |label, raw: (f32, f32), inner, outer| {
        let filtered = apply_radial_deadzone(raw.0, raw.1, inner, outer);
        well(
            column![
                text(label).font(SEMIBOLD),
                tip(
                    canvas(crate::controller_canvas::Stick { raw, inner, outer }).width(Fill).height(170),
                    "Hollow dot shows raw input. Filled dot shows filtered output. The inner ring marks the deadzone and the outer colored ring marks full output.",
                ),
                row![
                    muted(format!("Raw {:+.2}, {:+.2}", raw.0, raw.1)).width(Fill),
                    muted(format!("Filtered {:+.2}, {:+.2}", filtered.0, filtered.1)),
                ]
                .spacing(8),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
    };
    let slider_view = |label, field, range, value: f32, description| {
        let percent = (value * 100.0).round() as u8;
        row![
            text(label).width(130),
            tip(
                slider(range, percent, move |percent| Message::DeadzoneDraft(
                    controller.id.clone(),
                    field,
                    percent
                ))
                .on_release(Message::SaveDeadzones),
                description,
            ),
            text(format!("{percent}%")).font(SEMIBOLD).width(44),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    };
    let drift = app.drift.get(&controller.id).map(|sample| {
        let left = sample.peak_left_drift * 100.0;
        let right = sample.peak_right_drift * 100.0;
        let state = if sample.is_sampling() { "Sampling · " } else { "" };
        format!("{state}Peak drift: left {left:.1}%, right {right:.1}% · Recommended deadzone: left {:.1}%, right {:.1}%",
            (left + 2.0).min(100.0), (right + 2.0).min(100.0))
    }).unwrap_or_else(|| "Release both sticks and select Reset drift to measure resting input.".into());
    let triggers = |title, raw| {
        column![
            text(title).font(SEMIBOLD),
            controller_axis("Raw", 0.0..=1.0, raw, "Raw trigger travel."),
            controller_axis(
                "Output",
                0.0..=1.0,
                apply_trigger_deadzone(raw, config.trigger_threshold),
                "Trigger output after applying the configured threshold."
            ),
        ]
        .width(Fill)
        .spacing(6)
        .into()
    };
    column![
        columns(
            2,
            vec![
                stick(
                    "Left Stick",
                    (controller.left_x, controller.left_y),
                    config.left_inner,
                    config.left_outer
                ),
                stick(
                    "Right Stick",
                    (controller.right_x, controller.right_y),
                    config.right_inner,
                    config.right_outer
                ),
            ],
            12.0
        ),
        muted("Hollow dot · Raw input    Filled dot · Filtered output"),
        columns(
            2,
            vec![
                triggers("Left trigger", controller.left_trigger),
                triggers("Right trigger", controller.right_trigger)
            ],
            16.0
        ),
        well(
            column![
                row![
                    column![text("Drift tester").font(SEMIBOLD), muted(drift)]
                        .spacing(2)
                        .width(Fill),
                    tip(action("Reset drift", Some(Message::ResetDrift(controller.id.clone()))),
                        "Clear both peaks and measure for two seconds. Leave both sticks untouched during sampling."),
                ].spacing(10).align_y(Alignment::Center),
            ]
            .spacing(8)
        ),
        well(
            column![
                text("Deadzone tuning").font(SEMIBOLD),
                columns(
                    fit_columns(app, 330.0, 60.0, 2),
                    vec![
                        slider_view("Left inner", DeadzoneField::Left, 0..=45, config.left_inner, "Set the left stick's inner deadzone."),
                        slider_view("Right inner", DeadzoneField::Right, 0..=45, config.right_inner, "Set the right stick's inner deadzone."),
                        slider_view("Outer ceiling", DeadzoneField::Outer, 60..=100, config.left_outer, "Set where both sticks reach full output."),
                        slider_view("Trigger threshold", DeadzoneField::Trigger, 0..=45, config.trigger_threshold, "Set how far either trigger must move before producing output."),
                    ],
                    10.0
                ),
            ]
            .spacing(10)
        ),
    ].spacing(12).into()
}

fn controller_axis(
    label: &'static str,
    range: std::ops::RangeInclusive<f32>,
    value: f32,
    description: &'static str,
) -> View<'static> {
    row![
        muted(label).width(50),
        tip(meter(value, range, Tone::Accent), description),
        muted(format!("{value:.2}")).width(40),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

fn device_manager<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let items: Vec<_> = data
        .devices
        .iter()
        .filter(|item| {
            let visible = match app.filter_kind {
                "Problems" => item.has_problem,
                "Disabled" => !item.enabled,
                _ => true,
            };
            visible
                && [
                    &item.name,
                    &item.class_name,
                    &item.manufacturer,
                    &item.instance_id,
                ]
                .into_iter()
                .any(|field| filtered(&query, field))
        })
        .collect();
    let (offset, pager, bottom) = paginate(app, items.len());
    let mut body = vec![
        filter_bar(app, "Search devices", &["All", "Problems", "Disabled"]),
        pager,
    ];
    for item in items.into_iter().skip(offset).take(PAGE_SIZE) {
        let status = if item.has_problem {
            format!("{} · Code {}", item.status_text, item.problem_code)
        } else {
            item.status_text.clone()
        };
        let tone = if item.has_problem {
            Tone::Danger
        } else if !item.enabled {
            Tone::Warning
        } else {
            Tone::Success
        };
        let change = (!item.is_critical)
            .then(|| {
                command(
                    app,
                    Change::Admin(AdminCommand::SetDeviceEnabled {
                        instance_id: item.instance_id.clone(),
                        enabled: !item.enabled,
                    }),
                )
            })
            .flatten();
        body.push(list_row(row![
            column![
                tip(text(&item.name).font(SEMIBOLD), &item.instance_id),
                muted(format!("{} · {}", item.class_name, item.manufacturer)),
            ].spacing(2).width(Fill),
            tip(pill(status, tone), "Device status reported by Windows Plug and Play."),
            item.is_critical.then(|| tip(pill("Critical", Tone::Warning), "This device is protected because changing its state can affect core Windows functions.")),
            tip((if item.enabled { destructive } else { subtle })(if item.enabled { "Disable [Admin]" } else { "Enable [Admin]" }, change),
                if item.is_critical { "This device is protected from changes." }
                else { "Change the device’s Plug and Play state. Windows requires administrator approval." })
        ].spacing(8).align_y(Alignment::Center)));
    }
    body.push(bottom);
    Column::with_children(body).spacing(8).into()
}

fn input<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(current) = &data.input else {
        return placeholder("Mouse and keyboard settings unavailable");
    };
    let settings = app.input_draft.as_ref().unwrap_or(current);
    let enabled = app.can_change(Domain::Devices);
    let mouse = card(
        column![
            section("Mouse & Touchpad", "Pointer, scrolling and touch gestures"),
            input_slider(
                settings,
                "Mouse speed",
                1..=20,
                settings.mouse_speed,
                enabled,
                "Adjust how far the pointer moves for a given mouse movement.",
                |s, v| s.mouse_speed = v
            ),
            tip(
                toggle(
                    "Enhance pointer precision",
                    settings.mouse_enhance_precision,
                    enabled,
                    move |value| {
                        let mut draft = settings.clone();
                        draft.mouse_enhance_precision = value;
                        Message::InputDraft(draft)
                    }
                ),
                "Apply pointer acceleration based on how quickly you move the mouse."
            ),
            input_slider(
                settings,
                "Scroll wheel lines",
                1..=12,
                settings.wheel_scroll_lines,
                enabled,
                "Set how many lines scroll per wheel notch.",
                |s, v| s.wheel_scroll_lines = v
            ),
            divider(),
            input_toggle(
                settings,
                "Touchpad tap-to-click",
                settings.touchpad_tap_to_click,
                enabled,
                "Tap the touchpad to click.",
                |s, v| s.touchpad_tap_to_click = v
            ),
            input_toggle(
                settings,
                "Touchpad natural scroll",
                settings.touchpad_natural_scroll,
                enabled,
                "Move content in the same direction as your fingers.",
                |s, v| s.touchpad_natural_scroll = v
            ),
        ]
        .spacing(14),
    );
    let keyboard = card(column![
        section("Keyboard & AutoPlay", "Key repeat and removable media"),
        input_slider(settings, "Keyboard repeat delay", 0..=3, settings.keyboard_delay, enabled,
            "Set how long a key must be held before it repeats. 0 is shortest and 3 is longest.", |s, v| s.keyboard_delay = v),
        input_slider(settings, "Keyboard repeat speed", 0..=31, settings.keyboard_speed, enabled,
            "Set how quickly a held key repeats. 0 is slowest and 31 is fastest.", |s, v| s.keyboard_speed = v),
        divider(),
        input_toggle(settings, "AutoPlay", settings.autoplay_enabled, enabled,
            "Allow Windows AutoPlay for inserted media and removable devices.", |s, v| s.autoplay_enabled = v),
    ].spacing(14));
    let dirty = settings != current;
    page(vec![
        split(app, mouse, keyboard),
        apply_bar(
            dirty,
            tip(
                primary(
                    "Apply input settings",
                    dirty
                        .then(|| command(app, Change::Input(settings.clone())))
                        .flatten(),
                ),
                "Apply these values in Windows and record the previous settings in Undo History.",
            ),
        ),
    ])
}

/// Sticky-style apply bar shown under draft-based forms.
pub(super) fn apply_bar<'a>(dirty: bool, button: View<'a>) -> View<'a> {
    let message = if dirty {
        "You have unsaved changes."
    } else {
        "No pending changes."
    };
    let content = row![
        text(message).width(Fill).style(if dirty {
            theme::muted_text
        } else {
            theme::faint_text
        }),
        button,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if dirty {
        banner(Tone::Accent, content)
    } else {
        well(content)
    }
}

fn input_toggle<'a>(
    settings: &'a InputSettings,
    label: &'a str,
    value: bool,
    enabled: bool,
    description: &'a str,
    edit: fn(&mut InputSettings, bool),
) -> View<'a> {
    tip(
        toggle(label, value, enabled, move |value| {
            let mut draft = settings.clone();
            edit(&mut draft, value);
            Message::InputDraft(draft)
        }),
        description,
    )
}

fn input_slider<'a>(
    settings: &'a InputSettings,
    label: &'static str,
    range: std::ops::RangeInclusive<u32>,
    value: u32,
    enabled: bool,
    description: &'static str,
    set: fn(&mut InputSettings, u32),
) -> View<'a> {
    let displayed = value.clamp(*range.start(), *range.end());
    let control: View<'_> = if enabled {
        slider(range, displayed, move |value| {
            let mut draft = settings.clone();
            set(&mut draft, value);
            Message::InputDraft(draft)
        })
        .into()
    } else {
        meter(
            displayed as f32,
            *range.start() as f32..=*range.end() as f32,
            Tone::Accent,
        )
        .into()
    };
    let value_label = if label == "Scroll wheel lines" && value == u32::MAX {
        "One screen at a time".into()
    } else {
        value.to_string()
    };
    column![
        row![text(label).width(Fill), text(value_label).font(SEMIBOLD)].spacing(8),
        tip(control, description)
    ]
    .spacing(6)
    .into()
}

fn printers<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    if data.printers.is_empty() {
        return placeholder("No printers available");
    }
    let (offset, pager, bottom) = paginate(app, data.printers.len());
    let mut body = vec![pager];
    for printer in data.printers.iter().skip(offset).take(PAGE_SIZE) {
        body.push(list_row(
            row![
                column![
                    text(&printer.name).font(SEMIBOLD),
                    muted(format!(
                        "Driver {} · Port {}",
                        printer.driver_name, printer.port_name
                    )),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    pill(format!("{} jobs", printer.jobs), Tone::Neutral),
                    "Jobs currently in this printer’s queue."
                ),
                tip(
                    pill(&printer.status, status_tone(&printer.status)),
                    "Status reported by the Windows print spooler."
                ),
                if printer.is_default {
                    tip(
                        pill("Default", Tone::Accent),
                        "Windows currently uses this printer by default.",
                    )
                } else {
                    tip(
                        action(
                            "Set default",
                            command(app, Change::DefaultPrinter(printer.name.clone())),
                        ),
                        "Choose this printer for print dialogs that use the Windows default.",
                    )
                },
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ));
    }
    body.push(bottom);
    Column::with_children(body).spacing(8).into()
}

pub fn firewall_tasks<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let tabs = segmented(vec![
        (
            "Firewall",
            app.firewall_tab == FirewallTab::Firewall,
            Message::FirewallTab(FirewallTab::Firewall),
            "Review network profiles and inspect traffic rules.",
        ),
        (
            "Scheduled tasks",
            app.firewall_tab == FirewallTab::Tasks,
            Message::FirewallTab(FirewallTab::Tasks),
            "Review tasks and control whether they can run on their triggers.",
        ),
        (
            "Diagnostics & Hosts",
            app.firewall_tab == FirewallTab::Diagnostics,
            Message::FirewallTab(FirewallTab::Diagnostics),
            "Inspect indexing, Remote Desktop, the hosts file and recent system errors.",
        ),
    ]);
    let content = if app.loading() && app.data(Domain::FirewallTasks).is_none() {
        placeholder("Reading Windows settings…")
    } else {
        match app.firewall_tab {
            FirewallTab::Firewall => firewall(app, data),
            FirewallTab::Tasks => tasks(app, data),
            FirewallTab::Diagnostics => diagnostics::view(app, data),
        }
    };
    page(vec![tabs, content])
}

fn firewall<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let enabled = app.can_change(Domain::FirewallTasks);
    let mut items: Vec<View<'a>> = Vec::new();
    if let Some(selector) = &app.pending_firewall_delete {
        items.push(banner(
            Tone::Danger,
            column![
                text("Delete firewall rule?").font(SEMIBOLD),
                text(&selector.name),
                muted(format!(
                    "{} · {} · Ports {} · {}",
                    selector.direction,
                    shown(&selector.protocol),
                    shown(&selector.local_ports),
                    if selector.application.is_empty() {
                        "Any application"
                    } else {
                        &selector.application
                    }
                )),
                muted("Windows will remove this rule from its firewall policy."),
                row![
                    tip(
                        danger(
                            "Confirm delete [Admin]",
                            enabled.then_some(Message::ConfirmFirewallDelete)
                        ),
                        "Permanently remove the named rule after Windows administrator approval."
                    ),
                    tip(
                        action("Cancel", Some(Message::CancelFirewallDelete)),
                        "Keep the firewall rule and close this confirmation."
                    ),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(6),
        ));
    }
    items.push(card_header(
        heading("Firewall profiles"),
        pill("Admin", Tone::Warning),
    ));
    if data.firewall_profiles.is_empty() {
        items.push(placeholder("Firewall profiles unavailable"));
    } else {
        let profiles = data.firewall_profiles.iter().map(|profile| {
            card(column![
                row![
                    text(&profile.name).size(15).font(SEMIBOLD).width(Fill),
                    tip(toggler(profile.enabled).on_toggle_maybe(enabled.then_some(move |enabled|
                        Message::Change(Change::Admin(AdminCommand::SetFirewallProfileEnabled {
                            profile: profile.profile_id.clone(),
                            enabled,
                        }))
                    )), "Turn Windows Firewall on or off for this profile. Windows requires administrator approval."),
                ].spacing(8).align_y(Alignment::Center),
                tip(pill(if profile.enabled { "On" } else { "Off" }, if profile.enabled { Tone::Success } else { Tone::Danger }),
                    "Whether Windows Firewall is enabled for this network profile."),
                tip(column![
                    muted(format!("Inbound · {}", if profile.default_inbound_block { "Block" } else { "Allow" })),
                    muted(format!("Outbound · {}", if profile.default_outbound_allow { "Allow" } else { "Block" })),
                ].spacing(1), "Default policy for traffic that does not match an applicable rule."),
            ].spacing(8))
        }).collect();
        items.push(columns(fit_columns(app, 160.0, 0.0, 3), profiles, 12.0));
    }
    let query = app.filter.trim().to_lowercase();
    let rules: Vec<_> = data
        .firewall_rules
        .iter()
        .filter(|rule| {
            (app.filter_kind == "All" || rule.direction.eq_ignore_ascii_case(app.filter_kind))
                && [&rule.name, &rule.application, &rule.protocol]
                    .into_iter()
                    .any(|field| filtered(&query, field))
        })
        .collect();
    let (offset, pager, bottom) = paginate(app, rules.len());
    items.push(card_header(
        section(
            "Firewall rules",
            "Toggle or remove rules. Changes require administrator approval.",
        ),
        tip(
            if app.firewall_create_open {
                action("Hide new rule", Some(Message::ToggleFirewallCreate))
            } else {
                primary("＋ New rule", Some(Message::ToggleFirewallCreate))
            },
            "Show or hide the form for creating a firewall rule.",
        ),
    ));
    if app.firewall_create_open {
        items.push(create_firewall_rule(app, enabled));
    }
    items.push(filter_bar(
        app,
        "Search firewall rules",
        &["All", "Inbound", "Outbound"],
    ));
    let mut list = vec![pager];
    for rule in rules.into_iter().skip(offset).take(PAGE_SIZE) {
        let allow = rule.action.eq_ignore_ascii_case("Allow");
        list.push(list_row(
            column![
                row![
                    text(&rule.name).font(SEMIBOLD).width(Fill),
                    tip(
                        row![
                            pill(&rule.direction, Tone::Neutral),
                            pill(
                                &rule.action,
                                if allow { Tone::Success } else { Tone::Danger }
                            ),
                        ]
                        .spacing(4),
                        "Direction and action for traffic matching this rule."
                    ),
                    tip(
                        toggler(rule.enabled).on_toggle_maybe(enabled.then_some(move |enabled| {
                            Message::Change(Change::Admin(AdminCommand::SetFirewallRuleEnabled {
                                selector: firewall_selector(rule),
                                enabled,
                            }))
                        })),
                        "Enable or disable this rule after Windows administrator approval."
                    ),
                    tip(
                        destructive(
                            "Delete [Admin]",
                            enabled
                                .then(|| Message::RequestFirewallDelete(firewall_selector(rule)))
                        ),
                        "Review and confirm removal of this firewall rule."
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                muted(format!(
                    "{}{} · {}",
                    shown(&rule.protocol),
                    if rule.local_ports.is_empty() {
                        String::new()
                    } else {
                        format!(" · Ports {}", rule.local_ports)
                    },
                    if rule.application.is_empty() {
                        "Any application"
                    } else {
                        &rule.application
                    }
                ))
                .wrapping(text::Wrapping::WordOrGlyph),
                (!rule.description.is_empty()).then(|| muted(&rule.description)),
            ]
            .spacing(3),
        ));
    }
    list.push(bottom);
    items.push(Column::with_children(list).spacing(8).into());
    page(items)
}

fn create_firewall_rule(app: &App, enabled: bool) -> View<'_> {
    let draft = &app.firewall_draft;
    let command = draft.command();
    let apply = (enabled && !draft.name.trim().is_empty())
        .then_some(Message::Change(Change::Admin(command)));
    let update = |edit: fn(&mut FirewallDraft, String)| {
        move |value| {
            let mut next = draft.clone();
            edit(&mut next, value);
            Message::FirewallDraft(next)
        }
    };
    let pickers = vec![
        column![
            muted("Direction"),
            tip(
                pick_list(["Inbound", "Outbound"], Some(draft.direction), |value| {
                    Message::FirewallDraft(FirewallDraft {
                        direction: value,
                        ..draft.clone()
                    })
                })
                .width(Fill)
                .padding([6, 10]),
                "Choose whether the rule applies to incoming or outgoing traffic."
            )
        ]
        .spacing(4)
        .into(),
        column![
            muted("Action"),
            tip(
                pick_list(["Allow", "Block"], Some(draft.action), |value| {
                    Message::FirewallDraft(FirewallDraft {
                        action: value,
                        ..draft.clone()
                    })
                })
                .width(Fill)
                .padding([6, 10]),
                "Choose what Windows Firewall does when traffic matches the rule."
            )
        ]
        .spacing(4)
        .into(),
        column![
            muted("Protocol"),
            tip(
                pick_list(["TCP", "UDP", "Any"], Some(draft.protocol), |value| {
                    Message::FirewallDraft(FirewallDraft {
                        protocol: value,
                        ..draft.clone()
                    })
                })
                .width(Fill)
                .padding([6, 10]),
                "Choose TCP or UDP for port matching, or Any to match all protocols."
            )
        ]
        .spacing(4)
        .into(),
    ];
    let fields = vec![
        firewall_input(
            "Local ports",
            "e.g. 8080 or 80,443",
            if draft.protocol == "Any" {
                ""
            } else {
                &draft.local_ports
            },
            "For TCP and UDP, enter ports or ranges separated by commas. Leave blank for all ports.",
            enabled && draft.protocol != "Any",
            update(|draft, value| draft.local_ports = value),
        ),
        firewall_input(
            "Application (optional)",
            "Full path to an .exe",
            &draft.application,
            "Restrict the rule to this executable. Leave blank for all applications.",
            enabled,
            update(|draft, value| draft.application = value),
        ),
    ];
    card(column![
        card_header(section("Create firewall rule", "New rules apply to all firewall profiles"), pill("Admin", Tone::Warning)),
        firewall_input("Rule name", "Name shown in Windows Firewall", &draft.name,
            "Enter a unique name for the new rule.", enabled, update(|draft, value| draft.name = value)),
        columns(3, pickers, 10.0),
        columns(fit_columns(app, 260.0, 36.0, 2), fields, 10.0),
        firewall_input("Description (optional)", "What this rule is for", &draft.description,
            "Add a description to identify the rule’s purpose later.",
            enabled, update(|draft, value| draft.description = value)),
        row![tip(primary("Create rule [Admin]", apply), "Create an enabled rule for all firewall profiles after Windows administrator approval.")],
    ].spacing(12))
}

fn firewall_input<'a>(
    label: &'static str,
    placeholder: &'static str,
    value: &str,
    help: &'static str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
) -> View<'a> {
    let input = text_input(placeholder, value).padding([7, 10]);
    let input = if enabled {
        input.on_input(on_input)
    } else {
        input
    };
    column![muted(label), tip(input, help)].spacing(4).into()
}

fn tasks<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let tasks: Vec<_> = data
        .scheduled_tasks
        .iter()
        .filter(|task| {
            let visible = match app.filter_kind {
                "All" => true,
                "Disabled" => !task.enabled,
                state => task.state.eq_ignore_ascii_case(state),
            };
            visible
                && [&task.name, &task.path, &task.author]
                    .into_iter()
                    .any(|field| filtered(&query, field))
        })
        .collect();
    let (offset, pager, bottom) = paginate(app, tasks.len());
    let mut body = vec![
        filter_bar(
            app,
            "Search tasks",
            &["All", "Ready", "Running", "Disabled"],
        ),
        pager,
    ];
    for task in tasks.into_iter().skip(offset).take(PAGE_SIZE) {
        body.push(list_row(column![
            row![
                text(&task.name).font(SEMIBOLD).width(Fill),
                tip(pill(&task.state, status_tone(&task.state)), "Current state reported by Windows Task Scheduler."),
                task.is_system.then(|| tip(pill("System", Tone::Neutral), "Windows identifies this as a system task.")),
                tip(action("Run now [Admin]", task.enabled.then(|| command(app, Change::Admin(
                    AdminCommand::RunScheduledTask { task_path: task.path.clone() }
                ))).flatten()), "Start this enabled task immediately. Requires administrator approval."),
                tip((if task.enabled { destructive } else { subtle })(if task.enabled { "Disable [Admin]" } else { "Enable [Admin]" },
                    command(app, Change::Admin(AdminCommand::SetScheduledTaskEnabled {
                        task_path: task.path.clone(), enabled: !task.enabled,
                    }))
                ), "Change whether Task Scheduler can launch this task on its triggers. Windows requires administrator approval."),
            ].spacing(8).align_y(Alignment::Center),
            muted(&task.path).wrapping(text::Wrapping::WordOrGlyph),
            muted(format!("Last run {} · Next run {}", shown(&task.last_run), shown(&task.next_run))),
        ].spacing(3)));
    }
    body.push(bottom);
    Column::with_children(body).spacing(8).into()
}

pub fn time_updates<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let idle = app.update_job.is_none() && !app.checking_updates;
    let restart = (app.can_change(Domain::TimeUpdates) && idle).then_some(Message::RequestRestart);

    // Windows Update hero.
    let mut update = column![
        row![
            column![
                eyebrow("Windows Update"),
                text(if app.update_job.is_some() {
                    "Installing updates…"
                } else if app.checking_updates {
                    "Checking for updates…"
                } else {
                    match &app.update_check {
                        Some(Ok(summary)) if !summary.pending.is_empty() => "Updates available",
                        Some(Ok(_)) => "You're up to date",
                        Some(Err(_)) => "Update check failed",
                        None => "Check for the latest updates",
                    }
                })
                .size(19)
                .font(SEMIBOLD),
            ]
            .spacing(3)
            .width(Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            tip(primary(if app.checking_updates { "Checking for updates…" } else { "Check for updates" },
                (idle && app.can_change(Domain::TimeUpdates)).then_some(Message::CheckUpdates)),
                "Scan for pending updates through Windows Update. The scan does not install updates."),
            tip(action("Open Windows Update ↗", command(app, Change::Link("ms-settings:windowsupdate".into()))),
                "Open Windows Settings to install updates and manage restart or servicing options."),
            (!app.restart_required).then(|| tip(destructive("Restart PC [Admin]", restart.clone()),
                "Review and confirm a Windows restart. Requires administrator approval.")),
        ].spacing(8).wrap(),
    ]
    .spacing(14);
    if let Some(job) = &app.update_job {
        let mut progress = column![text("Windows Update progress").font(SEMIBOLD)].spacing(8);
        if let Some(AdminEvent::Progress {
            phase,
            percent,
            current_index,
            total_count,
            current_title,
            bytes_done,
            bytes_total,
        }) = &job.progress
        {
            progress = progress
                .push(
                    row![
                        text(phase.to_string()).width(Fill),
                        text(format!("{percent}%")).font(SEMIBOLD)
                    ]
                    .spacing(8),
                )
                .push(meter(f32::from(*percent), 0.0..=100.0, Tone::Accent).girth(8));
            if !current_title.is_empty() {
                progress = progress.push(
                    muted(format!("{current_title} ({current_index} / {total_count})"))
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            }
            if *bytes_total > 0 {
                progress = progress.push(muted(format!(
                    "{:.1} / {:.1} MB",
                    *bytes_done as f64 / 1_000_000.0,
                    *bytes_total as f64 / 1_000_000.0
                )));
            }
        } else {
            progress = progress.push(muted("Starting Windows Update…"));
        }
        update = update.push(well(progress));
    }
    if app.restart_required {
        update = update.push(banner(
            Tone::Warning,
            row![
                text("Restart required to finish updates")
                    .font(SEMIBOLD)
                    .style(text::warning),
                tip(
                    destructive("Restart PC now [Admin]", restart),
                    "Review the restart that Windows Update requires. Save your work first."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ));
    }
    if app.restart_confirmation.pending() {
        update = update.push(banner(
            Tone::Danger,
            column![
                text("Restart this PC?").font(SEMIBOLD),
                muted("Save your work and close any open applications before restarting Windows."),
                row![
                    tip(
                        danger(
                            "Confirm restart",
                            (app.can_change(Domain::TimeUpdates) && idle)
                                .then_some(Message::ConfirmRestart)
                        ),
                        "Restart Windows after administrator approval."
                    ),
                    tip(
                        action("Cancel", Some(Message::CancelRestart)),
                        "Close this confirmation and keep Windows running."
                    ),
                ]
                .spacing(8),
            ]
            .spacing(6),
        ));
    }
    if idle {
        match &app.update_check {
            Some(Ok(summary)) => {
                let mut pending = column![
                    row![
                        text("Pending updates").font(SEMIBOLD).width(Fill),
                        (!summary.pending.is_empty()).then(|| tip(
                            primary(
                                "Install all pending [Admin]",
                                command(
                                    app,
                                    Change::Admin(AdminCommand::InstallWindowsUpdates {
                                        update_ids: vec![]
                                    })
                                )
                            ),
                            "Download and install all pending Windows software updates. Requires administrator approval."
                        )),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                ]
                .spacing(8);
                if !summary.last_checked.is_empty() {
                    pending = pending.push(muted(format!("Last checked {}", summary.last_checked)));
                }
                if summary.pending.is_empty() {
                    pending = pending.push(muted("No pending updates found"));
                }
                for item in &summary.pending {
                    pending = pending.push(divider()).push(update_item(app, item, true));
                }
                update = update.push(well(pending));
            }
            Some(Err(error)) => {
                update = update.push(
                    text(format!("Update check failed · {error}"))
                        .size(13)
                        .style(text::danger),
                );
            }
            None => {}
        }
    }

    // Clock & timezone.
    let mut clock = column![eyebrow("Clock & timezone")].spacing(10);
    if let Some(time) = &data.time {
        let zones: Vec<_> = time
            .available_timezones
            .iter()
            .map(|zone| Choice::new(zone.id.clone(), &zone.display_name))
            .collect();
        let selected = zones
            .iter()
            .find(|zone| zone.value == app.timezone.as_deref().unwrap_or(&time.timezone_id))
            .cloned();
        let apply = selected
            .as_ref()
            .filter(|zone| zone.value != time.timezone_id)
            .and_then(|zone| {
                command(
                    app,
                    Change::Admin(AdminCommand::SetTimeZone {
                        timezone_id: zone.value.clone(),
                    }),
                )
            });
        let offset = time.utc_offset_minutes.unsigned_abs();
        let sign = if time.utc_offset_minutes < 0 {
            '-'
        } else {
            '+'
        };
        clock = clock
            .push(tip(
                text(&time.local_time_display).size(22).font(SEMIBOLD),
                "Local clock when these settings were read. Refresh to read it again.",
            ))
            .push(muted(format!(
                "{} · UTC{sign}{:02}:{:02} · DST {}",
                time.timezone_name,
                offset / 60,
                offset % 60,
                if time.dst_active {
                    "active"
                } else {
                    "inactive"
                }
            )))
            .push(tip(
                muted(format!(
                    "Locale {} · NTP server {}",
                    shown(&time.locale_name),
                    shown(&time.ntp_server)
                )),
                "Windows locale for regional formats and the configured Network Time Protocol server.",
            ))
            .push(tip(
                pick_list(zones, selected, |zone| Message::Timezone(zone.value))
                    .placeholder("Select timezone")
                    .width(Fill)
                    .padding([6, 10]),
                "Choose a Windows timezone for this PC.",
            ))
            .push(
                row![
                    tip(
                        primary("Set timezone [Admin]", apply),
                        "Apply this timezone to Windows with administrator approval."
                    ),
                    tip(action("Sync clock now [Admin]", command(app, Change::Admin(AdminCommand::SyncSystemTime))),
                        "Ask the Windows Time service to synchronize with its configured source. Windows requires administrator approval."),
                ]
                .spacing(8)
                .wrap(),
            );
    } else {
        clock = clock
            .push(muted("Time and region information unavailable"))
            .push(row![tip(action("Sync clock now [Admin]", command(app, Change::Admin(AdminCommand::SyncSystemTime))),
                "Ask the Windows Time service to synchronize with its configured source. Windows requires administrator approval.")]);
    }

    let mut items = vec![matched_cards(app, update, clock, [true, false])];
    if let Some(time) = &data.time {
        let (policy, typing) = time_policy::view(app, time);
        items.push(matched_cards(app, policy, typing, [false, false]));
    }
    items.push(section(
        "Update history",
        "Recently installed Windows updates",
    ));
    if data.updates.is_empty() {
        let failed = data
            .errors
            .iter()
            .any(|error| error.starts_with("Update history"));
        items.push(placeholder(if failed {
            "Update history unavailable"
        } else {
            "No update history reported"
        }));
    } else {
        let mut history = Column::new().spacing(8);
        for (index, item) in data.updates.iter().enumerate() {
            if index > 0 {
                history = history.push(divider());
            }
            history = history.push(update_item(app, item, false));
        }
        items.push(card(history));
    }
    page(items)
}

fn update_item<'a>(app: &'a App, item: &'a WindowsUpdateItem, pending: bool) -> View<'a> {
    row![
        column![
            text(&item.title).wrapping(text::Wrapping::WordOrGlyph),
            muted(if pending {
                format!("{} · {} MB", shown(&item.kb_ids.join(", ")), item.size_mb)
            } else {
                format!("{} · {}", shown(&item.kb_ids.join(", ")), shown(&item.date))
            }),
        ]
        .spacing(2)
        .width(Fill),
        item.is_mandatory.then(|| tip(
            pill("Mandatory", Tone::Warning),
            "Windows Update marks this update as mandatory."
        )),
        pending.then(|| tip(
            action(
                "Install [Admin]",
                command(
                    app,
                    Change::Admin(AdminCommand::InstallWindowsUpdates {
                        update_ids: vec![item.id.clone()]
                    })
                )
            ),
            "Download and install this update with administrator approval."
        )),
        (!pending).then(|| if item.is_installed {
            pill("Installed", Tone::Success)
        } else {
            pill("Not installed", Tone::Neutral)
        }),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn shown(value: &str) -> &str {
    if value.is_empty() { "—" } else { value }
}
