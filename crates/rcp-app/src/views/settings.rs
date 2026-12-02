use super::*;
use crate::{
    app::{PersonalizeTab, PowerSettingsDraft},
    backend::{Preference, can_undo},
};
use core_model::{
    AppKind, InstalledAppInfo, PersonalizeChange, PersonalizeState, StartupEntry, WallpaperStyle,
    locked_deep_links, rpc::AdminCommand,
};
use iced::widget::column;

// ── Apps & Startup ──────────────────────────────────────────────────────────

pub fn apps<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let mut items = vec![segmented(vec![
        (
            "Installed apps",
            !app.startup_tab,
            Message::StartupTab(false),
            "Browse installed desktop programs and Windows packages.",
        ),
        (
            "Startup manager",
            app.startup_tab,
            Message::StartupTab(true),
            "Manage Registry Run entries that launch at sign-in.",
        ),
    ])];
    let query = app.filter.trim().to_lowercase();
    let enabled = app.can_change(Domain::Apps);
    let mut list: Vec<View<'a>> = Vec::new();
    if app.startup_tab {
        if let Some(entry) = &app.pending_startup_remove {
            items.push(confirmation(
                format!("Remove {} from startup?", entry.name),
                format!("{} Registry Run entry", entry.location),
                &entry.command,
                "Confirm removal",
                enabled.then_some(Message::ConfirmStartupRemove),
                Message::CancelStartupRemove,
            ));
        }
        items.push(filter_bar(app, "Find startup items", &[]));
        let entries: Vec<_> = data
            .startup
            .iter()
            .filter(|item| filtered(&query, &item.name) || filtered(&query, &item.location))
            .collect();
        if entries.is_empty() {
            list.push(placeholder("No matching startup items"));
        }
        let (offset, pager, bottom) = paginate(app, entries.len());
        list.push(pager);
        for item in entries.into_iter().skip(offset).take(PAGE_SIZE) {
            let expanded = app.selected_startup_id.as_ref() == Some(&item.id);
            let mut content = column![
                row![
                    column![text(&item.name).font(SEMIBOLD), muted(&item.location)]
                        .spacing(2)
                        .width(Fill),
                    pill(
                        if item.enabled { "Enabled" } else { "Disabled" },
                        if item.enabled {
                            Tone::Success
                        } else {
                            Tone::Neutral
                        }
                    ),
                    item.requires_admin.then(|| tip(
                        pill("Admin", Tone::Warning),
                        "This machine-wide HKLM entry requires administrator approval."
                    )),
                    tip(
                        subtle(
                            if expanded { "Hide details" } else { "Details" },
                            Some(Message::SelectStartup(item.id.clone()))
                        ),
                        "Show or hide the startup command, executable status, and controls."
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            ]
            .spacing(12);
            if expanded {
                content = content.push(startup_details(app, item, enabled));
            }
            list.push(list_row(content));
        }
        list.push(bottom);
    } else {
        if let Some(item) = &app.pending_uninstall
            && let Some(target) = item.uninstall_command.as_deref()
        {
            let kind = match item.kind {
                AppKind::Win32 => "Win32 uninstall command",
                AppKind::Msix => "MSIX package full name",
            };
            items.push(confirmation(
                format!("Uninstall {}?", item.name),
                kind,
                target,
                "Confirm uninstall",
                enabled.then_some(Message::ConfirmUninstall),
                Message::CancelUninstall,
            ));
        }
        items.push(filter_bar(
            app,
            "Search installed apps",
            &["All", "Win32", "MSIX"],
        ));
        let entries: Vec<_> = data
            .apps
            .iter()
            .filter(|item| {
                let kind = match item.kind {
                    AppKind::Win32 => "Win32",
                    AppKind::Msix => "MSIX",
                };
                (app.filter_kind == "All" || app.filter_kind == kind)
                    && (filtered(&query, &item.name) || filtered(&query, &item.publisher))
            })
            .collect();
        let (offset, pager, bottom) = paginate(app, entries.len());
        list.push(pager);
        for item in entries.into_iter().skip(offset).take(PAGE_SIZE) {
            let kind = match item.kind {
                AppKind::Win32 => "Win32",
                AppKind::Msix => "MSIX",
            };
            let expanded = app.selected_app_id.as_ref() == Some(&item.id);
            let quick_uninstall: View<'a> = if item.is_protected {
                tip(
                    pill("Protected", Tone::Neutral),
                    "Windows protects this package from uninstall.",
                )
            } else {
                tip(
                    destructive(
                        "Uninstall",
                        (enabled && item.uninstall_command.is_some())
                            .then(|| Message::RequestUninstall(item.clone())),
                    ),
                    "Review the registered uninstall target before continuing.",
                )
            };
            let mut content = column![
                row![
                    column![
                        text(&item.name).font(SEMIBOLD),
                        muted(
                            [item.publisher.as_str(), item.version.as_str()]
                                .into_iter()
                                .filter(|value| !value.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ")
                        )
                    ]
                    .spacing(2)
                    .width(Fill),
                    item.size_kb.map(|kb| tip(
                        pill(size_label(kb), Tone::Neutral),
                        "Installed size reported by the app."
                    )),
                    tip(
                        pill(kind, Tone::Accent),
                        match item.kind {
                            AppKind::Win32 => "Traditional desktop program.",
                            AppKind::Msix => "Windows app package.",
                        }
                    ),
                    quick_uninstall,
                    tip(
                        action(
                            if expanded { "Hide details" } else { "Details" },
                            Some(Message::SelectApp(item.id.clone()))
                        ),
                        "Show or hide installation information and available actions."
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            ]
            .spacing(12);
            if expanded {
                content = content.push(installed_app_details(app, item, kind, enabled));
            }
            list.push(list_row(content));
        }
        list.push(bottom);
    }
    items.push(Column::with_children(list).spacing(8).into());
    page(items)
}

fn size_label(kb: u64) -> String {
    let mb = kb as f64 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.1} MB")
    }
}

fn detail<'a>(
    label: &'static str,
    value: Option<impl Into<std::borrow::Cow<'a, str>>>,
) -> View<'a> {
    column![
        muted(label),
        text(
            value
                .map(Into::into)
                .filter(|value| !value.is_empty())
                .unwrap_or("Unavailable".into())
        )
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
    ]
    .spacing(2)
    .into()
}

/// Monospace well for commands and paths.
fn code_detail<'a>(label: &'static str, value: Option<&'a str>) -> View<'a> {
    column![
        muted(label),
        well(
            text(
                value
                    .filter(|value| !value.is_empty())
                    .unwrap_or("Unavailable")
            )
            .size(12)
            .font(iced::Font::MONOSPACE)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        ),
    ]
    .spacing(4)
    .into()
}

fn installed_app_details<'a>(
    app: &App,
    item: &'a InstalledAppInfo,
    kind: &'static str,
    enabled: bool,
) -> View<'a> {
    let size = item
        .size_kb
        .map(|kb| format!("{:.1} MB", kb as f64 / 1024.0));
    let website = item
        .info_url
        .as_deref()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"));
    let uninstall = if item.is_protected {
        tip(
            action("Protected", None).width(Fill),
            "Windows protects this package from uninstall.",
        )
    } else {
        tip(
            destructive(
                "Uninstall",
                (enabled && item.uninstall_command.is_some())
                    .then(|| Message::RequestUninstall(item.clone())),
            )
            .width(Fill),
            "Review the registered uninstall target before continuing.",
        )
    };
    let inspector_wide = app.window_width >= 995.0;
    let metadata = columns(
        if inspector_wide { 2 } else { 1 },
        vec![
            detail("Publisher", Some(item.publisher.as_str())),
            detail("Version", Some(item.version.as_str())),
            detail("Kind", Some(kind)),
            detail("Size", size),
            detail("Install date", item.install_date.as_deref()),
            detail("Info URL", item.info_url.as_deref()),
        ],
        10.0,
    );
    let actions = column![
        eyebrow("Actions"),
        item.install_location.as_ref().map(|path| tip(
            action(
                "Open Install Folder",
                command(app, Change::OpenInExplorer(path.clone()))
            )
            .width(Fill),
            "Open the registered installation folder in File Explorer."
        )),
        item.modify_command.as_ref().map(|_| tip(
            action(
                "Modify / Repair",
                command(app, Change::ModifyApp(item.clone()))
            )
            .width(Fill),
            "Launch the maintenance command registered by this app."
        )),
        website.map(|url| tip(
            action(
                "Open Website ↗",
                command(app, Change::OpenWebsite(url.into()))
            )
            .width(Fill),
            "Open the app’s information URL in the default browser."
        )),
        uninstall,
    ]
    .spacing(6);
    let top: View<'a> = if inspector_wide {
        row![
            container(metadata).width(FillPortion(3)),
            container(actions).width(FillPortion(1)),
        ]
        .spacing(16)
        .into()
    } else {
        column![metadata, actions].spacing(12).into()
    };
    container(
        column![
            top,
            code_detail("Install location", item.install_location.as_deref()),
            code_detail("Modify command", item.modify_command.as_deref()),
            code_detail(
                match item.kind {
                    AppKind::Win32 => "Uninstall command",
                    AppKind::Msix => "Package full name",
                },
                item.uninstall_command.as_deref(),
            ),
        ]
        .spacing(10),
    )
    .padding(Padding {
        top: 10.0,
        ..Padding::ZERO
    })
    .into()
}

fn startup_details<'a>(app: &App, item: &'a StartupEntry, enabled: bool) -> View<'a> {
    let location = match item.location.as_str() {
        "HKCU" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        "HKLM" => r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run",
        "HKLM32" => r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        location => location,
    };
    let status = row![
        tip(
            toggle("Enabled", item.enabled, enabled, move |value| {
                Message::Change(Change::Startup(item.id.clone(), item.name.clone(), value))
            }),
            "Control whether this entry launches at sign-in."
        ),
        Space::new().width(Fill),
        tip(
            if item.target_exists {
                pill("Executable found", Tone::Success)
            } else {
                pill("Missing on disk", Tone::Danger)
            },
            "Whether Windows could resolve the startup executable to an existing file."
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let commands = column![
        code_detail("Command line", Some(item.command.as_str())),
        code_detail("Registry location", Some(location)),
        code_detail("Executable path", item.target_path.as_deref()),
    ]
    .spacing(10)
    .width(Fill);
    let actions = row![
        item.target_path
            .as_ref()
            .filter(|_| item.target_exists)
            .map(|path| tip(
                action(
                    "Open File Location",
                    command(app, Change::OpenInExplorer(path.clone()))
                ),
                "Select the resolved executable in File Explorer."
            )),
        tip(
            destructive(
                "Remove",
                enabled.then(|| Message::RequestStartupRemove(item.clone()))
            ),
            "Review removal of the Registry Run entry."
        ),
    ]
    .spacing(8)
    .wrap();
    let details: View<'a> = if app.window_width >= 995.0 {
        row![
            container(commands).width(FillPortion(3)),
            container(actions).width(FillPortion(2)),
        ]
        .spacing(16)
        .into()
    } else {
        column![commands, actions].spacing(10).into()
    };
    column![status, details].spacing(10).into()
}

fn confirmation<'a>(
    title: String,
    detail: impl iced::widget::text::IntoFragment<'a>,
    target: &'a str,
    confirm_label: &'static str,
    confirm: Option<Message>,
    cancel: Message,
) -> View<'a> {
    banner(
        Tone::Danger,
        column![
            text(title).size(15).font(SEMIBOLD),
            muted(detail),
            well(
                text(target)
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            ),
            row![
                tip(
                    danger(confirm_label, confirm),
                    "Run the action shown above and record it in Undo History."
                ),
                tip(
                    action("Cancel", Some(cancel)),
                    "Close this confirmation without making changes."
                ),
            ]
            .spacing(8)
        ]
        .spacing(8),
    )
}

// ── Power ───────────────────────────────────────────────────────────────────

pub fn power<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let active = data.plans.iter().find(|plan| plan.active);
    let switcher = Row::with_children(data.plans.iter().map(|plan| {
        if plan.active {
            tip(
                button(text(&plan.name).size(13).font(SEMIBOLD))
                    .style(theme::chip_button(true))
                    .padding([5, 12]),
                "Windows is currently using this power plan.",
            )
        } else {
            tip(
                button(text(&plan.name).size(13))
                    .style(theme::chip_button(false))
                    .padding([5, 12])
                    .on_press_maybe(command(app, Change::PowerPlan(plan.guid.clone()))),
                "Activate this plan’s power and sleep settings.",
            )
        }
    }))
    .spacing(6)
    .wrap();
    let plan_card = column![
        eyebrow("Active power plan"),
        text(active.map_or("No active plan", |plan| plan.name.as_str()))
            .size(20)
            .font(SEMIBOLD),
        active.map(|plan| column![
            muted(format!(
                "Turn off display · Plugged in {} · On battery {}",
                timeout(plan.ac_display_timeout_sec),
                timeout(plan.dc_display_timeout_sec),
            )),
            muted(format!(
                "Sleep · Plugged in {} · On battery {}",
                timeout(plan.ac_sleep_timeout_sec),
                timeout(plan.dc_sleep_timeout_sec)
            )),
        ]
        .spacing(2)),
        divider(),
        muted("Switch plan"),
        if data.plans.is_empty() {
            Element::from(muted("No power plans available"))
        } else {
            switcher.into()
        },
    ]
    .spacing(8);
    let battery_card: View<'a> = match &data.battery {
        Some(battery) => {
            let charge = if battery.present {
                battery
                    .charge_percent
                    .map(|charge| format!("{charge}% charged"))
                    .unwrap_or_else(|| "Charge unknown".into())
            } else {
                "No battery detected".into()
            };
            column![
                eyebrow("Battery & health"),
                row![
                    text(charge).size(20).font(SEMIBOLD).width(Fill),
                    pill(
                        if battery.ac_online {
                            "AC power connected"
                        } else {
                            "AC power disconnected"
                        },
                        if battery.ac_online {
                            Tone::Success
                        } else {
                            Tone::Neutral
                        }
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                battery
                    .charge_percent
                    .filter(|_| battery.present)
                    .map(|charge| meter(
                        f32::from(charge),
                        0.0..=100.0,
                        if charge <= 20 {
                            Tone::Danger
                        } else {
                            Tone::Success
                        }
                    )),
                battery.health_percent.map(|health| row![
                    text(format!("Battery Health · {health}%")).width(Fill),
                    pill(
                        format!("Wear {}%", 100u8.saturating_sub(health)),
                        if health < 70 {
                            Tone::Warning
                        } else {
                            Tone::Neutral
                        }
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)),
                battery
                    .full_charge_capacity_mwh
                    .zip(battery.design_capacity_mwh)
                    .map(|(full, design)| muted(format!(
                        "Full charge / design capacity · {full} / {design} mWh"
                    ))),
                divider(),
                if let Some(enabled) = battery.hibernate_enabled {
                    tip(
                        toggle(
                            "Hibernate [Admin]",
                            enabled,
                            app.can_change(Domain::Power),
                            |enabled| {
                                Message::Change(Change::Admin(AdminCommand::SetHibernateEnabled {
                                    enabled,
                                }))
                            },
                        ),
                        "Enable or disable Windows hibernation with administrator approval.",
                    )
                } else {
                    muted("Hibernate status unavailable").into()
                },
            ]
            .spacing(9)
            .into()
        }
        None => column![
            eyebrow("Battery & health"),
            muted("Battery information unavailable."),
            muted("Hibernate status unavailable"),
        ]
        .spacing(6)
        .into(),
    };
    let mut items = vec![matched_cards(app, plan_card, battery_card, [true, true])];
    if let Some(plan) = data.plans.iter().find(|plan| {
        app.power.pending_delete.as_deref() == Some(plan.guid.as_str())
            && !plan.is_builtin
            && !plan.active
    }) {
        items.push(banner(
            Tone::Danger,
            column![
                text(format!("Delete {}?", plan.name)).font(SEMIBOLD),
                muted("Windows will remove this custom plan and its settings."),
                row![
                    tip(
                        danger(
                            "Confirm delete [Admin]",
                            app.can_change(Domain::Power)
                                .then_some(Message::ConfirmPowerDelete)
                        ),
                        "Permanently remove this custom power plan with administrator approval."
                    ),
                    tip(
                        action("Cancel", Some(Message::CancelPowerDelete)),
                        "Keep this power plan."
                    ),
                ]
                .spacing(8),
            ]
            .spacing(6),
        ));
    }
    items.push(edit_plan(app, data));
    items.push(create_plan(app, data));
    page(items)
}

fn create_plan<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let mut sources: Vec<_> = [
        ("381b4222-f694-41f0-9685-ff5bb260df2e", "Balanced"),
        ("a1841308-3541-4fab-bc81-f71556f20b4a", "Power Saver"),
        ("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", "High Performance"),
        (
            "e9a42b02-d5df-448d-aa00-03f14749eb61",
            "Ultimate Performance",
        ),
    ]
    .into_iter()
    .map(|(id, label)| Choice::new(id.to_owned(), label))
    .collect();
    sources.extend(
        data.plans
            .iter()
            .filter(|plan| !plan.is_builtin)
            .map(|plan| Choice::new(plan.guid.clone(), &plan.name)),
    );
    let selected = sources
        .iter()
        .find(|source| Some(&source.value) == app.power.source.as_ref())
        .unwrap_or(&sources[0])
        .clone();
    let create = AdminCommand::CreatePowerPlan {
        source_guid: selected.value.clone(),
        name: app.power.name.trim().into(),
        activate: app.power.activate,
    };
    let submit = core_model::rpc::validate_admin_command(&create)
        .ok()
        .and_then(|()| command(app, Change::Admin(create)));
    let mut custom = column![eyebrow("Custom plans")].spacing(6);
    let mut any = false;
    for plan in data.plans.iter().filter(|plan| !plan.is_builtin) {
        any = true;
        custom = custom.push(
            row![
                text(&plan.name).width(Fill),
                plan.active.then(|| tip(
                    pill("Active", Tone::Success),
                    "Windows is currently using this power plan."
                )),
                (!plan.active).then(|| tip(
                    destructive("Delete [Admin]", app.can_change(Domain::Power).then(|| Message::RequestPowerDelete(plan.guid.clone()))),
                    "Review deletion of this inactive custom plan. Requires administrator approval.",
                )),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    if !any {
        custom = custom.push(muted("No custom plans yet."));
    }
    let form = column![
        tip(
            text_input("Plan name, e.g. Gaming Performance", &app.power.name)
                .on_input(Message::PowerName)
                .padding([7, 10]),
            "Name the new plan using up to 80 characters."
        ),
        column![
            muted("Base template"),
            tip(
                pick_list(sources, Some(selected), |item| Message::PowerSource(
                    item.value
                ))
                .width(Fill)
                .padding([6, 10]),
                "Copy settings from a standard Windows template or an existing custom plan."
            ),
        ]
        .spacing(4),
        tip(
            toggle(
                "Activate after creating",
                app.power.activate,
                app.can_change(Domain::Power),
                Message::PowerActivate
            ),
            "Switch Windows to the new plan as soon as it is created."
        ),
        row![tip(
            primary("Create plan [Admin]", submit),
            "Create the named power plan using administrator approval."
        )],
    ]
    .spacing(10);
    card(
        column![
            card_header(
                section("Create a power plan", "Start from a Windows template"),
                pill("Admin", Tone::Warning)
            ),
            columns(
                fit_columns(app, 300.0, 36.0, 2),
                vec![form.into(), well(custom)],
                16.0
            ),
        ]
        .spacing(12),
    )
}

fn edit_plan<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(plan) = app.edited_power_plan(data) else {
        return card(
            column![heading("Plan settings"), muted("No power plans available.")].spacing(8),
        );
    };
    let plans: Vec<_> = data
        .plans
        .iter()
        .map(|plan| Choice::new(plan.guid.clone(), &plan.name))
        .collect();
    let current = Choice::new(plan.guid.clone(), &plan.name);
    let draft = app.power.settings;
    let change = AdminCommand::UpdatePowerPlanSettings {
        guid: plan.guid.clone(),
        ac_display_timeout_sec: draft.ac_display,
        dc_display_timeout_sec: draft.dc_display,
        ac_sleep_timeout_sec: draft.ac_sleep,
        dc_sleep_timeout_sec: draft.dc_sleep,
        ac_max_cpu_percent: draft.ac_cpu,
        dc_max_cpu_percent: draft.dc_cpu,
        ac_lid_action: draft.ac_lid,
        dc_lid_action: draft.dc_lid,
        ac_power_button_action: draft.ac_button,
        dc_power_button_action: draft.dc_button,
    };
    let dirty = [
        draft.ac_display,
        draft.dc_display,
        draft.ac_sleep,
        draft.dc_sleep,
        draft.ac_cpu,
        draft.dc_cpu,
        draft.ac_lid,
        draft.dc_lid,
        draft.ac_button,
        draft.dc_button,
    ]
    .iter()
    .any(Option::is_some);
    let save = dirty.then(|| command(app, Change::Admin(change))).flatten();
    const DISPLAY: &[u32] = &[0, 1, 2, 5, 10, 15, 30, 60];
    const SLEEP: &[u32] = &[0, 5, 10, 15, 30, 60, 120];
    let matrix_row = |label: &'a str, ac: View<'a>, dc: View<'a>| -> View<'a> {
        row![
            text(label).width(FillPortion(4)),
            container(ac).width(FillPortion(3)),
            container(dc).width(FillPortion(3)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    };
    card(
        column![
            row![
                column![
                    heading("Plan settings"),
                    muted("Changes apply to the plan selected here")
                ]
                .spacing(2)
                .width(Fill),
                container(tip(
                    pick_list(plans, Some(current), |item| Message::EditPowerPlan(
                        item.value
                    ))
                    .width(Fill)
                    .padding([6, 10]),
                    "Select the power plan to edit. The active plan is selected by default."
                ))
                .width(220),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            well(
                column![
                    row![
                        Space::new().width(FillPortion(4)),
                        eyebrow("Plugged in").width(FillPortion(3)),
                        eyebrow("On battery").width(FillPortion(3)),
                    ]
                    .spacing(10),
                    matrix_row(
                        "Turn off display",
                        timeout_picker(
                            DISPLAY,
                            draft.ac_display.or(plan.ac_display_timeout_sec),
                            move |value| PowerSettingsDraft {
                                ac_display: Some(value),
                                ..draft
                            }
                        ),
                        timeout_picker(
                            DISPLAY,
                            draft.dc_display.or(plan.dc_display_timeout_sec),
                            move |value| PowerSettingsDraft {
                                dc_display: Some(value),
                                ..draft
                            }
                        ),
                    ),
                    matrix_row(
                        "Put device to sleep",
                        timeout_picker(
                            SLEEP,
                            draft.ac_sleep.or(plan.ac_sleep_timeout_sec),
                            move |value| PowerSettingsDraft {
                                ac_sleep: Some(value),
                                ..draft
                            }
                        ),
                        timeout_picker(
                            SLEEP,
                            draft.dc_sleep.or(plan.dc_sleep_timeout_sec),
                            move |value| PowerSettingsDraft {
                                dc_sleep: Some(value),
                                ..draft
                            }
                        ),
                    ),
                    matrix_row(
                        "Max CPU state",
                        cpu_slider(draft.ac_cpu.or(plan.ac_max_cpu_percent), move |value| {
                            PowerSettingsDraft {
                                ac_cpu: Some(value),
                                ..draft
                            }
                        }),
                        cpu_slider(draft.dc_cpu.or(plan.dc_max_cpu_percent), move |value| {
                            PowerSettingsDraft {
                                dc_cpu: Some(value),
                                ..draft
                            }
                        }),
                    ),
                    matrix_row(
                        "Lid close action",
                        power_action(app, draft.ac_lid.or(plan.ac_lid_action), move |value| {
                            PowerSettingsDraft {
                                ac_lid: Some(value),
                                ..draft
                            }
                        }),
                        power_action(app, draft.dc_lid.or(plan.dc_lid_action), move |value| {
                            PowerSettingsDraft {
                                dc_lid: Some(value),
                                ..draft
                            }
                        }),
                    ),
                    matrix_row(
                        "Power button action",
                        power_action(
                            app,
                            draft.ac_button.or(plan.ac_power_button_action),
                            move |value| PowerSettingsDraft {
                                ac_button: Some(value),
                                ..draft
                            }
                        ),
                        power_action(
                            app,
                            draft.dc_button.or(plan.dc_power_button_action),
                            move |value| PowerSettingsDraft {
                                dc_button: Some(value),
                                ..draft
                            }
                        ),
                    ),
                ]
                .spacing(12)
            ),
            row![
                muted(if dirty {
                    "You have unsaved plan changes."
                } else {
                    "No pending changes."
                })
                .width(Fill),
                tip(
                    primary("Save plan settings [Admin]", save),
                    "Save edited settings for this plan with administrator approval."
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
}

fn power_action<'a>(
    app: &App,
    current: Option<u32>,
    edit: impl Fn(u32) -> PowerSettingsDraft + 'a,
) -> View<'a> {
    picker(
        choices(&["Do nothing", "Sleep", "Hibernate", "Shut down"]),
        current,
        app.can_change(Domain::Power),
        move |value| Message::PowerSettings(edit(value)),
        "Choose the action Windows takes in this power plan for the indicated power source.",
    )
}

fn timeout_picker(
    minutes: &[u32],
    value: Option<u32>,
    update: impl Fn(u32) -> PowerSettingsDraft + 'static,
) -> View<'static> {
    let choice = |seconds| Choice::new(seconds, timeout(Some(seconds)));
    let items: Vec<_> = minutes.iter().map(|minute| choice(minute * 60)).collect();
    tip(
        pick_list(items, value.map(choice), move |item| {
            Message::PowerSettings(update(item.value))
        })
        .placeholder("Unknown")
        .width(Fill)
        .padding([6, 10]),
        "Choose how long Windows waits while idle. Never disables this timeout.",
    )
}

fn cpu_slider(
    value: Option<u32>,
    update: impl Fn(u32) -> PowerSettingsDraft + 'static,
) -> View<'static> {
    row![
        tip(
            slider(5..=100, value.unwrap_or(100).clamp(5, 100), move |value| {
                Message::PowerSettings(update(value))
            }),
            "Limit the maximum processor performance state between 5% and 100%."
        ),
        text(value.map_or_else(|| "—".into(), |value| format!("{value}%")))
            .font(SEMIBOLD)
            .width(44),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn timeout(seconds: Option<u32>) -> String {
    match seconds {
        None => "Unknown".into(),
        Some(0) => "Never".into(),
        Some(seconds) if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        Some(seconds) => format!("{seconds} sec"),
    }
}

// ── Services ────────────────────────────────────────────────────────────────

pub fn services<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let items: Vec<_> = data
        .services
        .iter()
        .filter(|service| {
            (app.filter_kind == "All" || service.status.eq_ignore_ascii_case(app.filter_kind))
                && (filtered(&query, &service.name) || filtered(&query, &service.display_name))
        })
        .collect();
    let (offset, pager, bottom) = paginate(app, items.len());
    let mut body = vec![
        filter_bar(app, "Search services", &["All", "Running", "Stopped"]),
        pager,
    ];
    let wide = wide(app);
    for item in items.into_iter().skip(offset).take(PAGE_SIZE) {
        let running = item.status.eq_ignore_ascii_case("Running");
        let stopped = item.status.eq_ignore_ascii_case("Stopped");
        let protected = item.is_critical || core_model::rpc::is_protected_service(&item.name);
        let can_apply = stopped || running && !protected;
        let name = column![
            text(&item.display_name).font(SEMIBOLD),
            muted(format!("{} · {}", item.name, item.start_type))
        ]
        .spacing(2)
        .width(Fill);
        let streamline = app.streamline_overview().is_some_and(|overview| {
            use core_model::streamline::StreamlineTweakId::*;
            let services = [
                ("Spooler", DisablePrintSpooler),
                ("WMPNetworkSvc", DisableWmpNetworkSharing),
                ("MapsBroker", ManualOfflineMaps),
                ("RetailDemo", DisableRetailDemo),
                ("Fax", DisableFaxService),
            ];
            services.iter().any(|(name, id)| {
                item.name.eq_ignore_ascii_case(name)
                    && overview
                        .items
                        .iter()
                        .any(|state| state.id == *id && state.baseline.is_some())
            })
        });
        let pills = row![
            streamline.then(|| pill("Streamline", Tone::Neutral)),
            tip(pill(&item.status, status_tone(&item.status)), "State reported by Windows Service Control Manager."),
            protected.then(|| tip(pill("Protected", Tone::Warning), "Windows relies on this service. Stopping it and selecting Disabled are blocked here.")),
        ]
        .spacing(6);
        let controls = row![
            service_start_picker(app, item, protected),
            tip(
                action(
                    if running {
                        "Stop [Admin]"
                    } else {
                        "Start [Admin]"
                    },
                    can_apply
                        .then(|| command(
                            app,
                            Change::Admin(AdminCommand::SetServiceState {
                                service_name: item.name.clone(),
                                running: stopped,
                            })
                        ))
                        .flatten()
                ),
                "Start or stop this background Windows service. Requires administrator approval."
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        body.push(list_row(if wide {
            Element::from(
                row![name, pills, controls]
                    .spacing(10)
                    .align_y(Alignment::Center),
            )
        } else {
            column![
                row![name, pills].spacing(8).align_y(Alignment::Center),
                row![Space::new().width(Fill), controls].align_y(Alignment::Center),
            ]
            .spacing(8)
            .into()
        }));
    }
    body.push(bottom);
    Column::with_children(body).spacing(8).into()
}

fn service_start_picker<'a>(
    app: &App,
    item: &'a core_model::ServiceInfo,
    protected: bool,
) -> View<'a> {
    let mut types = vec![
        Choice::new("auto", "Automatic"),
        Choice::new("manual", "Manual"),
    ];
    let disabled = Choice::new("disabled", "Disabled");
    if !protected {
        types.push(disabled.clone());
    }
    let current = if item.start_type.starts_with("Automatic") {
        Some(types[0].clone())
    } else if item.start_type == "Manual" {
        Some(types[1].clone())
    } else if item.start_type == "Disabled" {
        Some(disabled)
    } else {
        None
    };
    let draft = app.service_start_drafts.get(&item.name).copied();
    let selected = draft
        .and_then(|value| types.iter().find(|choice| choice.value == value).cloned())
        .or_else(|| current.clone());
    let apply = selected
        .as_ref()
        .filter(|value| Some(*value) != current.as_ref())
        .and_then(|choice| {
            command(
                app,
                Change::Admin(AdminCommand::SetServiceStartType {
                    service_name: item.name.clone(),
                    start_type: choice.value.into(),
                }),
            )
        });
    row![
        tip(
            pick_list(types, selected, move |choice| {
                Message::ServiceStartDraft(item.name.clone(), choice.value)
            })
            .placeholder("Startup type")
            .width(120)
            .padding([6, 10]),
            "Choose a startup type, then apply it to save the change.",
        ),
        tip(
            subtle("Apply [Admin]", apply),
            "Save the selected startup type with administrator approval."
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

// ── Privacy ─────────────────────────────────────────────────────────────────

pub fn privacy<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let enabled = app.can_change(Domain::Privacy) && app.countdown.remaining().is_none();
    use core_model::ConsentState::*;
    let allowed = data
        .privacy
        .iter()
        .filter(|item| matches!(item.state, ExplicitAllow | Inherited))
        .count();
    let mut items = vec![
        filter_bar(
            app,
            "Search privacy permissions",
            &["All", "Allowed", "Denied", "Recently Used"],
        ),
        muted(format!(
            "{allowed} of {} permissions allowed",
            data.privacy.len()
        ))
        .into(),
    ];
    let matches: Vec<_> = data
        .privacy
        .iter()
        .filter(|item| match app.filter_kind {
            "Allowed" => matches!(item.state, ExplicitAllow | Inherited),
            "Denied" => item.state == ExplicitDeny,
            "Recently Used" => !item.recent_apps.is_empty(),
            _ => true,
        })
        .filter(|item| filtered(&query, &item.label) || filtered(&query, &item.key))
        .collect();
    if matches.is_empty() {
        items.push(placeholder("No matching permissions"));
    } else {
        let cards = matches
            .into_iter()
            .map(|item| {
                card(
                    column![
                        row![
                            text(&item.label).size(15).font(SEMIBOLD).width(Fill),
                            match item.state {
                                ExplicitAllow => pill("Allowed", Tone::Success),
                                Inherited => pill("Inherited (Allow)", Tone::Neutral),
                                ExplicitDeny => pill("Denied", Tone::Warning),
                                Unknown => pill("Unknown", Tone::Neutral),
                            },
                            tip(
                                toggle(
                                    if item.allowed { "Allow" } else { "Deny" },
                                    item.allowed,
                                    enabled,
                                    move |value| {
                                        Message::Change(Change::Privacy(item.key.clone(), value))
                                    }
                                ),
                                "Set this capability’s current-user permission in Windows ConsentStore."
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        muted(&item.description),
                        (!item.recent_apps.is_empty()).then(|| column![
                            eyebrow("Recently used by"),
                            Row::with_children(item.recent_apps.iter().map(|name| tip(
                                pill(name, Tone::Neutral),
                                "Windows ConsentStore lists this app among recent users of this capability."
                            )))
                            .spacing(6)
                            .wrap(),
                        ]
                        .spacing(6)),
                    ]
                    .spacing(8),
                )
            })
            .collect();
        items.push(columns(fit_columns(app, 320.0, 0.0, 2), cards, GAP));
    }
    page(items)
}

// ── Personalize ─────────────────────────────────────────────────────────────

pub fn personalize<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    use PersonalizeTab::*;
    let subtabs = [
        (
            Appearance,
            "Appearance & Wallpaper",
            "Choose Windows themes, accent options, and desktop backgrounds.",
        ),
        (
            Taskbar,
            "Taskbar & Effects",
            "Adjust taskbar, animation, and File Explorer preferences.",
        ),
        (Fonts, "Fonts", "Browse and preview installed fonts."),
    ];
    let content = if app.loading() && app.data(Domain::Personalize).is_none() {
        placeholder("Reading Windows settings…")
    } else if app.personalize_tab == Fonts {
        fonts(app, data)
    } else if let Some(state) = &data.personalize {
        match app.personalize_tab {
            Appearance => appearance(app, state),
            Taskbar => taskbar(app, state, data.launcher_enabled),
            Fonts => unreachable!(),
        }
    } else {
        placeholder("Personalization settings unavailable")
    };
    page(vec![
        segmented(
            subtabs
                .into_iter()
                .map(|(value, label, description)| {
                    (
                        label,
                        value == app.personalize_tab,
                        Message::PersonalizeTab(value),
                        description,
                    )
                })
                .collect(),
        ),
        content,
    ])
}

fn preference<'a>(app: &App, state: &PersonalizeState, pref: Preference) -> View<'a> {
    let enabled = app.can_change(Domain::Personalize);
    row![
        text(pref.label()).width(Fill),
        tip(toggler(pref.value(state)).on_toggle_maybe(
            enabled.then_some(move |value| Message::Change(Change::Preference(pref, value)))
        ), match pref {
            Preference::AppTheme => "Set the light or dark preference for apps that follow the Windows app theme.",
            Preference::SystemTheme => "Set the light or dark preference for Windows shell surfaces.",
            Preference::Transparency => "Enable translucent surfaces where Windows supports them.",
            Preference::Taskbar => "Switch taskbar icons between centered and left-aligned.",
            Preference::Extensions => "Show known file extensions in File Explorer.",
            Preference::Hidden => "Show files and folders marked hidden in File Explorer.",
            Preference::ClassicContextMenu => "Use the classic File Explorer context menu. Restarting Explorer applies the change immediately.",
        }),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn appearance<'a>(app: &'a App, state: &'a PersonalizeState) -> View<'a> {
    let enabled = app.can_change(Domain::Personalize);
    let mut monitors = vec![Choice::new(None, "All monitors")];
    monitors.extend(
        state
            .monitor_wallpapers
            .iter()
            .map(|monitor| Choice::new(Some(monitor.device_path.clone()), &monitor.label)),
    );
    let selected_monitor = monitors
        .iter()
        .find(|choice| choice.value == app.wallpaper_monitor)
        .cloned();
    let current_path = state
        .monitor_wallpapers
        .iter()
        .find(|monitor| Some(&monitor.device_path) == app.wallpaper_monitor.as_ref())
        .map_or(state.wallpaper_path.as_str(), |monitor| {
            monitor.wallpaper_path.as_str()
        });
    let path = app.wallpaper.as_deref().unwrap_or(current_path);
    let style = app.wallpaper_style.unwrap_or(state.wallpaper_style);
    let styles = WallpaperStyle::ALL
        .iter()
        .map(|&style| Choice::new(style, style.label()))
        .collect::<Vec<_>>();
    let editing = enabled && !app.picking_wallpaper;
    let apply = (editing && selected_monitor.is_some() && !path.trim().is_empty()).then(|| {
        Message::Change(Change::Wallpaper {
            monitor: app.wallpaper_monitor.clone(),
            path: path.trim().into(),
            style,
        })
    });
    let image_input = text_input("Path to an image file", path).padding([7, 10]);
    let image_input = if editing {
        image_input.on_input(Message::Wallpaper)
    } else {
        image_input
    };
    let gallery = Row::with_children(state.available_wallpapers.iter().map(|candidate| {
        let selected = candidate == path.trim();
        tip(
            button(
                column![
                    wallpaper_preview(app, candidate, 126.0, 71.0),
                    row![
                        text(wallpaper_filename(candidate))
                            .size(12)
                            .width(Fill)
                            .wrapping(text::Wrapping::WordOrGlyph),
                        selected.then(|| text("✓")
                            .size(12)
                            .font(SEMIBOLD)
                            .style(|theme| theme::tone_text(theme, Tone::Accent))),
                    ]
                    .spacing(4),
                ]
                .spacing(4),
            )
            .width(140)
            .padding(6)
            .style(theme::tile_button(selected))
            .on_press_maybe(editing.then(|| Message::Wallpaper(candidate.clone()))),
            candidate,
        )
    }))
    .spacing(8)
    .wrap();
    let theme_card = card(
        column![
            section("Theme & accent", "Light or dark mode and accent color"),
            preference(app, state, Preference::AppTheme),
            preference(app, state, Preference::SystemTheme),
            divider(),
            row![
                swatch(state.accent_rgb, 26.0),
                column![
                    text("Accent color").font(SEMIBOLD),
                    muted(format!(
                        "#{:02X}{:02X}{:02X}",
                        state.accent_rgb[0], state.accent_rgb[1], state.accent_rgb[2]
                    )),
                ]
                .spacing(1),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            personalize_toggle(
                app,
                "Show accent on title bars & borders",
                state.accent_on_title_bars,
                PersonalizeChange::AccentOnTitleBars,
                "Apply the Windows accent to supported window frames."
            ),
            personalize_toggle(
                app,
                "Show accent on Start & taskbar",
                state.accent_on_start_taskbar,
                PersonalizeChange::AccentOnStartTaskbar,
                "Apply the Windows accent to Start and the taskbar."
            ),
            row![tip(
                action(
                    "Open Windows Colors ↗",
                    command(app, Change::Link("ms-settings:colors".into()))
                ),
                "Choose a custom accent in Windows Settings."
            )],
        ]
        .spacing(12),
    );
    let preview = card(
        column![
            section("Wallpaper", "Choose an image and apply it to your desktop"),
            container(wallpaper_preview(app, path.trim(), 330.0, 186.0))
                .padding(4)
                .style(theme::well),
            muted(wallpaper_filename(path.trim())).wrapping(text::Wrapping::WordOrGlyph),
            column![
                muted("Image path"),
                row![
                    tip(image_input, "Enter the full local path to a wallpaper image."),
                    tip(action("Browse image…", editing.then_some(Message::BrowseWallpaper)),
                        "Choose a local image in the Windows file picker."),
                ].spacing(8).align_y(Alignment::Center),
            ].spacing(4),
            column![
                muted("Target monitor"),
                tip(pick_list(monitors, selected_monitor, |choice| Message::WallpaperMonitor(choice.value))
                    .placeholder("Choose a connected monitor").width(Fill).padding([6, 10]),
                    "Apply the image to one connected monitor or to all monitors."),
            ].spacing(4),
            column![
                muted("Fit / Style"),
                tip(pick_list(styles, Some(Choice::new(style, style.label())), |choice| Message::WallpaperStyle(choice.value)).width(Fill).padding([6, 10]),
                    "Windows uses this image layout across the desktop. Span stretches one image across the monitors."),
            ].spacing(4),
            row![tip(primary("Apply wallpaper", apply),
                "Set the image and layout and record the change in Undo History.")],
            divider(),
            eyebrow("Windows built-in wallpapers"),
            gallery,
        ]
        .spacing(12),
    );
    let preferences = column![theme_card, solid_color(app, state)].spacing(GAP);
    if wide(app) {
        row![
            container(preview).width(FillPortion(3)),
            container(preferences).width(FillPortion(2)),
        ]
        .spacing(GAP)
        .into()
    } else {
        column![preview, preferences].spacing(GAP).into()
    }
}

fn wallpaper_filename(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

fn wallpaper_preview<'a>(app: &'a App, path: &'a str, width: f32, height: f32) -> View<'a> {
    match app.thumbnails.get(path) {
        Some(Some(handle)) => image(handle.clone())
            .width(width)
            .height(height)
            .content_fit(iced::ContentFit::Cover)
            .border_radius(4)
            .into(),
        status => {
            let label = match status {
                _ if path.is_empty() => "No wallpaper selected",
                None if app.thumbnails_loading() => "Loading preview…",
                None => "Preview available after apply",
                _ => "Preview unavailable",
            };
            container(muted(label))
                .center_x(width)
                .center_y(height)
                .style(theme::panel)
                .into()
        }
    }
}

fn swatch(rgb: [u8; 3], size: f32) -> View<'static> {
    container(Space::new().width(size).height(size))
        .style(move |theme: &Theme| container::Style {
            background: Some(iced::Color::from_rgb8(rgb[0], rgb[1], rgb[2]).into()),
            border: iced::border::rounded(6)
                .width(1)
                .color(theme::tokens(theme).border),
            ..Default::default()
        })
        .into()
}

fn solid_color(app: &App, state: &PersonalizeState) -> View<'static> {
    let enabled = app.can_change(Domain::Personalize);
    let rgb = app.solid_color.unwrap_or(state.wallpaper_background_rgb);
    let presets = [
        ("Charcoal", [30, 34, 40]),
        ("Slate", [84, 99, 120]),
        ("Blue", [31, 92, 154]),
        ("Teal", [24, 112, 111]),
        ("Forest", [41, 101, 67]),
        ("Plum", [101, 61, 107]),
        ("Sand", [205, 182, 149]),
        ("Ivory", [243, 238, 226]),
    ];
    let sliders = Column::with_children(["Red", "Green", "Blue"].into_iter().enumerate().map(
        |(index, label)| {
            row![
                muted(label).width(44),
                tip(
                    slider(0..=255, u16::from(rgb[index]), move |value| {
                        let mut color = rgb;
                        color[index] = value as u8;
                        Message::SolidColor(color)
                    }),
                    "Adjust this channel of the desktop color.",
                ),
                text(rgb[index].to_string()).font(SEMIBOLD).width(32),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        },
    ))
    .spacing(6);
    card(
        column![
            row![
                section(
                    "Solid background color",
                    "Use a plain color instead of an image"
                ),
                Space::new().width(Fill),
                swatch(rgb, 30.0),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            Row::with_children(presets.into_iter().map(|(name, color)| {
                tip(
                    button(swatch(color, 22.0))
                        .padding(3)
                        .style(theme::tile_button(color == rgb))
                        .on_press_maybe(enabled.then_some(Message::SolidColor(color))),
                    name,
                )
            }))
            .spacing(6)
            .wrap(),
            sliders,
            row![tip(
                primary(
                    "Apply solid color",
                    command(
                        app,
                        Change::Personalize(PersonalizeChange::SolidBackgroundColor(rgb))
                    )
                ),
                "Use this color as the Windows desktop background."
            )],
        ]
        .spacing(12),
    )
}

fn personalize_toggle<'a>(
    app: &App,
    label: &'static str,
    value: bool,
    change: fn(bool) -> PersonalizeChange,
    description: &'static str,
) -> View<'a> {
    tip(
        toggle(
            label,
            value,
            app.can_change(Domain::Personalize),
            move |value| Message::Change(Change::Personalize(change(value))),
        ),
        description,
    )
}

fn taskbar<'a>(app: &App, state: &PersonalizeState, launcher_enabled: bool) -> View<'a> {
    use PersonalizeChange::*;
    let modes = core_model::TaskbarSearchMode::ALL
        .iter()
        .copied()
        .map(|mode| Choice::new(mode, mode.label()))
        .collect::<Vec<_>>();
    let current = Choice::new(state.taskbar_search_mode, state.taskbar_search_mode.label());
    let search_picker = pick_list(modes, Some(current), |choice| {
        Message::Change(Change::Personalize(TaskbarSearchMode(choice.value)))
    })
    .width(Fill)
    .padding([6, 10]);
    let taskbar = card(
        column![
            section(
                "Taskbar & Start menu",
                "Alignment, behavior and Start layout"
            ),
            preference(app, state, Preference::Taskbar),
            personalize_toggle(
                app,
                "Auto-hide taskbar",
                state.taskbar_auto_hide,
                TaskbarAutoHide,
                "Hide the taskbar until the pointer reaches its edge."
            ),
            personalize_toggle(
                app,
                "End Task on taskbar right-click",
                state.taskbar_end_task,
                TaskbarEndTask,
                "Add End Task to the right-click menu for running apps."
            ),
            personalize_toggle(
                app,
                "Show seconds in system clock",
                state.taskbar_clock_seconds,
                TaskbarClockSeconds,
                "Show seconds next to hours and minutes on the taskbar."
            ),
            setting_row(
                "WinPanel Search",
                Some("Tap the Windows key and type to search this PC and WinPanel settings.".into()),
                action(if launcher_enabled { "Restore Microsoft Search" } else { "Enable WinPanel Search" },
                    (!app.busy).then_some(Message::ConfigureLauncher(!launcher_enabled))),
            ),
            (!launcher_enabled).then(|| column![
                muted("Taskbar search box mode"),
                tip(
                    search_picker,
                    "Choose how Windows Search appears on the taskbar.",
                )
            ]
            .spacing(4)),
            choice_picker(
                "Start Menu Layout",
                core_model::StartLayoutMode::ALL
                    .iter()
                    .copied()
                    .map(|mode| Choice::new(mode, mode.label()))
                    .collect(),
                Some(state.start_layout),
                app.can_change(Domain::Personalize),
                |value| Message::Change(Change::Personalize(StartLayout(value))),
                "Choose how much space Start gives to pinned apps and recommendations.",
            ),
            personalize_toggle(
                app,
                "Start Recommendations",
                state.start_recommendations,
                StartRecommendations,
                "Show recommendations in the Windows Start menu."
            ),
        ]
        .spacing(12),
    );
    let effects = card(
        column![
            section(
                "File Explorer, lock screen & effects",
                "Files, visuals and animation"
            ),
            eyebrow("File Explorer"),
            preference(app, state, Preference::Extensions),
            preference(app, state, Preference::Hidden),
            preference(app, state, Preference::ClassicContextMenu),
            divider(),
            eyebrow("Lock screen"),
            personalize_toggle(
                app,
                "Lock Screen Fun Facts",
                state.lock_screen_fun_facts,
                LockScreenFunFacts,
                "Show facts and tips on the Windows lock screen."
            ),
            divider(),
            eyebrow("Visual effects"),
            preference(app, state, Preference::Transparency),
            personalize_toggle(
                app,
                "Client-area animations",
                state.client_animations,
                ClientAnimations,
                "Allow Windows controls and app content to animate."
            ),
        ]
        .spacing(12),
    );
    split(app, taskbar, effects)
}

fn fonts<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let entries: Vec<_> = data
        .fonts
        .iter()
        .zip(&data.font_previews)
        .filter(|(font, _)| filtered(&query, &font.name) || filtered(&query, &font.file))
        .collect();
    let (offset, top, bottom) = paginate(app, entries.len());
    let specimens = entries
        .into_iter()
        .skip(offset)
        .take(PAGE_SIZE)
        .map(|(font, preview)| {
            let sample = match preview {
                Some(face) => text("The quick brown fox jumps over the lazy dog. 0123456789")
                    .font(*face)
                    .size(19),
                None => muted("Preview unavailable"),
            };
            card(
                column![
                    row![
                        text(&font.name).font(SEMIBOLD).width(Fill),
                        pill(
                            std::path::Path::new(&font.file)
                                .extension()
                                .and_then(|ext| ext.to_str())
                                .unwrap_or("font")
                                .to_uppercase(),
                            Tone::Neutral
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    sample,
                    muted(&font.file).wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(8),
            )
        })
        .collect();
    page(vec![
        filter_bar(app, "Search fonts", &[]),
        top,
        columns(fit_columns(app, 340.0, 0.0, 2), specimens, 10.0),
        bottom,
    ])
}

// ── Windows Links ───────────────────────────────────────────────────────────

pub fn links(app: &App) -> View<'_> {
    let mut links = locked_deep_links();
    links.sort_by_key(|item| item.category);
    let mut groups: Vec<(&'static str, Vec<core_model::DeepLinkItem>)> = Vec::new();
    for item in links {
        match groups.last_mut() {
            Some((category, items)) if *category == item.category => items.push(item),
            _ => groups.push((item.category, vec![item])),
        }
    }
    let cards = groups
        .into_iter()
        .map(|(category, items)| {
            let count = items.len();
            let mut body = column![card_header(
                heading(category),
                pill(count.to_string(), Tone::Neutral)
            )]
            .spacing(8);
            for item in items {
                body = body.push(divider()).push(
                    row![
                        column![text(item.title).font(SEMIBOLD), muted(item.reason)]
                            .spacing(2)
                            .width(Fill),
                        tip(
                            action("Open ↗", command(app, Change::Link(item.target.into()))),
                            item.reason
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
            }
            card(body)
        })
        .collect();
    columns(fit_columns(app, 330.0, 0.0, 2), cards, GAP)
}

pub(super) fn link(app: &App, id: &str) -> Option<Message> {
    let item = locked_deep_links().into_iter().find(|item| item.id == id)?;
    command(app, Change::Link(item.target.into()))
}

// ── Undo History ────────────────────────────────────────────────────────────

pub fn history<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let undo = data
        .journal
        .entries
        .last()
        .filter(|entry| can_undo(entry))
        .and_then(|entry| command(app, Change::UndoHistory(entry.clone())));
    let count = data.journal.entries.len();
    let header = hero(
        row![
            column![
                eyebrow("Change journal"),
                text(match count {
                    0 => "No recorded changes".to_owned(),
                    1 => "1 recorded change".to_owned(),
                    count => format!("{count} recorded changes"),
                })
                .size(19)
                .font(SEMIBOLD),
                muted("Newest first. Undo restores the previous value of the latest entry."),
            ]
            .spacing(3)
            .width(Fill),
            tip(
                primary("Undo latest", undo),
                "Restore the previous setting for the latest reversible entry, then remove that entry."
            ),
            tip(
                action(
                    "Dismiss latest",
                    (!data.journal.entries.is_empty())
                        .then(|| command(app, Change::DismissHistory))
                        .flatten()
                ),
                "Remove the most recent record from this list. The Windows setting stays as it is."
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    let mut items = vec![header];
    for (index, item) in data.journal.entries.iter().rev().enumerate() {
        items.push(list_row(
            column![
                row![
                    text(&item.description).font(SEMIBOLD).width(Fill),
                    (index == 0).then(|| pill("Latest", Tone::Accent)),
                    muted(utc_timestamp(item.timestamp_unix)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                tip(
                    row![
                        pill(&item.previous_value, Tone::Neutral),
                        text("→").style(theme::faint_text),
                        pill(&item.new_value, Tone::Success),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .wrap(),
                    "Previous and recorded values for this change."
                ),
            ]
            .spacing(6),
        ));
    }
    page(items)
}

fn utc_timestamp(seconds: u64) -> String {
    // Convert Unix days to a Gregorian date, grouping leap years in 400-year cycles.
    let shifted = seconds / 86_400 + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}
