//! Small building blocks shared by the windows.

use egui::{pos2, vec2, Button, Color32, CornerRadius, Rect, Response, RichText, Sense, Ui};
use rustman_ui_kit::{
    checkbox, elided, hover_amount, mix, pal, semibold_font, title_text, ACCENT, HEIGHT_MD,
    RADIUS_MD,
};

/// Window or modal heading.
pub(crate) fn modal_title(ui: &mut Ui, text: &str) -> Response {
    ui.label(title_text(ui, text, 16.0))
}

/// "Cancel" button with the height of the other modal buttons.
pub(crate) fn cancel_button(ui: &mut Ui) -> Response {
    ui.add(Button::new("Cancel").min_size(vec2(72.0, HEIGHT_MD)))
}

/// Right-hand content of a list row.
pub(crate) enum Trailing {
    None,
    /// A muted counter.
    Count(usize),
    /// A small status dot.
    Dot(Color32),
}

/// Selectable row of a list pane (environments, cookie domains): hover fade, accent bar and
/// semibold label for the selected row, optional counter or dot on the right.
pub(crate) fn list_row(ui: &mut Ui, selected: bool, label: &str, trailing: &Trailing) -> Response {
    const PAD: f32 = 10.0;
    let p = pal(ui);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT_MD), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hover = hover_amount(ui, &resp);
    let radius = CornerRadius::same(RADIUS_MD - 1);
    if selected {
        ui.painter().rect_filled(rect, radius, p.selected);
        let bar = Rect::from_min_size(
            rect.left_top() + vec2(0.0, 7.0),
            vec2(3.0, rect.height() - 14.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(2), ACCENT);
    } else {
        ui.painter()
            .rect_filled(rect, radius, p.hover.gamma_multiply(hover));
    }

    let mut right = rect.right() - PAD;
    match trailing {
        Trailing::None => {}
        Trailing::Count(count) => {
            let galley = ui.painter().layout_no_wrap(
                count.to_string(),
                egui::FontId::proportional(11.5),
                p.muted,
            );
            let size = galley.size() + vec2(12.0, 4.0);
            let badge =
                Rect::from_min_size(pos2(right - size.x, rect.center().y - size.y / 2.0), size);
            let fill = if selected {
                mix(p.selected, p.text, 0.12)
            } else {
                p.subtle
            };
            ui.painter().rect_filled(
                badge,
                CornerRadius::same((size.y / 2.0).round() as u8),
                fill,
            );
            ui.painter()
                .galley(badge.center() - galley.size() / 2.0, galley, p.muted);
            right = badge.left() - 8.0;
        }
        Trailing::Dot(color) => {
            ui.painter()
                .circle_filled(pos2(right - 3.5, rect.center().y), 3.5, *color);
            right -= 15.0;
        }
    }

    let color = if selected { p.strong } else { p.text };
    let font = if selected {
        semibold_font(ui, 13.5)
    } else {
        egui::TextStyle::Body.resolve(ui.style())
    };
    let galley = elided(ui, label, font, color, right - (rect.left() + PAD));
    let pos = pos2(rect.left() + PAD, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
    resp
}

/// Checkbox followed by a label that toggles it too. Returns true when the value changed.
pub(crate) fn check_row(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut changed = checkbox(ui, value).changed();
        let text = ui.add(egui::Label::new(RichText::new(label)).sense(Sense::click()));
        if text.clicked() {
            *value = !*value;
            changed = true;
        }
        changed
    })
    .inner
}
