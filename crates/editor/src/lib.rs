//! Request editor with URL and query params sync.

mod checks_tab;
pub mod extract_tab;
pub mod urlparams;

use egui::{
    vec2, Button, Color32, ComboBox, CornerRadius, Frame, Key, Label, Margin, Rect, RichText,
    ScrollArea, Sense, Sides, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use extract_tab::{count_active_rules, extract_tab};
use rustman_core::{json, AuthKind, Body, BodyKind, Extraction, Method, RawLang, RequestItem};
use rustman_curl::{looks_like_curl, parse_curl};
use rustman_ui_kit::{
    auth_editor, caption, card, code_editor, count_active, file_label, ghost_button, human_size,
    icon_button, icon_text_button, kv_table, method_color, mix, muted, paint_icon, pal, pick_file,
    readable, segmented, semibold_font, strong_text, tab_bar, Icon, KvOptions, ACCENT, DANGER,
    RADIUS_MD,
};
use urlparams::{params_from_url, url_with_params};

/// Height of the URL bar and its buttons.
const URL_BAR_HEIGHT: f32 = 42.0;
/// Size of the heading with the request name.
const NAME_SIZE: f32 = 18.0;
/// Below this editor width the URL bar switches to its compact buttons.
const COMPACT_WIDTH: f32 = 520.0;
/// Below this editor width the Authorization tab is labelled "Auth".
const NARROW_TABS_WIDTH: f32 = 520.0;

/// Tabs of the request editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RequestTab {
    #[default]
    Params,
    Auth,
    Headers,
    Body,
    Extract,
    Checks,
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
    pub recheck: bool,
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
    show_with_path(
        ui,
        item,
        state,
        in_flight,
        inherit_hint,
        "",
        Recheck::Unavailable,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Recheck {
    Unavailable,
    Ready,
    Running,
}

pub fn show_with_path(
    ui: &mut Ui,
    item: &mut RequestItem,
    state: &mut EditorState,
    in_flight: bool,
    inherit_hint: &str,
    path: &str,
    recheck: Recheck,
) -> EditorOutput {
    let mut out = EditorOutput::default();
    let p = pal(ui);
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        if !path.is_empty() && width >= 480.0 {
            rustman_ui_kit::icon(ui, Icon::FolderOpen, 16.0, p.muted);
            let name = rustman_ui_kit::elided(
                ui,
                path,
                egui::FontId::proportional(13.0),
                p.muted,
                width * 0.34,
            );
            let (rect, resp) = ui.allocate_exact_size(name.size(), Sense::hover());
            ui.painter().galley(rect.min, name, p.muted);
            resp.on_hover_text(path);
            rustman_ui_kit::icon(ui, Icon::ChevronRight, 12.0, p.muted);
        }
        let curl_width = if width > 560.0 {
            rustman_ui_kit::icon_text_button_width(ui, "Copy cURL")
        } else {
            28.0
        };
        let edit_width = (ui.available_width() - curl_width - 10.0).max(64.0);
        out.changed |= ui
            .add_sized(
                vec2(edit_width, 28.0),
                TextEdit::singleline(&mut item.name)
                    .frame(Frame::NONE)
                    .font(semibold_font(ui, NAME_SIZE))
                    .hint_text("Request name")
                    .text_color(p.strong)
                    .desired_width(edit_width),
            )
            .on_hover_text("Rename request")
            .changed();
        let copy = if width > 560.0 {
            icon_text_button(ui, Icon::Code, "Copy cURL")
        } else {
            icon_button(ui, Icon::Code, "Copy as cURL")
        };
        out.copy_curl = copy
            .on_hover_text("Copy the prepared command, including authorization")
            .clicked();
    });
    ui.add_space(3.0);
    url_bar(ui, item, in_flight, &mut out);
    ui.add_space(4.0);

    let tabs = [
        (
            RequestTab::Params,
            with_count("Params", count_active(&item.request.params)),
        ),
        (RequestTab::Auth, auth_label(ui.available_width())),
        (
            RequestTab::Headers,
            with_count("Headers", count_active(&item.request.headers)),
        ),
        (RequestTab::Body, body_label(item.request.body.kind)),
        (RequestTab::Extract, extract_label(&item.request.extract)),
        (
            RequestTab::Checks,
            with_count(
                "Checks",
                item.request.checks.iter().filter(|c| c.enabled).count(),
            ),
        ),
    ];
    if width < 375.0 || rustman_ui_kit::tab_bar_min_width(ui, &tabs) > width {
        ui.horizontal(|ui| {
            let selected = tabs
                .iter()
                .find(|(t, _)| *t == state.tab)
                .map_or("Params", |(_, s)| s);
            ComboBox::from_id_salt("request_tab")
                .width(146.0)
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (value, label) in &tabs {
                        ui.selectable_value(&mut state.tab, *value, label);
                    }
                });
            if state.tab != RequestTab::Checks
                && icon_text_button(ui, Icon::Check, "Checks").clicked()
            {
                state.tab = RequestTab::Checks;
            }
        });
    } else {
        tab_bar(ui, &mut state.tab, &tabs);
    }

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
            RequestTab::Checks => {
                out.changed |=
                    checks_tab::checks_tab(ui, &mut item.request.checks, recheck, &mut out.recheck);
            }
        });

    out
}

/// Keep template variables distinct from the host, path and query while editing.
fn url_job(url: &str, p: rustman_ui_kit::Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::monospace(14.0);
    let mut rest = url;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((name, tail)) = after.split_once("}}") else {
            break;
        };
        job.append(
            before,
            0.0,
            egui::TextFormat::simple(font.clone(), p.strong),
        );
        let mut format = egui::TextFormat::simple(font.clone(), p.accent_text);
        format.background = p.accent_soft;
        job.append(
            &rest[before.len()..before.len() + name.len() + 4],
            0.0,
            format,
        );
        rest = tail;
    }
    job.append(rest, 0.0, egui::TextFormat::simple(font, p.strong));
    job
}

/// Method selector and URL field in one bordered unit, followed by Send or Cancel.
fn url_bar(ui: &mut Ui, item: &mut RequestItem, in_flight: bool, out: &mut EditorOutput) {
    let p = pal(ui);
    let request = &mut item.request;
    let url_id = ui.make_persistent_id("url");
    let focused = ui.memory(|m| m.has_focus(url_id));
    // Parse the original clipboard command before a single-line text edit can alter
    // it. A malformed command must never replace a saved URL or its query rows.
    let pasted_curl = if focused {
        ui.input_mut(|input| {
            let index = input.events.iter().position(|event| {
                matches!(event, egui::Event::Paste(text) if looks_like_curl(text) || text.trim() == "curl")
            })?;
            match input.events.remove(index) {
                egui::Event::Paste(command) => Some(command),
                _ => None,
            }
        })
    } else {
        None
    };

    let compact = ui.available_width() < COMPACT_WIDTH;
    let gap = 8.0;
    let send_width = if compact { 78.0 } else { 112.0 };
    let method_width = if compact { 86.0 } else { 100.0 };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let field_width = (ui.available_width() - send_width - gap).max(120.0);
        let border = if focused { ACCENT } else { p.border_strong };
        let mut enter = false;
        Frame::new()
            .fill(p.input)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(3, 3))
            .show(ui, |ui| {
                ui.set_width(field_width - 8.0);
                ui.set_height(URL_BAR_HEIGHT - 8.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let before = request.method;
                    let method_fill = mix(p.input, method_color(before), 0.14);
                    let method_ink = readable(ui, method_color(before));
                    ui.scope(|ui| {
                        let widgets = &mut ui.visuals_mut().widgets;
                        widgets.inactive.weak_bg_fill = method_fill;
                        widgets.inactive.fg_stroke = Stroke::new(1.0_f32, method_ink);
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

                    let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, _: f32| {
                        let job = url_job(buf.as_str(), p);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let url_resp = ui.add(
                        TextEdit::singleline(&mut request.url)
                            .id(url_id)
                            .hint_text("Enter a URL or paste cURL")
                            .layouter(&mut layout)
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
            let clicked = rustman_ui_kit::send_button(ui, button_size).clicked();
            out.send = clicked || enter;
        }
    });

    if let Some(text) = pasted_curl {
        out.send = false;
        let previous_auth = item.request.auth.kind;
        match apply_curl(item, &text) {
            Ok(warnings) => {
                out.changed = true;
                let mut message = "Imported cURL command".to_owned();
                if !warnings.is_empty() {
                    message.push_str(&format!(" ({} options ignored)", warnings.len()));
                }
                if previous_auth != AuthKind::None && item.request.auth.kind == AuthKind::None {
                    message.push_str(". Previous auth disabled for the new URL.");
                }
                out.message = Some((message, false));
            }
            Err(error) => {
                out.message = Some((error, true));
            }
        }
    }
}

fn same_http_origin(previous: &str, next: &str) -> bool {
    let origin = |text: &str| {
        let url = url::Url::parse(text.trim()).ok()?;
        matches!(url.scheme(), "http" | "https").then(|| url.origin())
    };
    previous == next || origin(previous).is_some_and(|old| Some(old) == origin(next))
}

/// Replaces the request fields supplied by a cURL command. A change of origin
/// disables previous credentials, leaving them available in the auth editor.
/// Returns the warnings about ignored options. `item` is unchanged on error.
pub fn apply_curl(item: &mut RequestItem, text: &str) -> Result<Vec<String>, String> {
    let parsed = parse_curl(text)?;
    let request = parsed.request;
    if request.auth.kind == AuthKind::Basic {
        item.request.auth = request.auth;
    } else if (item.request.auth.kind == AuthKind::Inherit || !item.request.url.trim().is_empty())
        && !same_http_origin(&item.request.url, &request.url)
    {
        item.request.auth.kind = AuthKind::None;
    }
    item.request.method = request.method;
    item.request.params = params_from_url(&request.url, &[]);
    item.request.url = request.url;
    item.request.headers = request.headers;
    item.request.body = request.body;
    let unnamed = item.name.trim().is_empty() || item.name == "New Request";
    if unnamed && !parsed.name.is_empty() {
        item.name = parsed.name;
    }
    Ok(parsed.warnings)
}

/// "Authorization" does not fit the tab strip of a narrow pane.
fn auth_label(width: f32) -> String {
    if width < NARROW_TABS_WIDTH {
        "Auth".to_owned()
    } else {
        "Authorization".to_owned()
    }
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

/// Rows the raw body editor needs to fill `height` points.
fn raw_editor_rows(ui: &Ui, height: f32) -> usize {
    // The editor's own vertical padding and border.
    const EDITOR_PADDING: f32 = 18.0;
    let font = TextStyle::Monospace.resolve(ui.style());
    let row_height = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
    let rows = ((height - EDITOR_PADDING) / row_height).floor();
    if rows.is_finite() {
        rows.clamp(4.0, 400.0) as usize
    } else {
        14
    }
}

/// Width [`segmented`] takes for `labels`.
fn segmented_width(ui: &Ui, labels: &[&str]) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    labels
        .iter()
        .map(|label| {
            let text = ui.painter().layout_no_wrap(
                (*label).to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
            );
            (text.size().x + 24.0).ceil()
        })
        .sum::<f32>()
        + 4.0
}

/// Body kind selector: a segmented control, or a combo box when the pane is too narrow for it.
fn body_kind_selector(ui: &mut Ui, kind: &mut BodyKind) -> bool {
    let before = *kind;
    let labels: Vec<&str> = BodyKind::ALL.iter().map(|k| k.label()).collect();
    if segmented_width(ui, &labels) <= ui.available_width() {
        let options: Vec<(BodyKind, Option<Icon>, &str)> = BodyKind::ALL
            .iter()
            .map(|k| (*k, None, k.label()))
            .collect();
        segmented(ui, kind, &options);
    } else {
        ComboBox::from_id_salt("body_kind")
            .width(180.0)
            .selected_text(kind.label())
            .show_ui(ui, |ui| {
                for option in BodyKind::ALL {
                    ui.selectable_value(kind, option, option.label());
                }
            });
    }
    *kind != before
}

fn raw_options(ui: &mut Ui, body: &mut Body) -> bool {
    let before = body.raw_lang;
    ComboBox::from_id_salt("raw_lang")
        .width(108.0)
        .selected_text(body.raw_lang.label())
        .show_ui(ui, |ui| {
            for lang in RawLang::ALL {
                ui.selectable_value(&mut body.raw_lang, lang, lang.label());
            }
        });
    if body.raw_lang == RawLang::Json && ghost_button(ui, "Beautify").clicked() {
        if let Some(pretty) = json::pretty(&body.raw) {
            body.raw = pretty;
            return true;
        }
    }
    body.raw_lang != before
}

fn body_tab(ui: &mut Ui, body: &mut Body, pane_height: f32) -> bool {
    let top = ui.cursor().top();
    let wide = ui.available_width() >= 720.0;
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= body_kind_selector(ui, &mut body.kind);
        if wide && body.kind == BodyKind::Raw {
            ui.add_space(4.);
            ui.separator();
            changed |= raw_options(ui, body);
        }
    });
    ui.add_space(3.0);

    match body.kind {
        BodyKind::None => {
            ui.add_space(2.0);
            ui.label(RichText::new("This request does not have a body").color(muted(ui)));
        }
        BodyKind::Raw => {
            if !wide {
                ui.horizontal(|ui| changed |= raw_options(ui, body));
            }
            let is_json = body.raw_lang == RawLang::Json;
            let above = ui.cursor().top() - top;
            let rows = raw_editor_rows(ui, pane_height - above);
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

/// What is known about the file of a binary body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileState {
    Empty,
    /// The path has variables that are only known at send time.
    Variable,
    Found(usize),
    Missing,
}

fn file_state(path: &str) -> FileState {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return FileState::Empty;
    }
    if trimmed.contains("{{") {
        return FileState::Variable;
    }
    match std::fs::metadata(trimmed) {
        Ok(meta) if meta.is_file() => {
            FileState::Found(usize::try_from(meta.len()).unwrap_or(usize::MAX))
        }
        _ => FileState::Missing,
    }
}

/// File chooser of the binary body: a card with the file name and size, "Select file" and a
/// clear button.
fn binary_picker(ui: &mut Ui, path: &mut String) -> bool {
    let mut changed = false;
    let p = pal(ui);
    let state = file_state(path);
    let name = file_label(path);
    let full_path = path.clone();
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        Sides::new().shrink_left().truncate().show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                let tint = if state == FileState::Missing {
                    DANGER
                } else {
                    ACCENT
                };
                ui.painter().rect(
                    tile,
                    CornerRadius::same(RADIUS_MD),
                    mix(p.bg, tint, 0.12),
                    Stroke::new(1.0_f32, mix(p.bg, tint, 0.35)),
                    egui::StrokeKind::Inside,
                );
                let glyph = Rect::from_center_size(tile.center(), Vec2::splat(20.0));
                paint_icon(ui.painter(), glyph, Icon::File, tint);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.vertical(|ui| {
                        if state == FileState::Empty {
                            ui.add(Label::new(strong_text(ui, "No file selected")).truncate());
                            ui.add(
                                Label::new(
                                    RichText::new("The file is sent as the raw request body")
                                        .small()
                                        .color(muted(ui)),
                                )
                                .truncate(),
                            );
                        } else {
                            ui.add(Label::new(strong_text(ui, name)).truncate())
                                .on_hover_text(full_path.as_str());
                            let (text, color) = match state {
                                FileState::Found(size) => (human_size(size), muted(ui)),
                                FileState::Variable => (
                                    "Path with variables, resolved when the request is sent"
                                        .to_owned(),
                                    muted(ui),
                                ),
                                _ => ("File not found".to_owned(), DANGER),
                            };
                            ui.add(Label::new(RichText::new(text).small().color(color)).truncate());
                        }
                    });
                });
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if state != FileState::Empty && icon_button(ui, Icon::Close, "Clear file").clicked()
                {
                    path.clear();
                    changed = true;
                }
                if icon_text_button(ui, Icon::Upload, "Select file").clicked() {
                    if let Some(picked) = pick_file("Select file") {
                        *path = picked;
                        changed = true;
                    }
                }
            },
        );
    });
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
            RequestTab::Checks,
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
    fn file_state_tells_empty_variable_found_and_missing_paths() {
        let file = std::env::temp_dir().join("rustman-editor-file-state.bin");
        std::fs::write(&file, b"abcd").expect("write temp file");
        assert_eq!(file_state(""), FileState::Empty);
        assert_eq!(file_state("  "), FileState::Empty);
        assert_eq!(file_state("{{dir}}/a.json"), FileState::Variable);
        assert_eq!(file_state(&file.to_string_lossy()), FileState::Found(4));
        assert_eq!(
            file_state(&std::env::temp_dir().to_string_lossy()),
            FileState::Missing
        );
        assert_eq!(file_state("/definitely/not/here.bin"), FileState::Missing);
        std::fs::remove_file(&file).expect("remove temp file");
    }

    #[test]
    fn body_kind_selector_keeps_the_kind_without_input() {
        let ctx = egui::Context::default();
        for width in [200.0, 1200.0] {
            let mut kind = BodyKind::Raw;
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_max_width(width);
                assert!(!body_kind_selector(ui, &mut kind));
            });
            assert_eq!(kind, BodyKind::Raw);
        }
    }

    #[test]
    fn auth_tab_is_shortened_in_narrow_panes() {
        assert_eq!(auth_label(338.0), "Auth");
        assert_eq!(auth_label(900.0), "Authorization");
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
    fn curl_replacement_disables_old_auth_when_the_destination_changes() {
        for (next, keep) in [
            ("https://API.example.test:443/users", true),
            ("http://api.example.test/users", false),
            ("https://api.example.test:8443/users", false),
            ("https://elsewhere.test/", false),
            ("{{base}}/users", false),
        ] {
            let mut item = RequestItem::new("Login");
            item.request.url = "https://api.example.test/login".into();
            item.request.auth.kind = AuthKind::Bearer;
            item.request.auth.bearer_token = "old-token".into();
            apply_curl(&mut item, &format!("curl {next}")).unwrap();
            assert_eq!(
                item.request.auth.kind,
                if keep {
                    AuthKind::Bearer
                } else {
                    AuthKind::None
                }
            );
            assert_eq!(item.request.auth.bearer_token, "old-token");
        }
        let mut item = RequestItem::new("New Request");
        apply_curl(&mut item, "curl https://example.test/").unwrap();
        assert_eq!(item.request.auth.kind, AuthKind::None);
        apply_curl(&mut item, "curl -u test:abc https://elsewhere.test/").unwrap();
        assert_eq!(item.request.auth.kind, AuthKind::Basic);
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

    #[test]
    fn url_highlighting_preserves_text_with_unicode_and_incomplete_variables() {
        let p = rustman_ui_kit::palette(true);
        let text = "{{сайт}}/надпись?q={{ключ}}&next={{";
        let job = url_job(text, p);
        assert_eq!(job.text, text);
        let vars: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.background == p.accent_soft)
            .map(|s| &text[s.byte_range.clone()])
            .collect();
        assert_eq!(vars, ["{{сайт}}", "{{ключ}}"]);
    }
}
