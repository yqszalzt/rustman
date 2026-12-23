//! Response viewer.

mod find;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Frame, Grid, Label, Layout, Margin, Rect, RichText,
    ScrollArea, Spinner, Stroke, Ui, UiBuilder,
};
use rustman_cookies::{format_cookie_date, now_secs};
use rustman_core::{json, CheckSummary, Cookie, ResponseData};
use rustman_ui_kit::{
    code_view_matches, empty_state, human_duration, human_size, icon, icon_button,
    icon_text_button, mix, muted, pal, pill, readable, segmented, semibold_font, small_icon_button,
    status_color, strong_text, tab_bar, Icon, ACCENT, DANGER, INFO, PURPLE, RADIUS_MD, SUCCESS,
    WARNING,
};

/// Most response text shown at once, in bytes.
pub const DISPLAY_LIMIT: usize = 1_048_576;

/// How many leading bytes are checked for NUL when deciding whether a body is binary.
const BINARY_PROBE: usize = 8 * 1024;

/// What the response area shows this frame.
pub enum ResponseView<'a> {
    Empty,
    Loading(u64),
    Error(&'a str),
    Done(&'a ResponseData),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Body,
    Headers,
    Cookies,
    Checks,
}

/// Viewer state kept between frames.
#[derive(Default)]
pub struct ResponseState {
    tab: Tab,
    raw: bool,
    cache: Option<(u64, BodyText)>,
    find: find::Find,
    rechecked: bool,
}

impl ResponseState {
    pub fn sending(&mut self) {
        self.cache = None;
        self.find.invalidate();
        self.rechecked = false;
    }

    pub fn rechecked(&mut self) {
        self.rechecked = true;
        self.select_checks();
    }

    pub fn find(&mut self, query: Option<String>) {
        self.tab = Tab::Body;
        self.find.start(query);
    }

    pub fn select_checks(&mut self) {
        self.tab = Tab::Checks;
    }

    /// Switches the viewer to the Cookies tab.
    pub fn select_cookies(&mut self) {
        self.tab = Tab::Cookies;
    }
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
            let cmd = if ui.ctx().os() == egui::os::OperatingSystem::Mac {
                "⌘Enter"
            } else {
                "Ctrl+Enter"
            };
            empty_state(
                ui,
                Icon::Send,
                "Ready to send",
                &format!("Click Send or press {cmd} to see the response."),
            );
            ResponseOutput::default()
        }
        ResponseView::Loading(ms) => show_loading(ui, ms),
        ResponseView::Error(message) => {
            ScrollArea::vertical()
                .id_salt("request_error")
                .show(ui, |ui| show_error(ui, message));
            ResponseOutput::default()
        }
        ResponseView::Done(resp) => show_done(ui, state, resp, generation),
    }
}

fn show_loading(ui: &mut Ui, ms: u64) -> ResponseOutput {
    let mut out = ResponseOutput::default();
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
    if ui.available_height() < 180. {
        ui.horizontal_centered(|ui| {
            ui.add(Spinner::new().size(20.).color(ACCENT));
            ui.label(format!("Sending · {:.1} s", ms as f64 / 1000.));
            out.cancel = icon_text_button(ui, Icon::Close, "Cancel").clicked();
        });
        return out;
    }
    ui.vertical_centered(|ui| {
        let top = ((ui.available_height() - 152.) * 0.48).clamp(6.0, 220.0);
        ui.add_space(top);
        ui.add(Spinner::new().size(28.0).color(ACCENT));
        ui.add_space(8.0);
        ui.label(strong_text(ui, "Sending request…"));
        ui.label(
            RichText::new(format!("{:.1} s elapsed", ms as f64 / 1000.0))
                .monospace()
                .color(muted(ui)),
        );
        ui.add_space(8.0);
        if icon_text_button(ui, Icon::Close, "Cancel").clicked() {
            out.cancel = true;
        }
    });
    out
}

fn show_error(ui: &mut Ui, message: &str) {
    let p = pal(ui);
    Frame::new()
        .fill(mix(p.bg, DANGER, 0.08))
        .stroke(Stroke::new(1.0_f32, mix(p.bg, DANGER, 0.45)))
        .corner_radius(CornerRadius::same(RADIUS_MD + 1))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icon(ui, Icon::Warning, 16.0, DANGER);
                ui.label(
                    RichText::new("Could not send request")
                        .font(semibold_font(ui, 14.0))
                        .color(readable(ui, DANGER)),
                );
            });
            ui.add_space(2.0);
            ui.add(Label::new(message).selectable(true));
            ui.add_space(2.0);
            ui.label(
                RichText::new("Check the URL, your network and the Settings (timeout, TLS)")
                    .small()
                    .color(muted(ui)),
            );
        });
}

/// Height of the tab strip row.
const TAB_ROW_HEIGHT: f32 = 32.0;
/// Gap between the tabs and the meta group.
const META_GAP: f32 = 12.0;

/// Pieces of the meta row after the status pill, in the order they are dropped last to first:
/// time, size, redirects.
fn meta_parts(resp: &ResponseData) -> Vec<String> {
    let mut parts = vec![human_duration(resp.elapsed_ms), human_size(resp.body.len())];
    if resp.redirects > 0 {
        parts.push(redirects_text(resp.redirects));
    }
    parts
}

/// Full meta line: "200 OK · 238 ms · 263 B · 1 redirect".
fn meta_summary(resp: &ResponseData) -> String {
    let mut all = vec![status_text(resp)];
    all.extend(meta_parts(resp));
    all.join(" · ")
}

fn status_text(resp: &ResponseData) -> String {
    format!("{} {}", resp.status, resp.status_text)
        .trim()
        .to_owned()
}

/// Width of the text pieces and separators of the meta group.
fn text_width(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x
}

/// How many of `parts` fit next to the status pill in `budget` points.
fn parts_that_fit(ui: &Ui, resp: &ResponseData, parts: &[String], budget: f32) -> usize {
    let spacing = ui.spacing().item_spacing.x;
    let pill_width = text_width(ui, &status_text(resp)) * 1.05 + 18.0;
    let mut used = pill_width;
    let mut fit = 0;
    for part in parts {
        used += spacing + 15.0 + spacing + text_width(ui, part);
        if used > budget {
            break;
        }
        fit += 1;
    }
    fit
}

/// Tab strip with the status pill and as much of the meta line as fits next to it. What does
/// not fit is in the pill's tooltip.
fn tabs_and_meta(ui: &mut Ui, state: &mut ResponseState, resp: &ResponseData) {
    let p = pal(ui);
    let mut tabs = tab_labels(resp);
    let parts = meta_parts(resp);
    let width = ui.available_width();
    if state.tab == Tab::Checks && resp.checks.is_empty() {
        state.tab = Tab::Body;
    }
    if width < 440.0 {
        tabs[1].1 = "Headers".into();
        tabs[2].1 = "Cookies".into();
    }
    if width < 365.0 && tabs.len() > 3 {
        tabs[3].1 = "Checks".into();
    }
    let tabs_min = rustman_ui_kit::tab_bar_min_width(ui, &tabs);
    let fit = parts_that_fit(ui, resp, &parts, (width - tabs_min - META_GAP).max(0.0));
    let tabs_width = if fit == parts.len() {
        // Everything fits: the tabs may spread out to their roomy spacing.
        (width - META_GAP - meta_width(ui, resp, &parts)).clamp(tabs_min.min(width), width)
    } else {
        tabs_min.min(width)
    };

    let origin = ui.cursor().min;
    let row = Rect::from_min_size(origin, vec2(width, TAB_ROW_HEIGHT));
    // The strip's baseline spans the whole row; the tab bar draws its own over the tab area.
    ui.painter()
        .hline(row.x_range(), row.bottom(), Stroke::new(1.0_f32, p.border));

    let mut tab_ui = ui.new_child(
        UiBuilder::new()
            .id_salt("resp_tabs")
            .max_rect(Rect::from_min_size(origin, vec2(tabs_width, 200.0))),
    );
    tab_bar(&mut tab_ui, &mut state.tab, &tabs);
    // The tab bar's own trailing space is not part of the row.
    let bottom = row.bottom();

    let meta_rect = Rect::from_min_max(
        pos2(origin.x + tabs_width, origin.y),
        pos2(row.right(), row.bottom()),
    );
    let mut meta_ui = ui.new_child(
        UiBuilder::new()
            .id_salt("resp_meta")
            .max_rect(meta_rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    // The right side lays out right-to-left, so the pieces are added in reverse.
    for (index, part) in parts.iter().enumerate().take(fit).rev() {
        let label = meta_ui.label(RichText::new(part).color(muted(&meta_ui)));
        if index == 2 {
            label.on_hover_text(format!("Final URL: {}", resp.final_url));
        }
        let color = muted(&meta_ui);
        icon(
            &mut meta_ui,
            [Icon::Clock, Icon::Package, Icon::Refresh][index],
            14.0,
            color,
        );
    }
    // A pill that does not fit shows only the status code; one that does not fit at all is
    // left out, so it never covers the tabs.
    let full = status_text(resp);
    let full_width = text_width(ui, &full) * 1.05 + 18.0;
    let code = resp.status.to_string();
    let label = if meta_rect.width() >= full_width {
        Some(full.as_str())
    } else if meta_rect.width() >= text_width(ui, &code) * 1.05 + 18.0 {
        Some(code.as_str())
    } else {
        None
    };
    if let Some(label) = label {
        let pill_resp = pill(&mut meta_ui, label, status_color(resp.status));
        if fit < parts.len() || label != full {
            let mut tip = meta_summary(resp);
            if resp.redirects > 0 && fit < 3 {
                tip.push_str(&format!("\nFinal URL: {}", resp.final_url));
            }
            pill_resp.on_hover_text(tip);
        }
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(origin, pos2(row.right(), bottom)));
}

/// Width of the whole meta group when every piece is shown.
fn meta_width(ui: &Ui, resp: &ResponseData, parts: &[String]) -> f32 {
    let spacing = ui.spacing().item_spacing.x;
    let mut width = text_width(ui, &status_text(resp)) * 1.05 + 18.0;
    for part in parts {
        width += spacing + 15.0 + spacing + text_width(ui, part);
    }
    width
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
    tabs_and_meta(ui, state, resp);
    let out = match state.tab {
        Tab::Body => show_body(ui, state, resp, &text, generation),
        Tab::Checks => {
            show_checks(ui, resp, state.rechecked);
            ResponseOutput::default()
        }
        Tab::Headers => {
            show_headers(ui, resp, generation);
            ResponseOutput::default()
        }
        Tab::Cookies => show_cookies(ui, resp, generation),
    };
    state.cache = Some((generation, text));
    out
}

fn show_checks(ui: &mut Ui, resp: &ResponseData, rechecked: bool) {
    let Some(summary) = CheckSummary::from_results(&resp.checks) else {
        return;
    };
    let p = pal(ui);
    let success = summary.passed == summary.total;
    let color = if success { SUCCESS } else { DANGER };
    ScrollArea::vertical()
        .id_salt("check_results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let status = format!("{} of {} passed", summary.passed, summary.total);
                ui.label(
                    RichText::new(status)
                        .font(semibold_font(ui, 14.0))
                        .color(readable(ui, color)),
                );
                let width =
                    (ui.available_width() - if rechecked { 98. } else { 0. }).clamp(20.0, 130.0);
                let (bar, _) = ui.allocate_exact_size(vec2(width, 5.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, 3, DANGER);
                let pass = Rect::from_min_size(
                    bar.min,
                    vec2(
                        bar.width() * summary.passed as f32 / summary.total as f32,
                        bar.height(),
                    ),
                );
                ui.painter().rect_filled(pass, 3, SUCCESS);
                if rechecked {
                    ui.label(RichText::new("Rechecked").small().color(p.muted))
                        .on_hover_text(
                            "Based on the last response. History keeps the original results.",
                        );
                }
            });
            let wide = ui.available_width() >= 610.0;
            for check in &resp.checks {
                let color = if check.passed { SUCCESS } else { DANGER };
                let result = if check.passed { "Pass" } else { "Fail" };
                Frame::new()
                    .fill(if check.passed {
                        p.subtle
                    } else {
                        mix(p.bg, DANGER, 0.07)
                    })
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.set_min_height(22.0);
                            icon(
                                ui,
                                if check.passed {
                                    Icon::Check
                                } else {
                                    Icon::Close
                                },
                                16.0,
                                readable(ui, color),
                            );
                            ui.add_sized(
                                [38.0, 20.0],
                                Label::new(
                                    RichText::new(result)
                                        .font(semibold_font(ui, 13.0))
                                        .color(readable(ui, color)),
                                ),
                            );
                            let w = ui.available_width();
                            ui.allocate_ui_with_layout(
                                vec2(if wide { w * 0.52 } else { w }, 20.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.add(
                                        Label::new(RichText::new(&check.label).color(p.strong))
                                            .truncate(),
                                    )
                                    .on_hover_text(&check.label);
                                },
                            );
                            if wide {
                                ui.add(
                                    Label::new(
                                        RichText::new(&check.detail).monospace().color(p.muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&check.detail);
                            }
                        });
                        if !wide {
                            ui.add(
                                Label::new(RichText::new(&check.detail).small().color(p.muted))
                                    .wrap(),
                            );
                        }
                    });
            }
        });
}

fn show_body(
    ui: &mut Ui,
    state: &mut ResponseState,
    resp: &ResponseData,
    text: &BodyText,
    generation: u64,
) -> ResponseOutput {
    let mut out = ResponseOutput::default();
    let searchable = !text.binary && !text.raw.is_empty();
    if !searchable {
        state.find.open = false;
    }
    let width = ui.available_width();
    let compact = width < 530.0;
    let finding = state.find.open;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if text.pretty.is_some() && (!finding || width > 500.0) {
            segmented(
                ui,
                &mut state.raw,
                &[(false, None, "Pretty"), (true, None, "Raw")],
            );
            if !finding && width > 570.0 {
                ui.add_space(5.0);
                ui.label(RichText::new("JSON").small().color(muted(ui)));
            }
        }
        let pretty = !state.raw && text.pretty.is_some();
        let shown = if pretty {
            text.pretty.as_deref().unwrap_or(&text.raw)
        } else {
            &text.raw
        };
        if finding {
            state.find.bar(ui, shown, generation, pretty);
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let action = |ui: &mut Ui, glyph, label| {
                if compact {
                    icon_button(ui, glyph, label)
                } else {
                    icon_text_button(ui, glyph, label)
                }
            };
            out.save_body = action(ui, Icon::Download, "Save")
                .on_hover_text("Save the full response body")
                .clicked();
            if searchable {
                if action(ui, Icon::Copy, "Copy")
                    .on_hover_text("Copy displayed text")
                    .clicked()
                {
                    ui.ctx().copy_text(shown.to_owned());
                }
                if action(ui, Icon::Search, "Find")
                    .on_hover_text("Find in response body")
                    .clicked()
                {
                    state.find.start(None);
                }
            }
        });
    });
    let pretty = if state.raw {
        None
    } else {
        text.pretty.as_deref()
    };
    let is_pretty = pretty.is_some();
    let shown = pretty.unwrap_or(&text.raw);
    if text.truncated {
        ui.horizontal(|ui| {
            icon(ui, Icon::Warning, 14.0, WARNING);
            ui.label(
                RichText::new("Showing and searching the first 1 MB. Save to get the full body.")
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
        empty_state(
            ui,
            Icon::Inbox,
            "No body",
            "The server returned an empty response body",
        );
    } else {
        viewer_frame(ui)
            .inner_margin(Margin::same(1))
            .show(ui, |ui| {
                ScrollArea::both()
                    .id_salt(("response_body", generation, is_pretty))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        code_view_matches(
                            ui,
                            ("resp", generation, is_pretty),
                            shown,
                            is_pretty,
                            state.find.highlights(),
                        );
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
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(6, 6))
}

fn show_headers(ui: &mut Ui, resp: &ResponseData, generation: u64) {
    viewer_frame(ui).show(ui, |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let p = pal(ui);
                Frame::NONE
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        Grid::new(("resp_headers", generation))
                            .num_columns(2)
                            .spacing([24.0, 8.0])
                            .min_col_width(120.0)
                            .with_row_color(move |row, _| (row % 2 == 1).then_some(p.subtle))
                            .show(ui, |ui| {
                                for (name, value) in &resp.headers {
                                    let name = RichText::new(name)
                                        .font(semibold_font(ui, 13.5))
                                        .color(p.strong);
                                    ui.add(Label::new(name).selectable(true));
                                    ui.add(Label::new(value.as_str()).selectable(true).wrap());
                                    ui.end_row();
                                }
                            });
                    });
            });
    });
}

/// Labels of the tab strip, with the counters of headers and cookies.
fn tab_labels(resp: &ResponseData) -> Vec<(Tab, String)> {
    let mut labels = vec![
        (Tab::Body, "Body".to_owned()),
        (Tab::Headers, format!("Headers ({})", resp.headers.len())),
        (
            Tab::Cookies,
            format!("Cookies ({})", resp.set_cookies.len()),
        ),
    ];
    if let Some(summary) = CheckSummary::from_results(&resp.checks) {
        labels.push((
            Tab::Checks,
            format!("Checks ({}/{})", summary.passed, summary.total),
        ));
    }
    labels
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
    ui.horizontal_wrapped(|ui| {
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
                let p = pal(ui);
                Frame::NONE
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        Grid::new(("resp_cookies", generation))
                            .num_columns(7)
                            .spacing([14.0, 8.0])
                            .min_row_height(26.0)
                            .with_row_color(move |row, _| {
                                (row > 0 && row % 2 == 0).then_some(p.subtle)
                            })
                            .show(ui, |ui| {
                                for title in ["Name", "Value", "Domain", "Path", "Expires", "Flags"]
                                {
                                    rustman_ui_kit::caption(ui, title);
                                }
                                ui.label("");
                                ui.end_row();
                                for cookie in &resp.set_cookies {
                                    cookie_row(ui, cookie, now);
                                    ui.end_row();
                                }
                            });
                    });
            });
    });
    out
}

/// The seven cells of one cookie row.
fn cookie_row(ui: &mut Ui, cookie: &Cookie, now: i64) {
    ui.add(
        Label::new(strong_text(ui, &cookie.name).font(semibold_font(ui, 13.5))).selectable(true),
    );
    ui.add(Label::new(shorten(&cookie.value, VALUE_CHARS)).selectable(true))
        .on_hover_text(cookie.value.as_str());
    ui.add(Label::new(domain_text(cookie)).selectable(true));
    ui.add(Label::new(cookie.path.as_str()).selectable(true));
    let expired = matches!(cookie.expires, Some(at) if at <= now);
    let color = if expired {
        readable(ui, WARNING)
    } else {
        muted(ui)
    };
    ui.add(Label::new(
        RichText::new(expires_text(cookie.expires, now)).color(color),
    ));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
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
                    (ResponseView::Loading(1250), 0),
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

    #[test]
    fn meta_text_lists_time_size_and_redirects() {
        let resp = ResponseData {
            elapsed_ms: 238,
            redirects: 2,
            ..response(b"{\"a\":1}", None)
        };
        assert_eq!(meta_parts(&resp), ["238 ms", "7 B", "2 redirects"]);
        assert_eq!(meta_summary(&resp), "200 OK · 238 ms · 7 B · 2 redirects");
        let plain = response(b"", None);
        assert_eq!(meta_parts(&plain).len(), 2);
    }

    #[test]
    fn narrow_and_wide_frames_keep_the_meta_row_inside() {
        let ctx = egui::Context::default();
        let resp = ResponseData {
            elapsed_ms: 1240,
            redirects: 1,
            set_cookies: vec![cookie("sid", None)],
            ..response(b"{\"a\":1}", Some("application/json"))
        };
        let slow = ResponseData {
            status: 429,
            status_text: "Too Many Requests".into(),
            ..resp.clone()
        };
        for (width, resp) in [300.0, 340.0, 520.0, 1200.0]
            .into_iter()
            .flat_map(|w| [(w, &resp), (w, &slow)])
        {
            let mut state = ResponseState::default();
            for tab in [Tab::Body, Tab::Headers, Tab::Cookies] {
                state.tab = tab;
                for _ in 0..2 {
                    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                        ui.set_max_width(width);
                        let before = ui.cursor().min;
                        assert_eq!(
                            show(ui, &mut state, ResponseView::Done(resp), 7),
                            ResponseOutput::default()
                        );
                        assert!(
                            ui.min_rect().width() <= width + 1.0,
                            "{width} {tab:?} {}",
                            ui.min_rect().width()
                        );
                        assert!(ui.cursor().min.y > before.y);
                    });
                }
            }
        }
    }
}
