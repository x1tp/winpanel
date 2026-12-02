use super::*;
use core_model::rpc::{AdminCommand, validate_admin_command};
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let Some(state) = &data.diagnostics else {
        return placeholder("Diagnostics unavailable.");
    };
    let content = app.hosts.text();
    let changed = app.hosts_dirty() && content != state.hosts_content;
    let hosts = AdminCommand::WriteHostsFile { content };
    let validation = validate_admin_command(&hosts);
    let save = (changed && validation.is_ok())
        .then(|| {
            confirmation(
                app,
                "Replace the Windows hosts file with this text?".into(),
                Change::Admin(hosts),
            )
        })
        .flatten();

    let indexing = card(
        column![
            section("Search Indexing", "Windows Search service (WSearch)"),
            row![pill(
                &state.search_service_status,
                status_tone(&state.search_service_status)
            )],
            windows_link(
                app,
                "Open Services ↗",
                "services.msc",
                "Open Windows Services to inspect the Windows Search service."
            ),
        ]
        .spacing(10),
    );
    let remote = card(
        column![
            section("Remote Desktop", "Allow other PCs to connect to this one"),
            if state.remote_desktop_supported {
                tip(
                    toggle(
                        "Remote Desktop [Admin]",
                        state.remote_desktop_enabled,
                        app.can_change(Domain::FirewallTasks),
                        |enabled| {
                            Message::Change(Change::Admin(AdminCommand::SetRemoteDesktopEnabled {
                                enabled,
                            }))
                        },
                    ),
                    "Allow Remote Desktop connections to this PC with administrator approval.",
                )
            } else {
                tip(
                    pill("Windows Pro or Enterprise required", Tone::Warning),
                    "This Windows edition cannot host Remote Desktop connections.",
                )
            },
        ]
        .spacing(10),
    );
    let hosts_card = card(
        column![
            card_header(
                section("Hosts file", "Local host name mappings used by Windows"),
                row![changed.then(|| pill("Unsaved changes", Tone::Accent))],
            ),
            tip(
                text_editor(&app.hosts)
                    .on_action(Message::EditHosts)
                    .font(iced::Font::MONOSPACE)
                    .size(13)
                    .padding(10)
                    .height(240),
                "Review or edit the local host name mappings used by Windows."
            ),
            row![
                tip(
                    primary("Save Hosts [Admin]", save),
                    "Review and confirm replacement of the Windows hosts file."
                ),
                validation
                    .err()
                    .map(|error| text(error).size(12).style(text::danger)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    );

    let mut events = column![card_header(
        section("Recent system errors", "Latest critical and error events"),
        windows_link(
            app,
            "Open Event Viewer ↗",
            "eventvwr.msc",
            "Open the full Windows event logs."
        ),
    )]
    .spacing(10);
    if state.recent_events.is_empty() {
        events = events.push(muted("No recent system errors reported."));
    }
    for event in &state.recent_events {
        let tone = if event.level.to_ascii_lowercase().contains("critical")
            || event.level.to_ascii_lowercase().contains("error")
        {
            Tone::Danger
        } else {
            Tone::Warning
        };
        events = events.push(divider()).push(
            column![
                row![
                    pill(&event.level, tone),
                    text(&event.provider).font(SEMIBOLD).width(Fill),
                    muted(format!("Event {}", event.event_id)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                muted(&event.time_created),
                text(&event.message)
                    .size(13)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(4),
        );
    }
    page(vec![split(app, indexing, remote), hosts_card, card(events)])
}
