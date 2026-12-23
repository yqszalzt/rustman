//! Small reusable widgets.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Button, Color32, CornerRadius, FontId, Frame, Galley, Id, Margin, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, Vec2, WidgetInfo, WidgetType,
};
use rustman_core::Method;

use crate::fonts::{semibold_font, title_text};
use crate::icons::{paint_icon, Icon};
use crate::theme::{
    method_color, mix, muted, pal, readable, ACCENT, DANGER, HEIGHT_MD, HEIGHT_SM, RADIUS_MD,
    RADIUS_SM, SUCCESS,
};

/// How hovered (or focused) a widget is, eased over a short time: 0.0 idle, 1.0 hovered.
pub fn hover_amount(ui: &Ui, response: &Response) -> f32 {
    let active = response.hovered() || response.has_focus();
    ui.ctx()
        .animate_bool_with_time(response.id.with("rustman_hover"), active, 0.12)
}

/// Short method label for narrow columns.
pub fn method_short(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DEL",
        Method::Head => "HEAD",
        Method::Options => "OPT",
    }
}

/// Consistent verb markers for the tree, tab strip and recent requests.
pub const METHOD_TAG_WIDTH: f32 = 44.0;
pub fn paint_method_tag(ui: &Ui, painter: &egui::Painter, origin: egui::Pos2, method: Method) {
    let tint = readable(ui, method_color(method));
    let rect = Rect::from_min_size(origin - vec2(0., 10.), vec2(METHOD_TAG_WIDTH, 20.));
    painter.rect_filled(
        rect,
        CornerRadius::same(5),
        tint.gamma_multiply(if ui.visuals().dark_mode { 0.13 } else { 0.09 }),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        method_short(method),
        FontId::monospace(11.5),
        tint,
    );
}

/// Bold monospace method label in its colour.
pub fn method_badge(ui: &mut Ui, m: Method, short: bool) -> Response {
    let text = if short { method_short(m) } else { m.as_str() };
    ui.label(
        RichText::new(text)
            .monospace()
            .strong()
            .color(readable(ui, method_color(m))),
    )
}

/// Single-line text that ends with "…" when it is wider than `max_width`.
pub fn elided(ui: &Ui, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Splits a trailing " (n)" counter or " •" marker off a tab label.
fn split_badge(label: &str) -> (&str, &str) {
    if let Some(head) = label.strip_suffix(" •") {
        return (head, &label[head.len()..]);
    }
    if label.ends_with(')') {
        if let Some(at) = label.rfind(" (") {
            return label.split_at(at);
        }
    }
    (label, "")
}

fn tab_galley(ui: &Ui, label: &str, selected: bool, font: &FontId) -> Arc<Galley> {
    let p = pal(ui);
    let font = &if selected {
        semibold_font(ui, font.size)
    } else {
        font.clone()
    };
    let (head, badge) = split_badge(label);
    let head_color = if selected { p.strong } else { p.muted };
    let badge_color = if badge.contains('•') {
        p.accent_text
    } else if badge.contains('/') {
        let counts = badge.trim().trim_matches(['(', ')']);
        let all_passed = counts
            .split_once('/')
            .is_some_and(|(passed, total)| passed == total);
        readable(ui, if all_passed { SUCCESS } else { DANGER })
    } else if selected {
        p.accent_text
    } else {
        p.muted
    };
    let mut job = LayoutJob::default();
    job.append(head, 0.0, TextFormat::simple(font.clone(), head_color));
    if !badge.is_empty() {
        let value = badge.trim().trim_matches(['(', ')']);
        job.append(
            &format!(" {value}"),
            1.0,
            TextFormat::simple(semibold_font(ui, 12.0), badge_color),
        );
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

const TAB_GAP_MIN: f32 = 8.0;

/// Space required to keep every tab reachable without scrolling. Measure
/// counters with the badge font and account for the selected label's weight.
pub fn tab_bar_min_width<T>(ui: &Ui, tabs: &[(T, String)]) -> f32 {
    let font = TextStyle::Body.resolve(ui.style());
    let labels: f32 = tabs
        .iter()
        .map(|(_, label)| {
            let regular = tab_galley(ui, label, false, &font);
            regular
                .size()
                .x
                .max(tab_galley(ui, label, true, &font).size().x)
        })
        .sum();
    labels + TAB_GAP_MIN * tabs.len().saturating_sub(1) as f32
}

/// Underlined tab strip. A trailing " (n)" or " •" of a label is drawn as a coloured badge.
/// Returns true when the selection changed.
pub fn tab_bar<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, tabs: &[(T, String)]) -> bool {
    const HEIGHT: f32 = 32.0;
    let p = pal(ui);
    let font = TextStyle::Body.resolve(ui.style());
    let full = ui.max_rect().x_range();
    let galleys: Vec<Arc<Galley>> = tabs
        .iter()
        .map(|(value, label)| tab_galley(ui, label, *current == *value, &font))
        .collect();
    // Every slot is as wide as its selected (semibold) label, so labels do not move when the
    // selection changes.
    let slots: Vec<f32> = tabs
        .iter()
        .zip(&galleys)
        .map(|((_, label), galley)| {
            galley
                .size()
                .x
                .max(tab_galley(ui, label, true, &font).size().x)
        })
        .collect();
    let text_width: f32 = slots.iter().sum();
    let gaps = tabs.len().saturating_sub(1) as f32;
    let gap = if gaps > 0.0 {
        ((ui.available_width() - text_width) / gaps).clamp(TAB_GAP_MIN, 22.0)
    } else {
        0.0
    };

    let mut changed = false;
    let mut selected_rect = None;
    let row = egui::ScrollArea::horizontal()
        .id_salt(("tab_scroll", ui.next_auto_id()))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (((value, label), galley), slot) in tabs.iter().zip(galleys).zip(slots) {
                    let selected = *current == *value;
                    let size = vec2(slot, HEIGHT);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Button,
                            ui.is_enabled(),
                            selected,
                            label.as_str(),
                        )
                    });
                    if ui.is_rect_visible(rect) {
                        let pos = pos2(
                            rect.center().x - galley.size().x / 2.0,
                            rect.center().y - galley.size().y / 2.0,
                        );
                        if resp.hovered() && !selected {
                            ui.painter()
                                .galley_with_override_text_color(pos, galley, p.text);
                        } else {
                            ui.painter().galley(pos, galley, p.text);
                        }
                    }
                    if resp.clicked() && !selected {
                        *current = *value;
                        changed = true;
                    }
                    if *current == *value {
                        selected_rect = Some(rect);
                    }
                }
            })
        })
        .inner;
    let y = row.response.rect.bottom();
    ui.painter().hline(full, y, Stroke::new(1.0_f32, p.border));
    if let Some(rect) = selected_rect {
        ui.painter()
            .with_clip_rect(Rect::from_x_y_ranges(full, y - 3.0..=y + 1.0))
            .rect_filled(
                Rect::from_min_max(pos2(rect.left(), y - 2.0), pos2(rect.right(), y + 0.5)),
                1.5,
                ACCENT,
            );
    }
    ui.add_space(6.0);
    changed
}

/// Segmented control: one option of a few is selected. Returns true when the selection changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, Option<Icon>, &str)],
) -> bool {
    segmented_track(ui, current, options, false)
}

/// Distribute the space left after each label across all the segments.
pub fn segmented_full<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, Option<Icon>, &str)],
) -> bool {
    segmented_track(ui, current, options, true)
}

fn segmented_track<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, Option<Icon>, &str)],
    full_width: bool,
) -> bool {
    let height = if full_width { 34.0 } else { HEIGHT_SM };
    const INSET: f32 = 2.0;
    const PAD: f32 = 12.0;
    const ICON: f32 = 14.0;
    const ICON_GAP: f32 = 6.0;
    let p = pal(ui);
    let dark = ui.visuals().dark_mode;
    let font = TextStyle::Button.resolve(ui.style());

    let cells: Vec<(Arc<Galley>, f32)> = options
        .iter()
        .map(|(_, icon, label)| {
            let galley = ui.painter().layout_no_wrap(
                (*label).to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
            );
            let lead = if icon.is_some() { ICON + ICON_GAP } else { 0.0 };
            let width = (galley.size().x + lead + 2.0 * PAD).ceil();
            (galley, width)
        })
        .collect();
    let total: f32 = cells.iter().map(|(_, w)| *w).sum::<f32>() + 2.0 * INSET;
    let extra = if full_width {
        (ui.available_width() - total).max(0.0)
    } else {
        0.0
    };
    let (track, track_resp) = ui.allocate_exact_size(vec2(total + extra, height), Sense::hover());
    let track_fill = if dark { p.input } else { p.hover };
    ui.painter().rect(
        track,
        CornerRadius::same(RADIUS_MD),
        track_fill,
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );

    let mut changed = false;
    let mut x = track.left() + INSET;
    for (index, ((value, icon, label), (galley, width))) in options.iter().zip(cells).enumerate() {
        let width = width + extra / options.len() as f32;
        let rect = Rect::from_min_size(
            pos2(x, track.top() + INSET),
            vec2(width, height - 2.0 * INSET),
        );
        x += width;
        let resp = ui.interact(rect, track_resp.id.with(index), Sense::click());
        let selected = *current == *value;
        resp.widget_info(|| {
            WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, *label)
        });
        if resp.clicked() && !selected {
            *current = *value;
            changed = true;
        }
        let selected = *current == *value;
        if selected {
            let fill = if dark {
                mix(p.raised, p.text, 0.14)
            } else {
                Color32::WHITE
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(5),
                fill,
                Stroke::new(1.0_f32, p.border_strong),
                StrokeKind::Inside,
            );
        }
        let color = if selected {
            p.strong
        } else if resp.hovered() {
            p.text
        } else {
            p.muted
        };
        let lead = if icon.is_some() { ICON + ICON_GAP } else { 0.0 };
        let content = galley.size().x + lead;
        let mut cx = rect.center().x - content / 2.0;
        if let Some(icon) = icon {
            let icon_rect =
                Rect::from_center_size(pos2(cx + ICON / 2.0, rect.center().y), Vec2::splat(ICON));
            paint_icon(ui.painter(), icon_rect, *icon, color);
            cx += lead;
        }
        let pos = pos2(cx, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, color);
    }
    changed
}

fn filled_button(ui: &mut Ui, text: &str, fill: Color32, min_size: Vec2) -> Response {
    let font = semibold_font(ui, 14.0);
    let ink = Color32::from_rgb(38, 21, 17);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let size = vec2(
        (galley.size().x + 28.0).max(min_size.x),
        (galley.size().y + 10.0).max(min_size.y),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let hover = hover_amount(ui, &resp);
        let fill = if resp.is_pointer_button_down_on() {
            mix(fill, Color32::BLACK, 0.14)
        } else {
            mix(fill, Color32::WHITE, 0.12 * hover)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(RADIUS_MD + 2),
                Stroke::new(1.5_f32, mix(fill, Color32::WHITE, 0.45)),
                StrokeKind::Inside,
            );
        }
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, ink);
    }
    resp
}

/// The primary action of the URL bar.
pub fn send_button(ui: &mut Ui, size: Vec2) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Send"));
    let hover = hover_amount(ui, &resp);
    let fill = if resp.is_pointer_button_down_on() {
        mix(ACCENT, Color32::BLACK, 0.12)
    } else {
        mix(ACCENT, Color32::WHITE, hover * 0.18)
    };
    let ink = Color32::from_rgb(40, 23, 18);
    let painter = ui.painter();
    painter.rect_filled(rect, 9, fill);
    painter.hline(
        rect.x_range().shrink(8.0),
        rect.top() + 0.75,
        Stroke::new(1.0_f32, Color32::from_white_alpha(74)),
    );
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            10,
            Stroke::new(1.5_f32, pal(ui).accent_text),
            StrokeKind::Outside,
        );
    }
    let text = painter.layout_no_wrap("Send".into(), semibold_font(ui, 14.5), ink);
    let mid = rect.center();
    let x = mid.x - (text.size().x + 23.0) * 0.5;
    painter.galley(pos2(x, mid.y - text.size().y * 0.5), text.clone(), ink);
    paint_icon(
        painter,
        Rect::from_center_size(
            pos2(x + text.size().x + 15.0 + hover, mid.y),
            Vec2::splat(16.0),
        ),
        Icon::Send,
        ink,
    );
    resp.on_hover_text(if ui.ctx().os() == egui::os::OperatingSystem::Mac {
        "Send request  ⌘Enter"
    } else {
        "Send request  Ctrl+Enter"
    })
}

/// Filled orange button, at least 84x32.
pub fn accent_button(ui: &mut Ui, text: &str) -> Response {
    filled_button(ui, text, ACCENT, vec2(84.0, HEIGHT_MD))
}

/// Filled orange button that is at least `min_size` large.
pub fn accent_button_sized(ui: &mut Ui, text: &str, min_size: Vec2) -> Response {
    filled_button(ui, text, ACCENT, min_size)
}

/// Filled red button for destructive confirmations.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    filled_button(ui, text, DANGER, vec2(72.0, 30.0))
}

/// Small button without a frame until hovered.
pub fn ghost_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(text).frame_when_inactive(false))
}

const ICON_TEXT_PAD: f32 = 9.0;
const ICON_TEXT_ICON: f32 = 14.0;
const ICON_TEXT_GAP: f32 = 6.0;

/// Width [`icon_text_button`] takes for `text`.
pub fn icon_text_button_width(ui: &Ui, text: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    let label = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x;
    ICON_TEXT_PAD + ICON_TEXT_ICON + ICON_TEXT_GAP + label + ICON_TEXT_PAD
}

/// Frameless button with an icon in front of its label.
pub fn icon_text_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    const PAD: f32 = ICON_TEXT_PAD;
    const ICON: f32 = ICON_TEXT_ICON;
    const GAP: f32 = ICON_TEXT_GAP;
    let p = pal(ui);
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(
        PAD + ICON + GAP + galley.size().x + PAD,
        ui.spacing().interact_size.y,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let hover = hover_amount(ui, &resp);
        let fill = if resp.is_pointer_button_down_on() {
            ui.visuals().widgets.active.weak_bg_fill
        } else {
            p.hover.gamma_multiply(hover)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD - 1), fill);
        let color = mix(p.text, p.strong, hover);
        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + PAD + ICON / 2.0, rect.center().y),
            Vec2::splat(ICON),
        );
        paint_icon(ui.painter(), icon_rect, icon, color);
        let pos = pos2(
            rect.left() + PAD + ICON + GAP,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(pos, galley, color);
    }
    resp
}

/// Accent-coloured checkbox without a label.
pub fn checkbox(ui: &mut Ui, value: &mut bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    finish_checkbox(ui, rect, resp, value)
}

/// [`checkbox`] placed at a fixed rectangle with an explicit id.
pub fn checkbox_at(ui: &Ui, rect: Rect, id: Id, value: &mut bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    finish_checkbox(ui, rect, resp, value)
}

fn finish_checkbox(ui: &Ui, rect: Rect, mut resp: Response, value: &mut bool) -> Response {
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let checked = *value;
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), checked, ""));
    if ui.is_rect_visible(rect) {
        let p = pal(ui);
        let side = rect.width().min(rect.height()).min(16.0);
        let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
        let radius = CornerRadius::same(RADIUS_SM - 1);
        if checked {
            let fill = if resp.hovered() {
                mix(ACCENT, Color32::WHITE, 0.12)
            } else {
                ACCENT
            };
            ui.painter().rect_filled(square, radius, fill);
            paint_icon(
                ui.painter(),
                square.shrink(2.0),
                Icon::Check,
                Color32::from_rgb(38, 21, 17),
            );
        } else {
            let stroke = if resp.hovered() || resp.has_focus() {
                p.muted
            } else {
                p.border_strong
            };
            ui.painter().rect(
                square,
                radius,
                p.input,
                Stroke::new(1.0_f32, stroke),
                StrokeKind::Inside,
            );
        }
    }
    resp
}

/// Radio button with an accent dot. The caller changes the selection when it is clicked.
pub fn radio(ui: &mut Ui, selected: bool, text: &str) -> Response {
    const CIRCLE: f32 = 16.0;
    const GAP: f32 = 6.0;
    let p = pal(ui);
    let font = TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(CIRCLE + GAP + galley.size().x, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, text)
    });
    if ui.is_rect_visible(rect) {
        let center = pos2(rect.left() + CIRCLE / 2.0, rect.center().y);
        let active = resp.hovered() || resp.has_focus();
        let ring = if selected {
            ACCENT
        } else if active {
            p.muted
        } else {
            p.border_strong
        };
        ui.painter()
            .circle(center, 7.0, p.input, Stroke::new(1.5_f32, ring));
        if selected {
            ui.painter().circle_filled(center, 3.5, ACCENT);
        }
        let color = if selected || active { p.strong } else { p.text };
        let pos = pos2(
            rect.left() + CIRCLE + GAP,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(pos, galley, color);
    }
    resp
}

/// Rounded label tinted with `color` (status codes, counters).
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let p = pal(ui);
    let font = semibold_font(ui, 12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, readable(ui, color));
    let size = galley.size() + vec2(18.0, 6.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(6);
        ui.painter().rect(
            rect,
            radius,
            mix(p.bg, color, 0.12),
            Stroke::new(1.0_f32, mix(p.bg, color, 0.26)),
            StrokeKind::Inside,
        );
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, p.text);
    }
    resp
}

/// Single-line text field with the roomy padding used across the app.
pub fn input(text: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(text).margin(Margin::symmetric(8, 5))
}

/// Small muted caption above a group of controls.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    ui.label(
        RichText::new(text)
            .font(semibold_font(ui, 11.5))
            .extra_letter_spacing(0.3)
            .color(muted(ui)),
    )
}

/// Keyboard key cap ("Ctrl", "K") for shortcut hints.
pub fn keycap(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::monospace(11.5), p.muted);
    let size = vec2((galley.size().x + 12.0).max(22.0), 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS_SM),
            p.raised,
            Stroke::new(1.0_f32, p.border_strong),
            StrokeKind::Inside,
        );
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, p.muted);
    }
    resp
}

/// Thin horizontal separator that takes the full width of `ui`.
pub fn divider(ui: &mut Ui) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, p.border),
    );
}

/// Centred icon, title and subtitle for empty screens.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, subtitle: &str) {
    let p = pal(ui);
    ui.vertical_centered(|ui| {
        if ui.available_height() < 145. {
            ui.add_space(((ui.available_height() - 54.) * 0.5).clamp(0., 36.));
            ui.label(title_text(ui, title, 15.));
            ui.label(RichText::new(subtitle).color(p.muted).small());
            return;
        }
        let top = ((ui.available_height() - 136.) * 0.43).clamp(3.0, 175.0);
        ui.add_space(top);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter().circle(
                rect.center(),
                30.0,
                p.raised,
                Stroke::new(1.0_f32, p.border),
            );
            let glyph = Rect::from_center_size(rect.center(), Vec2::splat(26.0));
            paint_icon(ui.painter(), glyph, icon, p.muted);
        }
        ui.add_space(6.0);
        ui.label(title_text(ui, title, 17.0));
        ui.label(RichText::new(subtitle).color(p.muted));
        ui.add_space(8.0);
    });
}

/// Rounded bordered frame for grouping controls.
pub fn card(ui: &Ui) -> Frame {
    let p = pal(ui);
    Frame::new()
        .fill(p.raised)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(RADIUS_MD + 1))
        .inner_margin(Margin::symmetric(12, 10))
}

/// "512 B", "1.5 KB", "2.3 MB", "1.20 GB".
pub fn human_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

/// "850 ms", "1.24 s".
pub fn human_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

/// Native open-file dialog. Returns the chosen path, or None when the dialog was cancelled.
pub fn pick_file(title: &str) -> Option<String> {
    rfd::FileDialog::new()
        .set_title(title)
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
}

/// Last segment of a path, split on both `/` and `\`: "C:\\x\\y.txt" → "y.txt".
/// Trailing separators are ignored ("/a/b/" → "b").
pub fn file_label(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_durations() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(2_411_725), "2.3 MB");
        assert_eq!(human_duration(850), "850 ms");
        assert_eq!(human_duration(1240), "1.24 s");
        assert_eq!(method_short(Method::Delete), "DEL");
    }

    #[test]
    fn file_labels_keep_the_last_segment() {
        assert_eq!(file_label("/a/b/c.png"), "c.png");
        assert_eq!(file_label("C:\\x\\y.txt"), "y.txt");
        assert_eq!(file_label(""), "");
        assert_eq!(file_label("/a/b/"), "b");
    }

    #[test]
    fn tab_badges_are_split_off() {
        assert_eq!(split_badge("Params (3)"), ("Params", " (3)"));
        assert_eq!(split_badge("Body •"), ("Body", " •"));
        assert_eq!(split_badge("Authorization"), ("Authorization", ""));
        assert_eq!(split_badge("Odd)"), ("Odd)", ""));
    }

    #[test]
    fn tab_width_accounts_for_badges_and_inter_tab_gaps() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let first = (0, "Headers".to_string());
            let second = (1, "Checks (12/15)".to_string());
            let headers = tab_bar_min_width(ui, std::slice::from_ref(&first));
            let checks = tab_bar_min_width(ui, std::slice::from_ref(&second));
            assert!(checks > tab_bar_min_width(ui, &[(1, "Checks".into())]));
            let width = tab_bar_min_width(ui, &[first, second]);
            assert!((width - headers - checks - TAB_GAP_MIN).abs() < 0.01);
            assert_eq!(tab_bar_min_width::<u8>(ui, &[]), 0.);
        });
    }

    #[test]
    fn long_text_is_elided_to_the_width() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let font = FontId::proportional(14.0);
            let long = "a very long request name ".repeat(8);
            let galley = elided(ui, &long, font.clone(), Color32::WHITE, 120.0);
            assert!(galley.size().x <= 120.5);
            assert_eq!(galley.rows.len(), 1);
            let short = elided(ui, "short", font, Color32::WHITE, 120.0);
            assert!(short.size().x < 60.0);
        });
    }

    #[test]
    fn segmented_and_checkbox_keep_values_without_input() {
        let ctx = egui::Context::default();
        let mut choice = 1u8;
        let mut on = true;
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let options = [(0u8, Some(Icon::Moon), "Dark"), (1u8, None, "Light")];
                assert!(!segmented(ui, &mut choice, &options));
                assert!(!checkbox(ui, &mut on).changed());
                let _ = pill(ui, "200 OK", SUCCESS);
                let _ = danger_button(ui, "Delete");
                let _ = icon_text_button(ui, Icon::Copy, "Copy");
                let _ = caption(ui, "QUERY PARAMS");
                assert!(!radio(ui, true, "raw").clicked());
                let _ = accent_button_sized(ui, "Send", vec2(72.0, 36.0));
                assert!(icon_text_button_width(ui, "cURL") > 40.0);
                let mut text = String::from("value");
                let _ = ui.add(input(&mut text));
            });
        }
        assert_eq!(choice, 1);
        assert!(on);
    }
}
