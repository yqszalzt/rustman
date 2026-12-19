//! Request editor with URL and query params sync.

pub mod extract_tab;
pub mod urlparams;

use egui::{
    vec2, Button, Color32, ComboBox, CornerRadius, Frame, Key, Margin, RichText, ScrollArea, Sense,
    Stroke, TextEdit, TextStyle, Ui,
};
use extract_tab::{count_active_rules, extract_tab};
use rustman_core::{json, AuthKind, Body, BodyKind, Extraction, Method, RawLang, RequestItem};
use rustman_curl::{looks_like_curl, parse_curl};
use rustman_ui_kit::{
    accent_button_sized, auth_editor, caption, code_editor, count_active, file_label, ghost_button,
    human_size, icon_button, icon_text_button, icon_text_button_width, kv_table, method_color,
    muted, pal, pick_file, radio, readable, tab_bar, Icon, KvOptions, ACCENT, DANGER,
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
    Extract,
}

/// Editor state kept between frames.
#[derive(Default)]
pub struct EditorState {
    pub tab: RequestTab,
}

/// What the user did in one frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorOutput {
    pub changed: bool,
    pub send: bool,
    pub cancel: bool,
    pub copy_curl: bool,
    pub open_cookies: bool,
    /// (text, is_error) for a toast.
    pub message: Option<(String, bool)>,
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
        (RequestTab::Extract, extract_label(&item.request.extract)),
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
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Cookies from the cookie jar are added automatically.")
                            .small()
                            .color(muted(ui)),
                    );
                    let link = Button::new(RichText::new("Manage cookies").small().color(ACCENT))
                        .frame(false);
                    if ui.add(link).clicked() {
                        out.open_cookies = true;
                    }
                });
            }
            RequestTab::Body => {
                out.changed |= body_tab(ui, &mut item.request.body, pane_height);
            }
            RequestTab::Extract => {
                out.changed |= extract_tab(ui, &mut item.request.extract);
            }
        });

    out
}

/// Method selector and URL field in one bordered unit, then Send (or Cancel) and "copy as cURL".
fn url_bar(ui: &mut Ui, item: &mut RequestItem, in_flight: bool, out: &mut EditorOutput) {
    let p = pal(ui);
    let request = &mut item.request;
    let mut pasted_curl = None;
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
                        // The single-line field turns pasted newlines into spaces, so the curl
                        // command is parsed from the original clipboard text.
                        let paste = ui.input(|i| {
                            i.events.iter().rev().find_map(|e| match e {
                                egui::Event::Paste(text) => Some(text.clone()),
                                _ => None,
                            })
                        });
                        match paste.filter(|text| looks_like_curl(text)) {
                            Some(text) => pasted_curl = Some(text),
                            None => {
                                request.params = params_from_url(&request.url, &request.params);
                            }
                        }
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

    if let Some(text) = pasted_curl {
        match apply_curl(item, &text) {
            Ok(warnings) => {
                let mut message = "Imported cURL command".to_owned();
                if !warnings.is_empty() {
                    message.push_str(&format!(" ({} options ignored)", warnings.len()));
                }
                out.message = Some((message, false));
            }
            Err(error) => {
                item.request.params = params_from_url(&item.request.url, &item.request.params);
                out.message = Some((error, true));
            }
        }
    }
}

/// Replaces method, URL, headers, body (and Basic auth) of `item` with a pasted curl command.
/// Returns the warnings about ignored options. `item` is unchanged on error.
pub fn apply_curl(item: &mut RequestItem, text: &str) -> Result<Vec<String>, String> {
    let parsed = parse_curl(text)?;
    let request = parsed.request;
    item.request.method = request.method;
    item.request.params = params_from_url(&request.url, &[]);
    item.request.url = request.url;
    item.request.headers = request.headers;
    if request.auth.kind == AuthKind::Basic {
        item.request.auth = request.auth;
    }
    item.request.body = request.body;
    let unnamed = item.name.trim().is_empty() || item.name == "New Request";
    if unnamed && !parsed.name.is_empty() {
        item.name = parsed.name;
    }
    Ok(parsed.warnings)
}

fn with_count(label: &str, count: usize) -> String {
    if count > 0 {
        format!("{label} ({count})")
    } else {
        label.to_owned()
    }
}

fn extract_label(rules: &[Extraction]) -> String {
    with_count("Extract", count_active_rules(rules))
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
            let opts = KvOptions {
                allow_files: true,
                ..KvOptions::default()
            };
            changed |= kv_table(ui, "form_data", &mut body.form_data, &opts);
        }
        BodyKind::UrlEncoded => {
            changed |= kv_table(
                ui,
                "urlencoded",
                &mut body.urlencoded,
                &KvOptions::default(),
            );
        }
        BodyKind::Binary => {
            changed |= binary_picker(ui, &mut body.binary_path);
        }
    }
    changed
}

/// File chooser of the binary body: file name, "Select file", clear button and file size.
fn binary_picker(ui: &mut Ui, path: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut shown = file_label(path);
        let button_width = icon_text_button_width(ui, "Select file") + 28.0;
        let width = (ui.available_width() - button_width - 8.0).clamp(120.0, 420.0);
        let field = ui.add_sized(
            [width, URL_BAR_HEIGHT - 6.0],
            TextEdit::singleline(&mut shown)
                .interactive(false)
                .hint_text("No file selected")
                .margin(Margin::symmetric(8, 5)),
        );
        if !path.is_empty() {
            field.on_hover_text(path.as_str());
        }
        if icon_text_button(ui, Icon::Upload, "Select file").clicked() {
            if let Some(picked) = pick_file("Select file") {
                *path = picked;
                changed = true;
            }
        }
        if !path.is_empty() && icon_button(ui, Icon::Close, "Clear file").clicked() {
            path.clear();
            changed = true;
        }
    });
    let trimmed = path.trim();
    // Paths with variables are only known at send time.
    if !trimmed.is_empty() && !trimmed.contains("{{") {
        ui.add_space(4.0);
        match std::fs::metadata(trimmed) {
            Ok(meta) if meta.is_file() => {
                let size = usize::try_from(meta.len()).unwrap_or(usize::MAX);
                ui.label(RichText::new(human_size(size)).small().color(muted(ui)));
            }
            _ => {
                ui.label(RichText::new("File not found").small().color(DANGER));
            }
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
            RequestTab::Extract,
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

    fn run_frames(item: &mut RequestItem, state: &mut EditorState) {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let out = show(ui, item, state, false, "Using parent auth");
                assert_eq!(out, EditorOutput::default());
            });
        }
    }

    #[test]
    fn headless_binary_body_with_existing_and_missing_file() {
        let dir = std::env::temp_dir();
        let existing = dir.join("rustman-editor-binary-test.bin");
        std::fs::write(&existing, b"abc").expect("write temp file");
        let mut item = RequestItem::new("Binary");
        item.request.body.kind = BodyKind::Binary;
        let mut state = EditorState {
            tab: RequestTab::Body,
        };
        for path in [
            existing.to_string_lossy().into_owned(),
            dir.join("rustman-editor-missing.bin")
                .to_string_lossy()
                .into_owned(),
            "{{dir}}/a.json".to_owned(),
        ] {
            item.request.body.binary_path = path.clone();
            run_frames(&mut item, &mut state);
            assert_eq!(item.request.body.binary_path, path);
        }
        std::fs::remove_file(&existing).expect("remove temp file");
    }

    #[test]
    fn headless_form_data_with_file_row_and_extract_rules() {
        let mut item = RequestItem::new("Form");
        item.request.body.kind = BodyKind::FormData;
        item.request.body.form_data = vec![
            rustman_core::KeyValue::new("name", "x"),
            rustman_core::KeyValue {
                kind: rustman_core::FieldKind::File,
                ..rustman_core::KeyValue::new("upload", "/tmp/a.png")
            },
        ];
        item.request.extract = vec![Extraction {
            variable: "token".to_owned(),
            path: "data.token".to_owned(),
            ..Extraction::default()
        }];
        let mut state = EditorState {
            tab: RequestTab::Body,
        };
        run_frames(&mut item, &mut state);
        state.tab = RequestTab::Extract;
        run_frames(&mut item, &mut state);
        assert_eq!(item.request.body.form_data.len(), 2);
        assert_eq!(item.request.extract.len(), 1);
    }

    #[test]
    fn labels_count_active_rules_and_rows() {
        assert_eq!(extract_label(&[]), "Extract");
        let rules = vec![
            Extraction {
                variable: "a".to_owned(),
                ..Extraction::default()
            },
            Extraction {
                enabled: false,
                variable: "b".to_owned(),
                ..Extraction::default()
            },
            Extraction::default(),
        ];
        assert_eq!(extract_label(&rules), "Extract (1)");
        assert_eq!(with_count("Params", 0), "Params");
        assert_eq!(with_count("Params", 3), "Params (3)");
    }

    #[test]
    fn apply_curl_keeps_extract_rules_and_fills_params() {
        let mut item = RequestItem::new("New Request");
        item.request.extract = vec![Extraction {
            variable: "token".to_owned(),
            path: "data.token".to_owned(),
            ..Extraction::default()
        }];
        let warnings = apply_curl(
            &mut item,
            "curl -X POST 'https://e.com/api/login?a=1&b=two' -H 'Accept: application/json' -d 'x=1' --foo",
        )
        .expect("valid curl");
        assert_eq!(warnings.len(), 1);
        assert_eq!(item.request.method, Method::Post);
        assert_eq!(item.request.url, "https://e.com/api/login?a=1&b=two");
        assert_eq!(item.request.params.len(), 2);
        assert_eq!(item.request.params[1].key, "b");
        assert_eq!(item.request.params[1].value, "two");
        assert_eq!(item.request.extract.len(), 1);
        assert_eq!(item.request.extract[0].variable, "token");
        assert_eq!(item.name, "/api/login");
        assert!(item.request.headers.iter().any(|h| h.key == "Accept"));
    }

    #[test]
    fn apply_curl_renames_only_new_request_and_keeps_non_basic_auth() {
        let mut item = RequestItem::new("My login");
        item.request.auth.kind = AuthKind::Bearer;
        item.request.auth.bearer_token = "tok".to_owned();
        apply_curl(&mut item, "curl https://e.com/x").expect("valid curl");
        assert_eq!(item.name, "My login");
        assert_eq!(item.request.auth.kind, AuthKind::Bearer);
        assert_eq!(item.request.auth.bearer_token, "tok");

        let mut blank = RequestItem::new("  ");
        apply_curl(&mut blank, "curl -u user:pw https://e.com/y").expect("valid curl");
        assert_eq!(blank.name, "/y");
        assert_eq!(blank.request.auth.kind, AuthKind::Basic);
        assert_eq!(blank.request.auth.basic_username, "user");
        assert_eq!(blank.request.auth.basic_password, "pw");
    }

    #[test]
    fn apply_curl_error_leaves_item_unchanged() {
        let mut item = RequestItem::new("Keep");
        item.request.url = "https://old".to_owned();
        let before = item.clone();
        assert!(apply_curl(&mut item, "wget https://e.com").is_err());
        assert!(apply_curl(&mut item, "curl").is_err());
        assert_eq!(item, before);
    }
}
