//! Editable key/value table (params, headers, form fields, variables).

use std::hash::Hash;

use egui::{
    pos2, vec2, Align, Align2, Color32, ComboBox, CornerRadius, Frame, Id, Margin, Rect,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder,
};
use rustman_core::{FieldKind, KeyValue};

use crate::icons::{paint_icon_button, Icon};
use crate::theme::{pal, ACCENT};
use crate::widgets::{checkbox_at, elided, file_label, pick_file};

const CHECK_W: f32 = 28.0;
const DELETE_W: f32 = 28.0;
const KIND_W: f32 = 64.0;
const MIN_KEY_W: f32 = 90.0;
const MIN_VALUE_W: f32 = 120.0;
/// The description column is only shown when key and value keep at least these widths.
const DESC_MIN_KEY_W: f32 = 140.0;
const DESC_MIN_VALUE_W: f32 = 180.0;
const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 32.0;
const CELL_PAD: i8 = 8;

pub struct KvOptions {
    pub key_hint: &'static str,
    pub value_hint: &'static str,
    pub show_description: bool,
    /// Form-data tables: rows can switch between text and file values.
    pub allow_files: bool,
}

impl Default for KvOptions {
    fn default() -> Self {
        Self {
            key_hint: "Key",
            value_hint: "Value",
            show_description: false,
            allow_files: false,
        }
    }
}

/// Column widths of a key/value table row: enabled | key | (kind) | value | (description) | delete.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KvColumns {
    pub check: f32,
    pub key: f32,
    /// `None` unless the table allows files.
    pub kind: Option<f32>,
    pub value: f32,
    /// `None` when the description column is hidden.
    pub description: Option<f32>,
    pub delete: f32,
}

impl KvColumns {
    /// Width of the checkbox and delete columns together.
    pub fn fixed(&self) -> f32 {
        self.check + self.delete
    }

    /// Width of a whole row. Wider than the available width when the table has to scroll.
    pub fn total(&self) -> f32 {
        self.fixed()
            + self.key
            + self.kind.unwrap_or(0.0)
            + self.value
            + self.description.unwrap_or(0.0)
    }
}

/// Splits `total` points between the columns.
///
/// Key and value always fill the row together. With `allow_files` the kind column takes 64
/// points before the key/value split. The description column appears only when it leaves the
/// key at least 140 and the value at least 180 points. Key and value never get narrower than
/// 90 and 120 points: below that the row is wider than `total` and scrolls.
pub fn kv_columns(total: f32, show_description: bool, allow_files: bool) -> KvColumns {
    let kind = allow_files.then_some(KIND_W);
    let free = total - CHECK_W - DELETE_W - kind.unwrap_or(0.0);
    if show_description {
        let key = (free * 0.25).floor();
        let value = (free * 0.40).floor();
        if key >= DESC_MIN_KEY_W && value >= DESC_MIN_VALUE_W {
            return KvColumns {
                check: CHECK_W,
                key,
                kind,
                value,
                description: Some(free - key - value),
                delete: DELETE_W,
            };
        }
    }
    let key = (free * 0.38).floor().max(MIN_KEY_W);
    let value = (free - key).max(MIN_VALUE_W);
    KvColumns {
        check: CHECK_W,
        key,
        kind,
        value,
        description: None,
        delete: DELETE_W,
    }
}

/// Id of one cell widget: `column` is "on", "key", "value", "desc" or "del".
fn cell_id(table: Id, column: &'static str, row: usize) -> Id {
    table.with((column, row))
}

/// Columns: enabled | key | (kind) | value | (description) | delete.
/// A trailing empty row turns into a real row as soon as something is typed in it, or as soon
/// as its kind is set to file.
/// The description column is hidden (its data is kept) when the table is narrow, and the
/// table scrolls horizontally when even key and value do not fit.
/// Returns true when anything changed.
pub fn kv_table(
    ui: &mut Ui,
    id_salt: impl Hash,
    rows: &mut Vec<KeyValue>,
    opts: &KvOptions,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let available = ui.available_width();
    let available = if available.is_finite() {
        available
    } else {
        640.0
    };
    let cols = kv_columns(available.floor(), opts.show_description, opts.allow_files);
    let mut changed = false;
    let mut remove = None;

    ScrollArea::horizontal()
        .id_salt(id.with("scroll"))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = pal(ui);
            let line = Stroke::new(1.0_f32, p.border);
            let width = cols.total();
            let key_x = cols.check;
            let kind_x = key_x + cols.key;
            let value_x = kind_x + cols.kind.unwrap_or(0.0);
            let desc_x = value_x + cols.value;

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
                let font = crate::semibold_font(ui, 12.5);
                let head = |x: f32, text: &str| {
                    ui.painter().text(
                        pos2(header.left() + x + f32::from(CELL_PAD), header.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        p.muted,
                    );
                };
                head(key_x, opts.key_hint);
                if cols.kind.is_some() {
                    head(kind_x, "Type");
                }
                head(value_x, opts.value_hint);
                if cols.description.is_some() {
                    head(desc_x, "Description");
                }
            }

            let count = rows.len();
            for i in 0..=count {
                let placeholder = i == count;
                let mut scratch = KeyValue::default();
                let row = if placeholder {
                    &mut scratch
                } else {
                    &mut rows[i]
                };

                let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.top(), line);
                let cell = |x: f32, w: f32| {
                    Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(w, ROW_H))
                };

                if !placeholder {
                    let on = cell(0.0, cols.check);
                    changed |=
                        checkbox_at(ui, on, cell_id(id, "on", i), &mut row.enabled).changed();
                }

                let color = if row.enabled { p.text } else { p.muted };
                let hint = |h: &'static str| if placeholder { h } else { "" };
                changed |= text_cell(
                    ui,
                    cell(key_x, cols.key),
                    cell_id(id, "key", i),
                    &mut row.key,
                    hint(opts.key_hint),
                    color,
                );
                if let Some(kind_w) = cols.kind {
                    changed |= kind_cell(
                        ui,
                        cell(kind_x, kind_w),
                        cell_id(id, "kind", i),
                        &mut row.kind,
                    );
                }
                let value_rect = cell(value_x, cols.value);
                let file_row = opts.allow_files && row.kind == FieldKind::File;
                changed |= if file_row {
                    file_cell(
                        ui,
                        value_rect,
                        cell_id(id, "file", i),
                        &mut row.value,
                        color,
                    )
                } else {
                    text_cell(
                        ui,
                        value_rect,
                        cell_id(id, "value", i),
                        &mut row.value,
                        hint(opts.value_hint),
                        color,
                    )
                };
                if let Some(desc_w) = cols.description {
                    changed |= text_cell(
                        ui,
                        cell(desc_x, desc_w),
                        cell_id(id, "desc", i),
                        &mut row.description,
                        hint("Description"),
                        p.muted,
                    );
                }

                if !placeholder {
                    let del = cell(width - cols.delete, cols.delete).shrink(3.0);
                    let resp = ui.interact(del, cell_id(id, "del", i), Sense::click());
                    paint_icon_button(ui, del, &resp, Icon::Trash, 13.0);
                    if resp.on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                }

                if placeholder && (!scratch.is_blank() || !scratch.kind.is_text()) {
                    rows.push(scratch);
                }
            }

            let bottom = ui.min_rect().bottom();
            let left = header.left();
            let mut separators = vec![value_x];
            if cols.kind.is_some() {
                separators.push(kind_x);
            }
            if cols.description.is_some() {
                separators.push(desc_x);
            }
            for x in separators {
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
        if i < rows.len() {
            rows.remove(i);
            changed = true;
        }
    }
    changed
}

/// One frameless text field filling `rect`. The full text is shown in a tooltip when it is
/// wider than the cell. Returns true when the text changed.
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
    if resp.has_focus() {
        let frame = rect.shrink2(vec2(0.5, 0.5));
        ui.painter().set(
            background,
            Shape::Vec(vec![
                Shape::rect_filled(frame, CornerRadius::same(3), p.input),
                Shape::rect_stroke(
                    frame,
                    CornerRadius::same(3),
                    Stroke::new(1.0_f32, ACCENT),
                    StrokeKind::Inside,
                ),
            ]),
        );
    } else if resp.hovered() {
        ui.painter().set(
            background,
            Shape::rect_filled(rect.shrink(1.0), CornerRadius::same(3), p.hover),
        );
    }
    let changed = resp.changed();
    if resp.hovered() && !text.is_empty() {
        let font = TextStyle::Body.resolve(ui.style());
        let needed = ui
            .painter()
            .layout_no_wrap(text.clone(), font, color)
            .size()
            .x;
        if needed > rect.width() - 2.0 * f32::from(CELL_PAD) {
            resp.on_hover_text(text.as_str());
        }
    }
    changed
}

fn kind_label(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "Text",
        FieldKind::File => "File",
    }
}

/// Kind cell: a combo box switching a row between text and file, frameless until hovered and
/// as tall as the row. The combo box derives its own id, so the cell rectangle is also
/// registered under `id`. Returns true when the kind changed.
fn kind_cell(ui: &mut Ui, rect: Rect, id: Id, kind: &mut FieldKind) -> bool {
    ui.interact(rect, id, Sense::hover());
    let inner = rect.shrink2(vec2(4.0, 0.0));
    let mut changed = false;
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_stroke = Stroke::NONE;
        ComboBox::from_id_salt(id)
            .width(inner.width())
            .selected_text(kind_label(*kind))
            .show_ui(ui, |ui| {
                for option in [FieldKind::Text, FieldKind::File] {
                    if ui
                        .selectable_value(kind, option, kind_label(option))
                        .changed()
                    {
                        changed = true;
                    }
                }
            });
    });
    changed
}

/// Value cell of a file row: the file name (full path in the tooltip) and a button that picks
/// a file. Returns true when a file was picked.
fn file_cell(ui: &mut Ui, rect: Rect, id: Id, path: &mut String, color: Color32) -> bool {
    let p = pal(ui);
    let label = Rect::from_min_max(rect.min, pos2(rect.right() - DELETE_W, rect.bottom()));
    let button = Rect::from_min_size(
        pos2(rect.right() - DELETE_W, rect.top()),
        vec2(DELETE_W, rect.height()),
    )
    .shrink(3.0);

    let (text, text_color) = if path.is_empty() {
        ("Select file…".to_owned(), p.muted)
    } else {
        (file_label(path), color)
    };
    let font = TextStyle::Body.resolve(ui.style());
    let galley = elided(
        ui,
        &text,
        font,
        text_color,
        label.width() - 2.0 * f32::from(CELL_PAD),
    );
    let label_resp = ui.interact(label, id, Sense::hover());
    if !path.is_empty() {
        label_resp.on_hover_text(path.as_str());
    }
    if ui.is_rect_visible(rect) {
        let pos = pos2(
            label.left() + f32::from(CELL_PAD),
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(pos, galley, text_color);
    }

    let resp = ui.interact(button, id.with("pick"), Sense::click());
    paint_icon_button(ui, button, &resp, Icon::Upload, 13.0);
    let mut changed = false;
    if resp.on_hover_text("Select file").clicked() {
        if let Some(picked) = pick_file("Select file") {
            *path = picked;
            changed = true;
        }
    }
    changed
}

/// Number of enabled rows with a non-blank key.
pub fn count_active(rows: &[KeyValue]) -> usize {
    rows.iter().filter(|r| r.is_active()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, UiBuilder};

    fn big_screen() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))),
            ..egui::RawInput::default()
        }
    }

    /// Runs one frame with a `width` points wide ui holding the table.
    /// Returns the widths of the first row's key, value and description fields.
    fn frame(
        ctx: &egui::Context,
        width: f32,
        rows: &mut Vec<KeyValue>,
        show_description: bool,
    ) -> (Option<f32>, Option<f32>, Option<f32>) {
        let mut table = Id::NULL;
        let _ = ctx.run_ui(big_screen(), |ui| {
            let rect = Rect::from_min_size(pos2(8.0, 8.0), vec2(width, 600.0));
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                assert_eq!(ui.available_width(), width);
                table = ui.make_persistent_id("kv");
                let opts = KvOptions {
                    show_description,
                    ..KvOptions::default()
                };
                kv_table(ui, "kv", rows, &opts);
            });
        });
        let width_of = |column: &'static str| {
            ctx.read_response(cell_id(table, column, 0))
                .map(|r| r.rect.width())
        };
        (width_of("key"), width_of("value"), width_of("desc"))
    }

    #[test]
    fn columns_wide_with_description() {
        let cols = kv_columns(1000.0, true, false);
        assert!(cols.description.is_some());
        assert!(cols.key >= 140.0);
        assert!(cols.value >= 180.0);
        assert_eq!(cols.total(), 1000.0);
    }

    #[test]
    fn columns_medium_hide_description_and_fill_the_row() {
        let cols = kv_columns(500.0, true, false);
        assert_eq!(cols.description, None);
        assert_eq!(cols.key + cols.value + cols.fixed(), 500.0);
        assert_eq!(cols.total(), 500.0);
    }

    #[test]
    fn columns_narrow_keep_usable_widths() {
        let cols = kv_columns(370.0, false, false);
        assert!(cols.key >= 90.0);
        assert!(cols.value >= 120.0);
        assert_eq!(cols.total(), 370.0);
    }

    #[test]
    fn columns_tiny_stop_at_minimum_widths() {
        let cols = kv_columns(200.0, false, false);
        assert_eq!(cols.key, 90.0);
        assert_eq!(cols.value, 120.0);
        assert!(cols.total() > 200.0);
    }

    #[test]
    fn description_threshold_is_near_640() {
        assert_eq!(kv_columns(600.0, true, false).description, None);
        assert!(kv_columns(640.0, true, false).description.is_some());
    }

    #[test]
    fn kind_column_takes_64_points_before_the_key_value_split() {
        let cols = kv_columns(500.0, false, true);
        assert_eq!(cols.kind, Some(64.0));
        assert_eq!(cols.key + cols.value + 64.0 + cols.fixed(), 500.0);
        assert_eq!(cols.total(), 500.0);
    }

    #[test]
    fn no_kind_column_without_files() {
        assert_eq!(kv_columns(500.0, false, false).kind, None);
    }

    #[test]
    fn file_rows_get_a_kind_cell() {
        let ctx = egui::Context::default();
        let mut rows = vec![KeyValue {
            kind: FieldKind::File,
            ..KeyValue::new("upload", "/tmp/a.png")
        }];
        let mut table = Id::NULL;
        for _ in 0..3 {
            let _ = ctx.run_ui(big_screen(), |ui| {
                let rect = Rect::from_min_size(pos2(8.0, 8.0), vec2(700.0, 600.0));
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    table = ui.make_persistent_id("files");
                    let opts = KvOptions {
                        allow_files: true,
                        ..KvOptions::default()
                    };
                    kv_table(ui, "files", &mut rows, &opts);
                });
            });
        }
        assert!(ctx.read_response(cell_id(table, "kind", 0)).is_some());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value, "/tmp/a.png");
    }

    #[test]
    fn wide_table_gives_fields_real_width() {
        let ctx = egui::Context::default();
        let mut rows = vec![KeyValue::new("a", "1")];
        let mut key = None;
        for _ in 0..3 {
            (key, _, _) = frame(&ctx, 1000.0, &mut rows, false);
        }
        assert!(key.is_some_and(|w| w >= 150.0), "key width {key:?}");

        let ctx = egui::Context::default();
        let mut widths = (None, None, None);
        for _ in 0..3 {
            widths = frame(&ctx, 1000.0, &mut rows, true);
        }
        let (key, value, desc) = widths;
        assert!(key.is_some_and(|w| w >= 120.0), "key width {key:?}");
        assert!(value.is_some_and(|w| w >= 120.0), "value width {value:?}");
        assert!(desc.is_some_and(|w| w >= 120.0), "description {desc:?}");
        assert_eq!(rows, vec![KeyValue::new("a", "1")]);
    }

    #[test]
    fn narrow_table_hides_description_from_the_first_frame() {
        let ctx = egui::Context::default();
        let mut rows = vec![KeyValue::new("a", "1")];
        let first = frame(&ctx, 370.0, &mut rows, true);
        let mut last = first;
        for _ in 0..2 {
            last = frame(&ctx, 370.0, &mut rows, true);
        }
        for (key, value, desc) in [first, last] {
            assert_eq!(desc, None);
            let key = key.unwrap_or(0.0);
            let value = value.unwrap_or(0.0);
            assert!(key >= 90.0, "key width {key}");
            assert!(value >= 120.0, "value width {value}");
            assert!(key + value + CHECK_W + DELETE_W <= 370.0);
        }
        assert_eq!(first, last);
    }

    #[test]
    fn tiny_table_scrolls_instead_of_shrinking() {
        let ctx = egui::Context::default();
        let mut rows = vec![KeyValue::new("a", "1")];
        let mut widths = (None, None, None);
        for _ in 0..3 {
            widths = frame(&ctx, 200.0, &mut rows, true);
        }
        let (key, value, desc) = widths;
        assert_eq!(desc, None);
        assert!(key.is_some_and(|w| w >= 90.0), "key width {key:?}");
        assert!(value.is_some_and(|w| w >= 120.0), "value width {value:?}");
    }

    #[test]
    fn count_active_skips_disabled_and_blank_rows() {
        let mut off = KeyValue::new("b", "2");
        off.enabled = false;
        let rows = vec![KeyValue::new("a", "1"), off, KeyValue::new(" ", "3")];
        assert_eq!(count_active(&rows), 1);
    }
}
