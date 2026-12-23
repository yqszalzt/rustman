//! Collections tree sidebar.

use std::collections::HashSet;

use egui::epaint::Shadow;
use egui::{
    pos2, vec2, Align, Button, Color32, CornerRadius, CursorIcon, DragAndDrop, FontId, Frame, Id,
    Key, LayerId, Layout, Margin, Modal, Order, Painter, Popup, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, Vec2,
};
use rustman_core::{Folder, HistoryEntry, Node, NodeId, RequestItem};
use rustman_ui_kit::{
    accent_button, danger_button, elided, empty_state, ghost_button, hover_amount, icon,
    icon_button, mix, muted, paint_icon, paint_method_tag, pal, segmented_full, semibold_font,
    small_icon_button, title_text, Icon, ACCENT, DANGER, HEIGHT_MD, METHOD_TAG_WIDTH, RADIUS_MD,
    RADIUS_SM,
};

mod history;

const ROW_HEIGHT: f32 = 33.0;
const INDENT: f32 = 14.0;
const LEFT_PAD: f32 = 8.0;
const METHOD_COLUMN: f32 = METHOD_TAG_WIDTH + 9.0;
const FOLDER_NAME_OFFSET: f32 = 38.0;
const RIGHT_PAD: f32 = 8.0;

/// What the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Collections,
    History,
}

/// Persistent UI state of the sidebar.
#[derive(Default)]
pub struct SidebarState {
    pub filter: String,
    mode: Mode,
    renaming: Option<(NodeId, String)>,
    rename_focus: bool,
    confirm_delete: Option<(NodeId, String)>,
    history_confirm: Option<history::HistoryConfirm>,
}

impl SidebarState {
    /// Switches between the collection tree and the history list.
    #[doc(hidden)]
    pub fn show_history(&mut self, history: bool) {
        self.mode = if history {
            Mode::History
        } else {
            Mode::Collections
        };
    }

    pub fn confirm_clear_history(&mut self) {
        self.mode = Mode::History;
        self.history_confirm = Some(history::HistoryConfirm::Clear);
    }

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
    ImportCurl,
    /// Drag and drop: move `id` into `parent` (None = top level) at slot `index`,
    /// counted before the removal.
    MoveTo {
        id: NodeId,
        parent: Option<NodeId>,
        index: usize,
    },
    HistoryOpen(NodeId),
    HistorySaveAsNew(NodeId),
    HistoryRestore(NodeId),
    HistoryCopyCurl(NodeId),
    HistoryDelete(NodeId),
    HistoryClear,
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
    history: &[HistoryEntry],
    state: &mut SidebarState,
    active: Option<NodeId>,
    now_ms: i64,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();

    let icons = ui.available_width() >= 224.0;
    segmented_full(
        ui,
        &mut state.mode,
        &[
            (
                Mode::Collections,
                icons.then_some(Icon::Collection),
                "Collections",
            ),
            (Mode::History, icons.then_some(Icon::Clock), "History"),
        ],
    );
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let collections_mode = state.mode == Mode::Collections;
        let has_action = collections_mode || !history.is_empty();
        let width = ui.available_width() - if has_action { 34.0 } else { 0.0 };
        ui.allocate_ui(vec2(width, 34.0), |ui| {
            search_field(ui, &mut state.filter, collections_mode);
        });
        if collections_mode {
            let button = icon_button(ui, Icon::Plus, "New collection or import");
            Popup::menu(&button).show(|ui| {
                if menu_item(ui, RichText::new("New collection")) {
                    actions.push(SidebarAction::NewCollection);
                }
                if menu_item(ui, RichText::new("Import Postman collection…")) {
                    actions.push(SidebarAction::Import);
                }
                if menu_item(ui, RichText::new("Import cURL…")) {
                    actions.push(SidebarAction::ImportCurl);
                }
            });
        } else if has_action && icon_button(ui, Icon::Trash, "Clear history").clicked() {
            state.confirm_clear_history();
        }
    });
    ui.add_space(3.0);

    match state.mode {
        Mode::History => {
            history::show(ui, collections, history, state, now_ms, &mut actions);
        }
        Mode::Collections if collections.is_empty() => {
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
        }
        Mode::Collections => {
            let visible = filter_visible(collections, &state.filter);
            let dragging = DragAndDrop::payload::<NodeId>(ui.ctx()).map(|id| *id);
            let mut tree = TreeCtx {
                state: &mut *state,
                collections,
                active,
                visible: visible.as_ref(),
                dragging,
                actions: &mut actions,
            };
            ScrollArea::vertical()
                .id_salt("sidebar_tree")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if visible.as_ref().is_some_and(|set| set.is_empty()) {
                        no_match(ui);
                    }
                    for col in collections {
                        tree.folder_node(ui, col, 0, RowKind::Collection);
                    }
                });
            if let Some(name) = dragging.and_then(|id| name_of(collections, id)) {
                paint_drag_ghost(ui, &name);
            }
        }
    }

    delete_modal(ui, state, &mut actions);
    history::confirm_modal(ui, state, history.len(), &mut actions);
    actions
}

/// Small label that follows the pointer while a row is dragged.
fn paint_drag_ghost(ui: &Ui, name: &str) {
    let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    let p = pal(ui);
    let painter = ui.ctx().layer_painter(LayerId::new(
        Order::Tooltip,
        Id::new("rustman_sidebar_ghost"),
    ));
    let galley = elided(ui, name, semibold_font(ui, 13.0), p.strong, 240.0);
    let rect = Rect::from_min_size(pos + vec2(14.0, 14.0), galley.size() + vec2(24.0, 10.0));
    painter.add(
        Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(if ui.visuals().dark_mode { 110 } else { 40 }),
        }
        .as_shape(rect, CornerRadius::same(RADIUS_MD)),
    );
    painter.rect(
        rect,
        CornerRadius::same(RADIUS_MD),
        p.window,
        Stroke::new(1.0_f32, ACCENT),
        StrokeKind::Inside,
    );
    painter.circle_filled(rect.left_center() + vec2(9.0, 0.0), 3.0, ACCENT);
    painter.galley(rect.min + vec2(18.0, 5.0), galley, p.strong);
}

/// Search box: magnifier, frameless text field and a clear button while there is text.
fn search_field(ui: &mut Ui, filter: &mut String, collections: bool) {
    let p = pal(ui);
    let id = Id::new("rustman_sidebar_search");
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused {
        Stroke::new(1.0_f32, ACCENT)
    } else {
        Stroke::new(1.0_f32, p.border_strong)
    };
    Frame::new()
        .fill(p.input)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(9, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icon(ui, Icon::Search, 14.0, p.muted);
                let clear = !filter.is_empty();
                let width = ui.available_width() - if clear { 28.0 } else { 0.0 };
                ui.add(
                    TextEdit::singleline(filter)
                        .id(id)
                        .hint_text(if collections {
                            "Filter requests"
                        } else {
                            "Filter history"
                        })
                        .frame(Frame::new().inner_margin(Margin::symmetric(0, 5)))
                        .desired_width(width),
                );
                if clear && small_icon_button(ui, Icon::Close, "Clear search").clicked() {
                    filter.clear();
                }
            });
        });
}

/// Empty result of a search.
pub(crate) fn no_match(ui: &mut Ui) {
    empty_state(
        ui,
        Icon::Search,
        "No requests match",
        "Try a different search",
    );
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
    collections: &'a [Folder],
    active: Option<NodeId>,
    visible: Option<&'a HashSet<NodeId>>,
    /// Node being dragged right now.
    dragging: Option<NodeId>,
    actions: &'a mut Vec<SidebarAction>,
}

impl TreeCtx<'_> {
    fn is_visible(&self, id: NodeId) -> bool {
        self.visible.is_none_or(|set| set.contains(&id))
    }

    fn is_renaming(&self, id: NodeId) -> bool {
        matches!(&self.state.renaming, Some((rid, _)) if *rid == id)
    }

    /// Rows are draggable unless their name is being edited.
    fn row_sense(&self, id: NodeId) -> Sense {
        if self.is_renaming(id) {
            Sense::click()
        } else {
            Sense::click_and_drag()
        }
    }

    /// Starts a drag from this row, and while something is dragged over it shows the
    /// drop indicator and emits `MoveTo` on release.
    fn drag_and_drop(
        &mut self,
        ui: &Ui,
        rect: Rect,
        resp: &Response,
        id: NodeId,
        kind: RowKind,
        depth: usize,
    ) {
        if !self.is_renaming(id) {
            resp.dnd_set_drag_payload(id);
        }
        let Some(dragged) = self.dragging else {
            return;
        };
        if !resp.contains_pointer() {
            return;
        }
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let zone = zone_at(
            (pos.y - rect.top()) / rect.height(),
            kind != RowKind::Request,
        );
        let Some((parent, index)) = drop_target(self.collections, dragged, id, zone) else {
            return;
        };
        let mut indent = rect.left() + LEFT_PAD + depth as f32 * INDENT;
        if zone == Zone::After && parent == Some(id) {
            // The node becomes the first child: draw the line one level deeper.
            indent += INDENT;
        }
        paint_drop_indicator(ui, rect, zone, indent);
        if resp.dnd_release_payload::<NodeId>().is_some() {
            self.actions.push(SidebarAction::MoveTo {
                id: dragged,
                parent,
                index,
            });
        }
    }

    fn folder_node(&mut self, ui: &mut Ui, folder: &Folder, depth: usize, kind: RowKind) {
        if !self.is_visible(folder.id) {
            return;
        }
        let expanded = self.visible.is_some() || folder.expanded;
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(vec2(width, ROW_HEIGHT), self.row_sense(folder.id));
        let painter = ui.painter().with_clip_rect(rect);
        let p = pal(ui);
        paint_background(ui, &painter, rect, &resp, self.active == Some(folder.id));
        paint_guides(ui, &painter, rect, depth);
        self.drag_and_drop(ui, rect, &resp, folder.id, kind, depth);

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
            RowKind::Collection => (Icon::Collection, p.accent_text),
            _ if expanded => (Icon::FolderOpen, p.muted),
            _ => (Icon::Folder, p.muted),
        };
        let glyph_rect = Rect::from_center_size(pos2(x + 24.0, mid), Vec2::splat(16.0));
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
            let font = if kind == RowKind::Collection {
                semibold_font(ui, 14.0)
            } else {
                TextStyle::Body.resolve(ui.style())
            };
            let mut label = rect;
            if kind == RowKind::Collection && rect.right() - name_x > 105.0 {
                let count = match folder.items.len() {
                    1 => "1 item".to_owned(),
                    count => format!("{count} items"),
                };
                let galley = painter.layout_no_wrap(count, FontId::monospace(11.), p.muted);
                label.max.x -= galley.size().x + 10.;
                painter.galley(
                    pos2(label.right() + 2., mid - galley.size().y / 2.),
                    galley,
                    p.muted,
                );
            }
            paint_name(ui, &painter, label, name_x, &folder.name, name_color, font);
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
        let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), self.row_sense(req.id));
        let painter = ui.painter().with_clip_rect(rect);
        let p = pal(ui);
        let is_active = self.active == Some(req.id);
        paint_background(ui, &painter, rect, &resp, is_active);
        paint_guides(ui, &painter, rect, depth);
        self.drag_and_drop(ui, rect, &resp, req.id, RowKind::Request, depth);

        let x = rect.left() + LEFT_PAD + depth as f32 * INDENT;
        let mid = rect.center().y;
        paint_method_tag(ui, &painter, pos2(x, mid), req.request.method);

        let name_x = x + METHOD_COLUMN;
        let name_rect = Rect::from_min_max(
            pos2(name_x - 6.0, rect.top() + 2.0),
            pos2(rect.right() - 4.0, rect.bottom() - 2.0),
        );
        if self.is_renaming(req.id) {
            self.rename_field(ui, name_rect, req.id);
        } else {
            let name_color = if is_active { p.strong } else { p.text };
            let font = if is_active {
                semibold_font(ui, 14.0)
            } else {
                TextStyle::Body.resolve(ui.style())
            };
            paint_name(ui, &painter, rect, name_x, &req.name, name_color, font);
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

/// Where in a hovered row a dragged node would be dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zone {
    Before,
    Into,
    After,
}

/// Drop zone for a pointer at `frac` (0 = top, 1 = bottom) of a row. Rows that cannot
/// contain children are split in two halves.
fn zone_at(frac: f32, can_nest: bool) -> Zone {
    if can_nest {
        if frac < 0.25 {
            Zone::Before
        } else if frac > 0.75 {
            Zone::After
        } else {
            Zone::Into
        }
    } else if frac < 0.5 {
        Zone::Before
    } else {
        Zone::After
    }
}

/// Position of a node in the tree.
struct Located {
    /// None for a top-level collection.
    parent: Option<NodeId>,
    index: usize,
    is_folder: bool,
}

fn locate(collections: &[Folder], id: NodeId) -> Option<Located> {
    if let Some(index) = collections.iter().position(|c| c.id == id) {
        return Some(Located {
            parent: None,
            index,
            is_folder: true,
        });
    }
    collections.iter().find_map(|c| locate_in(c, id))
}

fn locate_in(folder: &Folder, id: NodeId) -> Option<Located> {
    if let Some(index) = folder.items.iter().position(|n| n.id() == id) {
        return Some(Located {
            parent: Some(folder.id),
            index,
            is_folder: matches!(folder.items[index], Node::Folder(_)),
        });
    }
    folder.items.iter().find_map(|n| match n {
        Node::Folder(f) => locate_in(f, id),
        Node::Request(_) => None,
    })
}

fn folder_by_id(folder: &Folder, id: NodeId) -> Option<&Folder> {
    if folder.id == id {
        return Some(folder);
    }
    folder.items.iter().find_map(|n| match n {
        Node::Folder(f) => folder_by_id(f, id),
        Node::Request(_) => None,
    })
}

/// True when `id` is somewhere below `folder`.
fn contains_id(folder: &Folder, id: NodeId) -> bool {
    folder.items.iter().any(|n| {
        n.id() == id
            || match n {
                Node::Folder(f) => contains_id(f, id),
                Node::Request(_) => false,
            }
    })
}

fn name_of(collections: &[Folder], id: NodeId) -> Option<String> {
    fn walk(folder: &Folder, id: NodeId) -> Option<String> {
        if folder.id == id {
            return Some(folder.name.clone());
        }
        folder.items.iter().find_map(|n| match n {
            Node::Folder(f) => walk(f, id),
            Node::Request(r) => (r.id == id).then(|| r.name.clone()),
        })
    }
    collections.iter().find_map(|c| walk(c, id))
}

/// Resolves a drop of `dragged` on the row `hovered` to `(parent, index)` for
/// `SidebarAction::MoveTo`; the index counts before the removal. None when the drop
/// is not allowed or would not change the position. The lower part of an expanded,
/// non-empty folder row means "first child".
pub(crate) fn drop_target(
    collections: &[Folder],
    dragged: NodeId,
    hovered: NodeId,
    zone: Zone,
) -> Option<(Option<NodeId>, usize)> {
    if dragged == hovered {
        return None;
    }
    let from = locate(collections, dragged)?;
    let (parent, index) = resolve_drop(collections, dragged, hovered, zone, &from)?;
    let unchanged = parent == from.parent && (index == from.index || index == from.index + 1);
    (!unchanged).then_some((parent, index))
}

fn resolve_drop(
    collections: &[Folder],
    dragged: NodeId,
    hovered: NodeId,
    zone: Zone,
    from: &Located,
) -> Option<(Option<NodeId>, usize)> {
    let over = locate(collections, hovered)?;
    if from.parent.is_none() {
        // Collections are only reordered among collections.
        if over.parent.is_some() {
            return None;
        }
        return match zone {
            Zone::Before => Some((None, over.index)),
            Zone::After => Some((None, over.index + 1)),
            Zone::Into => None,
        };
    }
    let dragged_folder = collections.iter().find_map(|c| folder_by_id(c, dragged));
    if dragged_folder.is_some_and(|f| contains_id(f, hovered)) {
        return None;
    }
    let target = collections.iter().find_map(|c| folder_by_id(c, hovered));
    match zone {
        Zone::Into => {
            if !over.is_folder {
                return None;
            }
            Some((Some(hovered), target?.items.len()))
        }
        Zone::Before => Some((Some(over.parent?), over.index)),
        Zone::After => {
            if target.is_some_and(|f| f.expanded && !f.items.is_empty()) {
                Some((Some(hovered), 0))
            } else {
                Some((Some(over.parent?), over.index + 1))
            }
        }
    }
}

/// Insertion line between rows, or an outline around the folder that would take the node.
fn paint_drop_indicator(ui: &Ui, rect: Rect, zone: Zone, indent: f32) {
    let painter = ui.painter();
    let radius = CornerRadius::same(RADIUS_SM + 1);
    match zone {
        Zone::Into => {
            painter.rect_filled(rect, radius, mix(pal(ui).bg, ACCENT, 0.14));
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.5_f32, ACCENT),
                StrokeKind::Inside,
            );
        }
        Zone::Before | Zone::After => {
            let y = if zone == Zone::Before {
                rect.top() + 1.0
            } else {
                rect.bottom() - 1.0
            };
            painter.hline(indent..=rect.right() - 4.0, y, Stroke::new(2.0_f32, ACCENT));
            painter.circle_filled(pos2(indent, y), 3.0, ACCENT);
        }
    }
}

fn paint_background(ui: &Ui, painter: &Painter, rect: Rect, resp: &Response, active: bool) {
    let p = pal(ui);
    let radius = CornerRadius::same(RADIUS_SM + 1);
    if active {
        painter.rect_filled(rect, radius, p.selected);
        let bar = Rect::from_min_size(
            rect.left_top() + vec2(0.0, 5.0),
            vec2(3.0, rect.height() - 10.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    } else {
        painter.rect_filled(rect, radius, p.hover.gamma_multiply(hover_amount(ui, resp)));
    }
}

/// Thin vertical lines that connect a row to each of its ancestors.
fn paint_guides(ui: &Ui, painter: &Painter, rect: Rect, depth: usize) {
    let stroke = Stroke::new(1.0_f32, pal(ui).border);
    for level in 0..depth {
        let x = rect.left() + LEFT_PAD + level as f32 * INDENT + 6.0;
        painter.vline(x, rect.y_range(), stroke);
    }
}

/// Row name, cut with "…" at the right edge of the row.
fn paint_name(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    x: f32,
    name: &str,
    color: Color32,
    font: FontId,
) {
    let galley = elided(ui, name, font, color, rect.right() - RIGHT_PAD - x);
    let pos = pos2(x, rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley, color);
}

/// "Cancel" button with the height of the other modal buttons.
pub(crate) fn cancel_button(ui: &mut Ui) -> Response {
    ui.add(Button::new("Cancel").min_size(vec2(72.0, HEIGHT_MD)))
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
        ui.label(title_text(ui, format!("Delete “{name}”?"), 16.0));
        ui.add_space(2.0);
        ui.label(
            RichText::new("This also deletes everything inside it. This cannot be undone.")
                .color(muted(ui)),
        );
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            confirmed = danger_button(ui, "Delete").clicked();
            cancelled = cancel_button(ui).clicked();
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
                actions = show(ui, &cols, &[], &mut state, Some(deep_id), 0);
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
                show(ui, &cols, &[], &mut state, Some(deep_id), 0);
            });
        }

        let empty: Vec<Folder> = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &empty, &[], &mut state, None, 0);
            });
        }
    }

    fn sample_history() -> Vec<HistoryEntry> {
        let mut ok = HistoryEntry {
            name: "List".to_owned(),
            url: "https://api.test/users".to_owned(),
            status: Some(200),
            elapsed_ms: 120,
            size: 2048,
            sent_at_ms: 1_000_000,
            ..HistoryEntry::default()
        };
        ok.request.url = ok.url.clone();
        let failed = HistoryEntry {
            url: "http://localhost:1/x".to_owned(),
            error: Some("Connection refused".to_owned()),
            sent_at_ms: 500_000,
            ..HistoryEntry::default()
        };
        let pending = HistoryEntry {
            sent_at_ms: 999_000,
            ..HistoryEntry::default()
        };
        vec![ok, pending, failed]
    }

    #[test]
    fn headless_smoke_history_mode() {
        let ctx = egui::Context::default();
        let (cols, _) = three_level_tree();
        let history = sample_history();
        let mut state = SidebarState {
            mode: Mode::History,
            ..SidebarState::default()
        };
        let mut actions = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                actions = show(ui, &cols, &history, &mut state, None, 100_000_000);
            });
        }
        assert!(actions.is_empty());

        state.filter = "users".to_owned();
        state.history_confirm = Some(history::HistoryConfirm::Clear);
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &cols, &history, &mut state, None, 100_000_000);
            });
        }

        state.filter.clear();
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(ui, &cols, &[], &mut state, None, 0);
            });
        }
    }

    struct Dnd {
        cols: Vec<Folder>,
        col1: NodeId,
        col2: NodeId,
        folder: NodeId,
        child_folder: NodeId,
        a: NodeId,
        b: NodeId,
        c: NodeId,
        other: NodeId,
    }

    /// C1 { F { A, B, G { C } }, other }, C2 {}
    fn dnd_tree() -> Dnd {
        let a = request("A", "u");
        let b = request("B", "u");
        let c = request("C", "u");
        let other = request("Other", "u");
        let (a_id, b_id, c_id, other_id) = (a.id, b.id, c.id, other.id);
        let mut g = Folder::new_folder("G");
        g.items.push(Node::Request(c));
        let child_folder = g.id;
        let mut f = Folder::new_folder("F");
        f.items.push(Node::Request(a));
        f.items.push(Node::Request(b));
        f.items.push(Node::Folder(g));
        let folder = f.id;
        let mut col1 = Folder::new_collection("C1");
        col1.items.push(Node::Folder(f));
        col1.items.push(Node::Request(other));
        let col2 = Folder::new_collection("C2");
        Dnd {
            col1: col1.id,
            col2: col2.id,
            cols: vec![col1, col2],
            folder,
            child_folder,
            a: a_id,
            b: b_id,
            c: c_id,
            other: other_id,
        }
    }

    #[test]
    fn drop_target_request_before_and_after_sibling() {
        let t = dnd_tree();
        assert_eq!(
            drop_target(&t.cols, t.b, t.a, Zone::Before),
            Some((Some(t.folder), 0))
        );
        assert_eq!(
            drop_target(&t.cols, t.a, t.b, Zone::After),
            Some((Some(t.folder), 2))
        );
        assert_eq!(
            drop_target(&t.cols, t.other, t.a, Zone::After),
            Some((Some(t.folder), 1))
        );
    }

    #[test]
    fn drop_target_into_folder_appends() {
        let t = dnd_tree();
        assert_eq!(
            drop_target(&t.cols, t.other, t.folder, Zone::Into),
            Some((Some(t.folder), 3))
        );
        assert_eq!(
            drop_target(&t.cols, t.a, t.col2, Zone::Into),
            Some((Some(t.col2), 0))
        );
        assert_eq!(drop_target(&t.cols, t.other, t.a, Zone::Into), None);
    }

    #[test]
    fn drop_target_rejects_cycles_and_self() {
        let t = dnd_tree();
        assert_eq!(
            drop_target(&t.cols, t.folder, t.child_folder, Zone::Into),
            None
        );
        assert_eq!(drop_target(&t.cols, t.folder, t.c, Zone::Before), None);
        assert_eq!(drop_target(&t.cols, t.folder, t.folder, Zone::Into), None);
        assert_eq!(drop_target(&t.cols, t.a, t.a, Zone::After), None);
    }

    #[test]
    fn drop_target_collections_reorder_only() {
        let t = dnd_tree();
        assert_eq!(drop_target(&t.cols, t.col1, t.folder, Zone::Into), None);
        assert_eq!(drop_target(&t.cols, t.col1, t.folder, Zone::After), None);
        assert_eq!(drop_target(&t.cols, t.col1, t.col2, Zone::Into), None);
        assert_eq!(
            drop_target(&t.cols, t.col1, t.col2, Zone::After),
            Some((None, 2))
        );
        assert_eq!(
            drop_target(&t.cols, t.col2, t.col1, Zone::Before),
            Some((None, 0))
        );
        // A request or folder cannot become a sibling of a collection.
        assert_eq!(drop_target(&t.cols, t.a, t.col1, Zone::Before), None);
        assert_eq!(drop_target(&t.cols, t.folder, t.col2, Zone::After), None);
    }

    #[test]
    fn zone_at_splits_rows() {
        assert_eq!(zone_at(0.1, true), Zone::Before);
        assert_eq!(zone_at(0.5, true), Zone::Into);
        assert_eq!(zone_at(0.9, true), Zone::After);
        assert_eq!(zone_at(0.4, false), Zone::Before);
        assert_eq!(zone_at(0.6, false), Zone::After);
    }

    #[test]
    fn drop_target_rejects_no_op_positions() {
        let mut t = dnd_tree();
        set_expanded(&mut t.cols, t.child_folder, false);
        // F = [A, B, G]
        assert_eq!(drop_target(&t.cols, t.b, t.a, Zone::After), None);
        assert_eq!(
            drop_target(&t.cols, t.b, t.child_folder, Zone::Before),
            None
        );
        assert_eq!(drop_target(&t.cols, t.b, t.b, Zone::Before), None);
        assert_eq!(
            drop_target(&t.cols, t.b, t.child_folder, Zone::After),
            Some((Some(t.folder), 3))
        );
        // Collections [C1, C2].
        assert_eq!(drop_target(&t.cols, t.col1, t.col2, Zone::Before), None);
        assert_eq!(drop_target(&t.cols, t.col2, t.col1, Zone::After), None);
        // Last child dropped into its own parent stays where it is.
        assert_eq!(
            drop_target(&t.cols, t.child_folder, t.folder, Zone::Into),
            None
        );
    }

    fn set_expanded(cols: &mut [Folder], id: NodeId, expanded: bool) {
        for c in cols {
            if c.id == id {
                c.expanded = expanded;
            }
            for n in &mut c.items {
                if let Node::Folder(f) = n {
                    set_expanded(std::slice::from_mut(f), id, expanded);
                }
            }
        }
    }

    #[test]
    fn drop_target_after_expanded_folder_means_first_child() {
        let mut t = dnd_tree();
        // Expanded folder with children: first child.
        assert_eq!(
            drop_target(&t.cols, t.other, t.folder, Zone::After),
            Some((Some(t.folder), 0))
        );
        // Collapsed folder: after the folder in its parent.
        set_expanded(&mut t.cols, t.folder, false);
        assert_eq!(
            drop_target(&t.cols, t.a, t.folder, Zone::After),
            Some((Some(t.col1), 1))
        );
        set_expanded(&mut t.cols, t.folder, true);
        // The folder's own first child dropped as first child changes nothing.
        assert_eq!(drop_target(&t.cols, t.a, t.folder, Zone::After), None);
        // A folder cannot become its own first child or go into a descendant.
        assert_eq!(drop_target(&t.cols, t.folder, t.folder, Zone::After), None);
        assert_eq!(
            drop_target(&t.cols, t.folder, t.child_folder, Zone::After),
            None
        );
        // Expanded collection with children: index 0 of the collection.
        assert_eq!(
            drop_target(&t.cols, t.c, t.col1, Zone::After),
            Some((Some(t.col1), 0))
        );
        // Collections still reorder among themselves.
        assert_eq!(drop_target(&t.cols, t.col2, t.col1, Zone::After), None);
        assert_eq!(
            drop_target(&t.cols, t.col1, t.col2, Zone::After),
            Some((None, 2))
        );
    }

    #[test]
    fn drop_target_after_empty_expanded_folder_is_sibling_slot() {
        let mut t = dnd_tree();
        let empty = Folder::new_folder("Empty");
        let empty_id = empty.id;
        t.cols[0].items.push(Node::Folder(empty));
        // C1 = [F, Other, Empty]
        assert_eq!(
            drop_target(&t.cols, t.a, empty_id, Zone::After),
            Some((Some(t.col1), 3))
        );
    }

    #[test]
    fn history_mode_can_be_chosen_from_outside() {
        let ctx = egui::Context::default();
        let (cols, _) = three_level_tree();
        let mut state = SidebarState::default();
        state.show_history(true);
        assert_eq!(state.mode, Mode::History);
        let entries = vec![HistoryEntry::default()];
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(show(ui, &cols, &entries, &mut state, None, 0).is_empty());
            });
        }
        state.show_history(false);
        assert_eq!(state.mode, Mode::Collections);
    }
}
