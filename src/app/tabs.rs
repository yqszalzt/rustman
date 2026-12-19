//! The tab strip: scrolls the active tab into view, reorders tabs by dragging, lists every tab
//! in an overflow menu and has a "+" button for a new request.

use egui::text::{LayoutJob, TextFormat};
use egui::{
    pos2, vec2, Align, CornerRadius, CursorIcon, FontId, Frame, Layout, Rect, ScrollArea, Sense,
    Spinner, Stroke, TextStyle, Ui, UiBuilder, Vec2,
};
use rustman_core::NodeId;
use rustman_store::tree;
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

use super::{short_name, App, TAB_STRIP_HEIGHT};

/// Distance from the strip edge in which dragging a tab scrolls the strip.
const EDGE_SCROLL_ZONE: f32 = 36.0;

/// Index at which a tab dropped at pointer position `x` is inserted: the number of tab
/// centres left of the pointer.
pub(super) fn drop_index(centers: &[f32], x: f32) -> usize {
    centers.iter().filter(|c| **c < x).count()
}

/// Moves the item at `from` so that it ends up before the item that is at `insert_at` now
/// (`insert_at == len` appends). Returns false when the order does not change.
pub(super) fn move_tab<T>(tabs: &mut Vec<T>, from: usize, insert_at: usize) -> bool {
    if from >= tabs.len() || insert_at > tabs.len() {
        return false;
    }
    let target = if insert_at > from {
        insert_at - 1
    } else {
        insert_at
    };
    if target == from {
        return false;
    }
    let item = tabs.remove(from);
    tabs.insert(target, item);
    true
}

/// Index of the next (`delta = 1`) or previous (`delta = -1`) tab, wrapping around.
/// Without a current tab the first (or last) one is chosen.
pub(super) fn cycle_index(len: usize, current: Option<usize>, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let Some(current) = current else {
        return Some(if delta >= 0 { 0 } else { len - 1 });
    };
    let len = len as isize;
    Some((current as isize + delta).rem_euclid(len) as usize)
}

/// Tab index for Cmd+1…9: 1–8 pick that tab, 9 always picks the last one.
pub(super) fn shortcut_index(number: usize, len: usize) -> Option<usize> {
    match number {
        0 => None,
        9 => len.checked_sub(1),
        n if n <= len => Some(n - 1),
        _ => None,
    }
}

/// What a tab shows in front of its name.
#[derive(Clone, Copy)]
enum TabLead {
    Method(rustman_core::Method),
    Folder { collection: bool },
}

/// Responses of one tab of the strip.
struct TabResponse {
    tab: egui::Response,
    close: egui::Response,
}

/// One tab: lead, name and a close button (a spinner while the request runs).
fn tab_button(
    ui: &mut Ui,
    lead: TabLead,
    name: &str,
    active: bool,
    loading: bool,
    dragged: bool,
) -> TabResponse {
    const PAD: f32 = 12.0;
    const GAP: f32 = 7.0;
    const CLOSE: f32 = 18.0;
    const FOLDER_ICON: f32 = 14.0;
    let p = kit::pal(ui);
    let name_color = if active { p.strong } else { p.muted };
    let name_galley = ui.painter().layout_no_wrap(
        short_name(name),
        TextStyle::Body.resolve(ui.style()),
        name_color,
    );
    let lead_galley = match lead {
        TabLead::Method(m) => Some(ui.painter().layout_no_wrap(
            kit::method_short(m).to_owned(),
            FontId::monospace(10.5),
            kit::readable(ui, kit::method_color(m)),
        )),
        TabLead::Folder { .. } => None,
    };
    let lead_width = lead_galley.as_ref().map_or(FOLDER_ICON, |g| g.size().x);
    let width = PAD + lead_width + GAP + name_galley.size().x + GAP + CLOSE + 8.0;
    let (rect, tab) =
        ui.allocate_exact_size(vec2(width, TAB_STRIP_HEIGHT), Sense::click_and_drag());
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - 8.0 - CLOSE / 2.0, rect.center().y),
        Vec2::splat(CLOSE),
    );
    let close = ui.interact(close_rect, tab.id.with("close"), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = tab.hovered() || close.hovered();
        let hover = kit::hover_amount(ui, &tab);
        let painter = ui.painter();
        if active {
            painter.rect_filled(rect, CornerRadius::ZERO, p.bg);
            painter.hline(
                rect.x_range(),
                rect.top() + 1.0,
                Stroke::new(2.0, kit::ACCENT),
            );
        } else if dragged {
            painter.rect_filled(rect, CornerRadius::ZERO, p.hover);
        } else {
            painter.rect_filled(
                rect.shrink2(vec2(2.0, 5.0)),
                CornerRadius::same(kit::RADIUS_MD - 1),
                p.hover.gamma_multiply(hover),
            );
        }
        painter.vline(
            rect.right() - 0.5,
            rect.y_range().shrink(10.0),
            Stroke::new(1.0, p.border),
        );
        let name_color = if active {
            name_color
        } else {
            kit::mix(p.muted, p.strong, hover * 0.6)
        };
        let mid = rect.center().y;
        let mut cursor = rect.left() + PAD;
        match (lead, lead_galley) {
            (_, Some(galley)) => {
                painter.galley(pos2(cursor, mid - galley.size().y / 2.0), galley, p.text);
            }
            (TabLead::Folder { collection }, None) => {
                let glyph = if collection {
                    Icon::Collection
                } else {
                    Icon::Folder
                };
                let glyph_rect = Rect::from_center_size(
                    pos2(cursor + FOLDER_ICON / 2.0, mid),
                    Vec2::splat(FOLDER_ICON),
                );
                kit::paint_icon(painter, glyph_rect, glyph, name_color);
            }
            (TabLead::Method(_), None) => {}
        }
        cursor += lead_width + GAP;
        painter.galley_with_override_text_color(
            pos2(cursor, mid - name_galley.size().y / 2.0),
            name_galley,
            name_color,
        );
        if loading {
            Spinner::new()
                .size(12.0)
                .color(kit::ACCENT)
                .paint_at(ui, close_rect.shrink(3.0));
        } else if active || hovered {
            kit::paint_icon_button(ui, close_rect, &close, Icon::Close, 10.0);
        }
    }
    TabResponse {
        tab: tab.on_hover_text(name),
        close: close.on_hover_text("Close tab"),
    }
}

/// The label of a tab in the overflow menu: coloured method, then the name.
fn menu_label(ui: &Ui, lead: TabLead, name: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let color = ui.visuals().text_color();
    match lead {
        TabLead::Method(m) => {
            job.append(
                &format!("{:<5}", kit::method_short(m)),
                0.0,
                TextFormat::simple(
                    FontId::monospace(11.0),
                    kit::readable(ui, kit::method_color(m)),
                ),
            );
        }
        TabLead::Folder { .. } => {
            job.append(
                "      ",
                0.0,
                TextFormat::simple(FontId::monospace(11.0), color),
            );
        }
    }
    job.append(
        &short_name(name),
        6.0,
        TextFormat::simple(TextStyle::Body.resolve(ui.style()), color),
    );
    job
}

impl App {
    pub(super) fn tab_strip(&mut self, ui: &mut Ui) {
        if self.ws.open_tabs.is_empty() {
            return;
        }
        let mut activate = None;
        let mut close = None;
        let mut close_others = None;
        let mut close_all = false;
        let mut new_request = false;
        let mut reorder: Option<(NodeId, NodeId)> = None;
        let mut move_to_end: Option<NodeId> = None;
        let p = kit::pal(ui);
        let scroll_to_active = self.strip_active != self.ws.active_tab;
        let mut drag = self.tab_drag;

        egui::Panel::top("rustman_tab_strip")
            .exact_size(TAB_STRIP_HEIGHT)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.chrome))
            .show_inside(ui, |ui| {
                let strip = ui.max_rect();
                ui.painter().hline(
                    strip.x_range(),
                    strip.bottom() - 0.5,
                    Stroke::new(1.0, p.border),
                );
                let controls = 2.0 * kit::HEIGHT_SM + 14.0;
                let tabs_rect =
                    Rect::from_min_max(strip.min, pos2(strip.right() - controls, strip.bottom()));
                let controls_rect =
                    Rect::from_min_max(pos2(tabs_rect.right(), strip.top()), strip.max);

                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(controls_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(6.0);
                        if kit::icon_button(ui, Icon::Plus, "New request").clicked() {
                            new_request = true;
                        }
                        let all = kit::icon_button(ui, Icon::ChevronDown, "All tabs");
                        egui::Popup::menu(&all).show(|ui| {
                            ui.set_min_width(240.0);
                            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                for &id in &self.ws.open_tabs {
                                    let lead_name = match tree::find(&self.ws.collections, id) {
                                        Some(tree::NodeRef::Request(r)) => {
                                            (TabLead::Method(r.request.method), r.name.as_str())
                                        }
                                        Some(tree::NodeRef::Folder(f)) => {
                                            let collection =
                                                self.ws.collections.iter().any(|c| c.id == id);
                                            (TabLead::Folder { collection }, f.name.as_str())
                                        }
                                        None => continue,
                                    };
                                    let active = self.ws.active_tab == Some(id);
                                    let job = menu_label(ui, lead_name.0, lead_name.1);
                                    if ui.selectable_label(active, job).clicked() {
                                        activate = Some(id);
                                        ui.close();
                                    }
                                }
                            });
                        });
                    },
                );

                ui.scope_builder(UiBuilder::new().max_rect(tabs_rect), |ui| {
                    let mut rects: Vec<(NodeId, Rect)> = Vec::new();
                    let mut dragging_now = false;
                    let mut released = false;
                    ScrollArea::horizontal()
                        .id_salt("rustman_tab_strip")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                for &id in &self.ws.open_tabs {
                                    let (lead, name) = match tree::find(&self.ws.collections, id) {
                                        Some(tree::NodeRef::Request(r)) => {
                                            (TabLead::Method(r.request.method), r.name.as_str())
                                        }
                                        Some(tree::NodeRef::Folder(f)) => {
                                            let collection =
                                                self.ws.collections.iter().any(|c| c.id == id);
                                            (TabLead::Folder { collection }, f.name.as_str())
                                        }
                                        None => continue,
                                    };
                                    let active = self.ws.active_tab == Some(id);
                                    let loading =
                                        self.tabs.get(&id).is_some_and(|t| t.in_flight.is_some());
                                    let being_dragged = drag == Some(id);
                                    let TabResponse { tab, close: x } =
                                        tab_button(ui, lead, name, active, loading, being_dragged);
                                    rects.push((id, tab.rect));
                                    if active && scroll_to_active {
                                        tab.scroll_to_me(Some(Align::Center));
                                    }
                                    if tab.clicked() {
                                        activate = Some(id);
                                    }
                                    if tab.middle_clicked() || x.clicked() {
                                        close = Some(id);
                                    }
                                    if tab.drag_started() {
                                        drag = Some(id);
                                    }
                                    if tab.dragged() {
                                        dragging_now = true;
                                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                                    }
                                    if tab.drag_stopped() {
                                        released = true;
                                    }
                                    tab.context_menu(|ui| {
                                        if ui.button("Close").clicked() {
                                            close = Some(id);
                                            ui.close();
                                        }
                                        if ui.button("Close other tabs").clicked() {
                                            close_others = Some(id);
                                            ui.close();
                                        }
                                        if ui.button("Close all tabs").clicked() {
                                            close_all = true;
                                            ui.close();
                                        }
                                    });
                                }
                            });
                            if dragging_now {
                                if let Some(pointer) = ui.ctx().pointer_interact_pos() {
                                    if pointer.x < tabs_rect.left() + EDGE_SCROLL_ZONE {
                                        ui.scroll_with_delta(vec2(10.0, 0.0));
                                    } else if pointer.x > tabs_rect.right() - EDGE_SCROLL_ZONE {
                                        ui.scroll_with_delta(vec2(-10.0, 0.0));
                                    }
                                    ui.ctx().request_repaint();
                                }
                            }
                        });

                    let Some(dragged) = drag else {
                        return;
                    };
                    if !dragging_now && !released {
                        drag = None;
                        return;
                    }
                    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
                        return;
                    };
                    let centers: Vec<f32> = rects.iter().map(|(_, r)| r.center().x).collect();
                    let slot = drop_index(&centers, pointer.x);
                    if dragging_now {
                        let x = match rects.get(slot) {
                            Some((_, r)) => r.left(),
                            None => rects.last().map_or(strip.left(), |(_, r)| r.right()),
                        };
                        ui.painter().vline(
                            x.clamp(tabs_rect.left() + 1.0, tabs_rect.right() - 1.0),
                            strip.y_range().shrink(6.0),
                            Stroke::new(2.0, kit::ACCENT),
                        );
                    }
                    if released {
                        match rects.get(slot) {
                            Some((before, _)) => reorder = Some((dragged, *before)),
                            None => move_to_end = Some(dragged),
                        }
                        drag = None;
                    }
                });
            });
        self.tab_drag = drag;
        self.strip_active = self.ws.active_tab;

        if let Some((id, before)) = reorder {
            let tabs = &mut self.ws.open_tabs;
            let from = tabs.iter().position(|t| *t == id);
            let to = tabs.iter().position(|t| *t == before);
            if let (Some(from), Some(to)) = (from, to) {
                if move_tab(tabs, from, to) {
                    self.mark_dirty();
                }
            }
        }
        if let Some(id) = move_to_end {
            let tabs = &mut self.ws.open_tabs;
            if let Some(from) = tabs.iter().position(|t| *t == id) {
                let end = tabs.len();
                if move_tab(tabs, from, end) {
                    self.mark_dirty();
                }
            }
        }
        if new_request {
            self.new_request_shortcut();
        }
        if let Some(id) = activate {
            self.open_tab(id);
        }
        if let Some(id) = close {
            self.close_tab(id);
        }
        if let Some(keep) = close_others {
            let others: Vec<NodeId> = self
                .ws
                .open_tabs
                .iter()
                .copied()
                .filter(|t| *t != keep)
                .collect();
            for id in others {
                self.close_tab(id);
            }
            self.open_tab(keep);
        }
        if close_all {
            for id in self.ws.open_tabs.clone() {
                self.close_tab(id);
            }
        }
    }

    /// Activates the tab `delta` places away from the active one (Ctrl+Tab).
    pub(super) fn cycle_tab(&mut self, delta: isize) {
        let tabs = &self.ws.open_tabs;
        let current = self
            .ws
            .active_tab
            .and_then(|a| tabs.iter().position(|t| *t == a));
        if let Some(index) = cycle_index(tabs.len(), current, delta) {
            let id = tabs[index];
            self.open_tab(id);
        }
    }

    /// Activates the N-th tab (Cmd+1…9).
    pub(super) fn select_tab_number(&mut self, number: usize) {
        if let Some(index) = shortcut_index(number, self.ws.open_tabs.len()) {
            let id = self.ws.open_tabs[index];
            self.open_tab(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_index_counts_tabs_left_of_the_pointer() {
        let centers = [50.0, 150.0, 250.0];
        assert_eq!(drop_index(&centers, 10.0), 0);
        assert_eq!(drop_index(&centers, 100.0), 1);
        assert_eq!(drop_index(&centers, 200.0), 2);
        assert_eq!(drop_index(&centers, 999.0), 3);
        assert_eq!(drop_index(&[], 5.0), 0);
    }

    #[test]
    fn move_tab_reorders_in_both_directions() {
        let mut tabs = vec!['a', 'b', 'c', 'd'];
        assert!(move_tab(&mut tabs, 0, 3));
        assert_eq!(tabs, ['b', 'c', 'a', 'd']);
        assert!(move_tab(&mut tabs, 3, 0));
        assert_eq!(tabs, ['d', 'b', 'c', 'a']);
        assert!(move_tab(&mut tabs, 1, 4));
        assert_eq!(tabs, ['d', 'c', 'a', 'b']);
    }

    #[test]
    fn move_tab_ignores_no_ops_and_bad_indexes() {
        let mut tabs = vec![1, 2, 3];
        assert!(!move_tab(&mut tabs, 1, 1));
        assert!(!move_tab(&mut tabs, 1, 2));
        assert!(!move_tab(&mut tabs, 3, 0));
        assert!(!move_tab(&mut tabs, 0, 4));
        assert_eq!(tabs, [1, 2, 3]);
    }

    #[test]
    fn cycle_index_wraps_around() {
        assert_eq!(cycle_index(0, None, 1), None);
        assert_eq!(cycle_index(3, Some(0), 1), Some(1));
        assert_eq!(cycle_index(3, Some(2), 1), Some(0));
        assert_eq!(cycle_index(3, Some(0), -1), Some(2));
        assert_eq!(cycle_index(3, None, 1), Some(0));
        assert_eq!(cycle_index(3, None, -1), Some(2));
    }

    #[test]
    fn number_shortcuts_pick_tabs_and_nine_picks_the_last() {
        assert_eq!(shortcut_index(1, 3), Some(0));
        assert_eq!(shortcut_index(3, 3), Some(2));
        assert_eq!(shortcut_index(4, 3), None);
        assert_eq!(shortcut_index(9, 3), Some(2));
        assert_eq!(shortcut_index(9, 12), Some(11));
        assert_eq!(shortcut_index(9, 0), None);
        assert_eq!(shortcut_index(0, 3), None);
    }
}
