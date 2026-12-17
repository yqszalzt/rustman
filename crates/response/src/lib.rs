//! Response viewer.

use egui::{
    CornerRadius, Frame, Grid, Label, Margin, RichText, ScrollArea, Sides, Spinner, Stroke, Ui,
};
use rustman_core::{json, ResponseData};
use rustman_ui_kit::{
    code_view, empty_state, human_duration, human_size, icon, icon_text_button, mix, muted, pal,
    pill, readable, segmented, status_color, tab_bar, Icon, ACCENT, DANGER, WARNING,
};

/// Most response text shown at once, in bytes.
pub const DISPLAY_LIMIT: usize = 1_048_576;

/// How many leading bytes are checked for NUL when deciding whether a body is binary.
const BINARY_PROBE: usize = 8 * 1024;

/// What the response area shows this frame.
pub enum ResponseView<'a> {
    Empty,
    Loading,
    Error(&'a str),
    Done(&'a ResponseData),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Body,
    Headers,
}

/// Viewer state kept between frames.
#[derive(Default)]
pub struct ResponseState {
    tab: Tab,
    raw: bool,
    cache: Option<(u64, BodyText)>,
}

/// Actions requested by the viewer this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResponseOutput {
    pub cancel: bool,
    pub save_body: bool,
}

/// Display forms of a response body.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyText {
    pub pretty: Option<String>,
    pub raw: String,
    pub truncated: bool,
    pub binary: bool,
}

/// Converts a response body into its display forms.
pub fn body_text(resp: &ResponseData) -> BodyText {
    let probe = &resp.body[..resp.body.len().min(BINARY_PROBE)];
    let binary = std::str::from_utf8(&resp.body).is_err() && probe.contains(&0);
    if binary {
        return BodyText {
            pretty: None,
            raw: String::new(),
            truncated: false,
            binary,
        };
    }
    let lossy = String::from_utf8_lossy(&resp.body);
    let truncated = lossy.len() > DISPLAY_LIMIT;
    let mut end = lossy.len().min(DISPLAY_LIMIT);
    while !lossy.is_char_boundary(end) {
        end -= 1;
    }
    let raw = lossy[..end].to_owned();
    let pretty = if !truncated && json::is_json(resp.content_type(), &resp.body) {
        json::pretty(&raw)
    } else {
        None
    };
    BodyText {
        pretty,
        raw,
        truncated,
        binary,
    }
}

/// Draws the response area and reports the actions the user took.
pub fn show(
    ui: &mut Ui,
    state: &mut ResponseState,
    view: ResponseView<'_>,
    generation: u64,
) -> ResponseOutput {
    match view {
        ResponseView::Empty => {
            empty_state(
                ui,
                Icon::Send,
                "Response",
                "Enter a URL and hit Send to get a response",
            );
            ResponseOutput::default()
        }
        ResponseView::Loading => show_loading(ui),
        ResponseView::Error(message) => {
            show_error(ui, message);
            ResponseOutput::default()
        }
        ResponseView::Done(resp) => show_done(ui, state, resp, generation),
    }
}

fn show_loading(ui: &mut Ui) -> ResponseOutput {
    let mut out = ResponseOutput::default();
    ui.vertical_centered(|ui| {
        let top = (ui.available_height() * 0.22).clamp(8.0, 120.0);
        ui.add_space(top);
        ui.add(Spinner::new().size(28.0).color(ACCENT));
        ui.add_space(6.0);
        ui.label(RichText::new("Sending request…").color(muted(ui)));
        ui.add_space(4.0);
        if ui.button("Cancel").clicked() {
            out.cancel = true;
        }
    });
    out
}

fn show_error(ui: &mut Ui, message: &str) {
    let p = pal(ui);
    Frame::new()
        .fill(mix(p.bg, DANGER, 0.08))
        .stroke(Stroke::new(1.0, mix(p.bg, DANGER, 0.55)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icon(ui, Icon::Warning, 16.0, DANGER);
                ui.label(
                    RichText::new("Could not send request")
                        .strong()
                        .color(readable(ui, DANGER)),
                );
            });
            ui.add(Label::new(message).selectable(true));
            ui.label(
                RichText::new("Check the URL, your network and the Settings (timeout, TLS)")
                    .color(muted(ui)),
            );
        });
}

fn show_done(
    ui: &mut Ui,
    state: &mut ResponseState,
    resp: &ResponseData,
    generation: u64,
) -> ResponseOutput {
    let text = match state.cache.take() {
        Some((cached, text)) if cached == generation => text,
        _ => body_text(resp),
    };
    Sides::new().show(
        ui,
        |ui| {
            let tabs = [
                (Tab::Body, "Body".to_owned()),
                (Tab::Headers, format!("Headers ({})", resp.headers.len())),
            ];
            tab_bar(ui, &mut state.tab, &tabs);
        },
        |ui| {
            // The right side lays out right-to-left, so labels are added in reverse.
            ui.label(RichText::new(human_size(resp.body.len())).color(muted(ui)));
            ui.label(RichText::new("·").color(muted(ui)));
            ui.label(RichText::new(human_duration(resp.elapsed_ms)).color(muted(ui)));
            let status = format!("{} {}", resp.status, resp.status_text);
            pill(ui, status.trim(), status_color(resp.status));
        },
    );
    let out = match state.tab {
        Tab::Body => show_body(ui, &mut state.raw, resp, &text, generation),
        Tab::Headers => {
            show_headers(ui, resp, generation);
            ResponseOutput::default()
        }
    };
    state.cache = Some((generation, text));
    out
}

fn show_body(
    ui: &mut Ui,
    raw: &mut bool,
    resp: &ResponseData,
    text: &BodyText,
    generation: u64,
) -> ResponseOutput {
    let mut out = ResponseOutput::default();
    let pretty = if *raw { None } else { text.pretty.as_deref() };
    let is_pretty = pretty.is_some();
    let shown = pretty.unwrap_or(text.raw.as_str());

    ui.horizontal(|ui| {
        if text.pretty.is_some() {
            segmented(ui, raw, &[(false, None, "Pretty"), (true, None, "Raw")]);
        }
        let can_copy = !text.binary && !shown.is_empty();
        if can_copy && icon_text_button(ui, Icon::Copy, "Copy").clicked() {
            ui.ctx().copy_text(shown.to_owned());
        }
        if icon_text_button(ui, Icon::Download, "Save…").clicked() {
            out.save_body = true;
        }
    });

    if text.truncated {
        ui.horizontal(|ui| {
            icon(ui, Icon::Warning, 14.0, WARNING);
            ui.label(
                RichText::new("Showing first 1 MB. Use Save… to get the full body")
                    .color(readable(ui, WARNING)),
            );
        });
    }
    if text.binary {
        empty_state(
            ui,
            Icon::Package,
            "Binary response",
            &format!("{} — use Save… to store it", human_size(resp.body.len())),
        );
    } else if resp.body.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Response has no body").color(muted(ui)));
    } else {
        viewer_frame(ui).show(ui, |ui| {
            ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    code_view(ui, ("resp", generation), shown, is_pretty);
                });
        });
    }
    out
}

/// Bordered area holding the body text or the headers table.
fn viewer_frame(ui: &Ui) -> Frame {
    let p = pal(ui);
    Frame::new()
        .fill(p.input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(6, 6))
}

fn show_headers(ui: &mut Ui, resp: &ResponseData, generation: u64) {
    viewer_frame(ui).show(ui, |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Grid::new(("resp_headers", generation))
                    .striped(true)
                    .num_columns(2)
                    .spacing([24.0, 8.0])
                    .min_col_width(120.0)
                    .show(ui, |ui| {
                        for (name, value) in &resp.headers {
                            ui.add(Label::new(RichText::new(name).strong()).selectable(true));
                            ui.add(Label::new(value.as_str()).selectable(true).wrap());
                            ui.end_row();
                        }
                    });
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(body: &[u8], content_type: Option<&str>) -> ResponseData {
        ResponseData {
            status: 200,
            status_text: "OK".into(),
            headers: content_type
                .map(|ct| vec![("Content-Type".to_owned(), ct.to_owned())])
                .unwrap_or_default(),
            body: body.to_vec(),
            ..ResponseData::default()
        }
    }

    #[test]
    fn json_body_is_pretty_printed() {
        let text = body_text(&response(b"{\"a\":1}", Some("application/json")));
        assert_eq!(text.pretty.as_deref(), Some("{\n  \"a\": 1\n}"));
        assert!(!text.truncated);
        assert!(!text.binary);
    }

    #[test]
    fn json_shape_detected_without_content_type() {
        let text = body_text(&response(b"[1]", None));
        assert_eq!(text.pretty.as_deref(), Some("[\n  1\n]"));
    }

    #[test]
    fn invalid_json_is_shown_raw() {
        let text = body_text(&response(b"{bad", Some("application/json")));
        assert_eq!(text.pretty, None);
        assert_eq!(text.raw, "{bad");
    }

    #[test]
    fn nul_in_invalid_utf8_is_binary() {
        let text = body_text(&response(&[0xff, 0x00, 0x01], None));
        assert!(text.binary);
        assert_eq!(text.raw, "");
        assert_eq!(text.pretty, None);
    }

    #[test]
    fn invalid_utf8_without_nul_is_lossy_text() {
        let text = body_text(&response(&[0xff, b'a'], None));
        assert!(!text.binary);
        assert!(text.raw.contains('\u{FFFD}'));
    }

    #[test]
    fn long_body_is_truncated_to_display_limit() {
        let body = vec![b'a'; DISPLAY_LIMIT + 10];
        let text = body_text(&response(&body, None));
        assert!(text.truncated);
        assert_eq!(text.raw.len(), DISPLAY_LIMIT);
        assert_eq!(text.pretty, None);
    }

    #[test]
    fn headless_smoke() {
        let ctx = egui::Context::default();
        let json = response(b"{\"a\":1}", Some("application/json"));
        let binary = ResponseData {
            status: 500,
            ..response(&[0xff, 0x00, 0x01], None)
        };
        let empty = ResponseData {
            status: 204,
            ..response(b"", None)
        };
        let mut state = ResponseState::default();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let cases = [
                    (ResponseView::Empty, 0),
                    (ResponseView::Loading, 0),
                    (ResponseView::Error("x"), 0),
                    (ResponseView::Done(&json), 1),
                    (ResponseView::Done(&binary), 2),
                    (ResponseView::Done(&empty), 3),
                ];
                for (view, generation) in cases {
                    assert_eq!(
                        show(ui, &mut state, view, generation),
                        ResponseOutput::default()
                    );
                }
                state.tab = Tab::Headers;
                assert_eq!(
                    show(ui, &mut state, ResponseView::Done(&json), 1),
                    ResponseOutput::default()
                );
                state.tab = Tab::Body;
            });
        }
    }
}
