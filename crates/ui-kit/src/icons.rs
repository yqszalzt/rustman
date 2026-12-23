//! Vector icons painted with egui shapes, so they look the same with every OS and font set.

use std::f32::consts::TAU;

use egui::{
    vec2, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::theme::pal;

/// Every icon of the app. Geometry is defined on a 24x24 grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    ChevronUp,
    Lock,
    Sidebar,
    ChevronRight,
    ChevronDown,
    Folder,
    FolderOpen,
    Collection,
    Plus,
    Search,
    Close,
    Gear,
    Sun,
    Moon,
    Copy,
    Download,
    Eye,
    EyeOff,
    Globe,
    Trash,
    Code,
    Send,
    Check,
    Warning,
    Inbox,
    Package,
    Clock,
    Cookie,
    File,
    Upload,
    Grip,
    Columns,
    Rows,
    Braces,
    Terminal,
    Command,
    Refresh,
}

impl Icon {
    pub const ALL: [Icon; 37] = [
        Icon::ChevronUp,
        Icon::Lock,
        Icon::Sidebar,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::Folder,
        Icon::FolderOpen,
        Icon::Collection,
        Icon::Plus,
        Icon::Search,
        Icon::Close,
        Icon::Gear,
        Icon::Sun,
        Icon::Moon,
        Icon::Copy,
        Icon::Download,
        Icon::Eye,
        Icon::EyeOff,
        Icon::Globe,
        Icon::Trash,
        Icon::Code,
        Icon::Send,
        Icon::Check,
        Icon::Warning,
        Icon::Inbox,
        Icon::Package,
        Icon::Clock,
        Icon::Cookie,
        Icon::File,
        Icon::Upload,
        Icon::Grip,
        Icon::Columns,
        Icon::Rows,
        Icon::Braces,
        Icon::Terminal,
        Icon::Command,
        Icon::Refresh,
    ];
}

/// Draws strokes given in 24-grid coordinates into a square on screen.
struct Pen<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn points(&self, points: &[(f32, f32)]) -> Vec<Pos2> {
        points.iter().map(|&(x, y)| self.at(x, y)).collect()
    }

    fn line(&self, points: &[(f32, f32)]) {
        self.painter
            .add(Shape::line(self.points(points), self.stroke));
    }

    fn closed(&self, points: &[(f32, f32)]) {
        self.painter
            .add(Shape::closed_line(self.points(points), self.stroke));
    }

    fn circle(&self, x: f32, y: f32, radius: f32) {
        self.painter
            .circle_stroke(self.at(x, y), radius * self.scale, self.stroke);
    }

    fn dot(&self, x: f32, y: f32, radius: f32) {
        self.painter
            .circle_filled(self.at(x, y), radius * self.scale, self.stroke.color);
    }

    fn rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let rect = Rect::from_min_size(self.at(x, y), vec2(w, h) * self.scale);
        let radius = CornerRadius::same((radius * self.scale).round().clamp(0.0, 255.0) as u8);
        self.painter
            .rect_stroke(rect, radius, self.stroke, StrokeKind::Middle);
    }
}

/// Points of an elliptic arc; angles in degrees, 0 = right, growing towards the bottom.
fn arc(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32, steps: usize) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let angle = (from + (to - from) * t).to_radians();
            (cx + rx * angle.cos(), cy + ry * angle.sin())
        })
        .collect()
}

/// Points of a quadratic Bézier curve.
fn quad(from: (f32, f32), ctrl: (f32, f32), to: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            (
                u * u * from.0 + 2.0 * u * t * ctrl.0 + t * t * to.0,
                u * u * from.1 + 2.0 * u * t * ctrl.1 + t * t * to.1,
            )
        })
        .collect()
}

fn eye(pen: &Pen<'_>) {
    let mut lens = quad((2.0, 12.0), (12.0, 1.5), (22.0, 12.0), 14);
    lens.extend(quad((22.0, 12.0), (12.0, 22.5), (2.0, 12.0), 14));
    pen.closed(&lens);
    pen.circle(12.0, 12.0, 2.9);
}

/// Paints `icon` centred in `rect`, scaled to the largest square that fits.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    if side <= 0.0 {
        return;
    }
    let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let pen = Pen {
        painter,
        origin: square.min,
        scale: side / 24.0,
        stroke: Stroke::new((side / 12.0).clamp(1.3, 2.6), color),
    };
    match icon {
        Icon::ChevronUp => pen.line(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]),
        Icon::Lock => {
            pen.rounded_rect(4.5, 10.0, 15.0, 11.0, 2.2);
            pen.line(&arc(12.0, 8.0, 4.5, 5.0, 180.0, 360.0, 16));
            pen.line(&[(7.5, 8.0), (7.5, 10.0)]);
            pen.line(&[(16.5, 8.0), (16.5, 10.0)]);
            pen.line(&[(12.0, 14.0), (12.0, 17.0)]);
        }
        Icon::Sidebar => {
            pen.rounded_rect(2.5, 4.0, 19.0, 16.0, 2.4);
            pen.line(&[(9.0, 4.0), (9.0, 20.0)]);
        }
        Icon::ChevronRight => pen.line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
        Icon::ChevronDown => pen.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::Folder => pen.closed(&[
            (3.0, 5.5),
            (9.5, 5.5),
            (11.8, 8.3),
            (21.0, 8.3),
            (21.0, 19.0),
            (3.0, 19.0),
        ]),
        Icon::FolderOpen => {
            pen.line(&[
                (3.0, 19.0),
                (3.0, 5.5),
                (9.5, 5.5),
                (11.8, 8.3),
                (19.5, 8.3),
                (19.5, 11.2),
            ]);
            pen.closed(&[(5.6, 11.2), (22.3, 11.2), (19.7, 19.0), (3.0, 19.0)]);
        }
        Icon::Collection => {
            pen.rounded_rect(3.0, 4.5, 18.0, 4.5, 1.0);
            pen.line(&[(5.0, 9.0), (5.0, 19.5), (19.0, 19.5), (19.0, 9.0)]);
            pen.line(&[(10.0, 13.3), (14.0, 13.3)]);
        }
        Icon::Plus => {
            pen.line(&[(12.0, 5.0), (12.0, 19.0)]);
            pen.line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Search => {
            pen.circle(10.5, 10.5, 6.3);
            pen.line(&[(15.2, 15.2), (20.5, 20.5)]);
        }
        Icon::Close => {
            pen.line(&[(6.5, 6.5), (17.5, 17.5)]);
            pen.line(&[(17.5, 6.5), (6.5, 17.5)]);
        }
        Icon::Gear => {
            let mut outline = Vec::with_capacity(32);
            for tooth in 0..8 {
                let a = tooth as f32 * TAU / 8.0;
                for (offset, radius) in [(-0.30, 7.2), (-0.17, 9.8), (0.17, 9.8), (0.30, 7.2)] {
                    let angle: f32 = a + offset;
                    outline.push((12.0 + radius * angle.cos(), 12.0 + radius * angle.sin()));
                }
            }
            pen.closed(&outline);
            pen.circle(12.0, 12.0, 3.1);
        }
        Icon::Sun => {
            pen.circle(12.0, 12.0, 4.1);
            for ray in 0..8 {
                let a = ray as f32 * TAU / 8.0;
                let (sin, cos) = a.sin_cos();
                pen.line(&[
                    (12.0 + 7.3 * cos, 12.0 + 7.3 * sin),
                    (12.0 + 10.0 * cos, 12.0 + 10.0 * sin),
                ]);
            }
        }
        Icon::Moon => {
            let mut crescent = arc(12.0, 12.0, 9.0, 9.0, 5.0, 265.0, 28);
            crescent.extend(arc(16.5, 7.5, 6.95, 6.95, 220.4, 49.6, 18));
            pen.closed(&crescent);
        }
        Icon::Copy => {
            pen.rounded_rect(9.0, 9.0, 11.5, 11.5, 2.0);
            pen.line(&[
                (5.5, 15.2),
                (4.2, 15.2),
                (3.5, 14.5),
                (3.5, 4.2),
                (4.2, 3.5),
                (14.5, 3.5),
                (15.2, 4.2),
                (15.2, 5.5),
            ]);
        }
        Icon::Download => {
            pen.line(&[(12.0, 3.5), (12.0, 15.0)]);
            pen.line(&[(7.5, 10.5), (12.0, 15.0), (16.5, 10.5)]);
            pen.line(&[(4.0, 16.5), (4.0, 20.0), (20.0, 20.0), (20.0, 16.5)]);
        }
        Icon::Eye => eye(&pen),
        Icon::EyeOff => {
            eye(&pen);
            pen.line(&[(4.5, 4.0), (19.5, 20.0)]);
        }
        Icon::Globe => {
            pen.circle(12.0, 12.0, 9.0);
            pen.closed(&arc(12.0, 12.0, 3.9, 9.0, 0.0, 345.0, 23));
            pen.line(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Trash => {
            pen.line(&[(4.0, 7.0), (20.0, 7.0)]);
            pen.line(&[(9.0, 7.0), (9.0, 4.2), (15.0, 4.2), (15.0, 7.0)]);
            pen.line(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]);
            pen.line(&[(10.2, 11.0), (10.2, 16.5)]);
            pen.line(&[(13.8, 11.0), (13.8, 16.5)]);
        }
        Icon::Code => {
            pen.line(&[(8.0, 7.0), (3.0, 12.0), (8.0, 17.0)]);
            pen.line(&[(16.0, 7.0), (21.0, 12.0), (16.0, 17.0)]);
            pen.line(&[(13.6, 5.0), (10.4, 19.0)]);
        }
        Icon::Send => {
            pen.closed(&[(21.0, 3.0), (3.0, 10.5), (10.5, 13.5), (13.5, 21.0)]);
            pen.line(&[(21.0, 3.0), (10.5, 13.5)]);
        }
        Icon::Check => pen.line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)]),
        Icon::Warning => {
            pen.closed(&[(12.0, 3.5), (21.5, 20.0), (2.5, 20.0)]);
            pen.line(&[(12.0, 10.0), (12.0, 14.5)]);
            pen.dot(12.0, 17.2, 1.1);
        }
        Icon::Inbox => {
            pen.closed(&[
                (3.0, 13.0),
                (6.5, 5.0),
                (17.5, 5.0),
                (21.0, 13.0),
                (21.0, 19.0),
                (3.0, 19.0),
            ]);
            pen.line(&[
                (3.0, 13.0),
                (8.5, 13.0),
                (10.0, 15.6),
                (14.0, 15.6),
                (15.5, 13.0),
                (21.0, 13.0),
            ]);
        }
        Icon::Package => {
            pen.closed(&[
                (12.0, 2.5),
                (20.5, 7.0),
                (20.5, 17.0),
                (12.0, 21.5),
                (3.5, 17.0),
                (3.5, 7.0),
            ]);
            pen.line(&[(3.5, 7.0), (12.0, 11.5), (20.5, 7.0)]);
            pen.line(&[(12.0, 11.5), (12.0, 21.5)]);
        }
        Icon::Clock => {
            pen.circle(12.0, 12.0, 9.0);
            pen.line(&[(12.0, 7.0), (12.0, 12.0), (15.8, 14.4)]);
        }
        Icon::Cookie => {
            // A round cookie with a bite out of the upper right corner, and chocolate chips.
            let mut outline = arc(12.0, 12.0, 9.0, 9.0, -18.5, 288.5, 40);
            // The bite starts and ends where the outline is, so its end points are left out.
            let bite = arc(18.5, 5.5, 4.2, 4.2, 209.1, 61.0, 12);
            outline.extend(&bite[1..bite.len() - 1]);
            pen.closed(&outline);
            pen.dot(8.0, 9.2, 1.25);
            pen.dot(9.6, 15.6, 1.25);
            pen.dot(15.2, 15.0, 1.1);
            pen.dot(12.6, 10.8, 0.9);
        }
        Icon::File => {
            pen.closed(&[
                (6.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (6.0, 21.0),
            ]);
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
        }
        Icon::Upload => {
            pen.line(&[(12.0, 15.0), (12.0, 3.5)]);
            pen.line(&[(7.5, 8.0), (12.0, 3.5), (16.5, 8.0)]);
            pen.line(&[(4.0, 16.5), (4.0, 20.0), (20.0, 20.0), (20.0, 16.5)]);
        }
        Icon::Grip => {
            for (x, y) in [
                (9.0, 6.0),
                (15.0, 6.0),
                (9.0, 12.0),
                (15.0, 12.0),
                (9.0, 18.0),
                (15.0, 18.0),
            ] {
                pen.dot(x, y, 1.5);
            }
        }
        Icon::Columns => {
            pen.rounded_rect(3.0, 4.0, 18.0, 16.0, 2.0);
            pen.line(&[(12.0, 4.0), (12.0, 20.0)]);
        }
        Icon::Rows => {
            pen.rounded_rect(3.0, 4.0, 18.0, 16.0, 2.0);
            pen.line(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Braces => {
            pen.line(&[
                (9.0, 3.5),
                (7.0, 3.5),
                (7.0, 10.0),
                (4.0, 12.0),
                (7.0, 14.0),
                (7.0, 20.5),
                (9.0, 20.5),
            ]);
            pen.line(&[
                (15.0, 3.5),
                (17.0, 3.5),
                (17.0, 10.0),
                (20.0, 12.0),
                (17.0, 14.0),
                (17.0, 20.5),
                (15.0, 20.5),
            ]);
        }
        Icon::Terminal => {
            pen.rounded_rect(3.0, 4.0, 18.0, 16.0, 2.0);
            pen.line(&[(7.0, 9.5), (10.5, 12.5), (7.0, 15.5)]);
            pen.line(&[(12.5, 15.5), (17.0, 15.5)]);
        }
        Icon::Command => {
            pen.line(&[(9.0, 6.0), (15.0, 6.0)]);
            pen.line(&[(9.0, 18.0), (15.0, 18.0)]);
            pen.line(&[(6.0, 9.0), (6.0, 15.0)]);
            pen.line(&[(18.0, 9.0), (18.0, 15.0)]);
            pen.circle(6.0, 6.0, 3.0);
            pen.circle(18.0, 6.0, 3.0);
            pen.circle(6.0, 18.0, 3.0);
            pen.circle(18.0, 18.0, 3.0);
        }
        Icon::Refresh => {
            pen.line(&arc(12.0, 12.0, 8.0, 8.0, -70.0, 200.0, 24));
            pen.line(&[(3.2, 5.8), (4.5, 9.6), (8.4, 8.6)]);
        }
    }
}

/// A non-interactive icon taking `size` x `size` points.
pub fn icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui.painter(), rect, icon, color);
    }
    response
}

/// Square, frameless button showing an icon; `tooltip` is also its accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    sized_icon_button(ui, icon, tooltip, 28.0, 16.0)
}

/// Compact variant of [`icon_button`] for dense rows.
pub fn small_icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    sized_icon_button(ui, icon, tooltip, 22.0, 13.0)
}

fn sized_icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, side: f32, glyph: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tooltip));
    paint_icon_button(ui, rect, &response, icon, glyph);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Paints the hover background and the glyph of an icon button that was already allocated.
pub fn paint_icon_button(ui: &Ui, rect: Rect, response: &Response, icon: Icon, glyph: f32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = pal(ui);
    let hover = crate::widgets::hover_amount(ui, response);
    let fill = if response.is_pointer_button_down_on() {
        ui.visuals().widgets.active.weak_bg_fill
    } else {
        p.hover.gamma_multiply(hover)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let color = crate::theme::mix(p.muted, p.strong, hover);
    let glyph_rect = Rect::from_center_size(rect.center(), Vec2::splat(glyph));
    paint_icon(ui.painter(), glyph_rect, icon, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_paints_at_common_sizes() {
        let ctx = egui::Context::default();
        let mut painted = 0;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            for variant in Icon::ALL {
                for size in [12.0, 16.0, 24.0] {
                    let response = icon(ui, variant, size, Color32::WHITE);
                    assert_eq!(response.rect.size(), Vec2::splat(size));
                    painted += 1;
                }
                let _ = icon_button(ui, variant, "Tooltip");
                let _ = small_icon_button(ui, variant, "");
            }
            let empty = Rect::from_min_size(ui.cursor().min, Vec2::ZERO);
            paint_icon(ui.painter(), empty, Icon::Gear, Color32::WHITE);
        });
        assert_eq!(painted, Icon::ALL.len() * 3);
    }

    #[test]
    fn all_lists_every_variant_once() {
        let unique: std::collections::HashSet<Icon> = Icon::ALL.into_iter().collect();
        assert_eq!(unique.len(), Icon::ALL.len());
    }
}
