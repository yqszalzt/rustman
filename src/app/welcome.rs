//! The welcome screen: quick actions, recent requests and the shortcut list.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Margin, Rect, RichText,
    ScrollArea, Sense, Shape, Stroke, TextEdit, TextStyle, Ui, Vec2,
};
use rustman_core::{HistoryEntry, Method, Node, NodeId, RequestItem};
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

use super::{cmd_key, now_ms, App};

const CONTENT_WIDTH: f32 = 680.0;
const RECENT_COUNT: usize = 4;

/// "just now", "5 min ago", "3 h ago", "2 d ago".
pub(super) fn ago(age_ms: i64) -> String {
    let secs = age_ms.max(0) / 1000;
    if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} h ago", secs / 3600)
    } else {
        format!("{} d ago", secs / 86_400)
    }
}

/// The newest distinct requests (same method and URL count once), newest first.
pub(super) fn recent_entries(history: &[HistoryEntry], count: usize) -> Vec<&HistoryEntry> {
    if count == 0 {
        return Vec::new();
    }
    let mut seen: Vec<(Method, &str)> = Vec::new();
    let mut out = Vec::new();
    for entry in history {
        let key = (entry.request.method, entry.url.as_str());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(entry);
        if out.len() == count {
            break;
        }
    }
    out
}

/// Keys of every shortcut as separate key caps; `cmd` is "Ctrl" or "⌘".
fn shortcuts(cmd: &str) -> [(Vec<String>, &'static str); 10] {
    let combo = |keys: &[&str]| -> Vec<String> {
        std::iter::once(cmd.to_owned())
            .chain(keys.iter().map(|k| (*k).to_owned()))
            .collect()
    };
    [
        (combo(&["K"]), "Command palette"),
        (combo(&["Enter"]), "Send request"),
        (combo(&["N"]), "New request"),
        (combo(&["S"]), "Save now"),
        (combo(&["W"]), "Close tab"),
        (combo(&["L"]), "Focus the URL"),
        (vec!["Ctrl".to_owned(), "Tab".to_owned()], "Next tab"),
        (combo(&["1…9"]), "Go to tab"),
        (combo(&["F"]), "Find in response"),
        (combo(&["B"]), "Toggle sidebar"),
    ]
}

/// A paper plane and its flight path. The whole illustration is resolution independent.
fn flight(ui: &Ui, rect: Rect) {
    let p = kit::pal(ui);
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let at = |x, y| rect.left_top() + vec2(x, y);
    for column in 0..22 {
        for row in 0..8 {
            let strength = (1.0 - ((column as f32 - 11.0) / 11.0).abs()) * 0.3;
            paint.circle_filled(
                at(column as f32 * 12.0, row as f32 * 12.0 + 5.0),
                1.05,
                kit::mix(p.bg, p.muted, strength),
            );
        }
    }
    let orange = kit::ACCENT;
    let teal = kit::readable(ui, kit::SUCCESS);
    let track = [
        at(8., 61.),
        at(54., 88.),
        at(118., 38.),
        at(86., 34.),
        at(52., 31.),
        at(80., 112.),
        at(179., 44.),
    ];
    for start in [0, 3] {
        let knots = &track[start..=start + 3];
        let curve = |t: f32| {
            let u = 1.0 - t;
            let [a, b, c, d] = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
            (knots[0].to_vec2() * a
                + knots[1].to_vec2() * b
                + knots[2].to_vec2() * c
                + knots[3].to_vec2() * d)
                .to_pos2()
        };
        let mut last = curve(0.);
        let mut travelled = 0.;
        for i in 1..=90 {
            let next = curve(i as f32 / 90.);
            travelled += last.distance(next);
            if travelled % 8.0 < 4.5 {
                paint.line_segment(
                    [last, next],
                    Stroke::new(1.35_f32, kit::mix(p.bg, orange, 0.82)),
                );
            }
            last = next;
        }
    }
    for (x, y, size, color) in [
        (31., 27., 3., teal),
        (127., 19., 3., orange),
        (222., 64., 4., teal),
        (236., 31., 2.5, p.muted),
    ] {
        let center = at(x, y);
        for d in [vec2(size, 0.), vec2(0., size)] {
            paint.line_segment([center - d, center + d], Stroke::new(1.5_f32, color));
        }
    }
    for (x, y, icon, color) in [
        (15., 60., Icon::Terminal, teal),
        (143., 78., Icon::Braces, p.muted),
    ] {
        let r = Rect::from_center_size(at(x, y), Vec2::splat(22.));
        paint.rect_filled(r, 6, kit::mix(p.bg, color, 0.14));
        kit::paint_icon(&paint, r.shrink(4.), icon, color);
    }
    let nose = at(207., 8.);
    let wing = at(136., 35.);
    let fold = at(162., 44.);
    let tail = at(164., 68.);
    let ridge = at(168., 49.);
    for (points, color) in [
        ([nose, wing, fold], Color32::from_rgb(255, 176, 112)),
        ([nose, fold, tail], Color32::from_rgb(214, 74, 37)),
        ([tail, ridge, at(180., 53.)], Color32::from_rgb(174, 54, 30)),
        ([nose, ridge, at(191., 68.)], orange),
    ] {
        paint.add(Shape::convex_polygon(points.into(), color, Stroke::NONE));
    }
    paint.line_segment(
        [wing, nose],
        Stroke::new(1.2_f32, Color32::from_rgb(255, 211, 169)),
    );
}

/// The first few real requests in the user's tree, without copying their bodies.
fn examples<'a>(items: &'a [Node], out: &mut Vec<&'a RequestItem>) {
    for node in items {
        if out.len() == RECENT_COUNT {
            break;
        }
        match node {
            Node::Folder(folder) => examples(&folder.items, out),
            Node::Request(item) => out.push(item),
        }
    }
}

fn request_row(
    ui: &mut Ui,
    name: &str,
    method: Method,
    url: &str,
    history: Option<&HistoryEntry>,
    now: i64,
) -> bool {
    let p = kit::pal(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let hover = kit::hover_amount(ui, &response);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), p.hover.gamma_multiply(hover));
    let mid = rect.center().y;
    kit::paint_method_tag(ui, painter, pos2(rect.left() + 10., mid), method);
    let left = rect.left() + 66.;
    let right = rect.right() - 14.;
    let compact = rect.width() < 450.;
    let mut details_x = right;
    if let Some(entry) = history {
        let age = ago(now - entry.sent_at_ms);
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            age,
            FontId::proportional(12.),
            p.muted,
        );
        details_x -= 75.;
        if let Some(status) = entry.status.filter(|_| !compact) {
            painter.text(
                pos2(details_x, mid),
                Align2::RIGHT_CENTER,
                status,
                FontId::monospace(12.),
                kit::readable(ui, kit::status_color(status)),
            );
            details_x -= 40.;
        }
    } else {
        kit::paint_icon(
            painter,
            Rect::from_center_size(pos2(right - 6. + hover * 2., mid), Vec2::splat(14.)),
            Icon::ChevronRight,
            kit::mix(p.muted, p.accent_text, hover),
        );
        details_x -= 26.;
    }
    let room = details_x - left;
    let label = kit::elided(
        ui,
        if name.trim().is_empty() {
            "Untitled"
        } else {
            name
        },
        kit::semibold_font(ui, 13.5),
        p.text,
        if compact { room } else { room * 0.4 },
    );
    painter.galley(pos2(left, mid - label.size().y / 2.), label, p.text);
    if !compact {
        let x = left + room * 0.43;
        // Don't put resolved query parameters on the start screen.
        let address = url.split(['?', '#']).next().unwrap_or_default();
        let address = kit::elided(ui, address, FontId::monospace(12.5), p.muted, details_x - x);
        painter.galley(pos2(x, mid - address.size().y / 2.), address, p.muted);
    }
    response.clicked()
}

impl App {
    /// Open a draft. Only an explicit Send in the editor makes a network request.
    fn open_quick_request(&mut self) {
        let value = self.quick_url.trim();
        if value.is_empty() {
            self.new_request_shortcut();
        } else if rustman_curl::looks_like_curl(value) || value == "curl" {
            match rustman_curl::parse_curl(value) {
                Ok(parsed) => self.import_parsed_curl(parsed),
                Err(message) => {
                    self.toast_error(message);
                    self.focus_url = true;
                    return;
                }
            }
        } else {
            let mut item = RequestItem::new("New Request");
            item.request.url = value.to_owned();
            item.request.params = rustman_editor::urlparams::params_from_url(value, &[]);
            self.add_request(None, "My Collection", item);
        }
        self.quick_url.clear();
    }

    fn quick_entry(&mut self, ui: &mut Ui, cmd: &str) -> bool {
        let p = kit::pal(ui);
        let id = Id::new("rustman_quick_entry");
        if std::mem::take(&mut self.focus_url) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let mut open = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            let width = ui.available_width() - 108.;
            Frame::new()
                .fill(p.input)
                .stroke(Stroke::new(
                    1.0_f32,
                    if focused {
                        kit::ACCENT
                    } else {
                        p.border_strong
                    },
                ))
                .corner_radius(9)
                .inner_margin(Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.set_width(width - 26.);
                    ui.set_height(32.);
                    ui.horizontal_centered(|ui| {
                        kit::icon(ui, Icon::Globe, 17., p.muted);
                        let show_hint = !focused && self.quick_url.is_empty() && width >= 390.;
                        let field = ui.add(
                            TextEdit::singleline(&mut self.quick_url)
                                .id(id)
                                .font(TextStyle::Monospace)
                                .hint_text("https://api.example.com/users")
                                .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 5)))
                                .desired_width(
                                    (ui.available_width() - if show_hint { 64. } else { 0. })
                                        .max(60.),
                                ),
                        );
                        if field.changed() {
                            if let Some(text) = ui.input(|i| {
                                i.events.iter().find_map(|e| match e {
                                    egui::Event::Paste(text)
                                        if text.contains('\n')
                                            && rustman_curl::looks_like_curl(text) =>
                                    {
                                        Some(text.clone())
                                    }
                                    _ => None,
                                })
                            }) {
                                // Single-line text fields flatten shell continuations. Preserve the command verbatim.
                                self.curl_import.prefill(&text, None);
                                self.curl_import.open = true;
                                self.quick_url.clear();
                            }
                        }
                        open |= field.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                            && !self.curl_import.open;
                        if show_hint {
                            kit::keycap(ui, &format!("{cmd}L"));
                        }
                    });
                });
            open |= kit::accent_button_sized(ui, "Open", vec2(98., 44.))
                .on_hover_text("Open in the request editor")
                .clicked();
        });
        open
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let p = kit::pal(ui);
        let cmd = cmd_key(ui.ctx());
        let mut create = false;
        let mut open = false;
        let mut import_collection = false;
        let mut open_history: Option<NodeId> = None;
        let mut selected: Option<NodeId> = None;
        let mut palette = false;
        let now = now_ms();

        ScrollArea::vertical()
            .id_salt("rustman_welcome")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail = ui.available_width();
                let width = (avail - 48.).clamp(260., CONTENT_WIDTH);
                let top = ((ui.available_height() - 572.) * 0.35).clamp(10., 110.);
                ui.add_space(top);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.add_space(((avail - width) * 0.5).max(0.));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.x = 8.;
                        let wide = width >= 640.;
                        let (hero, _) = ui.allocate_exact_size(
                            vec2(width, if wide { 100. } else { 80. }),
                            Sense::hover(),
                        );
                        if wide {
                            flight(
                                ui,
                                Rect::from_min_size(
                                    hero.right_top() - vec2(260., 0.),
                                    vec2(260., 100.),
                                ),
                            );
                        }
                        let center = hero.center().y;
                        ui.painter().text(
                            pos2(hero.left(), center - 13.),
                            Align2::LEFT_CENTER,
                            "Start a request",
                            kit::semibold_font(ui, if wide { 31. } else { 26. }),
                            p.strong,
                        );
                        let sub = if width >= 410. {
                            "Paste a URL or cURL command to open it in the editor."
                        } else {
                            "Paste a URL or a cURL command."
                        };
                        ui.painter().text(
                            pos2(hero.left(), center + 22.),
                            Align2::LEFT_CENTER,
                            sub,
                            FontId::proportional(14.),
                            p.muted,
                        );
                        ui.add_space(5.);
                        open = self.quick_entry(ui, cmd);
                        ui.add_space(3.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = if wide { 14. } else { 4. };
                            create = kit::icon_text_button(ui, Icon::Plus, "New request")
                                .on_hover_text(format!("{cmd}N"))
                                .clicked();
                            if kit::icon_text_button(ui, Icon::Terminal, "Import cURL").clicked() {
                                self.curl_import.open = true;
                            }
                            import_collection =
                                kit::icon_text_button(ui, Icon::Download, "Import collection")
                                    .on_hover_text("Import Postman v2.1 JSON")
                                    .clicked();
                        });

                        let recent = recent_entries(&self.history, RECENT_COUNT);
                        let mut available = Vec::new();
                        if recent.is_empty() {
                            for folder in &self.ws.collections {
                                examples(&folder.items, &mut available);
                                if available.len() == RECENT_COUNT {
                                    break;
                                }
                            }
                        }
                        if !recent.is_empty() || !available.is_empty() {
                            ui.add_space(20.);
                            ui.horizontal(|ui| {
                                let title = if recent.is_empty() {
                                    "From your collections"
                                } else {
                                    "Recent requests"
                                };
                                ui.label(kit::title_text(ui, title, 16.));
                                if width >= 380. {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            palette = kit::icon_text_button(
                                                ui,
                                                Icon::Search,
                                                "Find request",
                                            )
                                            .clicked();
                                        },
                                    );
                                }
                            });
                            kit::divider(ui);
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.;
                                for entry in recent {
                                    if request_row(
                                        ui,
                                        &entry.name,
                                        entry.request.method,
                                        &entry.request.url,
                                        Some(entry),
                                        now,
                                    ) {
                                        open_history = Some(entry.id);
                                    }
                                }
                                for item in available {
                                    if request_row(
                                        ui,
                                        &item.name,
                                        item.request.method,
                                        &item.request.url,
                                        None,
                                        now,
                                    ) {
                                        selected = Some(item.id);
                                    }
                                }
                            });
                        }

                        ui.add_space(18.);
                        egui::CollapsingHeader::new(kit::title_text(ui, "Keyboard shortcuts", 15.))
                            .default_open(width >= 490.)
                            .show(ui, |ui| {
                                ui.add_space(5.);
                                let list = shortcuts(cmd.trim_end_matches('+'));
                                let count = if width >= 490. { 2 } else { 1 };
                                ui.columns(count, |columns| {
                                    for (i, (column, chunk)) in columns
                                        .iter_mut()
                                        .zip(list.chunks(list.len() / count))
                                        .enumerate()
                                    {
                                        egui::Grid::new(("rustman_shortcuts", i))
                                            .num_columns(2)
                                            .spacing([14., 6.])
                                            .show(column, |ui| {
                                                for (keys, what) in chunk {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 3.;
                                                        for key in keys {
                                                            kit::keycap(ui, key);
                                                        }
                                                    });
                                                    ui.label(
                                                        RichText::new(*what)
                                                            .size(13.)
                                                            .color(p.muted),
                                                    );
                                                    ui.end_row();
                                                }
                                            });
                                    }
                                });
                            });
                        ui.add_space(20.);
                    });
                });
            });
        if open {
            self.open_quick_request();
        }
        if create {
            self.new_request_shortcut();
        }
        if import_collection {
            self.import_collection();
        }
        if let Some(id) = open_history {
            self.history_open(id);
        }
        if let Some(id) = selected {
            self.open_tab(id);
        }
        if palette {
            self.open_palette();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::Method;

    fn entry(method: Method, url: &str, at: i64) -> HistoryEntry {
        let mut e = HistoryEntry {
            url: url.into(),
            sent_at_ms: at,
            ..HistoryEntry::default()
        };
        e.request.method = method;
        e
    }

    #[test]
    fn ago_uses_the_largest_whole_unit() {
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(59_999), "just now");
        assert_eq!(ago(60_000), "1 min ago");
        assert_eq!(ago(59 * 60_000), "59 min ago");
        assert_eq!(ago(3_600_000), "1 h ago");
        assert_eq!(ago(23 * 3_600_000), "23 h ago");
        assert_eq!(ago(24 * 3_600_000), "1 d ago");
        assert_eq!(ago(3 * 86_400_000), "3 d ago");
    }

    #[test]
    fn recent_entries_skip_repeats_and_stop_at_the_count() {
        let history = vec![
            entry(Method::Get, "http://a", 5),
            entry(Method::Get, "http://a", 4),
            entry(Method::Post, "http://a", 3),
            entry(Method::Get, "http://b", 2),
            entry(Method::Get, "http://c", 1),
        ];
        let recent = recent_entries(&history, 3);
        let urls: Vec<(&str, &str)> = recent
            .iter()
            .map(|e| (e.request.method.as_str(), e.url.as_str()))
            .collect();
        assert_eq!(
            urls,
            [
                ("GET", "http://a"),
                ("POST", "http://a"),
                ("GET", "http://b")
            ]
        );
        assert!(recent_entries(&[], 5).is_empty());
    }

    #[test]
    fn shortcut_list_starts_with_the_command_key() {
        let list = shortcuts("⌘");
        assert_eq!(list[0].0, ["⌘", "K"]);
        assert_eq!(list[6].0, ["Ctrl", "Tab"]);
        assert_eq!(list.len(), 10);
    }
    #[test]
    fn quick_entry_builds_a_draft_with_params_but_never_sends_it() {
        let mut app = super::super::screenshots::sample_app("quick-url");
        app.quick_url = "  {{baseUrl}}/users?name=Alice&sort=desc ".into();
        app.open_quick_request();
        let id = app.active_request().unwrap();
        let req = &rustman_store::tree::find_request(&app.ws.collections, id)
            .unwrap()
            .request;
        assert_eq!(req.url, "{{baseUrl}}/users?name=Alice&sort=desc");
        assert_eq!(req.params[1].key, "sort");
        assert_eq!(req.params[0].value, "Alice");
        assert!(app.quick_url.is_empty());
        assert!(app.history.is_empty());
        assert!(app.tabs.values().all(|tab| tab.in_flight.is_none()));
    }

    #[test]
    fn quick_entry_preserves_bad_curl_and_imports_valid_curl() {
        let mut app = super::super::screenshots::sample_app("quick-curl");
        app.quick_url = "curl -X".into();
        app.open_quick_request();
        assert_eq!(app.quick_url, "curl -X");
        assert!(app.ws.open_tabs.is_empty());
        app.quick_url = "curl -X PATCH 'https://example.test/items?key=1'".into();
        app.open_quick_request();
        let id = app.active_request().unwrap();
        let req = &rustman_store::tree::find_request(&app.ws.collections, id)
            .unwrap()
            .request;
        assert_eq!(req.method, Method::Patch);
        assert_eq!(req.params[0].key, "key");
        assert!(app.history.is_empty());
        assert!(app.tabs.values().all(|tab| tab.in_flight.is_none()));
    }

    #[test]
    fn standalone_drafts_do_not_inherit_credentials_from_the_storage_collection() {
        let mut app = super::super::screenshots::sample_app("standalone-credentials");
        let auth = &mut app.ws.collections[0].auth;
        auth.kind = rustman_core::AuthKind::Bearer;
        auth.bearer_token = "collection-only".into();
        for input in [
            "https://example.test",
            "curl https://example.test",
            "curl -u test:abc https://example.test",
        ] {
            app.quick_url = input.into();
            app.open_quick_request();
            let id = app.active_request().unwrap();
            let prepared = app.prepare_request(id).unwrap();
            assert!(prepared
                .headers
                .iter()
                .all(|(_, v)| !v.contains("collection-only")));
            assert_eq!(
                prepared
                    .headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("authorization")),
                input.contains("-u")
            );
            app.close_tab(id);
        }
    }
}
