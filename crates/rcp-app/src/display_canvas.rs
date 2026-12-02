use crate::app::Message;
use core_model::DisplayInfo;
use iced::{Event, Point, Rectangle, Renderer, Size, Theme, mouse, widget::canvas};

pub struct MonitorLayout<'a> {
    pub displays: &'a [DisplayInfo],
    pub selected: &'a str,
    pub hovered: Option<&'a str>,
}

impl MonitorLayout<'_> {
    fn rectangles(&self, bounds: Rectangle) -> impl Iterator<Item = (&DisplayInfo, Rectangle)> {
        let left = self
            .displays
            .iter()
            .map(|display| display.x as f32)
            .reduce(f32::min)
            .unwrap_or(0.0);
        let top = self
            .displays
            .iter()
            .map(|display| display.y as f32)
            .reduce(f32::min)
            .unwrap_or(0.0);
        let right = self
            .displays
            .iter()
            .map(|display| display.x as f32 + display.width as f32)
            .reduce(f32::max)
            .unwrap_or(1.0);
        let bottom = self
            .displays
            .iter()
            .map(|display| display.y as f32 + display.height as f32)
            .reduce(f32::max)
            .unwrap_or(1.0);
        let width = (right - left).max(1.0);
        let height = (bottom - top).max(1.0);
        let scale =
            ((bounds.width - 40.0).max(1.0) / width).min((bounds.height - 32.0).max(1.0) / height);
        let offset_x = (bounds.width - width * scale) / 2.0;
        let offset_y = (bounds.height - height * scale) / 2.0;

        self.displays.iter().map(move |display| {
            (
                display,
                Rectangle {
                    x: offset_x + (display.x as f32 - left) * scale + 2.0,
                    y: offset_y + (display.y as f32 - top) * scale + 2.0,
                    width: (display.width as f32 * scale - 4.0).max(1.0),
                    height: (display.height as f32 * scale - 4.0).max(1.0),
                },
            )
        })
    }

    fn hit(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<&DisplayInfo> {
        let point = cursor.position_in(bounds)?;
        self.rectangles(bounds)
            .filter(|(_, rect)| rect.contains(point))
            .last()
            .map(|(display, _)| display)
    }
}

impl canvas::Program<Message> for MonitorLayout<'_> {
    type State = ();

    fn update(
        &self,
        _: &mut (),
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.hit(bounds, cursor).map(|display| {
                    canvas::Action::publish(Message::SelectMonitor(display.id.clone()))
                        .and_capture()
                })
            }
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let hovered = self.hit(bounds, cursor).map(|display| display.id.as_str());
                (hovered != self.hovered).then(|| {
                    canvas::Action::publish(Message::HoverMonitor(hovered.map(str::to_owned)))
                })
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        _: &(),
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.hit(bounds, cursor).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let tokens = crate::theme::tokens(theme);
        let tint = |amount: f32| iced::Color {
            r: tokens.card.r + (tokens.accent.r - tokens.card.r) * amount,
            g: tokens.card.g + (tokens.accent.g - tokens.card.g) * amount,
            b: tokens.card.b + (tokens.accent.b - tokens.card.b) * amount,
            a: 1.0,
        };
        for (index, (display, rect)) in self.rectangles(bounds).enumerate() {
            let selected = display.id == self.selected;
            let hovered = self.hovered == Some(display.id.as_str());
            let fill = iced::theme::palette::Pair::new(
                if selected {
                    tint(if tokens.dark { 0.30 } else { 0.18 })
                } else if hovered {
                    tint(0.08)
                } else {
                    tokens.card
                },
                if selected { tokens.text } else { tokens.muted },
            );
            let edge = if selected {
                tokens.accent
            } else {
                tokens.border
            };
            let path = canvas::Path::rectangle(
                Point::new(rect.x, rect.y),
                Size::new(rect.width, rect.height),
            );
            frame.fill(&path, fill.color);
            frame.stroke(
                &path,
                canvas::Stroke::default()
                    .with_color(edge)
                    .with_width(if selected { 2.0 } else { 1.0 }),
            );
            if rect.width >= 30.0 && rect.height >= 24.0 {
                frame.fill_text(canvas::Text {
                    content: (index + 1).to_string(),
                    position: Point::new(rect.x + 8.0, rect.y + 4.0),
                    color: fill.text,
                    size: 18.0.into(),
                    ..Default::default()
                });
            }
            if display.is_primary && rect.width >= 62.0 && rect.height >= 48.0 {
                frame.fill_text(canvas::Text {
                    content: "PRIMARY".into(),
                    position: Point::new(rect.x + 8.0, rect.y + 27.0),
                    color: fill.text,
                    size: 10.0.into(),
                    ..Default::default()
                });
            }
        }
        vec![frame.into_geometry()]
    }
}
