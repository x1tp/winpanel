use super::*;
use crate::app::UpdatePolicyDraft;
use core_model::{TimeRegionInfo, rpc::AdminCommand};
use iced::widget::column;

/// Returns the Update Policy card and the Language & Typing card.
pub fn view<'a>(app: &'a App, time: &'a TimeRegionInfo) -> (View<'a>, View<'a>) {
    let enabled =
        app.can_change(Domain::TimeUpdates) && !app.checking_updates && app.update_job.is_none();
    let language = &time.language;
    let typing = column![
        section("Language & Typing", "Regional formats and spelling"),
        column![
            text(format!("Locale · {}", language.locale_name)).font(SEMIBOLD),
            muted(format!(
                "Short date · {}   Time · {}",
                language.short_date_format, language.time_format
            )),
            muted(format!(
                "Keyboards · {}",
                language.keyboard_layouts.join(", ")
            ))
            .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(3),
        divider(),
        tip(
            toggle(
                "Autocorrect",
                language.autocorrect_enabled,
                enabled,
                |value| Message::Change(Change::LanguageTyping(
                    value,
                    language.highlight_misspelled
                ))
            ),
            "Automatically correct misspelled words in supported Windows text fields."
        ),
        tip(
            toggle(
                "Highlight Misspelled",
                language.highlight_misspelled,
                enabled,
                |value| Message::Change(Change::LanguageTyping(
                    language.autocorrect_enabled,
                    value
                ))
            ),
            "Underline misspelled words in supported Windows text fields."
        ),
        row![windows_link(
            app,
            "Open Language & Region ↗",
            "ms-settings:regionlanguage",
            "Manage Windows display language, region and keyboards."
        )],
    ]
    .spacing(12)
    .into();

    let state = &time.update_policy;
    let draft = app.update_policy;
    let start = draft.start.unwrap_or(state.active_hours_start);
    let end = draft.end.unwrap_or(state.active_hours_end);
    let hours = || {
        (0..=23)
            .map(|hour| Choice::new(hour, format!("{hour:02}:00")))
            .collect()
    };
    let change = AdminCommand::SetUpdatePolicy {
        active_hours_start: (draft.start.is_some() || draft.end.is_some()).then_some(start),
        active_hours_end: (draft.start.is_some() || draft.end.is_some()).then_some(end),
        pause_days: draft.pause,
        delivery_opt_p2p: draft.p2p,
    };
    let dirty = draft.start.is_some()
        || draft.end.is_some()
        || draft.pause.is_some()
        || draft.p2p.is_some();
    let save = (dirty && enabled && core_model::rpc::validate_admin_command(&change).is_ok())
        .then(|| command(app, Change::Admin(change)))
        .flatten();
    let status = state.paused_until.as_deref().map_or_else(
        || "Windows reports no pause date.".to_owned(),
        |date| format!("Reported pause end · {date}"),
    );
    let policy = column![
        card_header(
            section("Update Policy", "Active hours, pausing and delivery"),
            pill("Admin", Tone::Warning)
        ),
        row![
            choice_picker(
                "Active Hours Start",
                hours(),
                Some(start),
                enabled,
                move |value| Message::UpdatePolicyDraft(UpdatePolicyDraft {
                    start: Some(value),
                    ..draft
                }),
                "Choose when active hours start in local time."
            ),
            choice_picker(
                "Active Hours End",
                hours(),
                Some(end),
                enabled,
                move |value| Message::UpdatePolicyDraft(UpdatePolicyDraft {
                    end: Some(value),
                    ..draft
                }),
                "Choose when active hours end in local time."
            ),
        ]
        .spacing(10),
        choice_picker(
            "Pause Updates",
            [
                (0, "Resume (0 days)"),
                (7, "1 week (7 days)"),
                (14, "2 weeks (14 days)"),
                (35, "5 weeks (35 days)")
            ]
            .into_iter()
            .map(|(days, label)| Choice::new(days, label))
            .collect(),
            draft.pause,
            enabled,
            move |value| Message::UpdatePolicyDraft(UpdatePolicyDraft {
                pause: Some(value),
                ..draft
            }),
            "Choose how long to pause updates, or resume updates now."
        ),
        muted(status),
        tip(
            toggle(
                "Delivery Optimization P2P",
                draft.p2p.unwrap_or(state.delivery_opt_p2p),
                enabled,
                move |value| Message::UpdatePolicyDraft(UpdatePolicyDraft {
                    p2p: Some(value),
                    ..draft
                })
            ),
            "Allow Delivery Optimization to exchange update content with peers."
        ),
        row![tip(
            primary("Save Update Policy [Admin]", save),
            "Save the selected Windows Update policy changes with administrator approval."
        )],
    ]
    .spacing(12)
    .into();
    (policy, typing)
}
