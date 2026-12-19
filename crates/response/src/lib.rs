//! Response viewer.

use egui::{
    CornerRadius, Frame, Grid, Label, Margin, RichText, ScrollArea, Sides, Spinner, Stroke, Ui,
};
use rustman_cookies::{format_cookie_date, now_secs};
use rustman_core::{json, Cookie, ResponseData};
use rustman_ui_kit::{
    code_view, empty_state, human_duration, human_size, icon, icon_text_button, mix, muted, pal,
    pill, readable, segmented, small_icon_button, status_color, tab_bar, Icon, ACCENT, DANGER,
    INFO, PURPLE, SUCCESS, WARNING,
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
    Cookies,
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
    pub open_cookies: bool,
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
            let tabs = tab_labels(resp);
            tab_bar(ui, &mut state.tab, &tabs);
        },
        |ui| {
            // The right side lays out right-to-left, so labels are added in reverse.
            ui.label(RichText::new(human_size(resp.body.len())).color(muted(ui)));
            ui.label(RichText::new("·").color(muted(ui)));
            ui.label(RichText::new(human_duration(resp.elapsed_ms)).color(muted(ui)));
            let status = format!("{} {}", resp.status, resp.status_text);
            pill(ui, status.trim(), status_color(resp.status));
            if resp.redirects > 0 {
                ui.label(RichText::new(redirects_text(resp.redirects)).color(muted(ui)))
                    .on_hover_text(resp.final_url.as_str());
            }
        },
    );
    let out = match state.tab {
        Tab::Body => show_body(ui, &mut state.raw, resp, &text, generation),
        Tab::Headers => {
            show_headers(ui, resp, generation);
            ResponseOutput::default()
        }
        Tab::Cookies => show_cookies(ui, resp, generation),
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

/// Labels of the tab strip, with the counters of headers and cookies.
fn tab_labels(resp: &ResponseData) -> [(Tab, String); 3] {
    [
        (Tab::Body, "Body".to_owned()),
        (Tab::Headers, format!("Headers ({})", resp.headers.len())),
        (
            Tab::Cookies,
            format!("Cookies ({})", resp.set_cookies.len()),
        ),
    ]
}

/// Meta row text for a response that followed redirects.
fn redirects_text(redirects: u32) -> String {
    let noun = if redirects == 1 {
        "redirect"
    } else {
        "redirects"
    };
    format!("{redirects} {noun}")
}

/// Cookies set by the response: a table with copy buttons and the cookie header copy.
fn show_cookies(ui: &mut Ui, resp: &ResponseData, generation: u64) -> ResponseOutput {
    let mut out = ResponseOutput::default();
    if resp.set_cookies.is_empty() {
        empty_state(
            ui,
            Icon::Cookie,
            "No cookies",
            "This response did not set any cookies",
        );
        return out;
    }
    let now = now_secs();
    ui.horizontal(|ui| {
        if icon_text_button(ui, Icon::Copy, "Copy as Cookie header").clicked() {
            ui.ctx().copy_text(cookie_header(&resp.set_cookies));
        }
        if icon_text_button(ui, Icon::Cookie, "Open cookie manager").clicked() {
            out.open_cookies = true;
        }
    });
    viewer_frame(ui).show(ui, |ui| {
        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Grid::new(("resp_cookies", generation))
                    .striped(true)
                    .num_columns(7)
                    .spacing([20.0, 8.0])
                    .show(ui, |ui| {
                        for cookie in &resp.set_cookies {
                            ui.add(
                                Label::new(RichText::new(&cookie.name).strong()).selectable(true),
                            );
                            ui.add(
                                Label::new(shorten(&cookie.value, VALUE_CHARS)).selectable(true),
                            )
                            .on_hover_text(cookie.value.as_str());
                            ui.add(Label::new(domain_text(cookie)).selectable(true));
                            ui.add(Label::new(cookie.path.as_str()).selectable(true));
                            ui.add(Label::new(
                                RichText::new(expires_text(cookie.expires, now)).color(muted(ui)),
                            ));
                            ui.horizontal(|ui| {
                                if cookie.http_only {
                                    pill(ui, "HttpOnly", INFO);
                                }
                                if cookie.secure {
                                    pill(ui, "Secure", SUCCESS);
                                }
                                if !cookie.same_site.is_empty() {
                                    pill(ui, &cookie.same_site, PURPLE);
                                }
                            });
                            if small_icon_button(ui, Icon::Copy, "Copy name=value").clicked() {
                                ui.ctx().copy_text(pair(cookie));
                            }
                            ui.end_row();
                        }
                    });
            });
    });
    out
}

/// Cookie value shown in the table is cut after this many characters.
const VALUE_CHARS: usize = 60;

/// Text cut after `max_chars` characters, with "…" appended when it was cut.
fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(max_chars).collect();
    short.push('…');
    short
}

/// `name=value` of one cookie.
fn pair(cookie: &Cookie) -> String {
    format!("{}={}", cookie.name, cookie.value)
}

/// `Cookie` header value of all cookies: `name=value; name=value`.
fn cookie_header(cookies: &[Cookie]) -> String {
    cookies.iter().map(pair).collect::<Vec<_>>().join("; ")
}

/// Domain as the table shows it: a leading dot marks cookies that also cover subdomains.
fn domain_text(cookie: &Cookie) -> String {
    if cookie.host_only {
        cookie.domain.clone()
    } else {
        format!(".{}", cookie.domain)
    }
}

/// Expiry as the table shows it.
fn expires_text(expires: Option<i64>, now: i64) -> String {
    match expires {
        None => "Session".to_owned(),
        Some(at) if at <= now => "Expired".to_owned(),
        Some(at) => format_cookie_date(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, expires: Option<i64>) -> Cookie {
        Cookie {
            name: name.into(),
            value: "v".into(),
            domain: "example.com".into(),
            host_only: false,
            expires,
            secure: true,
            http_only: true,
            same_site: "Lax".into(),
            ..Cookie::default()
        }
    }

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

    #[test]
    fn tab_labels_count_headers_and_cookies() {
        let resp = ResponseData {
            headers: vec![("A".to_owned(), "1".to_owned())],
            set_cookies: vec![cookie("a", None), cookie("b", None), cookie("c", None)],
            ..response(b"", None)
        };
        let labels = tab_labels(&resp);
        assert_eq!(labels[1], (Tab::Headers, "Headers (1)".to_owned()));
        assert_eq!(labels[2], (Tab::Cookies, "Cookies (3)".to_owned()));
        let none = tab_labels(&response(b"", None));
        assert_eq!(none[2], (Tab::Cookies, "Cookies (0)".to_owned()));
    }

    #[test]
    fn expires_text_session_expired_or_formatted() {
        let now = 1_000_000;
        assert_eq!(expires_text(None, now), "Session");
        assert_eq!(expires_text(Some(999_999), now), "Expired");
        assert_eq!(expires_text(Some(now), now), "Expired");
        assert_eq!(
            expires_text(Some(1_445_412_480), now),
            "Wed, 21 Oct 2015 07:28:00 GMT"
        );
    }

    #[test]
    fn redirects_text_counts_redirects() {
        assert_eq!(redirects_text(1), "1 redirect");
        assert_eq!(redirects_text(2), "2 redirects");
    }

    #[test]
    fn shorten_cuts_after_max_chars() {
        assert_eq!(shorten("abc", 3), "abc");
        assert_eq!(shorten("abcd", 3), "abc…");
        assert_eq!(shorten(&"x".repeat(60), VALUE_CHARS), "x".repeat(60));
    }

    #[test]
    fn headless_cookies_tab() {
        let ctx = egui::Context::default();
        let now = now_secs();
        let with_cookies = ResponseData {
            set_cookies: vec![
                cookie("sid", None),
                cookie("old", Some(now - 60)),
                cookie("keep", Some(now + 3600)),
            ],
            ..response(b"", None)
        };
        let without = response(b"", None);
        let mut state = ResponseState {
            tab: Tab::Cookies,
            ..ResponseState::default()
        };
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(
                    show(ui, &mut state, ResponseView::Done(&with_cookies), 4),
                    ResponseOutput::default()
                );
                assert_eq!(
                    show(ui, &mut state, ResponseView::Done(&without), 5),
                    ResponseOutput::default()
                );
            });
        }
    }
}
