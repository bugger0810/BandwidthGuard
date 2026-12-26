//! Custom-painted widgets: toggle switch, traffic graph, program badge and
//! small card helpers.

use std::collections::VecDeque;

use egui::{
    Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Shape, Stroke, Ui, Vec2, Widget,
};

use crate::theme::Palette;

/// 120 samples x 0.5 s = the last 60 seconds.
pub const GRAPH_SAMPLES: usize = 120;

/// Rounded card frame, used for the panels of the main window.
pub fn card_frame(palette: &Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(palette.card)
        .rounding(Rounding::same(14.0))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(egui::Margin::same(18.0))
}

/// A modern on/off toggle (replaces the old-fashioned check box).
pub struct Switch<'a> {
    checked: &'a mut bool,
}

impl<'a> Switch<'a> {
    pub fn new(checked: &'a mut bool) -> Self {
        Self { checked }
    }
}

impl Widget for Switch<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let palette = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("bg_palette")).unwrap_or(crate::theme::DARK));
        let size = Vec2::new(44.0, 24.0);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *self.checked = !*self.checked;
            response.mark_changed();
        }
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let track = if *self.checked {
                palette.accent
            } else {
                palette.switch_off
            };
            painter.rect_filled(rect, Rounding::same(rect.height() / 2.0), track);
            let diameter = 18.0;
            let margin = 3.0;
            let x = if *self.checked {
                rect.right() - margin - diameter / 2.0
            } else {
                rect.left() + margin + diameter / 2.0
            };
            painter.circle_filled(Pos2::new(x, rect.center().y), diameter / 2.0, Color32::WHITE);
        }
        response
    }
}

/// Coloured rounded badge with the first letter of a program name.
pub fn paint_badge(painter: &egui::Painter, rect: Rect, name: &str) {
    let color = badge_color(name);
    painter.rect_filled(rect, Rounding::same(6.0), color);
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().next().unwrap_or(c))
        .unwrap_or('?');
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial.to_string(),
        FontId::proportional(11.0),
        Color32::WHITE,
    );
}

/// Deterministic, pleasant colour for a program name.
pub fn badge_color(name: &str) -> Color32 {
    // FNV-1a hash of the lower-case name.
    let mut hash: u32 = 2_166_136_261;
    for byte in name.to_lowercase().bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    let hue = (hash % 360) as f32;
    hsl_to_rgb(hue, 0.55, 0.48)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

/// Line graph of the last 60 seconds of download and upload speed (Mbit/s).
pub struct TrafficGraph<'a> {
    pub down: &'a VecDeque<f32>,
    pub up: &'a VecDeque<f32>,
    pub limit_mbit: Option<f64>,
    pub limit_text: &'a str,
    pub palette: Palette,
}

impl Widget for TrafficGraph<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = ui.available_width().max(120.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 106.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);

        painter.rect_filled(rect, Rounding::same(12.0), self.palette.graph_bg);
        painter.rect_stroke(
            rect,
            Rounding::same(12.0),
            Stroke::new(1.0_f32, self.palette.border),
        );

        let plot = Rect::from_min_max(
            Pos2::new(rect.left() + 10.0, rect.top() + 22.0),
            Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0),
        );
        if plot.width() < 10.0 || plot.height() < 10.0 {
            return response;
        }

        let peak = self
            .down
            .iter()
            .chain(self.up.iter())
            .copied()
            .fold(0.0f32, f32::max)
            .max(self.limit_mbit.unwrap_or(0.0) as f32)
            .max(1.0)
            * 1.15;

        let y_of = |value: f32| plot.bottom() - (value / peak) * plot.height();

        // Horizontal grid lines + scale label.
        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let y = plot.top() + plot.height() * fraction;
            painter.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(1.0_f32, self.palette.grid),
            );
        }
        painter.text(
            Pos2::new(rect.left() + 10.0, rect.top() + 10.0),
            egui::Align2::LEFT_CENTER,
            format!("{peak:.1} Mbit/s"),
            FontId::proportional(10.0),
            self.palette.muted,
        );

        // The two data series (upload first so download is drawn on top).
        let step = plot.width() / (GRAPH_SAMPLES.max(2) - 1) as f32;
        for (series, color) in [(self.up, self.palette.up), (self.down, self.palette.down)] {
            if series.is_empty() {
                continue;
            }
            let points: Vec<Pos2> = series
                .iter()
                .enumerate()
                .map(|(index, value)| Pos2::new(plot.left() + index as f32 * step, y_of(*value)))
                .collect();
            if points.len() < 2 {
                continue;
            }

            // Soft gradient under the line.
            let mut mesh = egui::Mesh::default();
            let top_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70);
            let bottom_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
            for pair in points.windows(2) {
                let base = mesh.vertices.len() as u32;
                let (a, b) = (pair[0], pair[1]);
                mesh.colored_vertex(a, top_color);
                mesh.colored_vertex(b, top_color);
                mesh.colored_vertex(Pos2::new(a.x, plot.bottom()), bottom_color);
                mesh.colored_vertex(Pos2::new(b.x, plot.bottom()), bottom_color);
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 3, base + 2);
            }
            painter.add(Shape::mesh(mesh));
            painter.add(Shape::line(
                points,
                Stroke::new(2.0_f32, color),
            ));
        }

        // Dashed throttle limit line.
        if let Some(limit) = self.limit_mbit {
            let y = y_of(limit as f32).clamp(plot.top(), plot.bottom());
            let stroke = Stroke::new(1.5_f32, self.palette.danger);
            painter.add(Shape::dashed_line(
                &[Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                stroke,
                4.0,
                3.0,
            ));
            painter.text(
                Pos2::new(plot.right() - 4.0, y - 4.0),
                egui::Align2::RIGHT_BOTTOM,
                self.limit_text,
                FontId::proportional(10.0),
                self.palette.danger,
            );
        }

        response
    }
}
