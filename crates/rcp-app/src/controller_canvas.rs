use crate::app::Message;
use core_model::apply_radial_deadzone;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Point, Rectangle, Renderer, Theme, mouse};

pub struct Stick {
    pub raw: (f32, f32),
    pub inner: f32,
    pub outer: f32,
}

impl canvas::Program<Message> for Stick {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let radius = (bounds.width.min(bounds.height) / 2.0 - 9.0).max(0.0);
        let tokens = crate::theme::tokens(theme);
        let crosshair = Stroke::default().with_color(tokens.faint).with_width(1.0);
        let outline = Stroke::default().with_color(tokens.muted).with_width(1.25);
        for (x, y) in [(radius, 0.0), (0.0, radius)] {
            frame.stroke(
                &Path::line(
                    Point::new(center.x - x, center.y - y),
                    Point::new(center.x + x, center.y + y),
                ),
                crosshair,
            );
        }
        frame.stroke(&Path::circle(center, radius), outline);
        frame.stroke(
            &Path::circle(center, radius * self.outer),
            Stroke::default().with_color(tokens.warning).with_width(1.5),
        );
        if self.inner > 0.0 {
            frame.stroke(
                &Path::circle(center, radius * self.inner),
                Stroke::default().with_color(tokens.accent).with_width(1.5),
            );
        }
        let point = |(x, y): (f32, f32)| Point::new(center.x + x * radius, center.y - y * radius);
        let magnitude = self.raw.0.hypot(self.raw.1).max(1.0);
        let raw = (self.raw.0 / magnitude, self.raw.1 / magnitude);
        let filtered = apply_radial_deadzone(self.raw.0, self.raw.1, self.inner, self.outer);
        frame.stroke(
            &Path::circle(point(raw), 6.0),
            Stroke::default().with_color(tokens.text).with_width(2.0),
        );
        frame.fill(&Path::circle(point(filtered), 3.5), tokens.accent);
        vec![frame.into_geometry()]
    }
}
