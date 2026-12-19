//! Cookie manager window: view, add, edit and delete the cookies of the jar for any domain.

use std::collections::BTreeMap;

use egui::{
    vec2, Align, CornerRadius, Frame, Grid, Id, Key, Layout, Margin, Modal, Response, RichText,
    ScrollArea, Stroke, StrokeKind, Window,
};
use rustman_cookies::{format_cookie_date, group_by_domain, parse_cookie_date, store};
use rustman_core::Cookie;
use rustman_ui_kit::{
    accent_button, caption, checkbox, danger_button, empty_state, ghost_button, input, muted,
    readable, small_icon_button, title_text, Icon, DANGER, HEIGHT_SM,
};

use crate::common::{cancel_button, list_row, modal_title, Trailing};
use crate::ghost_button_colored;

const COOKIE_WINDOW_SIZE: egui::Vec2 = vec2(980.0, 460.0);
const DOMAIN_LIST_WIDTH: f32 = 200.0;

/// Editable cell of a cookie row that can hold text not yet applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Expires,
    Path,
}

#[derive(Default)]
pub struct CookieWindowState {
    pub open: bool,
    /// Selected domain (may have no cookies yet).
    domain: Option<String>,
    new_domain: String,
    filter: String,
    new_name: String,
    new_value: String,
    /// Text of a cell that is focused or does not apply yet, keyed by jar index and field.
    /// Cleared when the selection changes.
    drafts: BTreeMap<(usize, Field), String>,
    confirm_clear: bool,
}

impl CookieWindowState {
    /// Selects `domain` in the manager, as if it was clicked in the list.
    pub fn select_domain(&mut self, domain: &str) {
        self.domain = Some(domain.to_owned());
        self.drafts.clear();
    }
}

/// Reads the Expires field: "Session" or empty is a session cookie, otherwise a cookie date.
pub fn parse_expires_input(s: &str) -> Result<Option<i64>, String> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("session") {
        return Ok(None);
    }
    parse_cookie_date(s)
        .map(Some)
        .ok_or_else(|| "Use a date such as Wed, 21 Oct 2015 07:28:00 GMT, or Session".to_string())
}

/// Applies typed Expires text to the cookie. Returns whether the stored value changed.
fn apply_expires_edit(cookie: &mut Cookie, text: &str) -> Result<bool, String> {
    let expires = parse_expires_input(text)?;
    if cookie.expires == expires {
        return Ok(false);
    }
    cookie.expires = expires;
    Ok(true)
}

fn path_error(text: &str) -> Option<String> {
    (!text.starts_with('/')).then(|| "Path must start with /".to_string())
}

/// Applies typed path text to the cookie. Returns whether the stored value changed.
fn apply_path_edit(cookie: &mut Cookie, text: &str) -> Result<bool, String> {
    if let Some(error) = path_error(text) {
        return Err(error);
    }
    if cookie.path == text {
        return Ok(false);
    }
    cookie.path = text.to_string();
    Ok(true)
}

/// Keeps the text of a cell while it has focus, and while it does not apply. A valid text
/// the user has left is dropped, so the cell shows the stored value again.
fn keep_draft(
    drafts: &mut BTreeMap<(usize, Field), String>,
    key: (usize, Field),
    text: &str,
    focused: bool,
    valid: bool,
) {
    if focused || !valid {
        drafts.insert(key, text.to_string());
    } else {
        drafts.remove(&key);
    }
}

/// Frames an invalid cell in red and shows the reason on hover.
fn mark_invalid(ui: &egui::Ui, resp: Response, error: Option<String>) {
    let Some(error) = error else {
        return;
    };
    ui.painter().rect_stroke(
        resp.rect,
        CornerRadius::same(4),
        Stroke::new(1.0, readable(ui, DANGER)),
        StrokeKind::Outside,
    );
    resp.on_hover_text(error);
}

fn expires_text(expires: Option<i64>) -> String {
    match expires {
        None => "Session".to_string(),
        Some(t) => format_cookie_date(t),
    }
}

/// Turns typed text into a domain: drops a scheme, path, query, fragment, port and one leading
/// dot, and lower-cases it. None when nothing usable or when it contains whitespace.
pub fn normalize_domain(input: &str) -> Option<String> {
    let text = input.trim();
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(rest) => rest.split_once(']')?.0,
        None => match host.rsplit_once(':') {
            Some((name, port))
                if !name.contains(':') && port.chars().all(|c| c.is_ascii_digit()) =>
            {
                name
            }
            _ => host,
        },
    };
    let host = host.strip_prefix('.').unwrap_or(host).to_ascii_lowercase();
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        None
    } else {
        Some(host)
    }
}

fn domain_visible(domain: &str, filter: &str) -> bool {
    let filter = filter.trim().to_ascii_lowercase();
    filter.is_empty() || domain.contains(&filter)
}

pub fn cookies_window(
    ctx: &egui::Context,
    state: &mut CookieWindowState,
    jar: &mut Vec<Cookie>,
    now: i64,
) -> bool {
    let mut changed = false;
    let mut open = state.open;

    let screen = ctx.content_rect();
    let size = COOKIE_WINDOW_SIZE.min(screen.size() - vec2(32.0, 96.0));
    let default_pos = (screen.center() - size / 2.0 - vec2(0.0, 24.0)).max(screen.min);
    Window::new("Cookies")
        .open(&mut open)
        .default_size(size)
        .default_pos(default_pos)
        .min_size([520.0, 260.0])
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            let groups = group_by_domain(jar);
            let mut select: Option<String> = None;
            let mut remove: Option<usize> = None;
            let mut delete_domain = false;

            ui.horizontal(|ui| {
                let domain_resp = ui.add(
                    input(&mut state.new_domain)
                        .hint_text("example.com")
                        .desired_width(220.0),
                );
                let enter = domain_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if accent_button(ui, "Add").clicked() || enter {
                    if let Some(domain) = normalize_domain(&state.new_domain) {
                        state.domain = Some(domain);
                        state.new_domain.clear();
                        state.drafts.clear();
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let has_cookies = !jar.is_empty();
                    let clear = ui
                        .add_enabled_ui(has_cookies, |ui| {
                            ghost_button_colored(ui, "Clear all").clicked()
                        })
                        .inner;
                    if clear {
                        state.confirm_clear = true;
                    }
                });
            });
            ui.add_space(4.0);

            egui::Panel::left("rustman_cookie_domains")
                .resizable(false)
                .exact_size(DOMAIN_LIST_WIDTH)
                .frame(Frame::new().inner_margin(Margin {
                    left: 0,
                    right: 10,
                    top: 2,
                    bottom: 0,
                }))
                .show_inside(ui, |ui| {
                    ui.add(
                        input(&mut state.filter)
                            .hint_text("Filter domains")
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(6.0);
                    ScrollArea::vertical()
                        .id_salt("rustman_cookie_domain_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (domain, indices) in groups
                                    .iter()
                                    .filter(|(d, _)| domain_visible(d, &state.filter))
                                {
                                    let selected = state.domain.as_deref() == Some(domain.as_str());
                                    let trailing = Trailing::Count(indices.len());
                                    if list_row(ui, selected, domain, &trailing).clicked() {
                                        select = Some(domain.clone());
                                    }
                                }
                            });
                        });
                });

            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(Margin {
                    left: 12,
                    right: 2,
                    top: 2,
                    bottom: 0,
                }))
                .show_inside(ui, |ui| {
                    let Some(domain) = state.domain.clone() else {
                        if jar.is_empty() {
                            empty_state(
                                ui,
                                Icon::Cookie,
                                "No cookies yet",
                                "Cookies set by responses appear here. You can also add them for any domain.",
                            );
                        } else {
                            empty_state(
                                ui,
                                Icon::Cookie,
                                "No domain selected",
                                "Pick a domain on the left or add one above",
                            );
                        }
                        return;
                    };
                    let indices: Vec<usize> = groups
                        .iter()
                        .find(|(d, _)| *d == domain)
                        .map(|(_, idx)| idx.clone())
                        .unwrap_or_default();

                    ui.horizontal(|ui| {
                        ui.label(title_text(ui, domain.as_str(), 15.0));
                        ui.label(
                            RichText::new(format!("{} cookie(s)", indices.len()))
                                .color(muted(ui)),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            delete_domain = ghost_button_colored(ui, "Delete domain").clicked();
                        });
                    });
                    ui.add_space(4.0);

                    ScrollArea::both()
                        .id_salt(("rustman_cookie_rows_scroll", domain.as_str()))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            Grid::new(("rustman_cookie_rows", domain.as_str()))
                                .num_columns(8)
                                .striped(true)
                                .spacing([10.0, 6.0])
                                .show(ui, |ui| {
                                    for head in [
                                        "On", "Name", "Value", "Path", "Expires", "Secure",
                                        "HttpOnly", "",
                                    ] {
                                        caption(ui, head);
                                    }
                                    ui.end_row();

                                    for &i in &indices {
                                        let Some(cookie) = jar.get_mut(i) else {
                                            continue;
                                        };
                                        changed |= checkbox(ui, &mut cookie.enabled).changed();
                                        changed |= ui
                                            .add_sized([110.0, HEIGHT_SM], input(&mut cookie.name)
                                                    .id_salt(("cookie_name", i)))
                                            .changed();
                                        changed |= ui
                                            .add_sized([150.0, HEIGHT_SM], input(&mut cookie.value)
                                                    .id_salt(("cookie_value", i)))
                                            .changed();

                                        let key = (i, Field::Path);
                                        let mut path_text = state
                                            .drafts
                                            .get(&key)
                                            .cloned()
                                            .unwrap_or_else(|| cookie.path.clone());
                                        let path = ui.add_sized([64.0, HEIGHT_SM], input(&mut path_text)
                                                .id_salt(("cookie_path", i)));
                                        let error = if path.changed() {
                                            match apply_path_edit(cookie, &path_text) {
                                                Ok(edited) => {
                                                    changed |= edited;
                                                    None
                                                }
                                                Err(error) => Some(error),
                                            }
                                        } else {
                                            path_error(&path_text)
                                        };
                                        keep_draft(
                                            &mut state.drafts,
                                            key,
                                            &path_text,
                                            path.has_focus(),
                                            error.is_none(),
                                        );
                                        mark_invalid(ui, path, error);

                                        let key = (i, Field::Expires);
                                        let mut text = state
                                            .drafts
                                            .get(&key)
                                            .cloned()
                                            .unwrap_or_else(|| expires_text(cookie.expires));
                                        let expires = ui.add_sized([190.0, HEIGHT_SM], input(&mut text)
                                                .id_salt(("cookie_expires", i)));
                                        let error = if expires.changed() {
                                            match apply_expires_edit(cookie, &text) {
                                                Ok(edited) => {
                                                    changed |= edited;
                                                    None
                                                }
                                                Err(error) => Some(error),
                                            }
                                        } else {
                                            parse_expires_input(&text).err()
                                        };
                                        keep_draft(
                                            &mut state.drafts,
                                            key,
                                            &text,
                                            expires.has_focus(),
                                            error.is_none(),
                                        );
                                        mark_invalid(ui, expires, error);

                                        changed |= checkbox(ui, &mut cookie.secure).changed();
                                        changed |= checkbox(ui, &mut cookie.http_only).changed();
                                        if small_icon_button(ui, Icon::Trash, "Delete cookie")
                                            .clicked()
                                        {
                                            remove = Some(i);
                                        }
                                        ui.end_row();
                                    }

                                    // Placeholder row: typing a name and pressing Enter or Add creates a cookie.
                                    ui.label(RichText::new("+").color(muted(ui)));
                                    let name_resp = ui.add_sized([110.0, HEIGHT_SM], input(&mut state.new_name)
                                            .id_salt("rustman_cookie_new_name")
                                            .hint_text("Name"));
                                    let value_resp = ui.add_sized([150.0, HEIGHT_SM], input(&mut state.new_value)
                                            .id_salt("rustman_cookie_new_value")
                                            .hint_text("Value"));
                                    for _ in 0..4 {
                                        ui.label("");
                                    }
                                    let enter = (name_resp.lost_focus() || value_resp.lost_focus())
                                        && ui.input(|i| i.key_pressed(Key::Enter));
                                    let add = ghost_button(ui, "Add").clicked() || enter;
                                    ui.end_row();

                                    let name = state.new_name.trim().to_string();
                                    if add && !name.is_empty() {
                                        let cookie = Cookie {
                                            name,
                                            value: state.new_value.trim().to_string(),
                                            domain: domain.clone(),
                                            host_only: false,
                                            ..Cookie::default()
                                        };
                                        changed |= store(jar, cookie, now);
                                        state.new_name.clear();
                                        state.new_value.clear();
                                    }
                                });
                        });
                });

            if let Some(domain) = select {
                state.domain = Some(domain);
                state.drafts.clear();
            }
            if let Some(i) = remove {
                jar.remove(i);
                state.drafts.clear();
                changed = true;
            }
            if delete_domain {
                if let Some(domain) = state.domain.take() {
                    let before = jar.len();
                    jar.retain(|c| c.domain != domain);
                    changed |= jar.len() != before;
                }
                state.drafts.clear();
            }
        });
    state.open = open;

    if state.confirm_clear {
        let count = jar.len();
        let answer = Modal::new(Id::new("rustman_cookie_clear")).show(ctx, |ui| {
            ui.set_width(320.0);
            modal_title(ui, &format!("Delete all {count} cookies?"));
            ui.add_space(2.0);
            ui.label(RichText::new("This cannot be undone.").color(muted(ui)));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let delete = danger_button(ui, "Delete").clicked();
                let cancel = cancel_button(ui).clicked();
                (cancel, delete)
            })
            .inner
        });
        let (cancel, delete) = answer.inner;
        if delete {
            changed |= !jar.is_empty();
            jar.clear();
            state.domain = None;
            state.drafts.clear();
            state.confirm_clear = false;
        } else if cancel || answer.should_close() {
            state.confirm_clear = false;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, domain: &str, expires: Option<i64>) -> Cookie {
        Cookie {
            name: name.to_string(),
            value: "1".to_string(),
            domain: domain.to_string(),
            host_only: true,
            expires,
            ..Cookie::default()
        }
    }

    fn run_frame(
        ctx: &egui::Context,
        state: &mut CookieWindowState,
        jar: &mut Vec<Cookie>,
    ) -> bool {
        let mut changed = false;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            changed = cookies_window(ui.ctx(), state, jar, 1_000);
        });
        changed
    }

    #[test]
    fn parse_expires_input_accepts_session_and_dates() {
        assert_eq!(parse_expires_input("Session"), Ok(None));
        assert_eq!(parse_expires_input(""), Ok(None));
        assert_eq!(
            parse_expires_input("Wed, 21 Oct 2015 07:28:00 GMT"),
            Ok(Some(1_445_412_480))
        );
        assert!(parse_expires_input("tomorrow").is_err());
    }

    #[test]
    fn apply_expires_edit_same_value_is_not_a_change() {
        let mut c = cookie("a", "e.com", None);
        assert_eq!(apply_expires_edit(&mut c, "session"), Ok(false));
        assert_eq!(c.expires, None);
    }

    #[test]
    fn apply_expires_edit_valid_date_is_applied() {
        let mut c = cookie("a", "e.com", None);
        assert_eq!(
            apply_expires_edit(&mut c, "Wed, 21 Oct 2015 07:28:00 GMT"),
            Ok(true)
        );
        assert_eq!(c.expires, Some(1_445_412_480));
    }

    #[test]
    fn apply_expires_edit_invalid_text_leaves_cookie_unchanged() {
        let mut c = cookie("a", "e.com", Some(5));
        assert!(apply_expires_edit(&mut c, "tomorrow").is_err());
        assert_eq!(c.expires, Some(5));
    }

    #[test]
    fn apply_path_edit_applies_only_absolute_paths() {
        let mut c = cookie("a", "e.com", None);
        assert_eq!(apply_path_edit(&mut c, "/api"), Ok(true));
        assert_eq!(c.path, "/api");
        assert_eq!(apply_path_edit(&mut c, "/api"), Ok(false));
        assert!(apply_path_edit(&mut c, "").is_err());
        assert!(apply_path_edit(&mut c, "api").is_err());
        assert_eq!(c.path, "/api");
    }

    #[test]
    fn keep_draft_keeps_focused_and_invalid_text_only() {
        let key = (0, Field::Path);
        let mut drafts = BTreeMap::new();
        keep_draft(&mut drafts, key, "/a", true, true);
        assert_eq!(drafts.get(&key).map(String::as_str), Some("/a"));
        keep_draft(&mut drafts, key, "/a", false, true);
        assert!(drafts.is_empty());
        keep_draft(&mut drafts, key, "a", false, false);
        assert_eq!(drafts.get(&key).map(String::as_str), Some("a"));
    }

    #[test]
    fn normalize_domain_cases() {
        assert_eq!(
            normalize_domain("https://Example.com/x").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_domain("example.com:8080").as_deref(),
            Some("example.com")
        );
        assert_eq!(normalize_domain(".api.e.com").as_deref(), Some("api.e.com"));
        assert_eq!(normalize_domain("[::1]:3000").as_deref(), Some("::1"));
        assert_eq!(
            normalize_domain("  .Example.COM "),
            Some("example.com".to_string())
        );
        assert_eq!(normalize_domain("a b"), None);
        assert_eq!(normalize_domain(""), None);
        assert_eq!(normalize_domain("[::1"), None);
    }

    #[test]
    fn cookies_window_empty_jar_headless() {
        let ctx = egui::Context::default();
        let mut state = CookieWindowState {
            open: true,
            ..CookieWindowState::default()
        };
        let mut jar: Vec<Cookie> = Vec::new();
        for _ in 0..2 {
            assert!(!run_frame(&ctx, &mut state, &mut jar));
        }
        assert!(jar.is_empty());
    }

    #[test]
    fn cookies_window_with_two_domains_and_filter_headless() {
        let ctx = egui::Context::default();
        let mut jar = vec![
            cookie("sid", "example.com", None),
            cookie("theme", "example.com", Some(999)),
            cookie("token", "api.test", Some(2_000_000_000)),
        ];
        let mut state = CookieWindowState {
            open: true,
            domain: Some("example.com".to_string()),
            ..CookieWindowState::default()
        };
        for _ in 0..2 {
            assert!(!run_frame(&ctx, &mut state, &mut jar));
        }
        state.filter = "api".to_string();
        for _ in 0..2 {
            assert!(!run_frame(&ctx, &mut state, &mut jar));
        }
        assert_eq!(jar.len(), 3);
        assert_eq!(state.domain.as_deref(), Some("example.com"));
    }

    #[test]
    fn cookies_window_without_selection_shows_hint_headless() {
        let ctx = egui::Context::default();
        let mut jar = vec![cookie("sid", "example.com", None)];
        let mut state = CookieWindowState {
            open: true,
            ..CookieWindowState::default()
        };
        assert!(!run_frame(&ctx, &mut state, &mut jar));
        assert_eq!(state.domain, None);
    }

    #[test]
    fn select_domain_shows_its_cookies_without_changing_the_jar() {
        let ctx = egui::Context::default();
        let mut state = CookieWindowState {
            open: true,
            ..CookieWindowState::default()
        };
        state.select_domain("a.com");
        let mut jar = vec![cookie("sid", "a.com", None), cookie("x", "b.com", None)];
        for _ in 0..2 {
            assert!(!run_frame(&ctx, &mut state, &mut jar));
        }
        assert_eq!(state.domain.as_deref(), Some("a.com"));
        assert_eq!(jar.len(), 2);
    }
}
