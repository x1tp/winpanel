use super::{
    GAP, View, action, banner, card, danger, destructive, heading, meter, muted, pill, placeholder,
    primary, section, segmented, subtle, well,
};
use crate::disk_cleanup_state::{ActiveDiskScan, DiskCleanupState, DiskCleanupTab, display_path};
use crate::{
    app::{App, Message},
    theme::{self, SEMIBOLD, Tone},
};
use core_model::disk_cleanup::{
    CleanupFileEntry, DiskScanResult, FolderUsage, RecycleReport, format_bytes,
};
use iced::{
    Alignment, Fill,
    widget::{Column, Row, Text, checkbox, column, row, text, text_input},
};
use std::{path::Path, sync::atomic::Ordering};

pub(super) fn view(app: &App) -> View<'_> {
    let disk = &app.disk_cleanup;
    let mut content = column![controls(app)].spacing(GAP).width(Fill);
    if let Some(scan) = &disk.active_scan {
        content = content.push(progress(scan));
    }
    if let Some((is_error, notice)) = &disk.notice {
        let tone = if *is_error {
            Tone::Danger
        } else {
            Tone::Neutral
        };
        content = content.push(banner(tone, path_text(notice.as_str())));
    }
    if let Some(report) = &disk.last_report {
        content = content.push(recycle_report(report));
    }
    if let Some(result) = &disk.result {
        if result.cancelled {
            content = content.push(banner(
                Tone::Warning,
                text("Partial scan: cancelled before finishing."),
            ));
        }
        content = content.push(results(disk, result));
    }
    content.into()
}

fn controls(app: &App) -> View<'_> {
    let disk = &app.disk_cleanup;
    let enabled = disk.can_start_scan();
    let mut targets = Row::new().spacing(8);
    if let Some(specs) = app.specs_data() {
        for drive in specs
            .drives
            .iter()
            .filter(|drive| is_fixed_drive(&drive.root))
        {
            targets = targets.push(action(
                &drive.root,
                enabled.then(|| Message::DiskTarget(drive.root.clone())),
            ));
        }
    }
    targets = targets
        .push(action(
            "User Temp",
            enabled.then(|| Message::DiskTarget(display_path(&std::env::temp_dir()))),
        ))
        .push(action(
            "Choose folder…",
            enabled.then_some(Message::DiskChooseFolder),
        ));

    let start = (enabled && !disk.target.trim().is_empty()).then_some(Message::DiskStartScan(None));
    let mut path = text_input(r"Drive or folder path, e.g. C:\", &disk.target)
        .padding(8)
        .on_input_maybe(enabled.then_some(Message::DiskTarget));
    let scan_button = if let Some(scan) = &disk.active_scan {
        if scan.cancel.load(Ordering::Relaxed) {
            action("Cancelling…", None)
        } else {
            action("Cancel scan", Some(Message::DiskCancelScan)).style(theme::warning_button)
        }
    } else {
        path = path.on_submit_maybe(start.clone());
        primary("Scan", start)
    };

    card(
        column![
            section(
                "Disk usage & safe cleanup",
                "Scan any drive or folder for largest files, folder totals and old temporary files. Nothing is selected or deleted automatically; cleanup moves verified files to the Recycle Bin.",
            ),
            targets.wrap(),
            row![path, scan_button].spacing(8).align_y(Alignment::Center),
            row![
                subtle("Open Recycle Bin ↗", Some(Message::DiskOpenRecycleBin)),
                action("Export JSON", (enabled && disk.result.is_some()).then_some(Message::DiskExportReport)),
            ].spacing(8).wrap(),
        ]
        .spacing(12),
    )
}

/// The Specs list also includes removable drives. Quick targets use fixed drives only.
fn is_fixed_drive(root: &str) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root_path: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let root: Vec<_> = root.encode_utf16().chain(std::iter::once(0)).collect();
    // The buffer is NUL-terminated and remains live for the duration of the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
}

fn path_text<'a>(label: impl text::IntoFragment<'a>) -> Text<'a> {
    text(label)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
}

fn progress(scan: &ActiveDiskScan) -> View<'_> {
    let stats = &scan.progress;
    let mut content = column![
        heading(format!("Scanning {}…", display_path(&scan.root)))
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph),
        muted(format!(
            "{} files scanned · {} · {} skipped",
            stats.files,
            format_bytes(stats.bytes),
            stats.skipped,
        )),
    ]
    .spacing(8);
    if !stats.current.is_empty() {
        content = content.push(well(
            path_text(display_path(Path::new(&stats.current))).font(iced::Font::MONOSPACE),
        ));
    }
    card(content)
}

fn recycle_report(report: &RecycleReport) -> View<'_> {
    let tone = if report.failures.is_empty() {
        Tone::Success
    } else {
        Tone::Warning
    };
    let mut content = column![text(format!(
        "{} files · {} moved to the Recycle Bin.",
        report.succeeded.len(),
        format_bytes(report.bytes)
    ))]
    .spacing(6);
    if !report.failures.is_empty() {
        content = content.push(heading(format!(
            "{} files could not be moved",
            report.failures.len()
        )));
        for (path, error) in &report.failures {
            content = content.push(path_text(format!("{} · {error}", display_path(path))));
        }
    }
    banner(tone, content)
}

fn results<'a>(disk: &'a DiskCleanupState, result: &'a DiskScanResult) -> View<'a> {
    let stats = &result.progress;
    let mut root = row![path_text(display_path(&result.root)).font(SEMIBOLD)]
        .spacing(8)
        .align_y(Alignment::Center);
    if let Some(parent) = result.root.parent() {
        root = root.push(action("Up", scan_folder(disk, parent)));
    }
    let summary = card(column![
        root,
        muted(format!(
            "Scanned {} files · {} · {} skipped · {:.1} s",
            stats.files, format_bytes(stats.bytes), stats.skipped, result.elapsed_seconds
        )),
        muted("Sizes are logical bytes. Windows system folders, cloud placeholders and links are skipped."),
    ].spacing(6));

    let tabs = segmented(vec![
        (
            format!("Largest files ({})", result.largest.len()),
            disk.tab == DiskCleanupTab::Largest,
            Message::DiskTab(DiskCleanupTab::Largest),
            "Browse the largest files found in the scan.",
        ),
        (
            format!("Folders ({})", result.folders.len()),
            disk.tab == DiskCleanupTab::Folders,
            Message::DiskTab(DiskCleanupTab::Folders),
            "Browse scanned folder totals and open subfolders.",
        ),
        (
            format!("Old temp files ({})", result.temporary.len()),
            disk.tab == DiskCleanupTab::Temporary,
            Message::DiskTab(DiskCleanupTab::Temporary),
            "Browse temporary files older than 24 hours.",
        ),
    ]);
    let mut content = column![
        summary,
        tabs,
        text_input("Filter by name or path", &disk.filter)
            .on_input(Message::DiskFilter)
            .padding(8),
    ]
    .spacing(GAP);
    if !disk.selected.is_empty() {
        let bytes = disk.selected_bytes();
        content = content.push(selection_bar(disk, bytes));
        if disk.review_open {
            content = content.push(review(disk, bytes));
        }
    }

    let query = disk.filter.trim().to_lowercase();
    let (rows, remaining) = match disk.tab {
        DiskCleanupTab::Folders => visible_rows(
            result
                .folders
                .iter()
                .filter(|folder| matches_path(&folder.path, &query)),
            disk.visible_limit,
            |folder| folder_row(disk, folder, stats.bytes),
        ),
        DiskCleanupTab::Largest | DiskCleanupTab::Temporary => {
            let entries = if disk.tab == DiskCleanupTab::Largest {
                &result.largest
            } else {
                &result.temporary
            };
            visible_rows(
                entries
                    .iter()
                    .filter(|entry| matches_path(&entry.path, &query)),
                disk.visible_limit,
                |entry| file_row(disk, entry),
            )
        }
    };
    if rows.is_empty() {
        content = content.push(placeholder(if query.is_empty() {
            "No entries in this scan."
        } else {
            "No entries match the filter."
        }));
    } else {
        content = content.push(Column::with_children(rows).spacing(8).width(Fill));
    }
    if remaining > 0 {
        content = content.push(action(
            format!("Show more ({remaining} remaining)"),
            Some(Message::DiskShowMore),
        ));
    }
    content.into()
}

fn visible_rows<'a, T>(
    mut entries: impl Iterator<Item = T>,
    limit: usize,
    row: impl FnMut(T) -> View<'a>,
) -> (Vec<View<'a>>, usize) {
    let rows = entries.by_ref().take(limit).map(row).collect();
    (rows, entries.count())
}

fn matches_path(path: &Path, query: &str) -> bool {
    query.is_empty() || display_path(path).to_lowercase().contains(query)
}

fn item_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || display_path(path),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn scan_folder(disk: &DiskCleanupState, path: &Path) -> Option<Message> {
    disk.can_start_scan()
        .then(|| Message::DiskStartScan(Some(path.to_path_buf())))
}

fn selection_bar(disk: &DiskCleanupState, bytes: u64) -> View<'_> {
    banner(
        Tone::Accent,
        row![
            text(format!(
                "{} selected · {}",
                disk.selected.len(),
                format_bytes(bytes)
            ))
            .font(SEMIBOLD),
            subtle(
                "Clear",
                (!disk.recycling).then_some(Message::DiskClearSelection)
            ),
            destructive(
                "Review & move to Recycle Bin",
                disk.can_select().then_some(Message::DiskOpenReview)
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap(),
    )
}

fn review(disk: &DiskCleanupState, bytes: u64) -> View<'_> {
    const PREVIEW_COUNT: usize = 12;
    let mut paths = column![].spacing(6).width(Fill);
    for entry in disk.selected_entries().take(PREVIEW_COUNT) {
        paths = paths.push(
            row![
                path_text(display_path(&entry.path)),
                pill(format_bytes(entry.size), Tone::Neutral),
            ]
            .spacing(8),
        );
    }
    if disk.selected.len() > PREVIEW_COUNT {
        paths = paths.push(muted(format!(
            "+ {} more files",
            disk.selected.len() - PREVIEW_COUNT
        )));
    }
    card(column![
        heading("Review files to move to the Recycle Bin"),
        text(format!("{} files · {}", disk.selected.len(), format_bytes(bytes))),
        well(paths),
        banner(Tone::Warning, text(
            "Moving files to the Recycle Bin does not free disk space immediately. Open the Recycle Bin in Windows to restore or empty them.",
        )),
        row![
            danger(
                if disk.recycling { "Moving files…" } else { "Move to Recycle Bin" },
                disk.can_start_scan().then_some(Message::DiskConfirmRecycle),
            ),
            action("Cancel", (!disk.recycling).then_some(Message::DiskCancelReview)),
        ].spacing(8).wrap(),
    ].spacing(10))
}

fn folder_row<'a>(disk: &DiskCleanupState, folder: &FolderUsage, total: u64) -> View<'a> {
    let share = if total == 0 {
        0.0
    } else {
        folder.size as f32 / total as f32
    };
    card(
        column![
            row![
                path_text(item_name(&folder.path)).font(SEMIBOLD),
                pill(format_bytes(folder.size), Tone::Neutral),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            muted(format!("{} files", folder.files)),
            meter(share, 0.0..=1.0, Tone::Accent),
            row![
                action("Open", scan_folder(disk, &folder.path)),
                subtle(
                    "Show in Explorer",
                    Some(Message::DiskReveal(folder.path.clone()))
                ),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(6),
    )
}

fn file_row<'a>(disk: &DiskCleanupState, entry: &CleanupFileEntry) -> View<'a> {
    let selection: View<'_> = if entry.can_recycle {
        checkbox(disk.selected.contains(&entry.path))
            .label("Select")
            .on_toggle_maybe(disk.can_select().then(|| {
                let path = entry.path.clone();
                move |_| Message::DiskToggleSelect(path.clone())
            }))
            .into()
    } else {
        pill("Protected", Tone::Neutral)
    };
    let mut actions = row![selection, pill(format_bytes(entry.size), Tone::Neutral)]
        .spacing(8)
        .align_y(Alignment::Center);
    if entry.temporary {
        actions = actions.push(pill("Temp >24h", Tone::Accent));
    }
    actions = actions
        .push(subtle(
            "Explorer",
            Some(Message::DiskReveal(entry.path.clone())),
        ))
        .push(subtle(
            "Copy path",
            Some(Message::DiskCopyPath(entry.path.clone())),
        ));
    card(
        column![
            path_text(item_name(&entry.path)).font(SEMIBOLD),
            muted(display_path(&entry.path))
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph),
            actions.wrap(),
        ]
        .spacing(5),
    )
}
