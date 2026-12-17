//! Request editor with URL and query params sync.

pub mod urlparams;

use egui::{
    vec2, Button, Color32, ComboBox, CornerRadius, Frame, Key, Margin, RichText, ScrollArea, Sense,
    Stroke, TextEdit, TextStyle, Ui,
};
use rustman_core::{json, Body, BodyKind, Method, RawLang, RequestItem};
use rustman_ui_kit::{
    accent_button_sized, auth_editor, caption, code_editor, count_active, ghost_button,
    icon_button, icon_text_button, icon_text_button_width, kv_table, method_color, muted, pal,
    radio, readable, tab_bar, Icon, KvOptions, ACCENT,
};
use urlparams::{params_from_url, url_with_params};

/// Height of the URL bar and its buttons.
const URL_BAR_HEIGHT: f32 = 36.0;
/// Below this editor width the URL bar switches to its compact buttons.
const COMPACT_WIDTH: f32 = 520.0;

/// Tabs of the request editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RequestTab {
    #[default]
    Params,
    Auth,
    Headers,
    Body,
}

/// Editor state kept between frames.
#[derive(Default)]
pub struct EditorState {
    pub tab: RequestTab,
}

/// What the user did in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorOutput {
    pub changed: bool,
    pub send: bool,
    pub cancel: bool,
    pub copy_curl: bool,
}

/// Draws the request editor: name, URL bar, tabs and the content of the active tab.
pub fn show(
    ui: &mut Ui,
    item: &mut RequestItem,
    state: &mut EditorState,
    in_flight: bool,
    inherit_hint: &str,
) -> EditorOutput {
    let mut out = EditorOutput::default();

    out.changed |= ui
        .add(
            TextEdit::singleline(&mut item.name)
                .frame(Frame::NONE)
                .font(TextStyle::Heading)
                .text_color(pal(ui).strong)
                .desired_width(f32::INFINITY),
        )
        .changed();
    ui.add_space(2.0);

    url_bar(ui, item, in_flight, &mut out);
    ui.add_space(4.0);

    let tabs = [
        (
            RequestTab::Params,
            with_count("Params", count_active(&item.request.params)),
        ),
        (RequestTab::Auth, "Authorization".to_owned()),
        (
            RequestTab::Headers,
            with_count("Headers", count_active(&item.request.headers)),
        ),
        (RequestTab::Body, body_label(item.request.body.kind)),
    ];
    tab_bar(ui, &mut state.tab, &tabs);

    let pane_height = ui.available_height();
    ScrollArea::vertical()
        .id_salt("req_tab")
        .auto_shrink([false, false])
        .show(ui, |ui| match state.tab {
            RequestTab::Params => {
                out.changed |= params_tab(ui, item);
            }
            RequestTab::Auth => {
                ui.add_space(2.0);
                out.changed |= auth_editor(ui, "auth", &mut item.request.auth, true, inherit_hint);
            }
            RequestTab::Headers => {
                caption(ui, "Headers");
                let opts = KvOptions {
                    key_hint: "Header",
                    show_description: true,
                    ..KvOptions::default()
                };
                out.changed |= kv_table(ui, "headers", &mut item.request.headers, &opts);
            }
            RequestTab::Body => {
                out.changed |= body_tab(ui, &mut item.request.body, pane_height);
            }
        });

    out
}

/// Method selector and URL field in one bordered unit, then Send (or Cancel) and "copy as cURL".
fn url_bar(ui: &mut Ui, item: &mut RequestItem, in_flight: bool, out: &mut EditorOutput) {
    let p = pal(ui);
    let request = &mut item.request;
    let url_id = ui.make_persistent_id("url");
    let focused = ui.memory(|m| m.has_focus(url_id));
    let compact = ui.available_width() < COMPACT_WIDTH;
    let gap = 8.0;
    let send_width = if compact { 72.0 } else { 92.0 };
    let curl_width = if compact {
        28.0
    } else {
        icon_text_button_width(ui, "cURL")
    };
    let method_width = if compact { 86.0 } else { 100.0 };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let field_width = (ui.available_width() - send_width - curl_width - 2.0 * gap).max(120.0);
        let border = if focused { ACCENT } else { p.border_strong };
        let mut enter = false;
        Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(3, 3))
            .show(ui, |ui| {
                ui.set_width(field_width - 8.0);
                ui.set_height(URL_BAR_HEIGHT - 8.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let before = request.method;
                    ui.scope(|ui| {
                        let widgets = &mut ui.visuals_mut().widgets;
                        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                        widgets.inactive.bg_stroke = Stroke::NONE;
                        widgets.hovered.bg_stroke = Stroke::NONE;
                        widgets.active.bg_stroke = Stroke::NONE;
                        widgets.open.bg_stroke = Stroke::NONE;
                        ComboBox::from_id_salt("method")
                            .width(method_width)
                            .selected_text(
                                RichText::new(before.as_str())
                                    .monospace()
                                    .strong()
                                    .color(readable(ui, method_color(before))),
                            )
                            .show_ui(ui, |ui| {
                                for m in Method::ALL {
                                    ui.selectable_value(
                                        &mut request.method,
                                        m,
                                        RichText::new(m.as_str())
                                            .monospace()
                                            .strong()
                                            .color(readable(ui, method_color(m))),
                                    );
                                }
                            });
                    });
                    out.changed |= request.method != before;

                    let (divider, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
                    ui.painter().vline(
                        divider.center().x,
                        divider.y_range(),
                        Stroke::new(1.0, p.border_strong),
                    );

                    let url_resp = ui.add(
                        TextEdit::singleline(&mut request.url)
                            .id(url_id)
                            .hint_text("Enter URL or paste text")
                            .font(TextStyle::Monospace)
                            .frame(Frame::new().inner_margin(Margin::symmetric(6, 4)))
                            .desired_width(ui.available_width()),
                    );
                    if url_resp.changed() {
                        out.changed = true;
                        request.params = params_from_url(&request.url, &request.params);
                    }
                    enter = url_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
            });

        let button_size = vec2(send_width, URL_BAR_HEIGHT);
        if in_flight {
            out.cancel = ui.add_sized(button_size, Button::new("Cancel")).clicked();
        } else {
            let clicked = accent_button_sized(ui, "Send", button_size).clicked();
            out.send = clicked || enter;
        }
        let curl = if compact {
            icon_button(ui, Icon::Code, "Copy as cURL")
        } else {
            icon_text_button(ui, Icon::Code, "cURL").on_hover_text("Copy as cURL")
        };
        out.copy_curl = curl.clicked();
    });
}

fn with_count(label: &str, count: usize) -> String {
    if count > 0 {
        format!("{label} ({count})")
    } else {
        label.to_owned()
    }
}

fn body_label(kind: BodyKind) -> String {
    if kind == BodyKind::None {
        "Body".to_owned()
    } else {
        "Body •".to_owned()
    }
}

fn params_tab(ui: &mut Ui, item: &mut RequestItem) -> bool {
    caption(ui, "Query Params");
    let opts = KvOptions {
        show_description: true,
        ..KvOptions::default()
    };
    let changed = kv_table(ui, "params", &mut item.request.params, &opts);
    if changed {
        item.request.url = url_with_params(&item.request.url, &item.request.params);
    }
    changed
}

/// Rows the raw body editor needs to fill a pane `pane_height` points tall.
fn raw_editor_rows(ui: &Ui, pane_height: f32) -> usize {
    // Kind selector, language row, their spacing and the editor's own padding.
    const ABOVE_EDITOR: f32 = 92.0;
    let font = TextStyle::Monospace.resolve(ui.style());
    let row_height = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
    let rows = ((pane_height - ABOVE_EDITOR) / row_height).floor();
    if rows.is_finite() {
        rows.clamp(4.0, 400.0) as usize
    } else {
        14
    }
}

fn body_tab(ui: &mut Ui, body: &mut Body, pane_height: f32) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for kind in BodyKind::ALL {
            if radio(ui, body.kind == kind, kind.label()).clicked() && body.kind != kind {
                body.kind = kind;
                changed = true;
            }
        }
    });
    ui.add_space(2.0);

    match body.kind {
        BodyKind::None => {
            ui.label(RichText::new("This request does not have a body").color(muted(ui)));
        }
        BodyKind::Raw => {
            ui.horizontal(|ui| {
                let before = body.raw_lang;
                ComboBox::from_id_salt("raw_lang")
                    .width(120.0)
                    .selected_text(body.raw_lang.label())
                    .show_ui(ui, |ui| {
                        for lang in RawLang::ALL {
                            ui.selectable_value(&mut body.raw_lang, lang, lang.label());
                        }
                    });
                changed |= body.raw_lang != before;
                if body.raw_lang == RawLang::Json && ghost_button(ui, "Beautify").clicked() {
                    if let Some(pretty) = json::pretty(&body.raw) {
                        body.raw = pretty;
                        changed = true;
                    }
                }
            });
            let is_json = body.raw_lang == RawLang::Json;
            let rows = raw_editor_rows(ui, pane_height);
            changed |= code_editor(ui, "raw_body", &mut body.raw, is_json, rows);
        }
        BodyKind::FormData => {
            changed |= kv_table(ui, "form_data", &mut body.form_data, &KvOptions::default());
        }
        BodyKind::UrlEncoded => {
            changed |= kv_table(
                ui,
                "urlencoded",
                &mut body.urlencoded,
                &KvOptions::default(),
            );
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_smoke_every_tab_and_body_kind() {
        let ctx = egui::Context::default();
        let mut item = RequestItem::new("Smoke");
        item.request.method = Method::Post;
        item.request.url = "http://h/p?a=1".to_owned();
        item.request.params = urlparams::parse_query(&item.request.url);
        item.request.body.raw = "{\"a\":1}".to_owned();
        let mut state = EditorState::default();
        let tabs = [
            RequestTab::Params,
            RequestTab::Auth,
            RequestTab::Headers,
            RequestTab::Body,
        ];
        for tab in tabs {
            state.tab = tab;
            for kind in BodyKind::ALL {
                item.request.body.kind = kind;
                for _ in 0..2 {
                    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let out = show(ui, &mut item, &mut state, false, "Using parent auth");
                        assert_eq!(out, EditorOutput::default());
                    });
                }
            }
        }
    }
}
