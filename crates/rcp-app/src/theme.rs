//! Fluent-inspired design tokens and widget styles shared by every page.
//!
//! Surfaces are layered from back to front: the app canvas, the navigation
//! rail, elevated cards with hairline borders and inset wells for secondary
//! detail such as paths, commands and statistics.

use iced::{
    Background, Border, Color, Font, Shadow, Theme, Vector, border, font,
    theme::Palette,
    widget::{button, container, progress_bar, rule, text},
};

/// Interface typeface. Segoe UI ships with every Windows 11 installation.
pub const FONT: Font = Font::with_name("Segoe UI");
/// Semibold weight used for titles, section headers and the active navigation item.
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..FONT
};

/// Semantic tone for pills, banners and meters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Success,
    Warning,
    Danger,
    Neutral,
}

/// Resolved colours for the active theme.
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub canvas: Color,
    pub rail: Color,
    pub card: Color,
    pub card_hover: Color,
    pub border: Color,
    pub well: Color,
    pub well_border: Color,
    pub hover: Color,
    pub pressed: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub shadow: Color,
    pub dark: bool,
}

impl Tokens {
    pub fn tone(&self, tone: Tone) -> Color {
        match tone {
            Tone::Accent => self.accent,
            Tone::Success => self.success,
            Tone::Warning => self.warning,
            Tone::Danger => self.danger,
            Tone::Neutral => self.muted,
        }
    }
}

fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

fn mix(a: Color, b: Color, amount: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * amount,
        g: a.g + (b.g - a.g) * amount,
        b: a.b + (b.b - a.b) * amount,
        a: a.a + (b.a - a.a) * amount,
    }
}

fn light_tokens() -> Tokens {
    Tokens {
        canvas: rgb(0xf3f4f6),
        rail: rgb(0xeaecf0),
        card: rgb(0xffffff),
        card_hover: rgb(0xf6f7f9),
        border: rgb(0xdde1e7),
        well: rgb(0xf5f6f8),
        well_border: rgb(0xe5e8ed),
        hover: Color::from_rgba8(0, 0, 0, 0.045),
        pressed: Color::from_rgba8(0, 0, 0, 0.08),
        text: rgb(0x1b1f27),
        muted: rgb(0x5a6372),
        faint: rgb(0x868f9e),
        accent: rgb(0x005fb8),
        on_accent: rgb(0xffffff),
        success: rgb(0x0f7b3f),
        warning: rgb(0x9a5b00),
        danger: rgb(0xc42b1c),
        shadow: Color::from_rgba8(15, 23, 42, 0.07),
        dark: false,
    }
}

fn dark_tokens() -> Tokens {
    Tokens {
        canvas: rgb(0x16181d),
        rail: rgb(0x111317),
        card: rgb(0x1f2229),
        card_hover: rgb(0x262a32),
        border: rgb(0x2d323b),
        well: rgb(0x191c21),
        well_border: rgb(0x292d35),
        hover: Color::from_rgba8(255, 255, 255, 0.05),
        pressed: Color::from_rgba8(255, 255, 255, 0.085),
        text: rgb(0xe9edf3),
        muted: rgb(0xa1a9b7),
        faint: rgb(0x737c8b),
        accent: rgb(0x6cb6ff),
        on_accent: rgb(0x0a1a2c),
        success: rgb(0x6fcf97),
        warning: rgb(0xf2c063),
        danger: rgb(0xff8a80),
        shadow: Color::from_rgba8(0, 0, 0, 0.32),
        dark: true,
    }
}

pub fn tokens(theme: &Theme) -> Tokens {
    if theme.extended_palette().is_dark {
        dark_tokens()
    } else {
        light_tokens()
    }
}

pub fn make(light: bool) -> Theme {
    let t = if light { light_tokens() } else { dark_tokens() };
    Theme::custom_with_fn(
        if light {
            "WinPanel Light"
        } else {
            "WinPanel Dark"
        },
        Palette {
            background: t.canvas,
            text: t.text,
            primary: t.accent,
            success: t.success,
            warning: t.warning,
            danger: t.danger,
        },
        move |palette| {
            // Tune the slots iced's built-in pick lists, inputs, menus, sliders,
            // togglers and scrollbars draw from so they match the card surfaces.
            let mut extended = iced::theme::palette::Extended::generate(palette);
            let pair = iced::theme::palette::Pair::new;
            extended.background.weak = pair(t.card, t.text);
            extended.background.neutral = pair(t.card_hover, t.text);
            extended.background.strong =
                pair(if light { rgb(0xc4cad3) } else { rgb(0x3b414c) }, t.text);
            extended.background.strongest =
                pair(if light { rgb(0xa9b0bb) } else { rgb(0x535b68) }, t.text);
            extended.secondary.base = pair(t.faint, t.text);
            extended.primary.weak = pair(alpha(t.accent, 0.35), t.text);
            extended
        },
    )
}

fn soft_shadow(t: &Tokens, blur: f32, y: f32) -> Shadow {
    Shadow {
        color: t.shadow,
        offset: Vector::new(0.0, y),
        blur_radius: blur,
    }
}

// ── Surfaces ────────────────────────────────────────────────────────────────

/// Elevated card with a hairline border.
pub fn card(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.card)),
        border: border::rounded(8).width(1).color(t.border),
        shadow: soft_shadow(&t, 3.0, 1.0),
        text_color: Some(t.text),
        ..Default::default()
    }
}

/// Hero card: a card with a faint accent wash for the primary feature of a page.
pub fn hero(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(mix(
            t.card,
            t.accent,
            if t.dark { 0.06 } else { 0.035 },
        ))),
        border: border::rounded(10)
            .width(1)
            .color(mix(t.border, t.accent, 0.28)),
        shadow: soft_shadow(&t, 6.0, 2.0),
        text_color: Some(t.text),
        ..Default::default()
    }
}

/// Inset secondary well for paths, commands, statistics and nested forms.
pub fn well(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.well)),
        border: border::rounded(6).width(1).color(t.well_border),
        text_color: Some(t.text),
        ..Default::default()
    }
}

/// Kept for callers that predate the layered surfaces.
pub fn panel(theme: &Theme) -> container::Style {
    well(theme)
}

pub fn rail(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.rail)),
        text_color: Some(t.text),
        ..Default::default()
    }
}

/// Floating search results surface.
pub fn floating(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.card)),
        border: border::rounded(10)
            .width(1)
            .color(mix(t.border, t.accent, 0.35)),
        shadow: Shadow {
            color: alpha(Color::BLACK, if t.dark { 0.5 } else { 0.18 }),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 24.0,
        },
        text_color: Some(t.text),
        ..Default::default()
    }
}

/// Container for segmented sub-tab selectors.
pub fn segmented(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.rail)),
        border: border::rounded(8).width(1).color(t.well_border),
        ..Default::default()
    }
}

/// Status banner (toast, countdown, confirmation).
pub fn banner(theme: &Theme, tone: Tone) -> container::Style {
    let t = tokens(theme);
    let c = t.tone(tone);
    container::Style {
        background: Some(Background::Color(mix(
            t.card,
            c,
            if t.dark { 0.12 } else { 0.07 },
        ))),
        border: border::rounded(8).width(1).color(alpha(c, 0.45)),
        text_color: Some(t.text),
        ..Default::default()
    }
}

pub fn pill(theme: &Theme, tone: Tone) -> container::Style {
    let t = tokens(theme);
    let c = t.tone(tone);
    container::Style {
        text_color: Some(c),
        background: Some(Background::Color(alpha(
            c,
            if t.dark { 0.16 } else { 0.10 },
        ))),
        border: border::rounded(20).width(1).color(alpha(c, 0.30)),
        ..Default::default()
    }
}

/// Active-item indicator bar in the navigation rail and segmented controls.
pub fn indicator(theme: &Theme, active: bool) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: active.then_some(Background::Color(t.accent)),
        border: border::rounded(2),
        ..Default::default()
    }
}

pub fn tooltip(theme: &Theme) -> container::Style {
    let t = tokens(theme);
    container::Style {
        background: Some(Background::Color(t.card)),
        text_color: Some(t.text),
        border: border::rounded(6).width(1).color(t.border),
        shadow: Shadow {
            color: alpha(Color::BLACK, if t.dark { 0.45 } else { 0.14 }),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
        ..Default::default()
    }
}

pub fn divider(theme: &Theme) -> rule::Style {
    let t = tokens(theme);
    rule::Style {
        color: t.border,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

// ── Text ────────────────────────────────────────────────────────────────────

pub fn muted_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(tokens(theme).muted),
    }
}

pub fn faint_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(tokens(theme).faint),
    }
}

pub fn tone_text(theme: &Theme, tone: Tone) -> text::Style {
    text::Style {
        color: Some(tokens(theme).tone(tone)),
    }
}

// ── Meters ──────────────────────────────────────────────────────────────────

pub fn meter(theme: &Theme, tone: Tone) -> progress_bar::Style {
    let t = tokens(theme);
    progress_bar::Style {
        background: Background::Color(if t.dark { rgb(0x2c313a) } else { rgb(0xe3e7ed) }),
        bar: Background::Color(t.tone(tone)),
        border: border::rounded(20),
    }
}

// ── Buttons ─────────────────────────────────────────────────────────────────

fn base_button(t: &Tokens) -> button::Style {
    button::Style {
        background: None,
        text_color: t.text,
        border: border::rounded(6),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn secondary_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let background = match status {
        button::Status::Hovered => t.card_hover,
        button::Status::Pressed => t.well,
        _ => t.card,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if status == button::Status::Disabled {
            t.faint
        } else {
            t.text
        },
        border: Border {
            color: t.border,
            width: 1.0,
            radius: 6.0.into(),
        },
        shadow: if status == button::Status::Disabled {
            Shadow::default()
        } else {
            soft_shadow(&t, 1.5, 0.5)
        },
        ..base_button(&t)
    }
}

pub fn primary_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let hover_target = if t.dark { Color::WHITE } else { Color::BLACK };
    let (background, text_color) = match status {
        button::Status::Hovered => (mix(t.accent, hover_target, 0.10), t.on_accent),
        button::Status::Pressed => (mix(t.accent, hover_target, 0.18), t.on_accent),
        button::Status::Disabled => (mix(t.card, t.accent, 0.22), alpha(t.text, 0.45)),
        button::Status::Active => (t.accent, t.on_accent),
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color,
        border: Border {
            color: alpha(
                Color::BLACK,
                if status == button::Status::Disabled {
                    0.0
                } else {
                    0.08
                },
            ),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..base_button(&t)
    }
}

pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    let t = tokens(theme);
    let hover_target = if t.dark { Color::WHITE } else { Color::BLACK };
    let text_color = if t.dark { rgb(0x2a0a07) } else { Color::WHITE };
    let (background, text_color) = match status {
        button::Status::Hovered => (mix(t.danger, hover_target, 0.10), text_color),
        button::Status::Pressed => (mix(t.danger, hover_target, 0.18), text_color),
        button::Status::Disabled => (mix(t.card, t.danger, 0.2), alpha(t.text, 0.45)),
        button::Status::Active => (t.danger, text_color),
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color,
        ..base_button(&t)
    }
}

/// Low-emphasis action with a visible outline in every state.
pub fn subtle_button(theme: &Theme, status: button::Status) -> button::Style {
    outlined_button(theme, status, Tone::Neutral)
}

pub fn destructive_button(theme: &Theme, status: button::Status) -> button::Style {
    outlined_button(theme, status, Tone::Danger)
}

pub fn warning_button(theme: &Theme, status: button::Status) -> button::Style {
    outlined_button(theme, status, Tone::Warning)
}

fn outlined_button(theme: &Theme, status: button::Status, tone: Tone) -> button::Style {
    let t = tokens(theme);
    let color = match tone {
        Tone::Danger => t.danger,
        Tone::Warning => t.warning,
        _ => t.text,
    };
    let (fill, outline) = match status {
        button::Status::Active => (0.04, 0.38),
        button::Status::Hovered => (0.11, 0.60),
        button::Status::Pressed => (0.17, 0.74),
        button::Status::Disabled => (0.02, 0.20),
    };
    button::Style {
        background: Some(mix(t.card, color, fill).into()),
        text_color: if status == button::Status::Disabled {
            t.faint
        } else {
            color
        },
        border: border::rounded(6)
            .width(1)
            .color(mix(t.card, color, outline)),
        ..base_button(&t)
    }
}

/// Navigation rail item.
pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let background = match (active, status) {
            (true, button::Status::Pressed) => Some(t.pressed),
            (true, _) => Some(if t.dark {
                Color::from_rgba8(255, 255, 255, 0.075)
            } else {
                Color::from_rgba8(0, 0, 0, 0.06)
            }),
            (false, button::Status::Hovered) => Some(t.hover),
            (false, button::Status::Pressed) => Some(t.pressed),
            _ => None,
        };
        button::Style {
            background: background.map(Background::Color),
            text_color: if active {
                t.text
            } else {
                mix(t.text, t.muted, 0.35)
            },
            ..base_button(&t)
        }
    }
}

/// Segment of a segmented sub-tab control.
pub fn segment_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        if active {
            button::Style {
                background: Some(Background::Color(t.card)),
                text_color: t.text,
                border: Border {
                    color: t.border,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                shadow: soft_shadow(&t, 2.0, 1.0),
                snap: true,
            }
        } else {
            button::Style {
                background: match status {
                    button::Status::Hovered => Some(Background::Color(t.hover)),
                    button::Status::Pressed => Some(Background::Color(t.pressed)),
                    _ => None,
                },
                text_color: t.muted,
                ..base_button(&t)
            }
        }
    }
}

/// Filter chip / pill toggle.
pub fn chip_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        if active {
            button::Style {
                background: Some(Background::Color(alpha(
                    t.accent,
                    if t.dark { 0.20 } else { 0.11 },
                ))),
                text_color: t.accent,
                border: Border {
                    color: alpha(t.accent, 0.55),
                    width: 1.0,
                    radius: 20.0.into(),
                },
                ..base_button(&t)
            }
        } else {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(if hovered {
                    t.card_hover
                } else {
                    t.card
                })),
                text_color: if status == button::Status::Disabled {
                    t.faint
                } else {
                    t.text
                },
                border: Border {
                    color: t.border,
                    width: 1.0,
                    radius: 20.0.into(),
                },
                ..base_button(&t)
            }
        }
    }
}

/// Selectable tile (wallpaper thumbnails, monitor pills).
pub fn tile_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tokens(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if selected {
                mix(t.card, t.accent, if t.dark { 0.14 } else { 0.08 })
            } else if hovered {
                t.card_hover
            } else {
                t.card
            })),
            text_color: if status == button::Status::Disabled {
                t.faint
            } else {
                t.text
            },
            border: Border {
                color: if selected { t.accent } else { t.border },
                width: if selected { 2.0 } else { 1.0 },
                radius: 8.0.into(),
            },
            ..base_button(&t)
        }
    }
}
