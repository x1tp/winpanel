use super::*;
use crate::app::{StagedPreset, StreamlineTab};
use core_model::{
    rpc::AdminCommand,
    streamline::{
        ProcessGroupKind, ProcessInventory, RunningProcessItem, StreamlineCatalogEntry,
        StreamlineCategory, StreamlineItemState, StreamlineOverview, StreamlinePreset,
        StreamlineRisk, StreamlineTweakId, TweakLiveStatus, catalog, catalog_entry,
    },
};
use iced::widget::column;
use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamlinePreview {
    pub to_apply: Vec<StreamlineTweakId>,
    pub already_streamlined: usize,
    pub not_supported_on_edition: usize,
    pub not_present: usize,
    pub requires_admin: bool,
}

pub fn compute_streamline_preview(
    overview: &StreamlineOverview,
    requested: &[StreamlineTweakId],
) -> StreamlinePreview {
    let mut seen = HashSet::new();
    let mut preview = StreamlinePreview::default();
    for &id in requested.iter().filter(|&&id| seen.insert(id)) {
        let status = if overview.is_home && catalog_entry(id).pro_plus_only {
            TweakLiveStatus::NotSupportedOnEdition
        } else {
            overview
                .items
                .iter()
                .find(|item| item.id == id)
                .map_or(TweakLiveStatus::Unavailable, |item| item.status)
        };
        match status {
            TweakLiveStatus::Streamlined => preview.already_streamlined += 1,
            TweakLiveStatus::NotSupportedOnEdition => preview.not_supported_on_edition += 1,
            TweakLiveStatus::NotPresent | TweakLiveStatus::Unavailable => preview.not_present += 1,
            TweakLiveStatus::DefaultOrUnchanged | TweakLiveStatus::ResetByWindows => {
                preview.to_apply.push(id);
            }
        }
    }
    preview.requires_admin = preview
        .to_apply
        .iter()
        .any(|&id| catalog_entry(id).requires_admin);
    preview
}

pub fn view<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let count = app
        .streamline_overview()
        .map_or(0, |overview| overview.active_changes_count);
    let changes_label = if count == 0 {
        "Changes".into()
    } else {
        format!("Changes ({count})")
    };
    let tabs = segmented(
        [
            (
                "Tune-up".into(),
                StreamlineTab::TuneUp,
                "Preview presets and manage individual settings.",
            ),
            (
                "What's running".into(),
                StreamlineTab::Running,
                "Inspect processes and their private memory.",
            ),
            (
                changes_label,
                StreamlineTab::Changes,
                "Review or restore tracked settings.",
            ),
        ]
        .into_iter()
        .map(|(label, tab, description)| {
            (
                label,
                tab == app.streamline_tab,
                Message::StreamlineTab(tab),
                description,
            )
        })
        .collect(),
    );

    let content = match (app.streamline_tab, data) {
        (_, Some(data)) if !data.errors.is_empty() => placeholder(data.errors.join("\n")),
        (StreamlineTab::TuneUp, Some(data)) => tune_up(app, &data.streamline),
        (StreamlineTab::Running, Some(data)) => running(app, &data.processes),
        (StreamlineTab::Changes, Some(data)) => changes(app, &data.streamline),
        (_, _) if app.loading() => placeholder("Reading Windows settings…"),
        _ => placeholder("Streamline is unavailable. Select Refresh to try again."),
    };
    page(vec![tabs, content])
}

fn skipped_summary(preview: &StreamlinePreview) -> String {
    let mut labels = Vec::new();
    if preview.already_streamlined > 0 {
        labels.push(format!(
            "{} already streamlined",
            preview.already_streamlined
        ));
    }
    if preview.not_supported_on_edition > 0 {
        labels.push(format!(
            "{} Pro/Enterprise only",
            preview.not_supported_on_edition
        ));
    }
    if preview.not_present > 0 {
        labels.push(format!("{} missing or unavailable", preview.not_present));
    }
    labels.join(" · ")
}

fn tune_up<'a>(app: &'a App, overview: &'a StreamlineOverview) -> View<'a> {
    let tiles = StreamlinePreset::ALL
        .iter()
        .map(|&preset| {
            let preview = compute_streamline_preview(overview, preset.tweaks());
            let count = preview.to_apply.len();
            let skipped = skipped_summary(&preview);
            let summary = if preview.already_streamlined == preset.tweaks().len() {
                "Already applied".into()
            } else if skipped.is_empty() {
                format!("{count} changes available")
            } else {
                format!("{count} changes · {skipped}")
            };
            button(
                column![
                    heading(preset.title()),
                    muted(preset.promise()),
                    text(summary).size(13)
                ]
                .spacing(8)
                .width(Fill),
            )
            .style(theme::tile_button(
                app.streamline_preset.is_some_and(|s| s.preset == preset),
            ))
            .padding(14)
            .width(Fill)
            .on_press(Message::StageStreamlinePreset(preset))
            .into()
        })
        .collect();

    let mut body = vec![columns(if wide(app) { 3 } else { 1 }, tiles, GAP)];
    if let Some(staged) = app.streamline_preset {
        body.push(preset_preview(app, overview, staged));
    }
    let entries = catalog();
    for &category in StreamlineCategory::ALL {
        let mut rows = Column::new().spacing(12).push(heading(category.label()));
        for entry in entries.iter().filter(|entry| entry.category == category) {
            rows = rows.push(divider()).push(catalog_row(app, overview, entry));
        }
        body.push(card(rows));
    }
    body.push(consumer_apps(app, overview));
    body.push(card(column![
        heading("What Streamline deliberately doesn't do"),
        text("• Windows Defender & Tamper Protection\n• Windows Update\n• Search Indexing (WSearch)\n• Xbox & Gaming services\n• Microsoft Store\n• Edge & UCPD default associations\n• Core OS services (DiagTrack, SysMain, WerSvc)").size(14),
        action("Manage Camera, Mic & Location in Privacy →", Some(Message::Navigate(Domain::Privacy))),
    ].spacing(10)));
    page(body)
}

fn preset_preview<'a>(
    app: &'a App,
    overview: &'a StreamlineOverview,
    staged: StagedPreset,
) -> View<'a> {
    let preview = compute_streamline_preview(overview, staged.preset.tweaks());
    let count = preview.to_apply.len();
    let skipped = skipped_summary(&preview);
    let skipped_count = staged.preset.tweaks().len() - count;
    let enabled = app.can_change(Domain::Streamline) && count > 0;
    let mut body = column![
        eyebrow("Pre-Apply Preview"),
        heading(staged.preset.title()),
        text(format!(
            "{count} changes to apply · {skipped_count} skipped"
        )),
        (!skipped.is_empty()).then(|| muted(skipped)),
    ]
    .spacing(9);
    for item in preview.to_apply.iter().map(|&id| catalog_entry(id)) {
        body = body.push(
            column![
                text(format!("{} — {}", item.title, item.what_changes)).size(14),
                (item.risk == StreamlineRisk::Tradeoff).then(|| {
                    text(format!("What you lose: {}", item.what_you_lose))
                        .size(13)
                        .style(|theme| theme::tone_text(theme, Tone::Warning))
                }),
            ]
            .spacing(3),
        );
    }
    if count > 0 {
        body = body.push(subtle(
            if staged.exact_details {
                "Hide exact before -> after details"
            } else {
                "Show exact before -> after details"
            },
            Some(Message::ToggleStreamlineExactDetails),
        ));
        if staged.exact_details {
            let details = preview
                .to_apply
                .iter()
                .filter_map(|id| overview.items.iter().find(|item| item.id == *id))
                .map(|item| {
                    let entry = catalog_entry(item.id);
                    let (target, value) = entry
                        .technical_target
                        .rsplit_once(" = ")
                        .or_else(|| entry.technical_target.rsplit_once(" -> "))
                        .unwrap_or((entry.technical_target, entry.what_changes));
                    format!(
                        "{target}\nBefore: {}\nAfter: {value}",
                        item.current_value_label
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            body = body.push(technical(details));
        }
    }
    let suffix = if preview.requires_admin || staged.restore_point {
        " [Admin]"
    } else {
        ""
    };
    card(
        body.push(
            checkbox(staged.restore_point)
                .label("Create System Restore point first [Admin]")
                .on_toggle_maybe(enabled.then_some(Message::StreamlineRestorePoint)),
        )
        .push(
            preview.requires_admin.then(|| {
                muted("Elevated settings are applied together in one administrator prompt.")
            }),
        )
        .push(
            (preview.requires_admin && staged.restore_point)
                .then(|| muted("The restore point uses a separate administrator prompt.")),
        )
        .push(
            row![
                primary(
                    format!("Apply {count} changes{suffix}"),
                    enabled.then_some(Message::ApplyStreamlinePreset)
                ),
                action("Cancel", Some(Message::CancelStreamlinePreset)),
            ]
            .spacing(8)
            .wrap(),
        ),
    )
}

fn technical(value: String) -> View<'static> {
    well(
        text(value)
            .size(13)
            .font(iced::Font::MONOSPACE)
            .wrapping(text::Wrapping::WordOrGlyph),
    )
}

fn status_pill(status: TweakLiveStatus) -> View<'static> {
    let (label, tone) = match status {
        TweakLiveStatus::Streamlined => ("Streamlined", Tone::Success),
        TweakLiveStatus::ResetByWindows => ("Reset by Windows", Tone::Warning),
        TweakLiveStatus::NotSupportedOnEdition => ("Pro/Enterprise only", Tone::Neutral),
        TweakLiveStatus::NotPresent => ("Not present", Tone::Neutral),
        TweakLiveStatus::Unavailable => ("Unavailable", Tone::Neutral),
        TweakLiveStatus::DefaultOrUnchanged => ("Unchanged", Tone::Neutral),
    };
    pill(label, tone)
}

fn apply_one(id: StreamlineTweakId) -> Change {
    Change::StreamlineApply {
        tweaks: vec![id],
        create_restore_point: false,
    }
}

fn admin_label(label: &str, admin: bool) -> String {
    if admin {
        format!("{label} [Admin]")
    } else {
        label.into()
    }
}

fn catalog_row<'a>(
    app: &App,
    overview: &StreamlineOverview,
    entry: &StreamlineCatalogEntry,
) -> View<'a> {
    let state = overview.items.iter().find(|item| item.id == entry.id);
    let status = state.map_or(TweakLiveStatus::Unavailable, |item| item.status);
    let tracked = state.is_some_and(|item| item.baseline.is_some());
    let (risk, tone) = match entry.risk {
        StreamlineRisk::Safe => ("Safe", Tone::Neutral),
        StreamlineRisk::Tradeoff => ("Feature trade-off", Tone::Warning),
    };
    let control = match status {
        TweakLiveStatus::NotSupportedOnEdition => entry.settings_fallback_uri.map(|uri| {
            action(
                "Open in Windows Settings ↗",
                command(app, Change::DeepLink(uri.into())),
            )
        }),
        TweakLiveStatus::Streamlined if tracked => Some(action(
            "Revert",
            command(app, Change::StreamlineRevert(vec![entry.id])),
        )),
        TweakLiveStatus::DefaultOrUnchanged | TweakLiveStatus::ResetByWindows => Some(action(
            admin_label("Apply", entry.requires_admin),
            command(app, apply_one(entry.id)),
        )),
        _ => None,
    };
    let expanded = app.streamline_details.contains(&entry.id);
    column![
        row![
            column![
                text(entry.title).font(SEMIBOLD),
                muted(entry.what_changes),
                muted(format!("What you lose: {}", entry.what_you_lose))
            ]
            .spacing(3)
            .width(Fill),
            column![status_pill(status), control]
                .spacing(6)
                .align_x(Alignment::End),
        ]
        .align_y(Alignment::Center)
        .spacing(12),
        row![
            pill(risk, tone),
            entry.requires_admin.then(|| pill("Admin", Tone::Neutral)),
            entry
                .requires_signout
                .then(|| pill("Sign-out", Tone::Neutral)),
            entry
                .requires_restart
                .then(|| pill("Restart", Tone::Neutral)),
            subtle(
                if expanded { "Hide details" } else { "Details" },
                Some(Message::ToggleStreamlineDetails(entry.id))
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap(),
        expanded.then(|| technical(format!(
            "{}\nCurrent: {}",
            entry.technical_target,
            state.map_or("Unavailable", |item| item.current_value_label.as_str())
        ))),
    ]
    .spacing(6)
    .into()
}

fn inline_confirmation<'a>(
    app: &'a App,
    matches: impl FnOnce(&Change) -> bool,
) -> Option<View<'a>> {
    let (_, prompt, change) = app.pending_change.as_ref()?;
    matches(change).then(|| {
        banner(
            Tone::Warning,
            column![
                text(prompt).wrapping(text::Wrapping::WordOrGlyph),
                row![
                    danger(
                        "Confirm",
                        app.can_change(Domain::Streamline)
                            .then_some(Message::ConfirmChange)
                    ),
                    action("Cancel", Some(Message::CancelConfirmation)),
                ]
                .spacing(8),
            ]
            .spacing(8),
        )
    })
}

fn consumer_apps<'a>(app: &'a App, overview: &'a StreamlineOverview) -> View<'a> {
    let mut rows = column![
        heading("Optional consumer apps"),
        muted("One-way removal for the current user — reinstall anytime from Microsoft Store. Separate from reversible presets."),
    ].spacing(10);
    for item in &overview.consumer_apps {
        let control = if item.installed {
            destructive(
                "Remove",
                confirmation(
                    app,
                    item.warning.clone(),
                    Change::StreamlineRemoveConsumerApp(item.family_name.clone()),
                ),
            )
        } else {
            action(
                "Reinstall in Store ↗",
                command(app, Change::DeepLink(item.store_url.clone())),
            )
        };
        rows = rows.push(setting_row(
            &item.display_name,
            None,
            row![
                if item.installed {
                    pill("Installed", Tone::Success)
                } else {
                    pill("Not installed", Tone::Neutral)
                },
                control,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ));
        if let Some(prompt) = inline_confirmation(app, |change| {
            matches!(
                change, Change::StreamlineRemoveConsumerApp(family) if family == &item.family_name
            )
        }) {
            rows = rows.push(prompt);
        }
    }
    card(rows)
}

fn running<'a>(app: &'a App, inventory: &'a ProcessInventory) -> View<'a> {
    let groups = [
        (
            ProcessGroupKind::ActiveApps,
            inventory.active_apps_private_mb,
            Tone::Accent,
        ),
        (
            ProcessGroupKind::BackgroundStartup,
            inventory.background_private_mb,
            Tone::Success,
        ),
        (
            ProcessGroupKind::WindowsServices,
            inventory.services_private_mb,
            Tone::Warning,
        ),
        (
            ProcessGroupKind::WindowsCore,
            inventory.core_private_mb,
            Tone::Neutral,
        ),
    ];
    let total: f32 = groups.iter().map(|(_, mb, _)| mb).sum();
    let mut bar = Row::new().spacing(2).width(Fill);
    let mut legend = Row::new().spacing(8);
    for (group, mb, tone) in groups {
        if mb > 0.0 {
            let portion = ((mb / total * 10_000.0).round() as u16).max(1);
            bar = bar.push(
                container(Space::new().height(10))
                    .width(FillPortion(portion))
                    .style(move |theme| {
                        container::Style::default().background(theme::tokens(theme).tone(tone))
                    }),
            );
        }
        let count = inventory
            .items
            .iter()
            .filter(|item| item.group == group)
            .count();
        legend = legend.push(pill(
            format!("{} · {mb:.0} private MB · {count}", group.label()),
            tone,
        ));
    }
    let mut body = vec![
        hero(
            column![
                card_header(
                    heading("Processes & private memory"),
                    action(
                        "Refresh",
                        (!app.busy && app.countdown.remaining().is_none())
                            .then_some(Message::RefreshProcesses)
                    )
                ),
                text(format!(
                    "{} processes · {} Service Hosts · {:.2} GB attributed private RAM",
                    inventory.total_processes,
                    inventory.svchost_count,
                    total / 1024.0
                )),
                bar,
                legend.wrap(),
            ]
            .spacing(12),
        ),
        banner(
            Tone::Accent,
            text(format!(
                "This PC has {:.1} GB RAM. On PCs with more than 3.5 GB RAM, Windows 11 intentionally runs many services in separate svchost.exe processes. This is normal and helps keep a failure in one service from affecting others.",
                inventory.total_ram_gb,
            )),
        ),
        filter_bar(app, "Search processes, paths or hosted services", &[]),
    ];
    let query = app.filter.trim().to_lowercase();
    let mut matches = Vec::new();
    for &group in ProcessGroupKind::ALL {
        matches.clear();
        matches.extend(inventory.items.iter().filter(|item| {
            item.group == group
                && (filtered(&query, &item.name)
                    || filtered(&query, &item.display_label)
                    || filtered(&query, &item.exe_path)
                    || item
                        .hosted_services
                        .iter()
                        .any(|service| filtered(&query, service)))
        }));
        let collapsed = app.collapsed_process_groups.contains(&group);
        let mut rows = column![subtle(
            format!(
                "{} {} ({})",
                if collapsed { "▸" } else { "▾" },
                group.label(),
                matches.len()
            ),
            Some(Message::ToggleProcessGroup(group)),
        )]
        .spacing(8);
        if !collapsed {
            const INITIAL_ROWS: usize = 40;
            let show_all = app.full_process_groups.contains(&group);
            let limit = if show_all {
                matches.len()
            } else {
                INITIAL_ROWS
            };
            for item in matches.iter().take(limit) {
                rows = rows.push(process_row(app, item));
            }
            if matches.is_empty() {
                rows = rows.push(muted("No matching processes"));
            } else if matches.len() > limit {
                rows = rows.push(action(
                    format!("Show all ({})", matches.len()),
                    Some(Message::ShowAllProcesses(group)),
                ));
            }
        }
        body.push(card(rows));
    }
    page(body)
}

fn process_row<'a>(app: &App, item: &'a RunningProcessItem) -> View<'a> {
    let memory = item
        .private_mb
        .map_or_else(|| "Protected".into(), |mb| format!("{mb:.1} private MB"));
    let mut caption = format!("{} · PID {} · {memory}", item.name, item.pid);
    let control: Option<View<'a>> = match item.group {
        ProcessGroupKind::ActiveApps => None,
        ProcessGroupKind::BackgroundStartup => item
            .matched_startup_id
            .as_ref()
            .map(|id| {
                let name = item
                    .matched_startup_name
                    .as_ref()
                    .unwrap_or(&item.display_label);
                action(
                    "Don't start at sign-in",
                    command(app, Change::Startup(id.clone(), name.clone(), false)),
                )
            })
            .map(View::from),
        ProcessGroupKind::WindowsServices => {
            if !item.hosted_services.is_empty() {
                caption.push_str(&format!(" · {}", item.hosted_services.join(", ")));
            }
            item.hosted_services
                .first()
                .map(|service| {
                    action(
                        "Open in Services →",
                        Some(Message::OpenStreamlineService(service.clone())),
                    )
                })
                .map(View::from)
        }
        ProcessGroupKind::WindowsCore => Some(pill("Protected core", Tone::Neutral)),
    };
    list_row(setting_row(&item.display_label, Some(caption), control))
}

fn changes<'a>(app: &'a App, overview: &'a StreamlineOverview) -> View<'a> {
    let tracked: Vec<&StreamlineItemState> = overview
        .items
        .iter()
        .filter(|item| item.baseline.is_some())
        .collect();
    let restore = (!tracked.is_empty())
        .then(|| {
            confirmation(
                app,
                format!(
                    "Restore the original values for {} tracked settings?",
                    tracked.len()
                ),
                Change::StreamlineRevert(tracked.iter().map(|item| item.id).collect()),
            )
        })
        .flatten();
    let mut body = vec![card(
        column![
            heading("Safety & Restore"),
            row![
                action(
                    "Create System Restore point [Admin]",
                    command(
                        app,
                        Change::Admin(AdminCommand::CreateSystemRestorePoint {
                            description: "WinPanel Manual Restore Point".into()
                        })
                    )
                ),
                action(
                    "Export undo .reg",
                    command(app, Change::StreamlineExportUndoReg)
                ),
                action("Restore all Streamline changes", restore),
            ]
            .spacing(8)
            .wrap(),
            inline_confirmation(app, |change| matches!(change, Change::StreamlineRevert(_))),
        ]
        .spacing(10),
    )];
    let reset = overview.reset_by_windows_count;
    if reset > 0 {
        body.push(banner(Tone::Warning, text(format!(
            "{reset} tracked setting{} changed since Streamline applied {}. Windows Update or another tool may have reverted {}.",
            if reset == 1 { "" } else { "s" },
            if reset == 1 { "it" } else { "them" },
            if reset == 1 { "it" } else { "them" },
        ))));
    }
    let mut rows = column![heading("Tracked changes")].spacing(10);
    if tracked.is_empty() {
        rows = rows.push(muted("No Streamline changes are tracked yet."));
    }
    for item in tracked {
        let Some(baseline) = &item.baseline else {
            continue;
        };
        let entry = catalog_entry(item.id);
        let reset = item.status == TweakLiveStatus::ResetByWindows;
        rows = rows.push(divider()).push(
            column![
                card_header(text(entry.title).font(SEMIBOLD), status_pill(item.status)),
                muted(format!(
                    "{} → {}",
                    baseline.original_label, item.current_value_label
                )),
                row![
                    action(
                        "Revert",
                        command(app, Change::StreamlineRevert(vec![item.id]))
                    ),
                    reset.then(|| action(
                        admin_label("Reapply", entry.requires_admin),
                        command(app, apply_one(item.id))
                    )),
                    reset.then(|| subtle(
                        "Keep Windows' value",
                        command(app, Change::StreamlineDismissBaseline(item.id))
                    )),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(7),
        );
    }
    body.push(card(rows));
    page(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamline_preview_filters_already_set_and_home_only() {
        use StreamlineTweakId::*;
        use TweakLiveStatus::*;
        let mut overview = Data::default().streamline;
        overview.is_home = true;
        overview.items = [
            (AdvertisingId, Streamlined),
            (DisableFaxService, NotPresent),
            (DiagnosticDataRequired, NotSupportedOnEdition),
            (TailoredExperiences, DefaultOrUnchanged),
            (DisableRetailDemo, DefaultOrUnchanged),
        ]
        .into_iter()
        .map(|(id, status)| StreamlineItemState {
            id,
            status,
            current_value_label: String::new(),
            baseline: None,
        })
        .collect();
        let requested = [
            AdvertisingId,
            DisableFaxService,
            DiagnosticDataRequired,
            TailoredExperiences,
            TailoredExperiences,
        ];
        assert_eq!(
            compute_streamline_preview(&overview, &requested),
            StreamlinePreview {
                to_apply: vec![TailoredExperiences],
                already_streamlined: 1,
                not_supported_on_edition: 1,
                not_present: 1,
                requires_admin: false,
            }
        );
        let preview =
            compute_streamline_preview(&overview, &[DisableRetailDemo, TailoredExperiences]);
        assert_eq!(
            preview.to_apply,
            vec![DisableRetailDemo, TailoredExperiences]
        );
        assert!(preview.requires_admin);
    }
}
