//! The welcome screen: quick actions, recent requests and the shortcut list.

use egui::{
    pos2, vec2, CornerRadius, FontId, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use rustman_core::{HistoryEntry, NodeId};
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

use super::{cmd_key, now_ms, paint_logo, App};

const CONTENT_WIDTH: f32 = 580.0;
const RECENT_COUNT: usize = 5;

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
    let mut seen: Vec<(String, &str)> = Vec::new();
    let mut out = Vec::new();
    for entry in history {
        let key = (entry.request.method.as_str().to_owned(), entry.url.as_str());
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
fn shortcuts(cmd: &str) -> [(Vec<String>, &'static str); 8] {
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
    ]
}

/// A card-shaped button with an icon, a title and a hint. Returns true when clicked.
fn quick_action(ui: &mut Ui, width: f32, icon: Icon, title: &str, hint: &str) -> bool {
    let p = kit::pal(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 62.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover = kit::hover_amount(ui, &response);
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(kit::RADIUS_LG),
            kit::mix(p.raised, p.hover, hover),
            Stroke::new(1.0, kit::mix(p.border, kit::ACCENT, hover * 0.55)),
            StrokeKind::Inside,
        );
        let badge =
            Rect::from_center_size(pos2(rect.left() + 30.0, rect.center().y), vec2(32.0, 32.0));
        painter.rect_filled(badge, CornerRadius::same(kit::RADIUS_MD + 1), p.accent_soft);
        kit::paint_icon(
            painter,
            Rect::from_center_size(badge.center(), vec2(16.0, 16.0)),
            icon,
            p.accent_text,
        );
        let text_x = rect.left() + 54.0;
        let title_galley =
            painter.layout_no_wrap(title.to_owned(), kit::semibold_font(ui, 13.5), p.strong);
        let hint_galley = kit::elided(
            ui,
            hint,
            FontId::proportional(11.5),
            p.muted,
            rect.right() - text_x - 10.0,
        );
        let total = title_galley.size().y + 2.0 + hint_galley.size().y;
        let top = rect.center().y - total / 2.0;
        let painter = ui.painter();
        painter.galley(pos2(text_x, top), title_galley.clone(), p.strong);
        painter.galley(
            pos2(text_x, top + title_galley.size().y + 2.0),
            hint_galley,
            p.muted,
        );
    }
    response.clicked()
}

/// One recent request. Returns true when clicked.
fn recent_row(ui: &mut Ui, width: f32, entry: &HistoryEntry, now: i64) -> bool {
    let p = kit::pal(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover = kit::hover_amount(ui, &response);
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            CornerRadius::same(kit::RADIUS_MD),
            p.hover.gamma_multiply(hover),
        );
        let mid = rect.center().y;
        let method = entry.request.method;
        let method_galley = painter.layout_no_wrap(
            kit::method_short(method).to_owned(),
            FontId::monospace(11.0),
            kit::readable(ui, kit::method_color(method)),
        );
        painter.galley(
            pos2(rect.left() + 12.0, mid - method_galley.size().y / 2.0),
            method_galley,
            p.text,
        );
        let time = painter.layout_no_wrap(
            ago(now - entry.sent_at_ms),
            FontId::proportional(11.5),
            p.muted,
        );
        let time_width = time.size().x;
        painter.galley(
            pos2(rect.right() - 12.0 - time_width, mid - time.size().y / 2.0),
            time,
            p.muted,
        );
        let x = rect.left() + 62.0;
        let label = if entry.name.trim().is_empty() {
            entry.url.as_str()
        } else {
            entry.name.as_str()
        };
        let room = rect.right() - 24.0 - time_width - x;
        let name = kit::elided(ui, label, FontId::proportional(13.5), p.text, room * 0.5);
        let name_width = name.size().x;
        let painter = ui.painter();
        painter.galley(pos2(x, mid - name.size().y / 2.0), name, p.text);
        let url_x = x + name_width + 10.0;
        if !entry.name.trim().is_empty() && rect.right() - 24.0 - time_width - url_x > 40.0 {
            let url = kit::elided(
                ui,
                &entry.url,
                FontId::monospace(11.5),
                p.muted,
                rect.right() - 24.0 - time_width - url_x,
            );
            ui.painter()
                .galley(pos2(url_x, mid - url.size().y / 2.0), url, p.muted);
        }
    }
    response.clicked()
}

impl App {
    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let p = kit::pal(ui);
        let logo = self.logo.clone();
        let cmd = cmd_key(ui.ctx()).trim_end_matches('+').to_owned();
        let now = now_ms();
        let recent: Vec<HistoryEntry> = recent_entries(&self.history, RECENT_COUNT)
            .into_iter()
            .cloned()
            .collect();
        let path = self.path.display().to_string();
        let mut create = false;
        let mut import_curl = false;
        let mut import_collection = false;
        let mut open_history: Option<NodeId> = None;

        ScrollArea::vertical()
            .id_salt("rustman_welcome")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail = ui.available_width();
                let width = (avail - 48.0).clamp(280.0, CONTENT_WIDTH);
                let top = (ui.available_height() * 0.10).clamp(16.0, 80.0);
                ui.add_space(top);
                ui.horizontal(|ui| {
                    ui.add_space(((avail - width) / 2.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            if let Some(logo) = &logo {
                                paint_logo(ui, logo, 52.0);
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(kit::title_text(ui, "Welcome to Rustman", 24.0));
                                ui.label(
                                    RichText::new("A lightweight, native HTTP client")
                                        .color(p.muted),
                                );
                            });
                        });
                        ui.add_space(22.0);

                        let gap = 10.0;
                        let card = (width - 2.0 * gap) / 3.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            create |= quick_action(
                                ui,
                                card,
                                Icon::Plus,
                                "New request",
                                &format!("{cmd}+N"),
                            );
                            import_curl |= quick_action(
                                ui,
                                card,
                                Icon::Terminal,
                                "Import cURL",
                                "Paste a curl command",
                            );
                            import_collection |= quick_action(
                                ui,
                                card,
                                Icon::Download,
                                "Import collection",
                                "Postman v2.1 JSON",
                            );
                        });

                        if !recent.is_empty() {
                            ui.add_space(24.0);
                            kit::caption(ui, "RECENT");
                            ui.add_space(4.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for entry in &recent {
                                if recent_row(ui, width, entry, now) {
                                    open_history = Some(entry.id);
                                }
                            }
                        }

                        ui.add_space(24.0);
                        kit::caption(ui, "SHORTCUTS");
                        ui.add_space(6.0);
                        let list = shortcuts(&cmd);
                        ui.columns(2, |columns| {
                            for (index, (column, chunk)) in
                                columns.iter_mut().zip(list.chunks(4)).enumerate()
                            {
                                egui::Grid::new(("rustman_shortcuts", index))
                                    .num_columns(2)
                                    .spacing([14.0, 8.0])
                                    .show(column, |ui| {
                                        for (keys, what) in chunk {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 3.0;
                                                for key in keys {
                                                    kit::keycap(ui, key);
                                                }
                                            });
                                            ui.label(RichText::new(*what).color(p.muted));
                                            ui.end_row();
                                        }
                                    });
                            }
                        });

                        ui.add_space(22.0);
                        ui.label(
                            RichText::new(format!("Workspace file: {path}"))
                                .small()
                                .color(p.muted),
                        );
                        ui.add_space(16.0);
                    });
                });
            });
        if create {
            self.new_request_shortcut();
        }
        if import_curl {
            self.curl_import.open = true;
        }
        if import_collection {
            self.import_collection();
        }
        if let Some(id) = open_history {
            self.history_open(id);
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
        assert_eq!(list.len(), 8);
    }
}
