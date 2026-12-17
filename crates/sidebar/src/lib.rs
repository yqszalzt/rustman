//! Collections tree sidebar.

use std::collections::HashSet;

use egui::{
    pos2, vec2, Align, Align2, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modal,
    Painter, Popup, Rect, Response, RichText, ScrollArea, Sense, Sides, Stroke, TextEdit,
    TextStyle, Ui, Vec2,
};
use rustman_core::{Folder, Node, NodeId, RequestItem};
use rustman_ui_kit::{
    accent_button, danger_button, elided, empty_state, ghost_button, icon, icon_button,
    method_color, method_short, muted, paint_icon, pal, readable, small_icon_button, Icon, ACCENT,
    DANGER,
};

const ROW_HEIGHT: f32 = 28.0;
const INDENT: f32 = 14.0;
const LEFT_PAD: f32 = 8.0;
const METHOD_COLUMN: f32 = 40.0;
const FOLDER_NAME_OFFSET: f32 = 38.0;
const RIGHT_PAD: f32 = 8.0;

/// Persistent UI state of the sidebar.
#[derive(Default)]
pub struct SidebarState {
    pub filter: String,
    renaming: Option<(NodeId, String)>,
    rename_focus: bool,
    confirm_delete: Option<(NodeId, String)>,
}

impl SidebarState {
    pub fn start_rename(&mut self, id: NodeId, current_name: &str) {
        self.renaming = Some((id, current_name.to_owned()));
        self.rename_focus = true;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SidebarAction {
    Open(NodeId),
    NewCollection,
    Import,
    NewFolder(NodeId),
    NewRequest(NodeId),
    Rename(NodeId, String),
    Duplicate(NodeId),
    Delete(NodeId),
    SetExpanded(NodeId, bool),
    Move(NodeId, i32),
    Export(NodeId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Collection,
    Folder,
    Request,
}

/// Draws the sidebar and returns the actions chosen this frame.
pub fn show(
    ui: &mut Ui,
    collections: &[Folder],
    state: &mut SidebarState,
    active: Option<NodeId>,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();

    Sides::new().show(
        ui,
        |ui| {
            ui.add_space(2.0);
            ui.label(RichText::new("Collections").strong());
        },
        |ui| {
            let button = icon_button(ui, Icon::Plus, "New collection or import");
            Popup::menu(&button).show(|ui| {
                if menu_item(ui, RichText::new("New collection")) {
                    actions.push(SidebarAction::NewCollection);
                }
                if menu_item(ui, RichText::new("Import Postman collection…")) {
                    actions.push(SidebarAction::Import);
                }
            });
        },
    );

    search_field(ui, &mut state.filter);
    ui.add_space(2.0);

    if collections.is_empty() {
        empty_state(
            ui,
            Icon::Inbox,
            "No collections yet",
            "Create one or import from Postman",
        );
        ui.vertical_centered(|ui| {
            if accent_button(ui, "New collection").clicked() {
                actions.push(SidebarAction::NewCollection);
            }
            if ghost_button(ui, "Import").clicked() {
                actions.push(SidebarAction::Import);
            }
        });
    } else {
        let visible = filter_visible(collections, &state.filter);
        let mut tree = TreeCtx {
            state: &mut *state,
            active,
            visible: visible.as_ref(),
            actions: &mut actions,
        };
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if visible.as_ref().is_some_and(|set| set.is_empty()) {
                    ui.add_space(10.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No requests match").color(muted(ui)));
                    });
                }
                for col in collections {
                    tree.folder_node(ui, col, 0, RowKind::Collection);
                }
            });
    }

    delete_modal(ui, state, &mut actions);
    actions
}

/// Search box: magnifier, frameless text field and a clear button while there is text.
fn search_field(ui: &mut Ui, filter: &mut String) {
    let p = pal(ui);
    let id = Id::new("rustman_sidebar_search");
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, p.border_strong)
    };
    Frame::new()
        .fill(p.input)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 1))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icon(ui, Icon::Search, 14.0, p.muted);
                let clear = !filter.is_empty();
                let width = ui.available_width() - if clear { 28.0 } else { 0.0 };
                ui.add(
                    TextEdit::singleline(filter)
                        .id(id)
                        .hint_text("Search requests")
                        .frame(Frame::new().inner_margin(Margin::symmetric(0, 5)))
                        .desired_width(width),
                );
                if clear && small_icon_button(ui, Icon::Close, "Clear search").clicked() {
                    filter.clear();
                }
            });
        });
}

/// Ids of every node that matches the filter, or `None` when the filter is blank.
/// A request matches by name or URL; a folder matches by name, and then all its
/// descendants match too. Ancestors of matching nodes are included.
pub fn filter_visible(collections: &[Folder], filter: &str) -> Option<HashSet<NodeId>> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let mut visible = HashSet::new();
    for col in collections {
        walk_folder(col, &needle, false, &mut visible);
    }
    Some(visible)
}

fn walk_folder(folder: &Folder, needle: &str, force: bool, out: &mut HashSet<NodeId>) -> bool {
    let force = force || folder.name.to_lowercase().contains(needle);
    let mut visible = force;
    for node in &folder.items {
        let child = match node {
            Node::Folder(f) => walk_folder(f, needle, force, out),
            Node::Request(r) => {
                let hit = force
                    || r.name.to_lowercase().contains(needle)
                    || r.request.url.to_lowercase().contains(needle);
                if hit {
                    out.insert(r.id);
                }
                hit
            }
        };
        visible |= child;
    }
    if visible {
        out.insert(folder.id);
    }
    visible
}

struct TreeCtx<'a> {
    state: &'a mut SidebarState,
    active: Option<NodeId>,
    visible: Option<&'a HashSet<NodeId>>,
    actions: &'a mut Vec<SidebarAction>,
}

impl TreeCtx<'_> {
    fn is_visible(&self, id: NodeId) -> bool {
        self.visible.is_none_or(|set| set.contains(&id))
    }

    fn is_renaming(&self, id: NodeId) -> bool {
        matches!(&self.state.renaming, Some((rid, _)) if *rid == id)
    }

    fn folder_node(&mut self, ui: &mut Ui, folder: &Folder, depth: usize, kind: RowKind) {
        if !self.is_visible(folder.id) {
            return;
        }
        let expanded = self.visible.is_some() || folder.expanded;
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        let p = pal(ui);
        paint_background(ui, &painter, rect, &resp, false);
        paint_guides(ui, &painter, rect, depth);

        let x = rect.left() + LEFT_PAD + depth as f32 * INDENT;
        let mid = rect.center().y;
        let chevron = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let chevron_rect = Rect::from_center_size(pos2(x + 6.0, mid), Vec2::splat(12.0));
        paint_icon(&painter, chevron_rect, chevron, p.muted);

        let (glyph, glyph_color) = match kind {
            RowKind::Collection => (Icon::Collection, p.text),
            _ if expanded => (Icon::FolderOpen, p.muted),
            _ => (Icon::Folder, p.muted),
        };
        let glyph_rect = Rect::from_center_size(pos2(x + 24.0, mid), Vec2::splat(15.0));
        paint_icon(&painter, glyph_rect, glyph, glyph_color);

        let name_x = x + FOLDER_NAME_OFFSET;
        let name_rect = Rect::from_min_max(
            pos2(name_x - 6.0, rect.top() + 2.0),
            pos2(rect.right() - 4.0, rect.bottom() - 2.0),
        );
        if self.is_renaming(folder.id) {
            self.rename_field(ui, name_rect, folder.id);
        } else {
            let name_color = if kind == RowKind::Collection {
                p.strong
            } else {
                p.text
            };
            paint_name(ui, &painter, rect, name_x, &folder.name, name_color);
        }

        if resp.double_clicked() {
            self.actions.push(SidebarAction::Open(folder.id));
        } else if resp.clicked() {
            self.actions
                .push(SidebarAction::SetExpanded(folder.id, !folder.expanded));
        }
        resp.context_menu(|ui| self.row_menu(ui, folder.id, &folder.name, kind));

        if expanded {
            for node in &folder.items {
                match node {
                    Node::Folder(child) => self.folder_node(ui, child, depth + 1, RowKind::Folder),
                    Node::Request(req) => self.request_node(ui, req, depth + 1),
                }
            }
        }
    }

    fn request_node(&mut self, ui: &mut Ui, req: &RequestItem, depth: usize) {
        if !self.is_visible(req.id) {
            return;
        }
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        let p = pal(ui);
        let is_active = self.active == Some(req.id);
        paint_background(ui, &painter, rect, &resp, is_active);
        paint_guides(ui, &painter, rect, depth);

        let x = rect.left() + LEFT_PAD + depth as f32 * INDENT;
        let mid = rect.center().y;
        let method = req.request.method;
        painter.text(
            pos2(x + 1.0, mid),
            Align2::LEFT_CENTER,
            method_short(method),
            FontId::monospace(10.5),
            readable(ui, method_color(method)),
        );

        let name_x = x + METHOD_COLUMN;
        let name_rect = Rect::from_min_max(
            pos2(name_x - 6.0, rect.top() + 2.0),
            pos2(rect.right() - 4.0, rect.bottom() - 2.0),
        );
        if self.is_renaming(req.id) {
            self.rename_field(ui, name_rect, req.id);
        } else {
            let name_color = if is_active { p.strong } else { p.text };
            paint_name(ui, &painter, rect, name_x, &req.name, name_color);
        }

        if resp.clicked() {
            self.actions.push(SidebarAction::Open(req.id));
        }
        let resp = if req.request.url.is_empty() {
            resp
        } else {
            resp.on_hover_text(req.request.url.as_str())
        };
        resp.context_menu(|ui| self.row_menu(ui, req.id, &req.name, RowKind::Request));
    }

    /// Inline rename editor. Enter or focus loss commits a non-blank name, Escape cancels.
    fn rename_field(&mut self, ui: &mut Ui, rect: Rect, id: NodeId) {
        let Some((_, text)) = self.state.renaming.as_mut() else {
            return;
        };
        let edit = TextEdit::singleline(text)
            .id(Id::new(("rustman_sidebar_rename", id)))
            .margin(Margin::symmetric(6, 3));
        let resp = ui.put(rect, edit);
        if std::mem::take(&mut self.state.rename_focus) {
            resp.request_focus();
        }
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if !escape && !resp.lost_focus() {
            return;
        }
        let Some((_, text)) = self.state.renaming.take() else {
            return;
        };
        if !escape && !text.trim().is_empty() {
            self.actions.push(SidebarAction::Rename(id, text));
        }
    }

    fn row_menu(&mut self, ui: &mut Ui, id: NodeId, name: &str, kind: RowKind) {
        match kind {
            RowKind::Collection | RowKind::Folder => {
                if menu_item(ui, RichText::new("New request")) {
                    self.actions.push(SidebarAction::NewRequest(id));
                }
                if menu_item(ui, RichText::new("New folder")) {
                    self.actions.push(SidebarAction::NewFolder(id));
                }
                let open_label = if kind == RowKind::Collection {
                    "Edit auth & variables"
                } else {
                    "Edit auth"
                };
                if menu_item(ui, RichText::new(open_label)) {
                    self.actions.push(SidebarAction::Open(id));
                }
            }
            RowKind::Request => {
                if menu_item(ui, RichText::new("Open")) {
                    self.actions.push(SidebarAction::Open(id));
                }
            }
        }
        if menu_item(ui, RichText::new("Rename")) {
            self.state.start_rename(id, name);
        }
        if menu_item(ui, RichText::new("Duplicate")) {
            self.actions.push(SidebarAction::Duplicate(id));
        }
        if kind == RowKind::Collection && menu_item(ui, RichText::new("Export…")) {
            self.actions.push(SidebarAction::Export(id));
        }
        if menu_item(ui, RichText::new("Move up")) {
            self.actions.push(SidebarAction::Move(id, -1));
        }
        if menu_item(ui, RichText::new("Move down")) {
            self.actions.push(SidebarAction::Move(id, 1));
        }
        ui.separator();
        if menu_item(ui, RichText::new("Delete").color(DANGER)) {
            self.state.confirm_delete = Some((id, name.to_owned()));
        }
    }
}

fn paint_background(ui: &Ui, painter: &Painter, rect: Rect, resp: &Response, active: bool) {
    let p = pal(ui);
    let radius = CornerRadius::same(6);
    if active {
        painter.rect_filled(rect, radius, p.selected);
        let bar = Rect::from_min_size(
            rect.left_top() + vec2(0.0, 5.0),
            vec2(3.0, rect.height() - 10.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, p.hover);
    }
}

/// Thin vertical lines that connect a row to each of its ancestors.
fn paint_guides(ui: &Ui, painter: &Painter, rect: Rect, depth: usize) {
    let stroke = Stroke::new(1.0, pal(ui).border);
    for level in 0..depth {
        let x = rect.left() + LEFT_PAD + level as f32 * INDENT + 6.0;
        painter.vline(x, rect.y_range(), stroke);
    }
}

/// Row name, cut with "…" at the right edge of the row.
fn paint_name(ui: &Ui, painter: &Painter, rect: Rect, x: f32, name: &str, color: egui::Color32) {
    let font = TextStyle::Body.resolve(ui.style());
    let galley = elided(ui, name, font, color, rect.right() - RIGHT_PAD - x);
    let pos = pos2(x, rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley, color);
}

/// A context menu entry; closes the menu when clicked.
fn menu_item(ui: &mut Ui, text: RichText) -> bool {
    let clicked = ui.button(text).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn delete_modal(ui: &mut Ui, state: &mut SidebarState, actions: &mut Vec<SidebarAction>) {
    let Some((id, name)) = state.confirm_delete.clone() else {
        return;
    };
    let mut confirmed = false;
    let mut cancelled = false;
    let modal = Modal::new(Id::new("rustman_sidebar_delete")).show(ui.ctx(), |ui| {
        ui.set_width(340.0);
        ui.label(
            RichText::new(format!("Delete “{name}”?"))
                .strong()
                .size(16.0),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("This also deletes everything inside it. This cannot be undone.")
                .color(muted(ui)),
        );
        ui.add_space(10.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            confirmed = danger_button(ui, "Delete").clicked();
            cancelled = ui.button("Cancel").clicked();
        });
    });
    if confirmed {
        actions.push(SidebarAction::Delete(id));
        state.confirm_delete = None;
    } else if cancelled || modal.should_close() {
        state.confirm_delete = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(name: &str, url: &str) -> RequestItem {
        let mut r = RequestItem::new(name);
        r.request.url = url.to_owned();
        r
    }

    fn three_level_tree() -> (Vec<Folder>, NodeId) {
        let deep = request("Deep", "https://h/deep");
        let deep_id = deep.id;
        let mut inner = Folder::new_folder("Inner");
        inner.items.push(Node::Request(deep));
        let mut outer = Folder::new_folder("Outer");
        outer.items.push(Node::Folder(inner));
        let mut col = Folder::new_collection("Collection");
        col.items.push(Node::Folder(outer));
        col.items
            .push(Node::Request(request("Top", "https://h/top")));
        (vec![col], deep_id)
    }

    #[test]
    fn blank_filter_is_none() {
        let cols = vec![Folder::new_collection("C")];
        assert_eq!(filter_visible(&cols, ""), None);
        assert_eq!(filter_visible(&cols, "   "), None);
    }

    #[test]
    fn filter_keeps_matching_request_and_its_ancestors() {
        let users = request("Get users", "https://h/a");
        let login = request("Login", "https://h/login");
        let users_id = users.id;
        let login_id = login.id;
        let mut folder = Folder::new_folder("F");
        folder.items.push(Node::Request(users));
        folder.items.push(Node::Request(login));
        let folder_id = folder.id;
        let mut col = Folder::new_collection("C");
        col.items.push(Node::Folder(folder));
        let col_id = col.id;
        let cols = vec![col];

        let visible = filter_visible(&cols, "USERS").unwrap();
        assert!(visible.contains(&users_id));
        assert!(visible.contains(&folder_id));
        assert!(visible.contains(&col_id));
        assert!(!visible.contains(&login_id));
    }

    #[test]
    fn filter_matches_url_substring() {
        let orders = request("Orders", "https://h/v1/orders");
        let other = request("Other", "https://h/v2/items");
        let orders_id = orders.id;
        let other_id = other.id;
        let mut col = Folder::new_collection("C");
        col.items.push(Node::Request(orders));
        col.items.push(Node::Request(other));
        let cols = vec![col];

        let visible = filter_visible(&cols, "/v1/orders").unwrap();
        assert!(visible.contains(&orders_id));
        assert!(!visible.contains(&other_id));
    }

    #[test]
    fn folder_name_match_shows_all_descendants() {
        let a = request("A", "https://h/a");
        let b = request("B", "https://h/b");
        let other = request("Other", "https://h/other");
        let (a_id, b_id, other_id) = (a.id, b.id, other.id);
        let mut sub = Folder::new_folder("Sub");
        sub.items.push(Node::Request(b));
        let sub_id = sub.id;
        let mut orders = Folder::new_folder("Orders");
        orders.items.push(Node::Request(a));
        orders.items.push(Node::Folder(sub));
        let orders_id = orders.id;
        let mut col = Folder::new_collection("C");
        col.items.push(Node::Folder(orders));
        col.items.push(Node::Request(other));
        let cols = vec![col];

        let visible = filter_visible(&cols, "Orders").unwrap();
        assert!(visible.contains(&orders_id));
        assert!(visible.contains(&a_id));
        assert!(visible.contains(&sub_id));
        assert!(visible.contains(&b_id));
        assert!(!visible.contains(&other_id));
    }

    #[test]
    fn no_match_gives_empty_set() {
        let mut col = Folder::new_collection("C");
        col.items
            .push(Node::Request(request("Login", "https://h/login")));
        let cols = vec![col];
        assert_eq!(filter_visible(&cols, "zzz"), Some(HashSet::new()));
    }

    #[test]
    fn headless_smoke_renders_tree_without_actions() {
        let ctx = egui::Context::default();
        let (cols, deep_id) = three_level_tree();
        let mut state = SidebarState::default();
        let mut actions = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                actions = show(ui, &cols, &mut state, Some(deep_id));
            });
        }
        assert!(actions.is_empty());
    }

    #[test]
    fn headless_smoke_inline_rename_and_empty_tree() {
        let ctx = egui::Context::default();
        let (cols, deep_id) = three_level_tree();
        let mut state = SidebarState::default();
        state.start_rename(deep_id, "Deep");
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &cols, &mut state, Some(deep_id));
            });
        }

        let empty: Vec<Folder> = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &empty, &mut state, None);
            });
        }
    }
}
