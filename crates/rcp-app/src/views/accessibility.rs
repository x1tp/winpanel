use super::*;
use core_model::AccessibilityState;
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let enabled = app.can_change(Domain::Accessibility);
    let links: View<'a> = row![
        windows_link(
            app,
            "Open Display Accessibility ↗",
            "ms-settings:easeofaccess-display",
            "Open the Windows accessibility display settings."
        ),
        windows_link(
            app,
            "Open Narrator ↗",
            "ms-settings:easeofaccess-narrator",
            "Open the Windows screen reader settings."
        ),
    ]
    .spacing(8)
    .wrap()
    .into();
    let Some(current) = &data.accessibility else {
        return page(vec![
            placeholder("Accessibility settings unavailable."),
            links,
        ]);
    };
    let draft = app.accessibility_draft.as_ref().unwrap_or(current);
    let dirty = draft != current;
    let save = dirty
        .then(|| command(app, Change::Accessibility(draft.clone())))
        .flatten();
    type Setting = (
        &'static str,
        bool,
        &'static str,
        fn(&mut AccessibilityState, bool),
    );
    let switch = |(label, value, description, edit): Setting| -> View<'a> {
        tip(
            toggle(label, value, enabled, move |value| {
                let mut next = draft.clone();
                edit(&mut next, value);
                Message::AccessibilityDraft(next)
            }),
            description,
        )
    };
    let vision_toggles: [Setting; 2] = [
        (
            "Always Show Scrollbars",
            draft.always_show_scrollbars,
            "Keep supported scrollbars visible when idle.",
            |s, v| s.always_show_scrollbars = v,
        ),
        (
            "Color Filters",
            draft.color_filter_enabled,
            "Enable the configured Windows display color filter.",
            |s, v| s.color_filter_enabled = v,
        ),
    ];
    let hearing_toggles: [Setting; 4] = [
        (
            "Mono Audio",
            draft.mono_audio,
            "Combine left and right audio channels.",
            |s, v| s.mono_audio = v,
        ),
        (
            "Sticky Keys",
            draft.sticky_keys,
            "Press keyboard shortcut modifiers one at a time.",
            |s, v| s.sticky_keys = v,
        ),
        (
            "Filter Keys",
            draft.filter_keys,
            "Ignore brief or repeated keystrokes.",
            |s, v| s.filter_keys = v,
        ),
        (
            "Toggle Keys",
            draft.toggle_keys,
            "Play a sound when Caps Lock, Num Lock or Scroll Lock changes.",
            |s, v| s.toggle_keys = v,
        ),
    ];
    let mut vision = column![
        section(
            "Vision & Display",
            "Make text, pointers and colors easier to see"
        ),
        column![
            row![
                text("Text Size").width(Fill),
                text(format!("{}%", draft.text_scale_percent)).font(SEMIBOLD)
            ],
            tip(
                slider(100..=225, draft.text_scale_percent, |value| {
                    Message::AccessibilityDraft(AccessibilityState {
                        text_scale_percent: value,
                        ..draft.clone()
                    })
                }),
                "Set Windows text size from 100% to 225%."
            ),
        ]
        .spacing(6),
        column![
            row![
                text("Cursor / Pointer Size").width(Fill),
                text(draft.cursor_size.to_string()).font(SEMIBOLD)
            ],
            tip(
                slider(1..=15, draft.cursor_size, |value| {
                    Message::AccessibilityDraft(AccessibilityState {
                        cursor_size: value,
                        ..draft.clone()
                    })
                }),
                "Set the Windows pointer size from 1 to 15."
            ),
        ]
        .spacing(6),
        divider(),
    ]
    .spacing(14);
    for setting in vision_toggles {
        vision = vision.push(switch(setting));
    }
    let mut hearing =
        column![section("Hearing & Input", "Audio and keyboard assistance")].spacing(14);
    for setting in hearing_toggles {
        hearing = hearing.push(switch(setting));
    }
    page(vec![
        split(app, card(vision), card(hearing)),
        system::apply_bar(
            dirty,
            tip(
                primary("Apply Accessibility Settings", save),
                "Save these accessibility settings for the current Windows user.",
            ),
        ),
        card(
            column![
                section("More in Windows", "Narrator, magnifier and display options"),
                links,
            ]
            .spacing(10),
        ),
    ])
}
