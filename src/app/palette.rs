//! Command palette (Cmd+K / Cmd+P): fuzzy search over requests and commands.

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Margin, Modifiers, Order,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use rustman_core::{Method, Node, NodeId, PaneLayout, RequestItem};
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

use super::{cmd_key, App};

const MAX_RESULTS: usize = 40;
const ROW_HEIGHT: f32 = 36.0;
const LIST_HEIGHT: f32 = 328.0;
const FADE_ID: &str = "rustman_palette_fade";

/// What the palette is doing. The query and selection reset every time it opens.
#[derive(Default)]
pub(super) struct PaletteState {
    pub(super) open: bool,
    pub(super) query: String,
    pub(super) selected: usize,
    just_opened: bool,
}

impl PaletteState {
    pub(super) fn open_now(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.just_opened = true;
    }
}

/// An action the palette can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    NewRequest,
    ImportCollection,
    ImportCurl,
    Environments,
    Cookies,
    Settings,
    ToggleTheme,
    ToggleLayout,
    ToggleSidebar,
    ClearHistory,
}

impl Command {
    pub(super) const ALL: [Command; 10] = [
        Command::NewRequest,
        Command::ImportCollection,
        Command::ImportCurl,
        Command::Environments,
        Command::Cookies,
        Command::Settings,
        Command::ToggleTheme,
        Command::ToggleLayout,
        Command::ToggleSidebar,
        Command::ClearHistory,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Command::NewRequest => "New request",
            Command::ImportCollection => "Import collection",
            Command::ImportCurl => "Import cURL",
            Command::Environments => "Environments",
            Command::Cookies => "Cookies",
            Command::Settings => "Settings",
            Command::ToggleTheme => "Toggle theme",
            Command::ToggleLayout => "Toggle layout",
            Command::ToggleSidebar => "Toggle sidebar",
            Command::ClearHistory => "Clear history",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Command::NewRequest => Icon::Plus,
            Command::ImportCollection => Icon::Download,
            Command::ImportCurl => Icon::Terminal,
            Command::Environments => Icon::Globe,
            Command::Cookies => Icon::Cookie,
            Command::Settings => Icon::Gear,
            Command::ToggleTheme => Icon::Moon,
            Command::ToggleLayout => Icon::Columns,
            Command::ToggleSidebar => Icon::Sidebar,
            Command::ClearHistory => Icon::Trash,
        }
    }
}

/// What a palette row opens or runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Request(NodeId),
    Command(Command),
}

/// One row of the result list.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub(super) target: Target,
    pub(super) title: String,
    /// The URL of a request; empty for commands.
    pub(super) detail: String,
    pub(super) method: Option<Method>,
    score: i32,
}

/// Scores how well `query` matches `text`: `None` when its characters (ignoring case and
/// whitespace) do not appear in order. Higher is better: prefix, word-start and contiguous
/// matches win over scattered ones.
pub(super) fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let mut score = 0i32;
    let mut matched = 0;
    let mut previous: Option<usize> = None;
    for (at, &c) in t.iter().enumerate() {
        if matched < q.len() && c == q[matched] {
            score += 10;
            if at == 0 {
                score += 15;
            } else if !t[at - 1].is_alphanumeric() {
                score += 12;
            }
            match previous {
                Some(p) if p + 1 == at => score += 14,
                Some(p) => score -= (at - p - 1).min(8) as i32,
                None => score -= at.min(10) as i32,
            }
            previous = Some(at);
            matched += 1;
        }
    }
    if matched < q.len() {
        return None;
    }
    if t.windows(q.len()).any(|w| w == q.as_slice()) {
        score += 40;
    }
    score -= (t.len() / 20) as i32;
    Some(score)
}

fn collect_requests<'a>(nodes: &'a [Node], out: &mut Vec<&'a RequestItem>) {
    for node in nodes {
        match node {
            Node::Folder(folder) => collect_requests(&folder.items, out),
            Node::Request(item) => out.push(item),
        }
    }
}

/// Commands and requests matching `query`, best first. An empty query lists every command
/// followed by the requests in tree order.
pub(super) fn search(
    collections: &[rustman_core::Folder],
    query: &str,
    limit: usize,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (index, command) in Command::ALL.into_iter().enumerate() {
        if let Some(score) = fuzzy_score(query, command.title()) {
            let rank = if query.trim().is_empty() {
                1000 - index as i32
            } else {
                score + 10
            };
            entries.push(Entry {
                target: Target::Command(command),
                title: command.title().to_owned(),
                detail: String::new(),
                method: None,
                score: rank,
            });
        }
    }
    let mut requests = Vec::new();
    for collection in collections {
        collect_requests(&collection.items, &mut requests);
    }
    for (index, item) in requests.into_iter().enumerate() {
        let request = &item.request;
        let score = if query.trim().is_empty() {
            Some(-(index as i32))
        } else {
            [
                fuzzy_score(query, &item.name).map(|s| s + 30),
                fuzzy_score(query, &request.url),
                fuzzy_score(query, request.method.as_str()),
            ]
            .into_iter()
            .flatten()
            .max()
        };
        if let Some(score) = score {
            entries.push(Entry {
                target: Target::Request(item.id),
                title: if item.name.trim().is_empty() {
                    "Untitled".to_owned()
                } else {
                    item.name.clone()
                },
                detail: request.url.clone(),
                method: Some(request.method),
                score,
            });
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.score));
    entries.truncate(limit);
    entries
}

/// Index of the selected row after an arrow key; wraps around the list.
pub(super) fn move_selection(selected: usize, len: usize, up: bool, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let selected = selected.min(len - 1);
    if down {
        (selected + 1) % len
    } else if up {
        (selected + len - 1) % len
    } else {
        selected
    }
}

impl App {
    /// Opens the palette (used by the top bar and the shortcuts).
    pub(super) fn open_palette(&mut self) {
        self.palette.open_now();
    }

    pub(super) fn close_palette(&mut self, ctx: &egui::Context) {
        self.palette.open = false;
        // Restart the fade-in the next time the palette opens.
        ctx.animate_bool_with_time(Id::new(FADE_ID), false, 0.0);
    }

    pub(super) fn run_palette_target(&mut self, target: Target, ctx: &egui::Context) {
        match target {
            Target::Request(id) => self.open_tab(id),
            Target::Command(command) => match command {
                Command::NewRequest => self.new_request_shortcut(),
                Command::ImportCollection => self.import_collection(),
                Command::ImportCurl => self.curl_import.open = true,
                Command::Environments => self.env_win.open = true,
                Command::Cookies => self.cookie_win.open = true,
                Command::Settings => self.settings_open = true,
                Command::ToggleTheme => {
                    self.ws.settings.dark_mode = !self.ws.settings.dark_mode;
                    self.mark_dirty();
                }
                Command::ToggleLayout => self.toggle_layout(),
                Command::ToggleSidebar => self.toggle_sidebar(ctx),
                Command::ClearHistory => {
                    if self.history.is_empty() {
                        self.toast_info("History is empty");
                    } else {
                        if ctx.content_rect().width() < super::COMPACT_WINDOW {
                            self.compact_sidebar = true;
                        } else if self.ws.settings.sidebar_hidden {
                            self.toggle_sidebar(ctx);
                        }
                        self.sidebar.confirm_clear_history();
                    }
                }
            },
        }
        ctx.request_repaint();
    }

    pub(super) fn toggle_layout(&mut self) {
        self.ws.settings.layout = match self.ws.settings.layout {
            PaneLayout::Stacked => PaneLayout::SideBySide,
            PaneLayout::SideBySide => PaneLayout::Stacked,
        };
        self.mark_dirty();
    }

    pub(super) fn palette_window(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if esc {
            self.close_palette(ctx);
            return;
        }
        let dark = self.ws.settings.dark_mode;
        let p = kit::palette(dark);
        let screen = ctx.content_rect();
        let fade = ctx.animate_bool_with_time(Id::new(FADE_ID), true, 0.14);

        let scrim = egui::Area::new(Id::new("rustman_palette_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .constrain(false)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
                let alpha = if dark { 130.0 } else { 70.0 } * fade;
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(alpha as u8),
                );
                response
            })
            .inner;

        let width = (screen.width() - 48.0).clamp(320.0, 620.0);
        let top = (screen.height() * 0.12).max(24.0) - (1.0 - fade) * 8.0;
        let mut chosen = None;
        let leave = scrim.clicked();
        let shadow = ctx.global_style().visuals.window_shadow;
        let App { palette, ws, .. } = self;
        egui::Area::new(Id::new("rustman_palette"))
            .order(Order::Foreground)
            .fixed_pos(pos2(screen.center().x - width / 2.0, screen.top() + top))
            .constrain(false)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                Frame::new()
                    .fill(p.window)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(kit::RADIUS_LG + 2))
                    .shadow(shadow)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let changed = search_row(ui, palette, &p);
                        kit::divider(ui);
                        if changed {
                            palette.selected = 0;
                        }
                        let entries = search(&ws.collections, &palette.query, MAX_RESULTS);
                        palette.selected =
                            move_selection(palette.selected, entries.len(), up, down);
                        if enter {
                            chosen = entries.get(palette.selected).map(|e| e.target);
                        }
                        let nav = up || down;
                        if let Some(target) = results(ui, palette, &entries, &p, nav) {
                            chosen = Some(target);
                        }
                        kit::divider(ui);
                        footer(ui, &p);
                    });
            });
        if let Some(target) = chosen {
            self.close_palette(ctx);
            self.run_palette_target(target, ctx);
        } else if leave {
            self.close_palette(ctx);
        }
    }
}

/// The query field with its search icon. Returns true when the query changed.
fn search_row(ui: &mut Ui, state: &mut PaletteState, p: &kit::Palette) -> bool {
    let mut changed = false;
    Frame::new()
        .inner_margin(Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                kit::icon(ui, Icon::Search, 16.0, p.muted);
                let response = ui.add(
                    TextEdit::singleline(&mut state.query)
                        .id(Id::new("rustman_palette_input"))
                        .hint_text("Search requests and commands…")
                        .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 10)))
                        .font(FontId::proportional(16.0))
                        .desired_width(f32::INFINITY),
                );
                if state.just_opened {
                    response.request_focus();
                    state.just_opened = false;
                }
                changed = response.changed();
            });
        });
    changed
}

/// The scrolling result list. Returns the target of a clicked row.
fn results(
    ui: &mut Ui,
    state: &mut PaletteState,
    entries: &[Entry],
    p: &kit::Palette,
    keyboard_nav: bool,
) -> Option<Target> {
    if entries.is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No matches",
            FontId::proportional(13.5),
            p.muted,
        );
        return None;
    }
    let mut clicked = None;
    let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    ScrollArea::vertical()
        .id_salt("rustman_palette_list")
        .max_height((ui.ctx().content_rect().height() * 0.88 - 116.).clamp(64., LIST_HEIGHT))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add_space(6.0);
            for (index, entry) in entries.iter().enumerate() {
                let selected = index == state.selected;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
                if response.hovered() && moved {
                    state.selected = index;
                }
                if selected && keyboard_nav {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    clicked = Some(entry.target);
                }
                if ui.is_rect_visible(rect) {
                    paint_row(ui, rect, entry, selected, p);
                }
            }
            ui.add_space(6.0);
        });
    clicked
}

fn paint_row(ui: &Ui, rect: egui::Rect, entry: &Entry, selected: bool, p: &kit::Palette) {
    let painter = ui.painter();
    if selected {
        let bg = rect.shrink2(vec2(8.0, 1.0));
        painter.rect_filled(bg, CornerRadius::same(kit::RADIUS_MD), p.selected);
        let bar =
            egui::Rect::from_center_size(pos2(bg.left() + 1.5, bg.center().y), vec2(3.0, 16.0));
        painter.rect_filled(bar, CornerRadius::same(2), kit::ACCENT);
    }
    let mid = rect.center().y;
    let mut x = rect.left() + 22.0;
    match entry.method {
        Some(method) => {
            kit::paint_method_tag(ui, painter, pos2(x, mid), method);
            x += kit::METHOD_TAG_WIDTH + 10.;
        }
        None => {
            let command = match entry.target {
                Target::Command(command) => command.icon(),
                Target::Request(_) => Icon::Send,
            };
            kit::paint_icon(
                painter,
                egui::Rect::from_center_size(pos2(x + 8.0, mid), vec2(16.0, 16.0)),
                command,
                if selected { p.strong } else { p.muted },
            );
            x += 28.0;
        }
    }
    let right = rect.right() - 22.0;
    let tag = match entry.target {
        Target::Command(_) => Some("Command"),
        Target::Request(_) => None,
    };
    let mut limit = right;
    if let Some(tag) = tag {
        let galley = painter.layout_no_wrap(tag.to_owned(), FontId::proportional(11.5), p.muted);
        limit = right - galley.size().x - 12.0;
        painter.galley(
            pos2(right - galley.size().x, mid - galley.size().y / 2.0),
            galley,
            p.muted,
        );
    }
    let title_color = if selected { p.strong } else { p.text };
    let title = kit::elided(
        ui,
        &entry.title,
        FontId::proportional(13.5),
        title_color,
        ((limit - x) * 0.62).max(60.0),
    );
    let title_width = title.size().x;
    painter.galley(pos2(x, mid - title.size().y / 2.0), title, title_color);
    if !entry.detail.is_empty() {
        let dx = x + title_width + 10.0;
        let room = limit - dx;
        if room > 40.0 {
            let detail = kit::elided(ui, &entry.detail, FontId::monospace(11.5), p.muted, room);
            painter.galley(pos2(dx, mid - detail.size().y / 2.0), detail, p.muted);
        }
    }
}

fn footer(ui: &mut Ui, p: &kit::Palette) {
    Frame::new()
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (keys, what) in [("↑↓", "navigate"), ("Enter", "open"), ("Esc", "close")] {
                    kit::keycap(ui, keys);
                    ui.label(egui::RichText::new(what).small().color(p.muted));
                    ui.add_space(8.0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cmd = cmd_key(ui.ctx());
                    ui.label(
                        egui::RichText::new(format!("{cmd}K"))
                            .small()
                            .color(p.muted),
                    );
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::{Folder, RequestItem};

    #[test]
    fn fuzzy_score_matches_subsequences_only() {
        assert_eq!(fuzzy_score("", "anything"), Some(0));
        assert_eq!(fuzzy_score("  ", "anything"), Some(0));
        assert!(fuzzy_score("gpr", "Get Prices").is_some());
        assert_eq!(fuzzy_score("xyz", "Get Prices"), None);
        assert_eq!(fuzzy_score("abc", "acb"), None);
        assert_eq!(fuzzy_score("toolong", "too"), None);
    }

    #[test]
    fn fuzzy_score_ignores_case_and_query_spaces() {
        assert_eq!(
            fuzzy_score("GET", "get items"),
            fuzzy_score("get", "get items")
        );
        assert!(fuzzy_score("get p", "Get Prices").is_some());
    }

    #[test]
    fn prefix_and_contiguous_matches_rank_higher() {
        let prefix = fuzzy_score("get", "Get items").expect("matches");
        let inside = fuzzy_score("get", "Budget").expect("matches");
        assert!(prefix > inside);
        let contiguous = fuzzy_score("pri", "Get Prices").expect("matches");
        let scattered = fuzzy_score("gpi", "Get Prices").expect("matches");
        assert!(contiguous > scattered);
        let word_start = fuzzy_score("ni", "New Item").expect("matches");
        let mid_word = fuzzy_score("ni", "Canopies").expect("matches");
        assert!(word_start > mid_word);
    }

    fn sample() -> Vec<Folder> {
        let mut collection = Folder::new_collection("API");
        let mut list = RequestItem::new("List users");
        list.request.url = "https://example.com/users".into();
        let mut create = RequestItem::new("Create user");
        create.request.method = Method::Post;
        create.request.url = "https://example.com/users/new".into();
        let mut folder = Folder::new_folder("Admin");
        folder.items.push(Node::Request(create));
        collection.items.push(Node::Request(list));
        collection.items.push(Node::Folder(folder));
        vec![collection]
    }

    #[test]
    fn empty_query_lists_commands_then_requests_in_tree_order() {
        let cols = sample();
        let entries = search(&cols, "", 50);
        assert_eq!(entries.len(), Command::ALL.len() + 2);
        for (entry, command) in entries.iter().zip(Command::ALL) {
            assert_eq!(entry.target, Target::Command(command));
        }
        assert_eq!(entries[Command::ALL.len()].title, "List users");
        assert_eq!(entries[Command::ALL.len() + 1].title, "Create user");
    }

    #[test]
    fn query_finds_requests_by_name_url_and_method() {
        let cols = sample();
        let by_name = search(&cols, "create", 50);
        assert_eq!(by_name[0].title, "Create user");
        let by_url = search(&cols, "users/new", 50);
        assert_eq!(by_url[0].title, "Create user");
        assert_eq!(by_url[0].method, Some(Method::Post));
        let by_method = search(&cols, "post", 50);
        assert_eq!(by_method[0].title, "Create user");
        let commands = search(&cols, "cook", 50);
        assert_eq!(commands[0].target, Target::Command(Command::Cookies));
        assert!(search(&cols, "zzzzqq", 50).is_empty());
    }

    #[test]
    fn search_respects_the_limit() {
        assert_eq!(search(&sample(), "", 3).len(), 3);
    }

    #[test]
    fn selection_wraps_and_stays_in_range() {
        assert_eq!(move_selection(0, 0, false, true), 0);
        assert_eq!(move_selection(0, 3, false, true), 1);
        assert_eq!(move_selection(2, 3, false, true), 0);
        assert_eq!(move_selection(0, 3, true, false), 2);
        assert_eq!(move_selection(5, 3, false, false), 2);
    }
}
