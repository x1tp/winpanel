use super::*;
use crate::{app::OverviewTab, backend::Preference};
use core_model::rpc::{AdminCommand, validate_admin_command};
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let tabs = [
        (
            OverviewTab::Specs,
            "Specs & Drives",
            "Review hardware, drives and the computer name.",
        ),
        (
            OverviewTab::Storage,
            "Storage Cleanup",
            "Review temporary files and reclaim disk space.",
        ),
        (
            OverviewTab::Environment,
            "Environment & Credentials",
            "Manage environment variables and saved Windows credentials.",
        ),
    ];
    let tabs = segmented(
        tabs.into_iter()
            .map(|(key, label, description)| {
                (
                    label,
                    app.overview_tab == key,
                    Message::OverviewTab(key),
                    description,
                )
            })
            .collect(),
    );
    let content = match (app.overview_tab, data) {
        (OverviewTab::Specs, Some(data)) => specs(app, data),
        (OverviewTab::Storage, data) => storage(app, data),
        (OverviewTab::Environment, Some(data)) => environment(app, data),
        (_, None) if app.loading() => placeholder("Reading Windows settings…"),
        (_, None) => placeholder("Settings unavailable. Select Refresh to try again."),
    };
    page(vec![tabs, content])
}

fn specs<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let mut items: Vec<View<'a>> = Vec::new();
    if let Some(summary) = &data.summary {
        let e = &summary.edition;
        let product_name = if e.build_number >= 22000 {
            e.product_name.replacen("Windows 10", "Windows 11", 1)
        } else {
            e.product_name.clone()
        };
        let uptime = summary.uptime_seconds;
        items.push(hero(
            column![
                row![
                    column![
                        eyebrow("This PC"),
                        text(&summary.computer_name).size(22).font(SEMIBOLD),
                        muted(format!(
                            "{} · {} · Build {}.{}",
                            product_name, e.display_version, e.build_number, e.ubr
                        )),
                    ]
                    .spacing(3)
                    .width(Fill),
                    tip(
                        column![
                            muted("Uptime"),
                            text(format!(
                                "{}d {}h {}m",
                                uptime / 86_400,
                                uptime / 3600 % 24,
                                uptime / 60 % 60
                            ))
                            .size(18)
                            .font(SEMIBOLD),
                        ]
                        .spacing(2)
                        .align_x(Alignment::End),
                        "Time since Windows last started."
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    pill(format!("Signed in as {}", summary.user_name), Tone::Neutral),
                    ucpd_badge(e.ucpd_active),
                    tamper_badge(e.defender_tamper_protected),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(12),
        ));

        let ram_percent = if summary.total_ram_mb == 0 {
            0.0
        } else {
            (summary.used_ram_mb as f32 / summary.total_ram_mb as f32 * 100.0).clamp(0.0, 100.0)
        };
        let cpu = tip(
            column![
                eyebrow("Processor"),
                text(&summary.cpu_name).size(15).font(SEMIBOLD),
                row![pill(
                    format!("{} logical processors", summary.logical_cores),
                    Tone::Accent
                )],
            ]
            .spacing(8),
            "CPU model and logical processors available to Windows.",
        );
        let memory = tip(
            column![
                eyebrow("Memory"),
                row![
                    text(format!(
                        "{:.1} / {:.1} GB",
                        summary.used_ram_mb as f64 / 1024.0,
                        summary.total_ram_mb as f64 / 1024.0
                    ))
                    .size(15)
                    .font(SEMIBOLD)
                    .width(Fill),
                    muted(format!("{ram_percent:.0}% in use")),
                ]
                .align_y(Alignment::Center),
                meter(
                    ram_percent,
                    0.0..=100.0,
                    if ram_percent >= 90.0 {
                        Tone::Danger
                    } else if ram_percent >= 75.0 {
                        Tone::Warning
                    } else {
                        Tone::Success
                    }
                ),
                muted("Physical memory"),
            ]
            .spacing(8),
            "Physical memory currently in use and total physical memory.",
        );
        items.push(matched_cards(app, cpu, memory, [false, false]));
    }

    let dark = data.summary.as_ref().and_then(|summary| {
        command(
            app,
            Change::Preference(Preference::AppTheme, !summary.apps_use_light_theme),
        )
    });
    items.push(card(
        column![
            heading("Quick actions"),
            row![
                tip(
                    action("Toggle dark mode", dark),
                    "Change the Windows app theme for the current user."
                ),
                tip(
                    action(
                        "Flush DNS [Admin]",
                        command(app, Change::Admin(AdminCommand::FlushDnsCache))
                    ),
                    "Clear the Windows DNS resolver cache. Requires administrator approval."
                ),
                tip(
                    action("Windows Security ↗", settings::link(app, "link.defender")),
                    "Review Defender and security settings in Windows Security."
                ),
                tip(
                    action("Default Apps ↗", settings::link(app, "link.default_apps")),
                    "Open the Windows page that manages protected default app associations."
                ),
                tip(
                    action(
                        "Storage Cleanup",
                        Some(Message::OverviewTab(OverviewTab::Storage))
                    ),
                    "Review temporary files and reclaim disk space."
                ),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(12),
    ));

    items.push(section(
        "Storage drives",
        "Capacity in use on each fixed drive",
    ));
    if data.drives.is_empty() {
        items.push(placeholder("No storage drives reported."));
    } else {
        let drives = data
            .drives
            .iter()
            .map(|drive| {
                let used = (drive.total_gb - drive.free_gb).max(0.0);
                let percent = if drive.total_gb > 0.0 {
                    (used / drive.total_gb * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let tone = if percent >= 90.0 {
                    Tone::Danger
                } else if percent >= 75.0 {
                    Tone::Warning
                } else {
                    Tone::Accent
                };
                card(
                    column![
                        row![
                            text(&drive.root).size(15).font(SEMIBOLD),
                            text(&drive.label).width(Fill),
                            pill(&drive.file_system, Tone::Neutral),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        tip(
                            meter(percent as f32, 0.0..=100.0, tone),
                            "Portion of this drive’s capacity in use."
                        ),
                        row![
                            muted(format!("{used:.1} of {:.1} GB used", drive.total_gb))
                                .width(Fill),
                            muted(format!("{:.1} GB free", drive.free_gb)),
                        ]
                        .spacing(8),
                    ]
                    .spacing(9),
                )
            })
            .collect();
        items.push(columns(fit_columns(app, 260.0, 0.0, 2), drives, GAP));
    }
    items.push(rename(app, data));
    page(items)
}

fn rename<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(summary) = &data.summary else {
        return placeholder("Computer name unavailable.");
    };
    let current = &summary.computer_name;
    let name = app.computer_name.as_deref().unwrap_or(current);
    let change = AdminCommand::RenameComputer {
        new_name: name.trim().into(),
    };
    let save = (!current.eq_ignore_ascii_case(name.trim())
        && validate_admin_command(&change).is_ok())
    .then(|| command(app, Change::Admin(change)))
    .flatten();
    card(
        column![
            card_header(
                section("Rename PC", "Restart required after renaming."),
                pill("Admin", Tone::Warning)
            ),
            row![
                tip(
                    text_input("Computer name", name)
                        .on_input(Message::ComputerName)
                        .padding([7, 12]),
                    "Enter 1 to 15 letters, digits or hyphens for the computer name."
                ),
                tip(
                    primary("Save name [Admin]", save),
                    "Rename this PC with administrator approval. Restart Windows to apply the new name."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(12),
    )
}

fn storage<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let disk_cleanup = super::disk_cleanup::view(app);
    let Some(storage) = data.and_then(|data| data.storage.as_ref()) else {
        let status = if app.loading() {
            "Reading Windows storage settings…"
        } else {
            "Storage cleanup information unavailable."
        };
        return page(vec![placeholder(status), disk_cleanup]);
    };
    let total = storage.user_temp_mb
        + storage.windows_temp_mb
        + storage.recycle_bin_mb
        + storage.delivery_opt_mb;
    let summary = hero(
        row![
            column![
                eyebrow("Reclaimable space"),
                text(if total >= 1024 {
                    format!("{:.1} GB", total as f64 / 1024.0)
                } else {
                    format!("{total} MB")
                })
                .size(28)
                .font(SEMIBOLD),
                muted("Temporary files, recycled items and update cache"),
            ]
            .spacing(3)
            .width(Fill),
            tip(
                toggle(
                    "Storage Sense",
                    storage.storage_sense_enabled,
                    app.can_change(Domain::Overview),
                    |value| Message::Change(Change::StorageSense(value))
                ),
                "Let Windows reclaim storage automatically."
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    let tile = |title: &'a str, size: String, detail: &'a str, button: View<'a>| {
        card(
            column![
                row![heading(title).width(Fill), pill(size, Tone::Accent)]
                    .spacing(8)
                    .align_y(Alignment::Center),
                muted(detail),
                button,
            ]
            .spacing(10),
        )
    };
    let tiles = vec![
        tile(
            "User Temp",
            format!("{} MB", storage.user_temp_mb),
            "Temporary files created by apps you run.",
            tip(
                action("Clean User Temp", command(app, Change::CleanUserTemp)),
                "Remove temporary files from the current user's temp folder.",
            ),
        ),
        tile(
            "Windows Temp",
            format!("{} MB", storage.windows_temp_mb),
            "System-wide temporary files. Requires administrator approval.",
            tip(
                action(
                    "Clean Windows Temp [Admin]",
                    command(app, Change::Admin(AdminCommand::CleanWindowsTemp)),
                ),
                "Remove files from the Windows temp folder with administrator approval.",
            ),
        ),
        tile(
            "Recycle Bin",
            format!("{} MB", storage.recycle_bin_mb),
            "Deleted items waiting to be removed permanently.",
            row![
                tip(
                    action(
                        "Empty Recycle Bin",
                        confirmation(
                            app,
                            format!(
                                "Permanently delete {} items from the Recycle Bin?",
                                storage.recycle_bin_items
                            ),
                            Change::EmptyRecycleBin,
                        ),
                    ),
                    "Review and confirm permanent removal of recycled files.",
                ),
                muted(format!("{} items", storage.recycle_bin_items)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
        ),
        tile(
            "Delivery Optimization",
            format!("{} MB", storage.delivery_opt_mb),
            "Cached update content shared with other PCs.",
            tip(
                muted("Windows manages this cache automatically."),
                "Delivery Optimization cache size reported by Windows.",
            ),
        ),
    ];
    page(vec![
        summary,
        columns(fit_columns(app, 280.0, 0.0, 2), tiles, GAP),
        disk_cleanup,
    ])
}

fn environment<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let query = app.filter.trim().to_lowercase();
    let set = AdminCommand::SetSystemEnvVar {
        name: app.system_env_name.trim().into(),
        value: Some(app.system_env_value.clone()),
    };
    let save = validate_admin_command(&set)
        .ok()
        .and_then(|_| command(app, Change::Admin(set)));
    let mut system = column![
        card_header(
            section(
                "System environment variables",
                "Shared by every user on this PC"
            ),
            pill("Admin", Tone::Warning)
        ),
        well(
            row![
                tip(
                    text_input("Variable name", &app.system_env_name)
                        .on_input(Message::SystemEnvName)
                        .padding([7, 10]),
                    "Enter the name of a system-wide environment variable."
                ),
                tip(
                    text_input("Value", &app.system_env_value)
                        .on_input(Message::SystemEnvValue)
                        .padding([7, 10]),
                    "Enter the value to store for all Windows users."
                ),
                tip(
                    primary("Save [Admin]", save),
                    "Add or update this system variable with administrator approval."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
    ]
    .spacing(10);
    let mut any = false;
    for item in data
        .system_env
        .iter()
        .filter(|item| filtered(&query, &item.name) || filtered(&query, &item.value))
    {
        any = true;
        system = system.push(divider()).push(
            row![
                column![
                    text(&item.name).font(SEMIBOLD),
                    muted(&item.value).wrapping(text::Wrapping::WordOrGlyph)
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    destructive(
                        "Remove [Admin]",
                        validate_admin_command(&AdminCommand::SetSystemEnvVar {
                            name: item.name.clone(),
                            value: None,
                        })
                        .ok()
                        .and_then(|_| {
                            confirmation(
                                app,
                                format!("Remove system variable {}?", item.name),
                                Change::Admin(AdminCommand::SetSystemEnvVar {
                                    name: item.name.clone(),
                                    value: None,
                                }),
                            )
                        })
                    ),
                    "Review and remove this variable for all Windows users."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    if !any {
        system = system.push(muted("No matching system variables."));
    }

    let mut credentials = column![section(
        "Credential Manager",
        "Saved sign-ins for networks, apps and websites"
    )]
    .spacing(10);
    let mut matches = data
        .credentials
        .iter()
        .filter(|item| {
            filtered(&query, &item.target_name)
                || filtered(&query, &item.user_name)
                || filtered(&query, &item.kind)
        })
        .peekable();
    if matches.peek().is_none() {
        credentials = credentials.push(muted("No matching credentials."));
    }
    for item in matches {
        credentials = credentials.push(divider()).push(
            row![
                column![
                    text(&item.target_name).wrapping(text::Wrapping::WordOrGlyph),
                    row![
                        muted(&item.user_name),
                        pill(&item.kind, Tone::Neutral),
                        muted(&item.persistence),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .wrap(),
                ]
                .width(Fill)
                .spacing(4),
                tip(
                    destructive(
                        "Delete",
                        confirmation(
                            app,
                            format!("Delete the saved credential for {}?", item.target_name),
                            Change::DeleteCredential(item.target_name.clone())
                        )
                    ),
                    "Review and delete this credential from Windows Credential Manager."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    page(vec![
        search_filter(
            app,
            "Search variables and credentials",
            "Filter variables by name or value and credentials by target, user or type.",
        ),
        user_environment(app, data),
        card(system),
        card(credentials),
    ])
}

fn user_environment<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let name = app.env_name.trim();
    let save = (!name.is_empty())
        .then(|| {
            command(
                app,
                Change::EnvVar(name.into(), Some(app.env_value.clone())),
            )
        })
        .flatten();
    let mut items = column![
        section("User environment variables", "Apply to your account only"),
        well(
            row![
                tip(
                    text_input("Variable name", &app.env_name)
                        .on_input(Message::EnvName)
                        .padding([7, 10]),
                    "Enter a new name or the name of an existing user variable."
                ),
                tip(
                    text_input("Value", &app.env_value)
                        .on_input(Message::EnvValue)
                        .padding([7, 10]),
                    "Enter the value to store for this Windows user."
                ),
                tip(
                    primary("Save", save),
                    "Add or update the named user environment variable."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
    ]
    .spacing(10);
    let query = app.filter.trim().to_lowercase();
    let mut matches = data
        .env_vars
        .iter()
        .filter(|item| filtered(&query, &item.name) || filtered(&query, &item.value))
        .peekable();
    if matches.peek().is_none() {
        items = items.push(muted("No matching user variables."));
    }
    for item in matches {
        items = items.push(divider()).push(
            row![
                column![
                    text(&item.name).font(SEMIBOLD),
                    muted(&item.value).wrapping(text::Wrapping::WordOrGlyph)
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    destructive(
                        "Remove",
                        command(app, Change::EnvVar(item.name.clone(), None))
                    ),
                    "Remove this variable from the current user’s environment."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    card(items)
}
