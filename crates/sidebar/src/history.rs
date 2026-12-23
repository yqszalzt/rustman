//! History mode of the sidebar: sent requests grouped by age.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, CornerRadius, FontId, Galley, Id, Layout, Modal, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, TextStyle, Ui,
};
use rustman_core::{Folder, HistoryEntry, NodeId};
use rustman_ui_kit::{
    accent_button, caption, danger_button, elided, empty_state, human_duration, human_size, mix,
    muted, paint_method_tag, pal, readable, semibold_font, status_color, title_text, Icon, DANGER,
};

use crate::{
    cancel_button, locate, menu_item, no_match, paint_background, SidebarAction, SidebarState,
};
use crate::{LEFT_PAD, METHOD_COLUMN, RIGHT_PAD};

const HISTORY_ROW_HEIGHT: f32 = 48.0;
const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// A pending confirmation of a destructive history action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HistoryConfirm {
    Restore(NodeId),
    Clear,
}

/// Heading of the group an entry of the given age belongs to.
pub(crate) fn group_label(age_ms: i64) -> &'static str {
    if age_ms < HOUR_MS {
        "Last hour"
    } else if age_ms < DAY_MS {
        "Today"
    } else if age_ms < 2 * DAY_MS {
        "Yesterday"
    } else if age_ms < 7 * DAY_MS {
        "This week"
    } else {
        "Older"
    }
}

/// "just now", "5 min ago", "3 h ago", "2 d ago".
pub(crate) fn relative_time(age_ms: i64) -> String {
    if age_ms < MINUTE_MS {
        "just now".to_owned()
    } else if age_ms < HOUR_MS {
        format!("{} min ago", age_ms / MINUTE_MS)
    } else if age_ms < DAY_MS {
        format!("{} h ago", age_ms / HOUR_MS)
    } else {
        format!("{} d ago", age_ms / DAY_MS)
    }
}

/// Indices of the entries whose name, URL or method contains the filter (case-insensitive).
pub(crate) fn filter_history(entries: &[HistoryEntry], filter: &str) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            needle.is_empty()
                || e.name.to_lowercase().contains(&needle)
                || e.url.to_lowercase().contains(&needle)
                || e.request.method.as_str().to_lowercase().contains(&needle)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The URL without its `scheme://` prefix.
fn strip_scheme(url: &str) -> &str {
    match url.find("://") {
        Some(at) if at <= 10 => &url[at + 3..],
        _ => url,
    }
}

/// Single-line URL with the host emphasised and the path muted, cut with "…" at `max_width`.
fn url_galley(ui: &Ui, url: &str, max_width: f32) -> Arc<Galley> {
    let p = pal(ui);
    let (host, rest) = url.split_at(url.find(['/', '?', '#']).unwrap_or(url.len()));
    let mut job = LayoutJob::default();
    job.append(
        host,
        0.0,
        TextFormat::simple(semibold_font(ui, 13.5), p.strong),
    );
    job.append(
        rest,
        0.0,
        TextFormat::simple(TextStyle::Body.resolve(ui.style()), p.muted),
    );
    job.wrap = TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Draws the history list.
pub(crate) fn show(
    ui: &mut Ui,
    collections: &[Folder],
    history: &[HistoryEntry],
    state: &mut SidebarState,
    now_ms: i64,
    actions: &mut Vec<SidebarAction>,
) {
    if history.is_empty() {
        empty_state(
            ui,
            Icon::Clock,
            "No history yet",
            "Requests you send appear here",
        );
        return;
    }
    let hits = filter_history(history, &state.filter);
    if hits.is_empty() {
        no_match(ui);
        return;
    }
    ScrollArea::vertical()
        .id_salt("sidebar_history")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut last_group = None;
            for &index in &hits {
                let entry = &history[index];
                let age = now_ms.saturating_sub(entry.sent_at_ms).max(0);
                let group = group_label(age);
                if last_group != Some(group) {
                    group_header(ui, group);
                    last_group = Some(group);
                }
                history_row(ui, entry, age, collections, state, actions);
            }
        });
}

fn group_header(ui: &mut Ui, label: &str) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(LEFT_PAD);
        caption(ui, label);
    });
    ui.add_space(2.0);
}

fn history_row(
    ui: &mut Ui,
    entry: &HistoryEntry,
    age_ms: i64,
    collections: &[Folder],
    state: &mut SidebarState,
    actions: &mut Vec<SidebarAction>,
) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, HISTORY_ROW_HEIGHT), Sense::click());
    let painter = ui.painter().with_clip_rect(rect);
    let p = pal(ui);
    paint_background(ui, &painter, rect, &resp, false);

    let x = rect.left() + LEFT_PAD;
    let line1 = rect.top() + 15.0;
    let line2 = rect.top() + 33.0;
    paint_method_tag(ui, &painter, pos2(x, line1), entry.request.method);

    let (status_text, status_tint) = match (entry.status, &entry.error) {
        (Some(code), _) => (code.to_string(), status_color(code)),
        (None, Some(reason)) if matches!(reason.as_str(), "Cancelled" | "Interrupted") => {
            (reason.clone(), p.muted)
        }
        (None, Some(_)) => ("Error".to_owned(), DANGER),
        (None, None) => ("Pending".to_owned(), p.muted),
    };
    let galley = painter.layout_no_wrap(
        status_text,
        FontId::monospace(10.5),
        readable(ui, status_tint),
    );
    let pill_size = galley.size() + vec2(14.0, 4.0);
    let pill_rect = Rect::from_min_size(
        pos2(
            rect.right() - RIGHT_PAD - pill_size.x,
            rect.center().y - pill_size.y / 2.0,
        ),
        pill_size,
    );
    painter.rect(
        pill_rect,
        CornerRadius::same((pill_size.y / 2.0).round().clamp(0.0, 255.0) as u8),
        mix(p.bg, status_tint, 0.16),
        Stroke::new(1.0_f32, mix(p.bg, status_tint, 0.40)),
        StrokeKind::Inside,
    );
    painter.galley(pill_rect.center() - galley.size() / 2.0, galley, p.text);

    let text_x = x + METHOD_COLUMN;
    let url = if entry.url.is_empty() {
        "(no URL)"
    } else {
        strip_scheme(&entry.url)
    };
    let url_galley = url_galley(ui, url, pill_rect.left() - 8.0 - text_x);
    painter.galley(
        pos2(text_x, line1 - url_galley.size().y / 2.0),
        url_galley,
        p.text,
    );

    let mut sub = relative_time(age_ms);
    if let Some(summary) = entry.checks {
        sub.push_str(&format!("  {}/{} passed", summary.passed, summary.total));
    }
    if !entry.name.is_empty() {
        sub.push_str(" · ");
        sub.push_str(&entry.name);
    }
    let sub_galley = elided(
        ui,
        &sub,
        TextStyle::Small.resolve(ui.style()),
        p.muted,
        pill_rect.left() - 8.0 - text_x,
    );
    painter.galley(
        pos2(text_x, line2 - sub_galley.size().y / 2.0),
        sub_galley,
        p.muted,
    );

    if resp.clicked() {
        actions.push(SidebarAction::HistoryOpen(entry.id));
    }
    let resp = resp.on_hover_ui(|ui| {
        ui.label(RichText::new(&entry.url).strong());
        if !entry.name.is_empty() {
            ui.label(format!("Name: {}", entry.name));
        }
        match (entry.status, &entry.error) {
            (Some(code), _) => ui.label(format!("Status: {code}")),
            (None, Some(error)) => ui.label(RichText::new(format!("Error: {error}")).color(DANGER)),
            (None, None) => ui.label("Status: pending"),
        };
        if let Some(summary) = entry.checks {
            ui.label(format!(
                "{} of {} checks passed",
                summary.passed, summary.total
            ));
        }
        ui.label(format!(
            "Time: {} · Size: {}",
            human_duration(entry.elapsed_ms),
            human_size(usize::try_from(entry.size).unwrap_or(usize::MAX))
        ));
    });
    resp.context_menu(|ui| {
        if menu_item(ui, RichText::new("Open")) {
            actions.push(SidebarAction::HistoryOpen(entry.id));
        }
        if menu_item(ui, RichText::new("Save as new request")) {
            actions.push(SidebarAction::HistorySaveAsNew(entry.id));
        }
        let source_exists = entry
            .source
            .is_some_and(|source| locate(collections, source).is_some());
        if source_exists && menu_item(ui, RichText::new("Restore into the original request")) {
            state.history_confirm = Some(HistoryConfirm::Restore(entry.id));
        }
        if menu_item(ui, RichText::new("Copy as cURL")) {
            actions.push(SidebarAction::HistoryCopyCurl(entry.id));
        }
        ui.separator();
        if menu_item(ui, RichText::new("Delete").color(DANGER)) {
            actions.push(SidebarAction::HistoryDelete(entry.id));
        }
    });
}

/// Confirmation modal for "Restore" and "Clear"; draws nothing when none is pending.
pub(crate) fn confirm_modal(
    ui: &mut Ui,
    state: &mut SidebarState,
    count: usize,
    actions: &mut Vec<SidebarAction>,
) {
    let Some(pending) = state.history_confirm else {
        return;
    };
    let (title, text, button) = match pending {
        HistoryConfirm::Restore(_) => (
            "Restore request?",
            "Replace the current request with this version?".to_owned(),
            "Restore",
        ),
        HistoryConfirm::Clear => (
            "Clear history?",
            format!("This removes all {count} saved requests. This cannot be undone."),
            "Clear",
        ),
    };
    let mut confirmed = false;
    let mut cancelled = false;
    let modal = Modal::new(Id::new("rustman_sidebar_history_confirm")).show(ui.ctx(), |ui| {
        ui.set_width(340.0);
        ui.label(title_text(ui, title, 16.0));
        ui.add_space(2.0);
        ui.label(RichText::new(text).color(muted(ui)));
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            confirmed = match pending {
                HistoryConfirm::Restore(_) => accent_button(ui, button).clicked(),
                HistoryConfirm::Clear => danger_button(ui, button).clicked(),
            };
            cancelled = cancel_button(ui).clicked();
        });
    });
    if confirmed {
        actions.push(match pending {
            HistoryConfirm::Restore(id) => SidebarAction::HistoryRestore(id),
            HistoryConfirm::Clear => SidebarAction::HistoryClear,
        });
        state.history_confirm = None;
    } else if cancelled || modal.should_close() {
        state.history_confirm = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::Method;

    const SEC: i64 = 1000;

    #[test]
    fn group_label_boundaries() {
        assert_eq!(group_label(59 * SEC), "Last hour");
        assert_eq!(group_label(60 * SEC), "Last hour");
        assert_eq!(group_label(59 * 60 * SEC), "Last hour");
        assert_eq!(group_label(60 * 60 * SEC), "Today");
        assert_eq!(group_label(23 * 3600 * SEC), "Today");
        assert_eq!(group_label(24 * 3600 * SEC), "Yesterday");
        assert_eq!(group_label(47 * 3600 * SEC), "Yesterday");
        assert_eq!(group_label(48 * 3600 * SEC), "This week");
        assert_eq!(group_label(6 * 86_400 * SEC), "This week");
        assert_eq!(group_label(7 * 86_400 * SEC), "Older");
    }

    #[test]
    fn relative_time_boundaries() {
        assert_eq!(relative_time(0), "just now");
        assert_eq!(relative_time(59 * SEC), "just now");
        assert_eq!(relative_time(60 * SEC), "1 min ago");
        assert_eq!(relative_time(59 * 60 * SEC), "59 min ago");
        assert_eq!(relative_time(60 * 60 * SEC), "1 h ago");
        assert_eq!(relative_time(23 * 3600 * SEC), "23 h ago");
        assert_eq!(relative_time(24 * 3600 * SEC), "1 d ago");
        assert_eq!(relative_time(47 * 3600 * SEC), "1 d ago");
        assert_eq!(relative_time(6 * 86_400 * SEC), "6 d ago");
        assert_eq!(relative_time(7 * 86_400 * SEC), "7 d ago");
    }

    fn entry(name: &str, url: &str, method: Method) -> HistoryEntry {
        let mut e = HistoryEntry {
            name: name.to_owned(),
            url: url.to_owned(),
            ..HistoryEntry::default()
        };
        e.request.method = method;
        e
    }

    #[test]
    fn filter_history_matches_name_url_and_method() {
        let entries = vec![
            entry("Login", "https://api.test/auth", Method::Post),
            entry("List users", "https://api.test/users", Method::Get),
            entry("Remove", "https://api.test/users/1", Method::Delete),
        ];
        assert_eq!(filter_history(&entries, ""), vec![0, 1, 2]);
        assert_eq!(filter_history(&entries, "  "), vec![0, 1, 2]);
        assert_eq!(filter_history(&entries, "LOGIN"), vec![0]);
        assert_eq!(filter_history(&entries, "/users"), vec![1, 2]);
        assert_eq!(filter_history(&entries, "delete"), vec![2]);
        assert_eq!(filter_history(&entries, "zzz"), Vec::<usize>::new());
    }

    #[test]
    fn strip_scheme_removes_prefix_only() {
        assert_eq!(strip_scheme("https://a.test/x"), "a.test/x");
        assert_eq!(strip_scheme("http://a.test"), "a.test");
        assert_eq!(strip_scheme("a.test/x?u=http://b"), "a.test/x?u=http://b");
        assert_eq!(strip_scheme(""), "");
    }
}
