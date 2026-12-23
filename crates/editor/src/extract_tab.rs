//! "Extract" tab: rules that save values of the response into variables.

use egui::{
    pos2, vec2, Align, Align2, Color32, ComboBox, CornerRadius, Frame, Id, Margin, Rect, RichText,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder,
};
use rustman_core::{ExtractSource, Extraction};
use rustman_ui_kit::{checkbox_at, muted, paint_icon_button, pal, Icon, ACCENT, RADIUS_SM};

const HEADER_H: f32 = 26.0;
const ROW_H: f32 = 28.0;
const CHECK_W: f32 = 28.0;
const DELETE_W: f32 = 28.0;
const SOURCE_W: f32 = 124.0;
const MIN_FLEX_W: f32 = 180.0;
const CELL_PAD: i8 = 8;

/// Column widths of the rules table.
struct Columns {
    variable: f32,
    path: f32,
}

impl Columns {
    fn new(available: f32) -> Self {
        let free = available - CHECK_W - SOURCE_W - DELETE_W;
        let flex = free.max(MIN_FLEX_W);
        let variable = (flex * 0.4).floor();
        Self {
            variable,
            path: flex - variable,
        }
    }

    fn total(&self) -> f32 {
        CHECK_W + self.variable + SOURCE_W + self.path + DELETE_W
    }
}

/// Number of enabled rules that have a variable or a path.
pub fn count_active_rules(rules: &[Extraction]) -> usize {
    rules.iter().filter(|r| r.enabled && !r.is_blank()).count()
}

fn path_hint(source: ExtractSource) -> &'static str {
    match source {
        ExtractSource::JsonBody => "data.token",
        ExtractSource::Header => "Header name",
        ExtractSource::Cookie => "Cookie name",
        ExtractSource::Status => "Not used",
    }
}

/// Draws the rules table. A trailing empty row turns into a real rule as soon as something is
/// typed in it. Returns true when anything changed.
pub fn extract_tab(ui: &mut Ui, rules: &mut Vec<Extraction>) -> bool {
    let mut changed = false;
    let mut remove = None;

    ui.label(
        RichText::new(
            "Save values from the response into variables (active environment, or collection \
             variables when no environment is active)",
        )
        .small()
        .color(muted(ui)),
    );
    ui.add_space(6.0);

    let id = ui.make_persistent_id("extract_table");
    let available = ui.available_width();
    let available = if available.is_finite() {
        available.floor()
    } else {
        640.0
    };
    let cols = Columns::new(available);

    ScrollArea::horizontal()
        .id_salt(id.with("scroll"))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = pal(ui);
            let line = Stroke::new(1.0_f32, p.border);
            let width = cols.total();
            let variable_x = CHECK_W;
            let source_x = variable_x + cols.variable;
            let path_x = source_x + SOURCE_W;

            let (header, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
            let top = header.top();
            if ui.is_rect_visible(header) {
                let corners = CornerRadius {
                    nw: 6,
                    ne: 6,
                    sw: 0,
                    se: 0,
                };
                ui.painter().rect_filled(header, corners, p.raised);
                let font = TextStyle::Small.resolve(ui.style());
                for (x, text) in [
                    (variable_x, "Variable"),
                    (source_x, "Source"),
                    (path_x, "Path"),
                ] {
                    ui.painter().text(
                        pos2(header.left() + x + f32::from(CELL_PAD), header.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        p.muted,
                    );
                }
            }

            let count = rules.len();
            for i in 0..=count {
                let placeholder = i == count;
                let mut scratch = Extraction::default();
                let rule = if placeholder {
                    &mut scratch
                } else {
                    &mut rules[i]
                };
                let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.top(), line);
                let cell = |x: f32, w: f32| {
                    Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(w, ROW_H))
                };

                if !placeholder {
                    changed |= checkbox_at(
                        ui,
                        cell(0.0, CHECK_W),
                        id.with(("on", i)),
                        &mut rule.enabled,
                    )
                    .changed();
                }
                let color = if rule.enabled { p.text } else { p.muted };

                changed |= text_cell(
                    ui,
                    cell(variable_x, cols.variable),
                    id.with(("variable", i)),
                    &mut rule.variable,
                    "Variable",
                    color,
                );
                changed |= source_cell(
                    ui,
                    cell(source_x, SOURCE_W),
                    id.with(("source", i)),
                    &mut rule.source,
                );
                let uses_path = rule.source != ExtractSource::Status;
                let hint = path_hint(rule.source);
                ui.add_enabled_ui(uses_path, |ui| {
                    changed |= text_cell(
                        ui,
                        cell(path_x, cols.path),
                        id.with(("path", i)),
                        &mut rule.path,
                        hint,
                        color,
                    );
                });

                if !placeholder {
                    let del = cell(width - DELETE_W, DELETE_W).shrink(3.0);
                    let resp = ui.interact(del, id.with(("del", i)), Sense::click());
                    paint_icon_button(ui, del, &resp, Icon::Trash, 13.0);
                    if resp.on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                }
                if placeholder && (!scratch.is_blank() || scratch.source != ExtractSource::JsonBody)
                {
                    rules.push(scratch);
                }
            }

            let bottom = ui.min_rect().bottom();
            let left = header.left();
            for x in [source_x, path_x] {
                ui.painter().vline(left + x, top..=bottom, line);
            }
            let outline = Rect::from_min_max(header.min, pos2(left + width, bottom));
            ui.painter().rect_stroke(
                outline,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
        });

    if let Some(i) = remove {
        if i < rules.len() {
            rules.remove(i);
            changed = true;
        }
    }
    changed
}

/// One frameless text field filling `rect`. Returns true when the text changed.
fn text_cell(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &'static str,
    color: Color32,
) -> bool {
    let p = pal(ui);
    let background = ui.painter().add(Shape::Noop);
    let resp = ui.put(
        rect,
        TextEdit::singleline(text)
            .id(id)
            .hint_text(hint)
            .frame(Frame::new().inner_margin(Margin::symmetric(CELL_PAD, 0)))
            .text_color(color)
            .vertical_align(Align::Center)
            .desired_width(f32::INFINITY),
    );
    let radius = CornerRadius::same(RADIUS_SM - 2);
    if resp.has_focus() {
        let frame = rect.shrink2(vec2(0.5, 0.5));
        ui.painter().set(
            background,
            Shape::Vec(vec![
                Shape::rect_filled(frame, radius, p.input),
                Shape::rect_stroke(
                    frame,
                    radius,
                    Stroke::new(1.0_f32, ACCENT),
                    StrokeKind::Inside,
                ),
            ]),
        );
    } else if resp.hovered() && ui.is_enabled() {
        ui.painter().set(
            background,
            Shape::rect_filled(rect.shrink(1.0), radius, p.hover),
        );
    }
    resp.changed()
}

/// Source cell: a combo box that is frameless until hovered. Returns true when the source changed.
fn source_cell(ui: &mut Ui, rect: Rect, id: Id, source: &mut ExtractSource) -> bool {
    let inner = rect.shrink2(vec2(4.0, 0.0));
    let before = *source;
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        ComboBox::from_id_salt(id)
            .width(inner.width())
            .selected_text(source.label())
            .show_ui(ui, |ui| {
                for option in ExtractSource::ALL {
                    ui.selectable_value(source, option, option.label());
                }
            });
    });
    *source != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(variable: &str, path: &str, enabled: bool) -> Extraction {
        Extraction {
            enabled,
            variable: variable.to_owned(),
            path: path.to_owned(),
            ..Extraction::default()
        }
    }

    #[test]
    fn count_skips_disabled_and_blank_rules() {
        let rules = vec![
            rule("token", "data.token", true),
            rule("off", "x", false),
            rule("", "", true),
            rule("only_var", "", true),
        ];
        assert_eq!(count_active_rules(&rules), 2);
    }

    #[test]
    fn hints_follow_the_source() {
        assert_eq!(path_hint(ExtractSource::JsonBody), "data.token");
        assert_eq!(path_hint(ExtractSource::Header), "Header name");
        assert_eq!(path_hint(ExtractSource::Cookie), "Cookie name");
    }

    #[test]
    fn frames_with_every_source_do_not_change_rules() {
        let ctx = egui::Context::default();
        let mut rules: Vec<Extraction> = ExtractSource::ALL
            .iter()
            .map(|&source| Extraction {
                variable: "v".to_owned(),
                source,
                path: "p".to_owned(),
                ..Extraction::default()
            })
            .collect();
        let before = rules.clone();
        for _ in 0..3 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(!extract_tab(ui, &mut rules));
            });
        }
        assert_eq!(rules, before);
    }
}
