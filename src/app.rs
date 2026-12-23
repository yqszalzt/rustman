//! Application state and top-level layout.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align2, Color32, ComboBox, CornerRadius, FontId, Frame, Id, Key, Margin, Modifiers,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextStyle, TextureFilter,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use rustman_core::{
    AuthKind, Folder, HistoryEntry, Node, NodeId, PaneLayout, RequestData, RequestItem,
    ResponseData, Workspace,
};
use rustman_curl::ParsedCurl;
use rustman_editor::{EditorOutput, Recheck};
use rustman_engine as engine;
use rustman_response::{ResponseOutput, ResponseView};
use rustman_sidebar::SidebarAction;
use rustman_store::{storage, tree};
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

mod startup;
pub use startup::Desktop;
mod palette;
mod statusbar;
mod tabs;
mod welcome;

#[cfg(test)]
mod demo;
#[cfg(test)]
mod request_tests;
#[cfg(test)]
mod screenshots;

type SendResult = Result<ResponseData, String>;
struct SendMessage {
    id: NodeId,
    generation: u64,
    result: SendResult,
    extracted: engine::extract::Outcomes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VariableTarget {
    Environment(NodeId),
    Collection(NodeId),
}

impl VariableTarget {
    fn at_send(ws: &Workspace, id: NodeId) -> Option<Self> {
        if let Some(env) = ws.active_env() {
            return Some(Self::Environment(env.id));
        }
        tree::collection_of(&ws.collections, id).map(|c| Self::Collection(c.id))
    }
}

/// All state needed to finish this specific request, even if the user edits or moves it.
struct InFlight {
    task: engine::RequestTask,
    entry: Option<NodeId>,
    target: Option<VariableTarget>,
    store_cookies: bool,
    started: Instant,
}

impl InFlight {
    fn new(ws: &Workspace, id: NodeId, entry: Option<NodeId>) -> Self {
        Self {
            task: engine::RequestTask::new(&ws.settings),
            entry,
            target: VariableTarget::at_send(ws, id),
            store_cookies: ws.settings.store_cookies,
            started: Instant::now(),
        }
    }
}

const SAVE_DELAY: Duration = Duration::from_secs(1);
const SAVE_RETRY: Duration = Duration::from_secs(10);
const TOAST_INFO: Duration = Duration::from_secs(3);
const TOAST_ERROR: Duration = Duration::from_secs(7);
const MAX_TOASTS: usize = 4;
const SIDEBAR_WIDTH: f32 = 284.0;
const COMPACT_WINDOW: f32 = 680.0;
const TAB_STRIP_HEIGHT: f32 = 42.0;
const REQUEST_PANE_ID: &str = "rustman_request_pane";
const REQUEST_PANE_ID_SIDE: &str = "rustman_request_pane_side";
/// Smallest width of either pane in the side-by-side layout.
const MIN_SIDE_PANE: f32 = 360.0;
/// Below this height two stacked editors can't both expose their controls.
const MIN_STACK_HEIGHT: f32 = 360.0;
const MIN_ZOOM: u16 = 50;
const MAX_ZOOM: u16 = 200;

/// Per-tab runtime state (not persisted).
#[derive(Default)]
struct TabRuntime {
    editor: rustman_editor::EditorState,
    response: rustman_response::ResponseState,
    result: Option<Result<Arc<ResponseData>, String>>,
    // The channel belongs to this response only. Starting a new send drops it.
    recheck: Option<Receiver<Vec<rustman_core::CheckResult>>>,
    generation: u64,
    in_flight: Option<InFlight>,
    compact_response: bool,
}

struct Toast {
    text: String,
    error: bool,
    born: Instant,
    until: Instant,
}

pub struct App {
    ws: Workspace,
    vault: storage::Vault,
    _workspace_lock: Option<std::fs::File>,
    path: PathBuf,
    history: Vec<HistoryEntry>,
    history_path: PathBuf,
    /// History changes that are not on disk yet.
    history_dirty: bool,
    sidebar: rustman_sidebar::SidebarState,
    env_win: rustman_panels::EnvWindowState,
    settings_open: bool,
    cookie_win: rustman_panels::CookieWindowState,
    curl_import: rustman_panels::CurlImportState,
    tabs: HashMap<NodeId, TabRuntime>,
    tx: Sender<SendMessage>,
    rx: Receiver<SendMessage>,
    next_gen: u64,
    /// When the next autosave is due; `None` when everything is saved.
    save_at: Option<Instant>,
    /// The last save failed (errors are toasted once per failure streak).
    save_failed: bool,
    confirm_exit: bool,
    discard_on_exit: bool,
    toasts: Vec<Toast>,
    applied_dark: Option<bool>,
    /// App logo for the top bar and the welcome screen; `None` when it could not be decoded.
    logo: Option<TextureHandle>,
    logo_loaded: bool,
    /// Width the sidebar starts with.
    sidebar_width: f32,
    /// On small displays the tree gets its own screen.
    compact_sidebar: bool,
    quick_url: String,
    /// Zoom (percent) that egui is set to; follows `settings.zoom_percent`.
    applied_zoom: u16,
    palette: palette::PaletteState,
    /// The active tab the strip was last scrolled to.
    strip_active: Option<NodeId>,
    /// Tab being dragged in the strip.
    tab_drag: Option<NodeId>,
    /// Focus the URL field of the active request on the next frame (Cmd+L).
    focus_url: bool,
}

impl App {
    #[cfg(test)]
    fn with_workspace(ws: Workspace, path: PathBuf, history: Vec<HistoryEntry>) -> Self {
        static TEST_VAULT: std::sync::OnceLock<storage::Vault> = std::sync::OnceLock::new();
        let vault =
            TEST_VAULT.get_or_init(|| storage::Vault::password("only in test fixtures").unwrap());
        Self::unlocked(ws, path, history, vault.clone(), None)
    }

    fn unlocked(
        mut ws: Workspace,
        path: PathBuf,
        mut history: Vec<HistoryEntry>,
        vault: storage::Vault,
        lock: Option<std::fs::File>,
    ) -> Self {
        sanitize_tabs(&mut ws);
        // No running worker survives a restart. Repair entries left by an interrupted session.
        let mut interrupted = false;
        for entry in &mut history {
            if entry.status.is_none() && entry.error.is_none() {
                entry.error = Some("Interrupted".into());
                interrupted = true;
            }
        }
        let (tx, rx) = channel();
        let history_path = storage::history_path(&path);
        Self {
            ws,
            vault,
            _workspace_lock: lock,
            path,
            history,
            history_path,
            history_dirty: interrupted,
            sidebar: Default::default(),
            env_win: Default::default(),
            settings_open: false,
            cookie_win: Default::default(),
            curl_import: Default::default(),
            tabs: HashMap::new(),
            tx,
            rx,
            next_gen: 0,
            save_at: interrupted.then(|| Instant::now() + SAVE_DELAY),
            save_failed: false,
            confirm_exit: false,
            discard_on_exit: false,
            toasts: Vec::new(),
            applied_dark: None,
            logo: None,
            logo_loaded: false,
            sidebar_width: SIDEBAR_WIDTH,
            compact_sidebar: false,
            quick_url: String::new(),
            applied_zoom: 100,
            palette: Default::default(),
            strip_active: None,
            tab_drag: None,
            focus_url: false,
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        self.sync_zoom(&ctx);
        self.load_logo(&ctx);
        self.poll_responses();
        self.handle_shortcuts(&ctx);
        let p = kit::pal(ui);

        egui::Panel::top("rustman_top_bar")
            .frame(
                Frame::new()
                    .fill(p.chrome)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show_inside(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("rustman_status_bar")
            .exact_size(statusbar::STATUS_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.chrome)
                    .inner_margin(Margin::symmetric(8, 0)),
            )
            .show_inside(ui, |ui| {
                let bar = ui.max_rect();
                ui.painter().hline(
                    bar.x_range(),
                    bar.top() - 0.5,
                    Stroke::new(1.0_f32, p.border),
                );
                self.status_bar(ui);
            });

        let width = ui.available_width();
        let compact = width < COMPACT_WINDOW;
        if !compact && !self.ws.settings.sidebar_hidden {
            let panel = egui::Panel::left("rustman_sidebar")
                .resizable(true)
                .default_size(self.sidebar_width)
                .size_range(220.0..=(width - 380.0).min(520.0))
                .frame(Frame::new().fill(p.chrome).inner_margin(Margin::same(10)))
                .show_inside(ui, |ui| self.draw_sidebar(ui));
            self.sidebar_width = panel.response.rect.width();
        }

        if compact && self.compact_sidebar {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(p.chrome).inner_margin(Margin::same(10)))
                .show_inside(ui, |ui| self.draw_sidebar(ui));
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(p.bg))
                .show_inside(ui, |ui| self.central(ui));
        }

        if rustman_panels::environments_window(
            &ctx,
            &mut self.env_win,
            &mut self.ws.environments,
            &mut self.ws.active_environment,
        ) {
            self.mark_dirty();
        }
        if rustman_panels::settings_window(&ctx, &mut self.settings_open, &mut self.ws.settings) {
            self.mark_dirty();
        }
        if rustman_panels::cookies_window(
            &ctx,
            &mut self.cookie_win,
            &mut self.ws.cookies,
            rustman_cookies::now_secs(),
        ) {
            self.mark_dirty();
        }
        if let Some(parsed) = rustman_panels::curl_import_window(&ctx, &mut self.curl_import) {
            self.import_parsed_curl(parsed);
        }

        self.palette_window(&ctx);
        self.show_toasts(&ctx);
        self.autosave(&ctx);
    }

    fn draw_sidebar(&mut self, ui: &mut Ui) {
        let actions = rustman_sidebar::show(
            ui,
            &self.ws.collections,
            &self.history,
            &mut self.sidebar,
            self.ws.active_tab,
            now_ms(),
        );
        for action in actions {
            self.handle_sidebar(action, ui.ctx());
        }
    }

    fn toggle_sidebar(&mut self, ctx: &egui::Context) {
        if ctx.content_rect().width() < COMPACT_WINDOW {
            self.compact_sidebar = !self.compact_sidebar;
        } else {
            self.ws.settings.sidebar_hidden = !self.ws.settings.sidebar_hidden;
            self.mark_dirty();
        }
    }

    /// Decodes the logo once and keeps it as a texture.
    fn load_logo(&mut self, ctx: &egui::Context) {
        if self.logo_loaded {
            return;
        }
        self.logo_loaded = true;
        // A logo that cannot be decoded is simply not shown.
        if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-64.png"))
        {
            let size = [icon.width as usize, icon.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
            let options = TextureOptions {
                mipmap_mode: Some(TextureFilter::Linear),
                ..TextureOptions::LINEAR
            };
            self.logo = Some(ctx.load_texture("rustman_logo", image, options));
        }
    }

    // ---- top bar -------------------------------------------------------------------------

    fn top_bar(&mut self, ui: &mut Ui) {
        let logo = self.logo.clone();
        let p = kit::pal(ui);
        ui.set_height(32.0);
        let bar = ui.max_rect();
        // The search field in the middle opens the command palette; the sides need room first.
        let narrow = bar.width() < 660.0;
        let pill_width = (bar.width() - 2.0 * 332.0).clamp(0.0, 410.0);
        let mut toggle_sidebar = false;
        let mut new_request = false;
        let mut search = false;
        let cmd = cmd_key(ui.ctx());
        if pill_width >= 150.0 {
            let rect = Rect::from_center_size(bar.center(), vec2(pill_width, kit::HEIGHT_MD));
            let response = ui.interact(rect, Id::new("rustman_palette_pill"), Sense::click());
            let hover = kit::hover_amount(ui, &response);
            ui.painter().rect(
                rect,
                CornerRadius::same(kit::RADIUS_MD + 1),
                p.input,
                Stroke::new(1.0_f32, kit::mix(p.border_strong, p.muted, hover * 0.6)),
                StrokeKind::Inside,
            );
            kit::paint_icon(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(13.0, 13.0)),
                Icon::Search,
                p.muted,
            );
            ui.painter().text(
                pos2(rect.left() + 30.0, rect.center().y),
                Align2::LEFT_CENTER,
                if pill_width >= 300.0 {
                    "Search requests and commands"
                } else {
                    "Search…"
                },
                TextStyle::Body.resolve(ui.style()),
                p.muted,
            );
            let hint = format!("{}K", cmd_key(ui.ctx()));
            let galley = ui
                .painter()
                .layout_no_wrap(hint, FontId::monospace(11.0), p.muted);
            let chip = Rect::from_center_size(
                pos2(
                    rect.right() - 10.0 - galley.size().x / 2.0 - 5.0,
                    rect.center().y,
                ),
                galley.size() + vec2(10.0, 4.0),
            );
            ui.painter().rect(
                chip,
                CornerRadius::same(kit::RADIUS_SM),
                p.raised,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
            ui.painter()
                .galley(chip.center() - galley.size() / 2.0, galley, p.muted);
            if response.clicked() {
                self.open_palette();
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Command palette")
            });
            response.on_hover_text("Command palette");
        }
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if !narrow {
                    if let Some(logo) = &logo {
                        paint_logo(ui, logo, 28.0);
                    }
                    ui.label(kit::title_text(ui, "Rustman", 17.0));
                    ui.add_space(6.0);
                    ui.separator();
                }
                toggle_sidebar =
                    kit::icon_button(ui, Icon::Sidebar, &format!("Toggle sidebar  {cmd}B"))
                        .clicked();
                new_request = if narrow {
                    kit::icon_button(ui, Icon::Plus, &format!("New request  {cmd}N"))
                } else {
                    kit::icon_text_button(ui, Icon::Plus, "New")
                        .on_hover_text(format!("New request  {cmd}N"))
                }
                .clicked();
                if pill_width < 150.0 {
                    search = kit::icon_button(
                        ui,
                        Icon::Search,
                        &format!("Search requests and commands  {cmd}K"),
                    )
                    .clicked();
                }
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let dark = self.ws.settings.dark_mode;
                let (icon, tip) = if dark {
                    (Icon::Sun, "Switch to light theme")
                } else {
                    (Icon::Moon, "Switch to dark theme")
                };
                if kit::icon_button(ui, icon, tip).clicked() {
                    self.ws.settings.dark_mode = !dark;
                    self.mark_dirty();
                }
                if kit::icon_button(ui, Icon::Gear, "Settings").clicked() {
                    self.settings_open = true;
                }
                if kit::icon_button(ui, Icon::Cookie, "Cookies").clicked() {
                    self.cookie_win.open = true;
                }
                if kit::icon_button(ui, Icon::Globe, "Manage environments").clicked() {
                    self.env_win.open = true;
                }
                ui.add_space(4.0);
                let before = self.ws.active_environment;
                let selected = self
                    .ws
                    .active_env()
                    .map_or("No Environment", |e| e.name.as_str())
                    .to_owned();
                ComboBox::from_id_salt("rustman_active_env")
                    .width(if narrow { 140.0 } else { 180.0 })
                    .truncate()
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.ws.active_environment,
                            None,
                            "No Environment",
                        );
                        for env in &self.ws.environments {
                            ui.selectable_value(
                                &mut self.ws.active_environment,
                                Some(env.id),
                                &env.name,
                            );
                        }
                    });
                if self.ws.active_environment != before {
                    self.mark_dirty();
                }
            },
        );
        if toggle_sidebar {
            self.toggle_sidebar(ui.ctx());
        }
        if new_request {
            self.new_request_shortcut();
        }
        if search {
            self.open_palette();
        }
    }

    // ---- central area --------------------------------------------------------------------

    fn central(&mut self, ui: &mut Ui) {
        self.tab_strip(ui);
        let Some(active) = self.ws.active_tab else {
            self.welcome(ui);
            return;
        };
        match tree::find(&self.ws.collections, active) {
            Some(tree::NodeRef::Request(_)) => self.request_view(ui, active),
            Some(tree::NodeRef::Folder(_)) => self.folder_view(ui, active),
            None => self.welcome(ui),
        }
    }

    fn request_view(&mut self, ui: &mut Ui, id: NodeId) {
        let ctx = ui.ctx().clone();
        let hint = inherit_hint(&self.ws.collections, id);
        let mut editor_out = EditorOutput::default();
        let mut response_out = ResponseOutput::default();

        let focus_url = std::mem::take(&mut self.focus_url);
        let side_by_side = self.ws.settings.layout == PaneLayout::SideBySide
            && ui.available_width() >= 2.0 * MIN_SIDE_PANE;
        let request_margin = Margin {
            left: 16,
            right: 16,
            top: 10,
            bottom: 8,
        };
        let mut split = None;
        let compact = !side_by_side && ui.available_height() < MIN_STACK_HEIGHT;
        let mut show_response = true;
        if compact {
            let rt = self.tabs.entry(id).or_default();
            if focus_url {
                rt.compact_response = false;
            }
            Frame::new()
                .inner_margin(Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        kit::segmented(
                            ui,
                            &mut rt.compact_response,
                            &[
                                (false, Some(Icon::Send), "Request"),
                                (true, Some(Icon::Inbox), "Response"),
                            ],
                        );
                        if rt.in_flight.is_some() {
                            ui.spinner();
                        } else if let Some(response) = rt
                            .result
                            .as_ref()
                            .and_then(|r| r.as_ref().ok())
                            .filter(|_| !rt.compact_response)
                        {
                            kit::pill(
                                ui,
                                &response.status.to_string(),
                                kit::status_color(response.status),
                            );
                        }
                    });
                });
            show_response = rt.compact_response;
            if !show_response {
                // In short windows the header and URL bar can scroll out of the way too.
                egui::CentralPanel::default()
                    .frame(Frame::new().inner_margin(Margin::symmetric(12, 2)))
                    .show_inside(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt(("compact_request", id))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                editor_out = editor_pane(
                                    ui,
                                    &mut self.ws,
                                    &mut self.tabs,
                                    id,
                                    &hint,
                                    focus_url,
                                );
                            });
                    });
            }
        } else if side_by_side {
            let width = ui.available_width();
            let max_width = (width - MIN_SIDE_PANE).max(MIN_SIDE_PANE);
            egui::Panel::left(REQUEST_PANE_ID_SIDE)
                .resizable(true)
                .default_size((width * 0.45).clamp(MIN_SIDE_PANE, max_width))
                .size_range(MIN_SIDE_PANE..=max_width)
                .frame(Frame::new().inner_margin(request_margin))
                .show_inside(ui, |ui| {
                    editor_out =
                        editor_pane(ui, &mut self.ws, &mut self.tabs, id, &hint, focus_url);
                });
        } else {
            let available = ui.available_height();
            let default_height = (available * 0.55).clamp(240.0, 400.0);
            let max_height = (available - 140.0).max(170.0);
            let pane = egui::Panel::top(REQUEST_PANE_ID)
                .resizable(true)
                .default_size(default_height)
                .size_range(160.0..=max_height)
                .frame(Frame::new().inner_margin(request_margin))
                .show_inside(ui, |ui| {
                    editor_out =
                        editor_pane(ui, &mut self.ws, &mut self.tabs, id, &hint, focus_url);
                });
            split = Some(pane.response.rect);
        }

        if show_response {
            let margin = if compact {
                Margin::symmetric(12, 2)
            } else {
                Margin {
                    left: 16,
                    right: 16,
                    top: 8,
                    bottom: 10,
                }
            };
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(margin))
                .show_inside(ui, |ui| {
                    response_out = response_pane(ui, &mut self.tabs, id);
                });
        }
        if let Some(split) = split {
            paint_split_grip(ui, split);
        }

        if editor_out.changed {
            self.mark_dirty();
        }
        if editor_out.send {
            self.send(id, &ctx);
        } else if editor_out.recheck {
            self.recheck(id, &ctx);
        }
        if editor_out.cancel || response_out.cancel {
            self.cancel(id);
        }
        if editor_out.copy_curl {
            self.copy_curl(id, &ctx);
        }
        if response_out.save_body {
            self.save_body(id);
        }
        if editor_out.open_cookies || response_out.open_cookies {
            self.cookie_win.open = true;
        }
        if let Some((text, error)) = editor_out.message.take() {
            self.push_toast(text, error);
        }
    }

    fn folder_view(&mut self, ui: &mut Ui, id: NodeId) {
        let is_collection = self.ws.collections.iter().any(|c| c.id == id);
        let hint = inherit_hint(&self.ws.collections, id);
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt("rustman_folder_view")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        if let Some(folder) = tree::find_folder_mut(&mut self.ws.collections, id) {
                            changed = ui
                                .push_id(id, |ui| {
                                    rustman_panels::folder_editor(ui, folder, is_collection, &hint)
                                })
                                .inner;
                        }
                    });
            });
        if changed {
            self.mark_dirty();
        }
    }

    // ---- requests ------------------------------------------------------------------------

    fn prepare_request(&self, id: NodeId) -> Result<engine::Prepared, String> {
        let item = tree::find_request(&self.ws.collections, id).ok_or("Request not found")?;
        self.prepare_data(&item.request, Some(id))
    }

    /// Prepares `req` as if it were sent from `source`: that node's inherited auth and its
    /// collection variables apply when it still exists.
    fn prepare_data(
        &self,
        req: &RequestData,
        source: Option<NodeId>,
    ) -> Result<engine::Prepared, String> {
        let cols = &self.ws.collections;
        let source = source.filter(|id| tree::find(cols, *id).is_some());
        let ancestors = source
            .and_then(|id| tree::ancestors(cols, id))
            .unwrap_or_default();
        let chain: Vec<&rustman_core::Auth> = ancestors.iter().rev().map(|f| &f.auth).collect();
        let auth = engine::resolve_auth(&req.auth, &chain);
        let collection_vars = source
            .and_then(|id| tree::collection_of(cols, id))
            .map_or(&[][..], |c| &c.variables[..]);
        let env_vars = self.ws.active_env().map(|e| &e.variables[..]);
        let vars = engine::collect_vars(collection_vars, env_vars);
        engine::prepare(req, &auth, &vars)
    }

    fn send(&mut self, id: NodeId, ctx: &egui::Context) {
        if self.tabs.get(&id).is_some_and(|t| t.in_flight.is_some()) {
            return;
        }
        let prepared = self.prepare_request(id);
        self.next_gen += 1;
        let generation = self.next_gen;
        let entry = self.record_history(id, &prepared);
        let rt = self.tabs.entry(id).or_default();
        rt.generation = generation;
        rt.compact_response = true;
        rt.recheck = None;
        rt.response.sending();
        rt.result = None;
        let result = prepared.and_then(|prepared| {
            let item = tree::find_request(&self.ws.collections, id).ok_or("Request not found")?;
            let rules = item.request.extract.clone();
            let checks = item.request.checks.clone();
            let jar = self.ws.cookies.clone();
            let flight = InFlight::new(&self.ws, id, entry);
            let worker = flight.task.clone();
            let tx = self.tx.clone();
            let repaint = ctx.clone();
            std::thread::Builder::new()
                .name("rustman-request".into())
                .spawn(move || {
                    let mut result = worker.execute(&prepared, &jar);
                    let extracted = match &mut result {
                        Ok(resp) => engine::checks::evaluate(resp, &checks, &rules),
                        Err(_) => Vec::new(),
                    };
                    let _ = tx.send(SendMessage {
                        id,
                        generation,
                        result,
                        extracted,
                    });
                    repaint.request_repaint();
                })
                .map_err(|e| format!("Could not start the request: {e}"))?;
            Ok(flight)
        });
        match result {
            Ok(flight) => rt.in_flight = Some(flight),
            Err(error) => {
                rt.result = Some(Err(error.clone()));
                self.update_history(entry, &Err(error));
            }
        }
    }

    fn cancel(&mut self, id: NodeId) {
        if let Some(flight) = self.tabs.get_mut(&id).and_then(|rt| rt.in_flight.take()) {
            flight.task.cancel();
            self.update_history(flight.entry, &Err("Cancelled".to_owned()));
        }
    }

    fn cancel_all(&mut self) {
        let ids: Vec<_> = self.tabs.keys().copied().collect();
        for id in ids {
            self.cancel(id);
        }
    }

    fn recheck(&mut self, id: NodeId, ctx: &egui::Context) {
        let Some(rt) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(Ok(response)) = &rt.result else {
            return;
        };
        let Some(item) = tree::find_request(&self.ws.collections, id) else {
            return;
        };
        if rt.recheck.is_some() || !item.request.checks.iter().any(|c| c.enabled) {
            return;
        }
        let response = Arc::clone(response);
        let checks = item.request.checks.clone();
        let repaint = ctx.clone();
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("rustman-checks".into())
            .spawn(move || {
                let results = engine::checks::recheck(&response, &checks);
                drop(response);
                let _ = tx.send(results);
                repaint.request_repaint();
            });
        match spawned {
            Ok(_) => rt.recheck = Some(rx),
            Err(error) => self.toast_error(format!("Could not run checks. {error}")),
        }
    }

    fn poll_rechecks(&mut self) {
        let mut failed = false;
        for rt in self.tabs.values_mut() {
            let Some(rx) = &rt.recheck else {
                continue;
            };
            match rx.try_recv() {
                Ok(results) => {
                    if let Some(Ok(response)) = &mut rt.result {
                        Arc::make_mut(response).checks = results;
                        rt.response.rechecked();
                        rt.compact_response = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => failed = true,
                Err(std::sync::mpsc::TryRecvError::Empty) => continue,
            }
            rt.recheck = None;
        }
        if failed {
            self.toast_error("The response checks stopped before returning a result");
        }
    }

    fn poll_responses(&mut self) {
        self.poll_rechecks();
        while let Ok(SendMessage {
            id,
            generation,
            result,
            extracted,
        }) = self.rx.try_recv()
        {
            let Some(rt) = self.tabs.get_mut(&id) else {
                continue;
            };
            if rt.generation != generation {
                continue;
            }
            let Some(flight) = rt.in_flight.take() else {
                continue;
            };
            self.update_history(flight.entry, &result);
            if let Ok(resp) = &result {
                self.apply_response(flight, resp, extracted);
            }
            if let Some(rt) = self.tabs.get_mut(&id) {
                rt.result = Some(result.map(Arc::new));
            }
        }
    }

    fn apply_response(
        &mut self,
        flight: InFlight,
        resp: &ResponseData,
        extracted: engine::extract::Outcomes,
    ) {
        let mut changed = false;
        if flight.store_cookies && self.ws.settings.store_cookies {
            let now = rustman_cookies::now_secs();
            for cookie in &resp.set_cookies {
                changed |= rustman_cookies::store(&mut self.ws.cookies, cookie.clone(), now);
            }
        }
        let (set, failed) = apply_extractions(&mut self.ws, flight.target, extracted);
        if !set.is_empty() {
            changed = true;
            self.toast_info(format!("Set variables: {}", set.join(", ")));
        }
        if !failed.is_empty() {
            self.toast_error(format!("Extraction failed: {}", failed.join("; ")));
        }
        if changed {
            self.mark_dirty();
        }
    }

    // ---- history -------------------------------------------------------------------------

    /// Adds a pending history entry for a request that is about to be sent.
    fn record_history(
        &mut self,
        id: NodeId,
        prepared: &Result<engine::Prepared, String>,
    ) -> Option<NodeId> {
        if !self.ws.settings.save_history {
            return None;
        }
        let item = tree::find_request(&self.ws.collections, id)?;
        let entry = HistoryEntry {
            sent_at_ms: now_ms(),
            source: Some(id),
            name: item.name.clone(),
            url: prepared
                .as_ref()
                .map_or_else(|_| item.request.url.clone(), |p| p.url.clone()),
            request: item.request.clone(),
            ..HistoryEntry::default()
        };
        let entry_id = entry.id;
        storage::push_history(&mut self.history, entry);
        self.mark_history_dirty();
        Some(entry_id)
    }

    /// Writes the outcome of a send into its history entry (if it still exists).
    fn update_history(&mut self, entry: Option<NodeId>, result: &SendResult) {
        let Some(entry) = entry.and_then(|id| self.history.iter_mut().find(|e| e.id == id)) else {
            return;
        };
        record_result(entry, result);
        self.mark_history_dirty();
    }

    fn mark_history_dirty(&mut self) {
        self.history_dirty = true;
        if self.save_at.is_none() {
            self.save_at = Some(Instant::now() + SAVE_DELAY);
        }
    }

    fn history_entry(&self, id: NodeId) -> Option<&HistoryEntry> {
        self.history.iter().find(|e| e.id == id)
    }

    /// Collection for a new request: the one of `source`, else of the active tab, else the
    /// first one, else a new collection called `fallback_name`.
    fn collection_for_new(&mut self, source: Option<NodeId>, fallback_name: &str) -> NodeId {
        let cols = &self.ws.collections;
        let found = source
            .and_then(|s| tree::collection_of(cols, s))
            .or_else(|| {
                self.ws
                    .active_tab
                    .and_then(|a| tree::collection_of(cols, a))
            })
            .or_else(|| cols.first())
            .map(|c| c.id);
        match found {
            Some(id) => id,
            None => {
                let col = Folder::new_collection(fallback_name);
                let id = col.id;
                self.ws.collections.push(col);
                id
            }
        }
    }

    /// Adds `item` to the collection chosen by `collection_for_new` and opens it in a tab.
    fn add_request(&mut self, source: Option<NodeId>, fallback_name: &str, mut item: RequestItem) {
        // A fallback collection only determines where the draft is saved. It
        // may carry credentials for a completely different service.
        let source = source.filter(|id| tree::find_request(&self.ws.collections, *id).is_some());
        if source.is_none() && item.request.auth.kind == AuthKind::Inherit {
            item.request.auth.kind = AuthKind::None;
        }
        let parent = self.collection_for_new(source, fallback_name);
        let id = item.id;
        if tree::add_child(&mut self.ws.collections, parent, Node::Request(item)) {
            self.open_tab(id);
            self.mark_dirty();
        }
    }

    fn history_open(&mut self, id: NodeId) {
        let Some(entry) = self.history_entry(id) else {
            return;
        };
        let source = entry
            .source
            .filter(|s| tree::find_request(&self.ws.collections, *s).is_some());
        match source {
            Some(source) => self.open_tab(source),
            None => self.history_save_as_new(id),
        }
    }

    fn history_save_as_new(&mut self, id: NodeId) {
        let Some(entry) = self.history_entry(id) else {
            return;
        };
        let (source, item) = (entry.source, request_from_history(entry));
        self.add_request(source, "History", item);
    }

    fn history_restore(&mut self, id: NodeId) {
        let Some(entry) = self.history_entry(id) else {
            return;
        };
        let (source, snapshot) = (entry.source, entry.request.clone());
        let item = source.and_then(|s| tree::find_request_mut(&mut self.ws.collections, s));
        match item {
            Some(item) => {
                item.request = snapshot;
                self.mark_dirty();
                self.toast_info("Restored the request from history");
            }
            None => self.toast_error("The original request no longer exists"),
        }
    }

    fn history_copy_curl(&mut self, id: NodeId, ctx: &egui::Context) {
        let Some(entry) = self.history_entry(id) else {
            return;
        };
        match self.prepare_data(&entry.request, entry.source) {
            Ok(prepared) => {
                ctx.copy_text(engine::to_curl(&prepared));
                self.toast_info("cURL command copied to clipboard");
            }
            Err(e) => self.toast_error(e),
        }
    }

    /// Creates a request from an imported cURL command.
    fn import_parsed_curl(&mut self, parsed: ParsedCurl) {
        let warnings = parsed.warnings.len();
        let item = item_from_curl(parsed);
        self.add_request(None, "My Collection", item);
        self.toast_info(if warnings > 0 {
            format!("Imported cURL command ({warnings} options ignored)")
        } else {
            "Imported cURL command".to_owned()
        });
    }

    fn copy_curl(&mut self, id: NodeId, ctx: &egui::Context) {
        match self.prepare_request(id) {
            Ok(prepared) => {
                ctx.copy_text(engine::to_curl(&prepared));
                self.toast_info("cURL command copied to clipboard");
            }
            Err(e) => self.toast_error(e),
        }
    }

    fn save_body(&mut self, id: NodeId) {
        let outcome = {
            let Some(Some(Ok(resp))) = self.tabs.get(&id).map(|t| &t.result) else {
                return;
            };
            let Some(path) = rfd::FileDialog::new()
                .set_title("Save response body")
                .set_file_name(suggested_file_name(resp))
                .save_file()
            else {
                return;
            };
            storage::write_export(&self.path, &path, &resp.body).map(|()| {
                format!(
                    "Saved {} to {}",
                    kit::human_size(resp.body.len()),
                    path.display()
                )
            })
        };
        match outcome {
            Ok(msg) => self.toast_info(msg),
            Err(msg) => self.toast_error(msg),
        }
    }

    // ---- tree and tabs -------------------------------------------------------------------

    fn handle_sidebar(&mut self, action: SidebarAction, ctx: &egui::Context) {
        let cols = &mut self.ws.collections;
        let changed = match action {
            SidebarAction::Open(id) => {
                self.open_tab(id);
                false
            }
            SidebarAction::NewCollection => {
                let col = Folder::new_collection("New Collection");
                self.sidebar.start_rename(col.id, &col.name);
                cols.push(col);
                true
            }
            SidebarAction::Import => {
                self.import_collection();
                false
            }
            SidebarAction::NewFolder(parent) => {
                let folder = Folder::new_folder("New Folder");
                let (id, name) = (folder.id, folder.name.clone());
                let added = tree::add_child(cols, parent, Node::Folder(folder));
                if added {
                    self.sidebar.start_rename(id, &name);
                }
                added
            }
            SidebarAction::NewRequest(parent) => {
                self.new_request_in(parent);
                false
            }
            SidebarAction::Rename(id, name) => tree::rename(cols, id, &name),
            SidebarAction::Duplicate(id) => tree::duplicate(cols, id).is_some(),
            SidebarAction::Delete(id) => {
                if let Some(node) = tree::remove(cols, id) {
                    for gone in tree::descendant_ids(&node) {
                        self.close_tab(gone);
                    }
                    true
                } else {
                    false
                }
            }
            SidebarAction::SetExpanded(id, expanded) => match tree::find_folder_mut(cols, id) {
                Some(folder) if folder.expanded != expanded => {
                    folder.expanded = expanded;
                    true
                }
                _ => false,
            },
            SidebarAction::Move(id, delta) => tree::move_by(cols, id, delta),
            SidebarAction::Export(id) => {
                self.export_collection(id);
                false
            }
            SidebarAction::ImportCurl => {
                self.curl_import.open = true;
                false
            }
            SidebarAction::MoveTo { id, parent, index } => tree::move_to(cols, id, parent, index),
            SidebarAction::HistoryOpen(id) => {
                self.history_open(id);
                false
            }
            SidebarAction::HistorySaveAsNew(id) => {
                self.history_save_as_new(id);
                false
            }
            SidebarAction::HistoryRestore(id) => {
                self.history_restore(id);
                false
            }
            SidebarAction::HistoryCopyCurl(id) => {
                self.history_copy_curl(id, ctx);
                false
            }
            SidebarAction::HistoryDelete(id) => {
                self.history.retain(|e| e.id != id);
                self.mark_history_dirty();
                false
            }
            SidebarAction::HistoryClear => {
                self.history.clear();
                self.mark_history_dirty();
                false
            }
        };
        if changed {
            self.mark_dirty();
        }
    }

    fn new_request_in(&mut self, parent: NodeId) {
        let item = RequestItem::new("New Request");
        let (id, name) = (item.id, item.name.clone());
        if tree::add_child(&mut self.ws.collections, parent, Node::Request(item)) {
            self.open_tab(id);
            self.sidebar.start_rename(id, &name);
            self.mark_dirty();
        }
    }

    /// New request in the active tab's collection, else the first one, else a new collection.
    fn new_request_shortcut(&mut self) {
        self.add_request(None, "My Collection", RequestItem::new("New Request"));
        self.focus_url = true;
    }

    fn open_tab(&mut self, id: NodeId) {
        self.compact_sidebar = false;
        if tree::find(&self.ws.collections, id).is_none() {
            return;
        }
        if !self.ws.open_tabs.contains(&id) {
            self.ws.open_tabs.push(id);
        }
        if self.ws.active_tab != Some(id) {
            self.ws.active_tab = Some(id);
        }
        self.mark_dirty();
    }

    fn close_tab(&mut self, id: NodeId) {
        self.cancel(id);
        self.tabs.remove(&id);
        let Some(pos) = self.ws.open_tabs.iter().position(|t| *t == id) else {
            return;
        };
        self.ws.open_tabs.remove(pos);
        if self.ws.active_tab == Some(id) {
            self.ws.active_tab = self
                .ws
                .open_tabs
                .get(pos)
                .or_else(|| self.ws.open_tabs.last())
                .copied();
        }
        self.mark_dirty();
    }

    fn active_request(&self) -> Option<NodeId> {
        let id = self.ws.active_tab?;
        tree::find_request(&self.ws.collections, id).map(|r| r.id)
    }

    fn import_collection(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Postman collection")
            .add_filter("Postman collection", &["json"])
            .pick_file()
        else {
            return;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                self.toast_error(format!("Could not read the file: {e}"));
                return;
            }
        };
        match rustman_postman::import_collection(&text) {
            Ok(col) => {
                let name = col.name.clone();
                self.ws.collections.push(col);
                self.mark_dirty();
                self.toast_info(format!("Imported “{name}”"));
            }
            Err(e) => self.toast_error(e),
        }
    }

    fn export_collection(&mut self, id: NodeId) {
        let Some(col) = self.ws.collections.iter().find(|c| c.id == id) else {
            return;
        };
        let json = rustman_postman::export_collection(col);
        let file_name = format!("{}.postman_collection.json", safe_file_name(&col.name));
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export collection as plain JSON, including credentials")
            .add_filter("Postman collection", &["json"])
            .set_file_name(file_name)
            .save_file()
        else {
            return;
        };
        match storage::write_export(&self.path, &path, json.as_bytes()) {
            Ok(()) => self.toast_info(format!("Exported to {}", path.display())),
            Err(e) => self.toast_error(e),
        }
    }

    // ---- shortcuts, theme, toasts, saving ------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.palette.open && ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        const NUMBERS: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        let (send, save, close, new, palette, focus_url, prev_tab, next_tab, number) = ctx
            .input_mut(|i| {
                // Shift+Ctrl+Tab first: a plain Ctrl+Tab pattern would also match it.
                let prev_tab = i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
                let next_tab = i.consume_key(Modifiers::CTRL, Key::Tab);
                let number = NUMBERS
                    .iter()
                    .position(|key| i.consume_key(Modifiers::COMMAND, *key))
                    .map(|index| index + 1);
                (
                    i.consume_key(Modifiers::COMMAND, Key::Enter),
                    i.consume_key(Modifiers::COMMAND, Key::S),
                    i.consume_key(Modifiers::COMMAND, Key::W),
                    i.consume_key(Modifiers::COMMAND, Key::N),
                    i.consume_key(Modifiers::COMMAND, Key::K)
                        | i.consume_key(Modifiers::COMMAND, Key::P),
                    i.consume_key(Modifiers::COMMAND, Key::L),
                    prev_tab,
                    next_tab,
                    number,
                )
            });
        if self.palette.open {
            // The palette is modal: only its own shortcut works while it is open.
            if palette {
                self.close_palette(ctx);
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::B)) {
            self.toggle_sidebar(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if let Some(tab) = self.active_request().and_then(|id| self.tabs.get_mut(&id)) {
                if let Some(Ok(resp)) = &tab.result {
                    if !resp.body.is_empty() {
                        tab.compact_response = true;
                        tab.response.find(None);
                        self.compact_sidebar = false;
                    }
                }
            }
        }
        if send && !(ctx.content_rect().width() < COMPACT_WINDOW && self.compact_sidebar) {
            if let Some(id) = self.active_request() {
                self.send(id, ctx);
            }
        }
        if save {
            self.save_now(true);
        }
        if close {
            if let Some(id) = self.ws.active_tab {
                self.close_tab(id);
            }
        }
        if new {
            self.new_request_shortcut();
        }
        if palette {
            self.open_palette();
        }
        if focus_url && (self.active_request().is_some() || self.ws.active_tab.is_none()) {
            self.compact_sidebar = false;
            self.focus_url = true;
        }
        if prev_tab {
            self.cycle_tab(-1);
        } else if next_tab {
            self.cycle_tab(1);
        }
        if let Some(number) = number {
            self.select_tab_number(number);
        }
    }

    /// Keeps egui's zoom and `settings.zoom_percent` in step (settings window, Ctrl +/-/0).
    fn sync_zoom(&mut self, ctx: &egui::Context) {
        let current = (ctx.zoom_factor() * 100.0).round().clamp(0.0, 1000.0) as u16;
        match zoom_step(self.ws.settings.zoom_percent, self.applied_zoom, current) {
            ZoomStep::Apply(percent) => {
                ctx.set_zoom_factor(f32::from(percent) / 100.0);
                self.applied_zoom = percent;
            }
            ZoomStep::Adopt(percent) => {
                self.ws.settings.zoom_percent = percent;
                self.applied_zoom = percent;
                self.mark_dirty();
            }
            ZoomStep::Keep => {}
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let dark = self.ws.settings.dark_mode;
        if self.applied_dark != Some(dark) {
            kit::apply_theme(ctx, dark);
            self.applied_dark = Some(dark);
        }
    }

    fn toast_info(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), false);
    }

    fn toast_error(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), true);
    }

    fn push_toast(&mut self, text: String, error: bool) {
        let ttl = if error { TOAST_ERROR } else { TOAST_INFO };
        let now = Instant::now();
        self.toasts.push(Toast {
            text,
            error,
            born: now,
            until: now + ttl,
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        const FADE_IN: f32 = 0.18;
        const FADE_OUT: f32 = 0.25;
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until).min() else {
            return;
        };
        let mut animating = false;
        egui::Area::new(Id::new("rustman_toasts"))
            .anchor(
                Align2::RIGHT_BOTTOM,
                [-16.0, -16.0 - statusbar::STATUS_BAR_HEIGHT],
            )
            .order(Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                let p = kit::pal(ui);
                for toast in &self.toasts {
                    let (color, icon) = if toast.error {
                        (kit::DANGER, Icon::Warning)
                    } else {
                        (kit::SUCCESS, Icon::Check)
                    };
                    let appear = (now.saturating_duration_since(toast.born).as_secs_f32()
                        / FADE_IN)
                        .clamp(0.0, 1.0);
                    let vanish = (toast.until.saturating_duration_since(now).as_secs_f32()
                        / FADE_OUT)
                        .clamp(0.0, 1.0);
                    animating |= appear < 1.0 || vanish < 1.0;
                    let eased = 1.0 - (1.0 - appear) * (1.0 - appear);
                    let slide = (1.0 - eased) * 14.0;
                    ui.add_space(slide);
                    ui.scope(|ui| {
                        ui.set_opacity(eased * vanish);
                        Frame::new()
                            .fill(p.window)
                            .stroke(Stroke::new(1.0_f32, kit::mix(p.border_strong, color, 0.45)))
                            .corner_radius(CornerRadius::same(kit::RADIUS_LG))
                            .shadow(ui.visuals().popup_shadow)
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_max_width(420.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let (badge, _) =
                                        ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        badge.center(),
                                        11.0,
                                        kit::mix(p.window, color, 0.2),
                                    );
                                    kit::paint_icon(
                                        ui.painter(),
                                        Rect::from_center_size(badge.center(), Vec2::splat(12.0)),
                                        icon,
                                        color,
                                    );
                                    ui.label(RichText::new(&toast.text).color(p.strong));
                                });
                            });
                    });
                    ui.add_space((6.0 - slide).max(0.0));
                }
            });
        if animating {
            ctx.request_repaint();
        }
        ctx.request_repaint_after(next.saturating_duration_since(now));
    }

    /// Schedules an autosave `SAVE_DELAY` after the latest change.
    fn mark_dirty(&mut self) {
        self.save_at = Some(Instant::now() + SAVE_DELAY);
    }

    /// Saves now. On failure the changes stay pending and the save is retried later.
    fn save_now(&mut self, announce: bool) {
        let saved = self.vault.save(&self.path, &self.ws).and_then(|()| {
            if self.history_dirty {
                self.vault.save_history(&self.history_path, &self.history)
            } else {
                Ok(())
            }
        });
        match saved {
            Ok(()) => {
                self.history_dirty = false;
                self.save_at = None;
                self.save_failed = false;
                self.confirm_exit = false;
                if announce {
                    self.toast_info("Workspace saved");
                }
            }
            Err(e) => {
                self.save_at = Some(Instant::now() + SAVE_RETRY);
                if announce || !self.save_failed {
                    self.toast_error(e);
                }
                self.save_failed = true;
            }
        }
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        if self.discard_on_exit {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.cancel_all();
            if self.save_at.is_some() {
                self.save_now(false);
            }
            if self.save_failed {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm_exit = true;
            }
        } else if self.save_at.is_some_and(|due| Instant::now() >= due) {
            self.save_now(false);
        }
        if let Some(due) = self.save_at {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        if self.confirm_exit {
            self.unsaved_dialog(ctx);
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let dialog = egui::Modal::new(Id::new("rustman_unsaved_exit")).show(ctx, |ui| {
            ui.set_width(384.0);
            ui.label(kit::title_text(ui, "Changes could not be saved", 18.));
            ui.label("Your last changes may be lost if you close Rustman now.");
            ui.label(
                RichText::new(self.path.display().to_string())
                    .small()
                    .color(kit::muted(ui)),
            );
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                let stay = kit::ghost_button(ui, "Keep editing").clicked();
                let discard = kit::danger_button(ui, "Close without saving").clicked();
                let retry = kit::accent_button(ui, "Retry").clicked();
                (stay, discard, retry)
            })
            .inner
        });
        let (stay, discard, retry) = dialog.inner;
        if discard {
            self.confirm_exit = false;
            self.discard_on_exit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if retry {
            self.save_now(true);
            if !self.save_failed {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if stay || dialog.should_close() {
            self.confirm_exit = false;
        }
    }
}

// ---- helpers -----------------------------------------------------------------------------

/// "⌘" on macOS, "Ctrl+" elsewhere: the prefix of shortcut hints.
fn cmd_key(ctx: &egui::Context) -> &'static str {
    if ctx.os() == egui::os::OperatingSystem::Mac {
        "⌘"
    } else {
        "Ctrl+"
    }
}

/// Unix time in milliseconds (0 if the clock is before 1970).
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What to do about the zoom this frame.
#[derive(Debug, PartialEq, Eq)]
enum ZoomStep {
    /// The setting changed: set egui's zoom to this many percent.
    Apply(u16),
    /// egui's zoom changed (keyboard): store this many percent in the settings.
    Adopt(u16),
    Keep,
}

/// `setting` is `settings.zoom_percent`, `applied` the zoom last set on egui and `current`
/// what egui reports now.
fn zoom_step(setting: u16, applied: u16, current: u16) -> ZoomStep {
    let wanted = setting.clamp(MIN_ZOOM, MAX_ZOOM);
    if wanted != applied {
        ZoomStep::Apply(wanted)
    } else if current.clamp(MIN_ZOOM, MAX_ZOOM) != applied {
        ZoomStep::Adopt(current.clamp(MIN_ZOOM, MAX_ZOOM))
    } else {
        ZoomStep::Keep
    }
}

/// Copies the outcome of a send into its history entry.
fn record_result(entry: &mut HistoryEntry, result: &SendResult) {
    match result {
        Ok(resp) => {
            entry.checks = rustman_core::CheckSummary::from_results(&resp.checks);
            entry.status = Some(resp.status);
            entry.error = None;
            entry.elapsed_ms = resp.elapsed_ms;
            entry.size = resp.body.len() as u64;
        }
        Err(e) => {
            entry.checks = None;
            entry.status = None;
            entry.error = Some(e.clone());
            entry.elapsed_ms = 0;
            entry.size = 0;
        }
    }
}

/// A new request that holds the snapshot of a history entry.
fn request_from_history(entry: &HistoryEntry) -> RequestItem {
    let name = if entry.name.trim().is_empty() {
        "History request"
    } else {
        entry.name.as_str()
    };
    let mut item = RequestItem::new(name);
    item.request = entry.request.clone();
    item
}

/// A new request from a parsed cURL command (the query becomes params).
fn item_from_curl(parsed: ParsedCurl) -> RequestItem {
    let name = if parsed.name.trim().is_empty() {
        "Imported request"
    } else {
        parsed.name.as_str()
    };
    let mut item = RequestItem::new(name);
    item.request = parsed.request;
    item.request.params = rustman_editor::urlparams::params_from_url(&item.request.url, &[]);
    item
}

/// Apply only to the original destination. A removed environment must never silently
/// redirect extracted credentials into another environment or the collection.
fn apply_extractions(
    ws: &mut Workspace,
    target: Option<VariableTarget>,
    outcomes: engine::extract::Outcomes,
) -> (Vec<String>, Vec<String>) {
    let mut updates = Vec::new();
    let mut failed = Vec::new();
    for outcome in outcomes {
        match outcome {
            Ok(update) => updates.push(update),
            Err(message) => failed.push(message),
        }
    }
    if updates.is_empty() {
        return (Vec::new(), failed);
    }
    let target = match target {
        Some(VariableTarget::Environment(id)) => ws
            .environments
            .iter_mut()
            .find(|e| e.id == id)
            .map(|e| &mut e.variables),
        Some(VariableTarget::Collection(id)) => ws
            .collections
            .iter_mut()
            .find(|c| c.id == id)
            .map(|c| &mut c.variables),
        None => None,
    };
    match target {
        Some(vars) => {
            engine::extract::set_variables(vars, &updates);
            (updates.into_iter().map(|(name, _)| name).collect(), failed)
        }
        None => {
            failed.push("The original environment or collection no longer exists".to_owned());
            (Vec::new(), failed)
        }
    }
}

/// The request editor of tab `id`, with widget ids scoped to the tab.
fn editor_pane(
    ui: &mut Ui,
    ws: &mut Workspace,
    tabs: &mut HashMap<NodeId, TabRuntime>,
    id: NodeId,
    hint: &str,
    focus_url: bool,
) -> EditorOutput {
    let rt = tabs.entry(id).or_default();
    let path = tree::ancestors(&ws.collections, id)
        .unwrap_or_default()
        .into_iter()
        .map(|folder| folder.name.as_str())
        .collect::<Vec<_>>()
        .join("   /   ");
    match tree::find_request_mut(&mut ws.collections, id) {
        // Scope widget ids per request so focus and undo history stay in their tab.
        Some(item) => {
            ui.push_id(id, |ui| {
                if focus_url {
                    let field = ui.make_persistent_id("url");
                    ui.memory_mut(|m| m.request_focus(field));
                }
                let recheck = if rt.recheck.is_some() {
                    Recheck::Running
                } else if matches!(rt.result, Some(Ok(_))) {
                    Recheck::Ready
                } else {
                    Recheck::Unavailable
                };
                rustman_editor::show_with_path(
                    ui,
                    item,
                    &mut rt.editor,
                    rt.in_flight.is_some(),
                    hint,
                    &path,
                    recheck,
                )
            })
            .inner
        }
        None => EditorOutput::default(),
    }
}

/// The response viewer of tab `id`, with widget ids scoped to the tab.
fn response_pane(
    ui: &mut Ui,
    tabs: &mut HashMap<NodeId, TabRuntime>,
    id: NodeId,
) -> ResponseOutput {
    let rt = tabs.entry(id).or_default();
    let view = if let Some(flight) = &rt.in_flight {
        ResponseView::Loading(flight.started.elapsed().as_millis() as u64)
    } else {
        match &rt.result {
            None => ResponseView::Empty,
            Some(Ok(resp)) => ResponseView::Done(resp),
            Some(Err(e)) => ResponseView::Error(e),
        }
    };
    ui.push_id(id, |ui| {
        rustman_response::show(ui, &mut rt.response, view, rt.generation)
    })
    .inner
}

/// Draws the logo texture as a square of `size` points.
fn paint_logo(ui: &mut Ui, logo: &TextureHandle, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(logo.id(), rect, uv, Color32::WHITE);
}

/// Pill on the line between request and response that shows where to drag.
fn paint_split_grip(ui: &Ui, pane: Rect) {
    let p = kit::pal(ui);
    let resize = ui
        .ctx()
        .read_response(Id::new(REQUEST_PANE_ID).with("__resize"));
    let hot = resize.is_some_and(|r| r.hovered() || r.dragged());
    let color = if hot { kit::ACCENT } else { p.border_strong };
    let grip = Rect::from_center_size(pos2(pane.center().x, pane.bottom()), vec2(44.0, 4.0));
    ui.painter().rect(
        grip,
        CornerRadius::same(2),
        color,
        Stroke::new(1.0_f32, p.bg),
        StrokeKind::Outside,
    );
}

/// Drops tabs of missing nodes and duplicates; keeps `active_tab` among the open tabs.
fn sanitize_tabs(ws: &mut Workspace) {
    let cols = &ws.collections;
    let mut seen = HashSet::new();
    ws.open_tabs
        .retain(|id| tree::find(cols, *id).is_some() && seen.insert(*id));
    if ws
        .active_tab
        .is_none_or(|active| !ws.open_tabs.contains(&active))
    {
        ws.active_tab = ws.open_tabs.first().copied();
    }
}

/// "Using Bearer Token from “Auth”" for the nearest ancestor with its own auth.
fn inherit_hint(cols: &[Folder], id: NodeId) -> String {
    tree::ancestors(cols, id)
        .unwrap_or_default()
        .iter()
        .rev()
        .find(|f| f.auth.kind != AuthKind::Inherit)
        .map_or_else(
            || "No auth set on parent folders".to_owned(),
            |f| format!("Using {} from “{}”", f.auth.kind.label(), f.name),
        )
}

fn short_name(name: &str) -> String {
    const MAX: usize = 28;
    let name = if name.trim().is_empty() {
        "Untitled"
    } else {
        name
    };
    if name.chars().count() <= MAX {
        name.to_owned()
    } else {
        let cut: String = name.chars().take(MAX - 1).collect();
        format!("{cut}…")
    }
}

fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        "collection".to_owned()
    } else {
        cleaned
    }
}

fn suggested_file_name(resp: &ResponseData) -> String {
    let ct = resp.content_type().unwrap_or("").to_ascii_lowercase();
    let ext = [
        ("json", "json"),
        ("html", "html"),
        ("xml", "xml"),
        ("javascript", "js"),
        ("csv", "csv"),
        ("png", "png"),
        ("jpeg", "jpg"),
        ("gif", "gif"),
        ("webp", "webp"),
        ("svg", "svg"),
        ("pdf", "pdf"),
        ("zip", "zip"),
        ("text/", "txt"),
    ]
    .iter()
    .find(|(needle, _)| ct.contains(needle))
    .map_or("bin", |(_, ext)| ext);
    format!("response.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::{Auth, ExtractSource, Extraction, Settings};

    pub(super) fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("rustman-app-{}-{}", std::process::id(), name))
            .join("workspace.json")
    }

    #[test]
    fn helpers() {
        assert_eq!(short_name("   "), "Untitled");
        assert_eq!(short_name("abc"), "abc");
        assert_eq!(short_name(&"x".repeat(40)).chars().count(), 28);
        assert_eq!(safe_file_name("a/b: c?"), "a_b_ c_");
        assert_eq!(safe_file_name(" .. "), "collection");
        let resp = ResponseData {
            headers: vec![(
                "Content-Type".into(),
                "application/json; charset=utf-8".into(),
            )],
            ..ResponseData::default()
        };
        assert_eq!(suggested_file_name(&resp), "response.json");
        assert_eq!(
            suggested_file_name(&ResponseData::default()),
            "response.bin"
        );
    }

    #[test]
    fn inherit_hint_uses_nearest_ancestor() {
        let mut col = Folder::new_collection("C");
        col.auth = Auth {
            kind: AuthKind::Basic,
            ..Auth::default()
        };
        let mut folder = Folder::new_folder("F");
        let req = RequestItem::new("R");
        let req_id = req.id;
        folder.items.push(Node::Request(req));
        col.items.push(Node::Folder(folder));
        let cols = vec![col];
        assert_eq!(inherit_hint(&cols, req_id), "Using Basic Auth from “C”");
        assert_eq!(
            inherit_hint(&cols, cols[0].id),
            "No auth set on parent folders"
        );
    }

    #[test]
    fn sanitize_drops_missing_tabs() {
        let mut ws = rustman_store::sample::sample_workspace();
        let first = tree::descendant_ids(&Node::Folder(ws.collections[0].clone()))[1];
        let missing = rustman_core::new_id();
        ws.open_tabs = vec![missing, first, first];
        ws.active_tab = Some(missing);
        sanitize_tabs(&mut ws);
        assert_eq!(ws.open_tabs, vec![first]);
        assert_eq!(ws.active_tab, Some(first));
    }

    #[test]
    fn failed_save_stays_pending_and_toasts_once() {
        let dir = temp_path("failed-save");
        let blocker = dir.parent().unwrap_or(&dir).to_path_buf();
        let _ = std::fs::remove_dir_all(&blocker);
        let _ = std::fs::create_dir_all(blocker.parent().unwrap_or(&blocker));
        // A regular file where the data directory should be makes every save fail.
        assert!(std::fs::write(&blocker, b"not a dir").is_ok());
        let mut app = App::with_workspace(Workspace::default(), dir, Vec::new());
        app.mark_dirty();
        app.save_now(false);
        assert!(app.save_at.is_some());
        assert!(app.save_failed);
        app.save_now(false);
        assert_eq!(app.toasts.len(), 1);
        app.save_now(true);
        assert_eq!(app.toasts.len(), 2);
        let _ = std::fs::remove_file(&blocker);
        app.save_now(false);
        assert!(app.save_at.is_none());
        assert!(!app.save_failed);
        let _ = std::fs::remove_dir_all(&blocker);
    }

    #[test]
    fn failed_save_cancels_window_close_and_retries_with_data_intact() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocked");
        let path = blocker.join("workspace.json");
        std::fs::write(&blocker, b"not a directory").unwrap();
        let mut app = App::with_workspace(Workspace::default(), path.clone(), vec![]);
        app.mark_dirty();
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = ctx.run_ui(input, |ui| app.frame(ui));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose)));
        assert!(app.save_at.is_some() && app.confirm_exit);
        std::fs::remove_file(blocker).unwrap();
        app.save_at = Some(Instant::now());
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.frame(ui));
        assert!(path.exists());
        assert!(!app.save_failed && !app.confirm_exit);
        assert!(app.save_at.is_none());
    }

    #[test]
    fn headless_frames_do_not_panic() {
        let path = temp_path("headless");
        let mut ws = rustman_store::sample::sample_workspace();
        ws.settings = Settings::default();
        let ids = tree::descendant_ids(&Node::Folder(ws.collections[0].clone()));
        let mut app = App::with_workspace(ws, path.clone(), Vec::new());
        let ctx = egui::Context::default();
        let run = |app: &mut App| {
            for _ in 0..2 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.frame(ui));
            }
        };
        run(&mut app);
        for id in &ids {
            app.open_tab(*id);
            run(&mut app);
        }
        app.ws.settings.dark_mode = false;
        app.env_win.open = true;
        app.settings_open = true;
        app.cookie_win.open = true;
        app.curl_import.open = true;
        run(&mut app);
        app.cookie_win.open = false;
        app.curl_import.open = false;
        let request = app.active_request().or_else(|| {
            ids.iter()
                .copied()
                .find(|id| tree::find_request(&app.ws.collections, *id).is_some())
        });
        if let Some(id) = request {
            app.open_tab(id);
            let rt = app.tabs.entry(id).or_default();
            rt.result = Some(Ok(Arc::new(ResponseData {
                status: 200,
                status_text: "OK".into(),
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: br#"{"ok":true}"#.to_vec(),
                elapsed_ms: 12,
                final_url: "http://h/".into(),
                ..ResponseData::default()
            })));
            rt.generation = 1;
            run(&mut app);
            app.tabs.entry(id).or_default().result = Some(Err("boom".into()));
            run(&mut app);
        }
        let open: Vec<NodeId> = app.ws.open_tabs.clone();
        for id in open {
            app.close_tab(id);
        }
        run(&mut app);
        assert!(app.ws.open_tabs.is_empty());
        assert_eq!(app.ws.active_tab, None);
        app.save_now(false);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap_or(&path));
    }

    pub(super) fn json_response(body: &str) -> ResponseData {
        ResponseData {
            status: 200,
            status_text: "OK".into(),
            headers: vec![("X-Trace".into(), "t-1".into())],
            body: body.as_bytes().to_vec(),
            elapsed_ms: 12,
            ..ResponseData::default()
        }
    }

    pub(super) fn rule(variable: &str, source: ExtractSource, path: &str) -> Extraction {
        Extraction {
            enabled: true,
            variable: variable.into(),
            source,
            path: path.into(),
        }
    }

    /// Workspace with one collection holding one request with `rules`.
    pub(super) fn workspace_with_request(rules: Vec<Extraction>) -> (Workspace, NodeId) {
        let mut ws = Workspace::default();
        let mut col = Folder::new_collection("C");
        let mut req = RequestItem::new("Login");
        req.request.url = "http://example.test/login".into();
        req.request.extract = rules;
        let id = req.id;
        col.items.push(Node::Request(req));
        ws.collections.push(col);
        (ws, id)
    }

    #[test]
    fn record_result_fills_the_entry() {
        let mut entry = HistoryEntry::default();
        record_result(&mut entry, &Ok(json_response("{\"a\":1}")));
        assert_eq!(entry.status, Some(200));
        assert_eq!(entry.error, None);
        assert_eq!(entry.elapsed_ms, 12);
        assert_eq!(entry.size, 7);
        record_result(&mut entry, &Err("boom".into()));
        assert_eq!(entry.status, None);
        assert_eq!(entry.error.as_deref(), Some("boom"));
        assert_eq!(entry.size, 0);
    }

    #[test]
    fn request_from_history_copies_snapshot_and_names_it() {
        let mut entry = HistoryEntry {
            name: "Login".into(),
            ..HistoryEntry::default()
        };
        entry.request.url = "{{base}}/login".into();
        let item = request_from_history(&entry);
        assert_eq!(item.name, "Login");
        assert_eq!(item.request.url, "{{base}}/login");
        assert_ne!(item.id, entry.id);
        entry.name = "  ".into();
        assert_eq!(request_from_history(&entry).name, "History request");
    }

    #[test]
    fn item_from_curl_fills_params_from_the_url() {
        let parsed = rustman_curl::parse_curl("curl 'http://h.test/api/items?a=1&b=2' -X POST")
            .expect("valid curl");
        let item = item_from_curl(parsed);
        assert_eq!(item.name, "/api/items");
        assert_eq!(item.request.method, rustman_core::Method::Post);
        let keys: Vec<&str> = item.request.params.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["a", "b"]);
    }

    #[test]
    fn extractions_go_to_the_collection_without_an_environment() {
        let rules = vec![
            rule("token", ExtractSource::JsonBody, "data.token"),
            rule("trace", ExtractSource::Header, "x-trace"),
            rule("missing", ExtractSource::JsonBody, "nope"),
        ];
        let (mut ws, id) = workspace_with_request(rules);
        let resp = json_response(r#"{"data":{"token":"abc"}}"#);
        let target = VariableTarget::at_send(&ws, id);
        let outcomes = engine::extract::run_extractions(
            &tree::find_request(&ws.collections, id)
                .unwrap()
                .request
                .extract,
            &resp,
        );
        let (set, failed) = apply_extractions(&mut ws, target, outcomes);
        assert_eq!(set, ["token", "trace"]);
        assert_eq!(failed.len(), 1);
        let vars = &ws.collections[0].variables;
        assert_eq!(vars.len(), 2);
        assert_eq!(
            (vars[0].key.as_str(), vars[0].value.as_str()),
            ("token", "abc")
        );
        assert_eq!(
            (vars[1].key.as_str(), vars[1].value.as_str()),
            ("trace", "t-1")
        );
    }

    #[test]
    fn extractions_go_to_the_active_environment() {
        let (mut ws, id) = workspace_with_request(vec![rule("code", ExtractSource::Status, "")]);
        let env = rustman_core::Environment {
            id: rustman_core::new_id(),
            name: "Dev".into(),
            variables: vec![rustman_core::KeyValue::new("code", "0")],
        };
        ws.active_environment = Some(env.id);
        ws.environments.push(env);
        let target = VariableTarget::at_send(&ws, id);
        let outcomes = engine::extract::run_extractions(
            &tree::find_request(&ws.collections, id)
                .unwrap()
                .request
                .extract,
            &json_response("{}"),
        );
        let (set, failed) = apply_extractions(&mut ws, target, outcomes);
        assert_eq!(set, ["code"]);
        assert!(failed.is_empty());
        assert_eq!(ws.environments[0].variables[0].value, "200");
        assert!(ws.collections[0].variables.is_empty());
    }

    #[test]
    fn zoom_step_follows_settings_then_egui() {
        assert_eq!(zoom_step(125, 100, 100), ZoomStep::Apply(125));
        assert_eq!(zoom_step(125, 125, 125), ZoomStep::Keep);
        assert_eq!(zoom_step(125, 125, 110), ZoomStep::Adopt(110));
        assert_eq!(zoom_step(125, 125, 300), ZoomStep::Adopt(200));
        assert_eq!(zoom_step(500, 100, 100), ZoomStep::Apply(200));
    }

    #[test]
    fn history_actions_edit_the_tree_and_the_list() {
        let (ws, id) = workspace_with_request(Vec::new());
        let mut app = App::with_workspace(ws, temp_path("history-actions"), Vec::new());
        let ctx = egui::Context::default();
        let mut entry = HistoryEntry {
            source: Some(id),
            name: "Login".into(),
            ..HistoryEntry::default()
        };
        entry.request.url = "http://example.test/old".into();
        let entry_id = entry.id;
        app.history.push(entry);

        app.handle_sidebar(SidebarAction::HistoryRestore(entry_id), &ctx);
        let restored = tree::find_request(&app.ws.collections, id).map(|r| r.request.url.clone());
        assert_eq!(restored.as_deref(), Some("http://example.test/old"));

        app.handle_sidebar(SidebarAction::HistorySaveAsNew(entry_id), &ctx);
        assert_eq!(app.ws.collections[0].items.len(), 2);
        assert_eq!(app.ws.open_tabs.len(), 1);

        app.handle_sidebar(SidebarAction::HistoryOpen(entry_id), &ctx);
        assert_eq!(app.ws.active_tab, Some(id));

        app.handle_sidebar(SidebarAction::HistoryDelete(entry_id), &ctx);
        assert!(app.history.is_empty());
        assert!(app.history_dirty);
        app.history.push(HistoryEntry::default());
        app.handle_sidebar(SidebarAction::HistoryClear, &ctx);
        assert!(app.history.is_empty());
    }

    #[test]
    fn send_records_history_stores_cookies_and_extracts_variables() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let body = r#"{"token":"xyz"}"#;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: sid=1; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        let (mut ws, id) =
            workspace_with_request(vec![rule("token", ExtractSource::JsonBody, "token")]);
        if let Some(item) = tree::find_request_mut(&mut ws.collections, id) {
            item.request.url = format!("http://127.0.0.1:{port}/login");
        }
        let mut app = App::with_workspace(ws, temp_path("send-flow"), Vec::new());
        let ctx = egui::Context::default();
        app.send(id, &ctx);
        assert_eq!(app.history.len(), 1);
        assert_eq!(app.history[0].status, None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.tabs.get(&id).is_some_and(|t| t.in_flight.is_some()) {
            assert!(Instant::now() < deadline, "request did not finish");
            std::thread::sleep(Duration::from_millis(10));
            app.poll_responses();
        }
        assert!(server.join().is_ok());
        assert_eq!(app.history[0].status, Some(200));
        assert_eq!(app.history[0].url, format!("http://127.0.0.1:{port}/login"));
        assert_eq!(app.ws.cookies.len(), 1);
        assert_eq!(app.ws.cookies[0].name, "sid");
        let vars = &app.ws.collections[0].variables;
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].value, "xyz");
        assert!(app.history_dirty);
    }

    #[test]
    fn cancel_marks_the_history_entry() {
        let (ws, id) = workspace_with_request(Vec::new());
        let mut app = App::with_workspace(ws, temp_path("cancel"), Vec::new());
        let prepared = app.prepare_request(id);
        let entry = app.record_history(id, &prepared);
        let rt = app.tabs.entry(id).or_default();
        rt.in_flight = Some(InFlight::new(&app.ws, id, entry));
        app.cancel(id);
        assert_eq!(app.history[0].error.as_deref(), Some("Cancelled"));
        assert!(app.tabs.get(&id).is_some_and(|t| t.in_flight.is_none()));
    }

    #[test]
    fn history_is_not_recorded_when_disabled() {
        let (mut ws, id) = workspace_with_request(Vec::new());
        ws.settings.save_history = false;
        let mut app = App::with_workspace(ws, temp_path("no-history"), Vec::new());
        let prepared = app.prepare_request(id);
        assert_eq!(app.record_history(id, &prepared), None);
        assert!(app.history.is_empty());
    }

    fn sample_app_with_tabs(name: &str) -> (App, Vec<NodeId>) {
        let mut ws = rustman_store::sample::sample_workspace();
        ws.settings = Settings::default();
        let mut requests = Vec::new();
        for id in tree::descendant_ids(&Node::Folder(ws.collections[0].clone())) {
            if tree::find_request(&ws.collections, id).is_some() {
                requests.push(id);
            }
        }
        let mut app = App::with_workspace(ws, temp_path(name), Vec::new());
        for id in &requests {
            app.open_tab(*id);
        }
        (app, requests)
    }

    fn command_modifiers() -> Modifiers {
        if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        }
    }

    fn key_press(key: Key, modifiers: Modifiers) -> egui::RawInput {
        let mut input = egui::RawInput {
            modifiers,
            ..egui::RawInput::default()
        };
        input.events.push(egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        });
        input
    }

    #[test]
    fn shell_frames_do_not_panic_with_palette_toasts_and_layouts() {
        let (mut app, requests) = sample_app_with_tabs("shell");
        let ctx = egui::Context::default();
        let run = |app: &mut App| {
            for _ in 0..2 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.frame(ui));
            }
        };
        run(&mut app);
        app.palette.open_now();
        run(&mut app);
        app.palette.query = "po".into();
        run(&mut app);
        app.palette.query = "zzzzzz".into();
        run(&mut app);
        app.palette.open = false;
        app.ws.settings.layout = PaneLayout::SideBySide;
        app.ws.settings.dark_mode = false;
        app.toast_info("Saved");
        app.toast_error("Something failed");
        app.focus_url = true;
        run(&mut app);
        assert!(!app.focus_url);
        app.history.push(HistoryEntry {
            url: "http://example.test/".into(),
            sent_at_ms: now_ms() - 5_000,
            ..HistoryEntry::default()
        });
        for id in requests {
            app.close_tab(id);
        }
        run(&mut app);
        assert!(app.ws.open_tabs.is_empty());
    }

    #[test]
    fn tab_shortcuts_pick_and_cycle_tabs() {
        let (mut app, requests) = sample_app_with_tabs("tab-shortcuts");
        assert!(requests.len() >= 3);
        app.select_tab_number(2);
        assert_eq!(app.ws.active_tab, Some(app.ws.open_tabs[1]));
        app.select_tab_number(9);
        assert_eq!(app.ws.active_tab, app.ws.open_tabs.last().copied());
        app.cycle_tab(1);
        assert_eq!(app.ws.active_tab, app.ws.open_tabs.first().copied());
        app.cycle_tab(-1);
        assert_eq!(app.ws.active_tab, app.ws.open_tabs.last().copied());
        let before = app.ws.active_tab;
        app.select_tab_number(0);
        assert_eq!(app.ws.active_tab, before);
    }

    #[test]
    fn keyboard_shortcuts_open_the_palette_and_switch_tabs() {
        let (mut app, _) = sample_app_with_tabs("keys");
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(key_press(Key::K, command_modifiers()), |ui| app.frame(ui));
        assert!(app.palette.open);
        let _ = ctx.run_ui(key_press(Key::P, command_modifiers()), |ui| app.frame(ui));
        assert!(!app.palette.open);
        let _ = ctx.run_ui(key_press(Key::Num1, command_modifiers()), |ui| {
            app.frame(ui)
        });
        assert_eq!(app.ws.active_tab, app.ws.open_tabs.first().copied());
        let _ = ctx.run_ui(key_press(Key::L, command_modifiers()), |ui| app.frame(ui));
        assert!(
            !app.focus_url,
            "the URL focus request is consumed by the frame"
        );
    }

    #[test]
    fn sidebar_shortcut_persists_only_for_wide_windows() {
        let mut app = screenshots::sample_app("keyboard-sidebar");
        let ctx = egui::Context::default();
        for width in [1120., 510.] {
            let mut input = key_press(Key::B, command_modifiers());
            input.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 550.)));
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
            assert!(app.ws.settings.sidebar_hidden);
            assert_eq!(app.compact_sidebar, width < COMPACT_WINDOW);
        }
        assert!(app.save_at.is_some());
    }

    #[test]
    fn quick_entry_shortcut_and_enter_open_a_draft_without_a_send() {
        let mut app = screenshots::sample_app("keyboard-quick");
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(key_press(Key::L, command_modifiers()), |ui| app.frame(ui));
        assert!(ctx.memory(|m| m.has_focus(Id::new("rustman_quick_entry"))));
        let paste = egui::RawInput {
            events: vec![egui::Event::Paste("https://example.test?x=y".into())],
            ..Default::default()
        };
        let _ = ctx.run_ui(paste, |ui| app.frame(ui));
        assert_eq!(app.quick_url, "https://example.test?x=y");
        let _ = ctx.run_ui(key_press(Key::Enter, Modifiers::NONE), |ui| app.frame(ui));
        let _ = ctx.run_ui(Default::default(), |ui| app.frame(ui));
        let id = app.active_request().expect("the draft opens");
        assert_eq!(
            tree::find_request(&app.ws.collections, id)
                .unwrap()
                .request
                .params[0]
                .value,
            "y"
        );
        assert!(app.history.is_empty());
        assert!(app.tabs[&id].in_flight.is_none());
    }

    #[test]
    fn multiline_curl_paste_opens_the_import_preview() {
        let mut app = screenshots::sample_app("keyboard-curl");
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(key_press(Key::L, command_modifiers()), |ui| app.frame(ui));
        let paste = egui::RawInput {
            events: vec![egui::Event::Paste(
                "curl https://example.test \\\n -X POST".into(),
            )],
            ..Default::default()
        };
        let _ = ctx.run_ui(paste, |ui| app.frame(ui));
        assert!(app.curl_import.open);
        assert!(app.quick_url.is_empty());
        assert!(app.history.is_empty() && app.ws.open_tabs.is_empty());
    }

    #[test]
    fn find_shortcut_selects_response_and_enter_never_sends() {
        let mut app = screenshots::sample_app("keyboard-find");
        let id = screenshots::open_with(
            &mut app,
            "Create JSON",
            Some(Ok(screenshots::json_response())),
            rustman_editor::RequestTab::Body,
        );
        app.tabs.get_mut(&id).unwrap().response.select_checks();
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| app.frame(ui));
        let _ = ctx.run_ui(key_press(Key::F, command_modifiers()), |ui| app.frame(ui));
        let focus = ctx.memory(|m| m.focused()).expect("search takes focus");
        assert!(app.tabs[&id].compact_response);
        let text = egui::RawInput {
            events: vec![egui::Event::Text("Rustman".into())],
            ..Default::default()
        };
        let _ = ctx.run_ui(text, |ui| app.frame(ui));
        let _ = ctx.run_ui(key_press(Key::Enter, Modifiers::NONE), |ui| app.frame(ui));
        assert!(ctx.memory(|m| m.has_focus(focus)));
        assert!(app.tabs[&id].in_flight.is_none() && app.history.is_empty());
        let _ = ctx.run_ui(key_press(Key::Escape, Modifiers::NONE), |ui| app.frame(ui));
        assert!(!ctx.memory(|m| m.has_focus(focus)));
        let _ = ctx.run_ui(key_press(Key::L, command_modifiers()), |ui| app.frame(ui));
        assert!(ctx.memory(|m| m.focused()).is_some_and(|id| id != focus));
    }

    #[test]
    fn new_request_shortcut_focuses_the_url_even_with_the_sidebar_hidden() {
        let mut app = screenshots::sample_app("keyboard-new");
        app.ws.settings.sidebar_hidden = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(key_press(Key::N, command_modifiers()), |ui| app.frame(ui));
        let input = egui::RawInput {
            events: vec![egui::Event::Text("https://example.test/".into())],
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.frame(ui));
        let id = app.active_request().unwrap();
        assert_eq!(
            tree::find_request(&app.ws.collections, id)
                .unwrap()
                .request
                .url,
            "https://example.test/"
        );
    }

    #[test]
    fn invalid_curl_paste_does_not_replace_an_existing_url_or_its_params() {
        let mut app = screenshots::sample_app("paste-url");
        let ctx = egui::Context::default();
        let id = screenshots::open_with(
            &mut app,
            "List query",
            None,
            rustman_editor::RequestTab::Params,
        );
        let before = tree::find_request(&app.ws.collections, id).unwrap().clone();
        let _ = ctx.run_ui(key_press(Key::L, command_modifiers()), |ui| app.frame(ui));
        for text in [
            "curl -H 'unfinished",
            "curl -X PUT 'https://example.test/data?x=3'",
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Paste(text.into())],
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
            let item = tree::find_request(&app.ws.collections, id).unwrap();
            if text.contains("unfinished") {
                assert_eq!(item, &before);
                assert!(app.toasts.last().unwrap().error);
            } else {
                assert_eq!(item.request.method, rustman_core::Method::Put);
                assert_eq!(item.request.params[0].value, "3");
                assert_eq!(item.request.checks, before.request.checks);
            }
            assert!(app.history.is_empty());
        }
    }

    #[test]
    fn shortcuts_are_blocked_while_the_palette_is_open() {
        let (mut app, _) = sample_app_with_tabs("palette-modal");
        let ctx = egui::Context::default();
        let tabs_before = app.ws.open_tabs.clone();
        let active_before = app.ws.active_tab;
        let _ = ctx.run_ui(key_press(Key::K, command_modifiers()), |ui| app.frame(ui));
        assert!(app.palette.open);
        for key in [Key::W, Key::N, Key::Num1, Key::L] {
            let _ = ctx.run_ui(key_press(key, command_modifiers()), |ui| app.frame(ui));
        }
        assert!(app.palette.open);
        assert_eq!(app.ws.open_tabs, tabs_before);
        assert_eq!(app.ws.active_tab, active_before);
        assert!(!app.focus_url);
        let _ = ctx.run_ui(key_press(Key::K, command_modifiers()), |ui| app.frame(ui));
        assert!(!app.palette.open);
    }

    #[test]
    fn palette_commands_change_the_app_state() {
        let (mut app, requests) = sample_app_with_tabs("palette-commands");
        let ctx = egui::Context::default();
        let dark = app.ws.settings.dark_mode;
        app.run_palette_target(
            palette::Target::Command(palette::Command::ToggleTheme),
            &ctx,
        );
        assert_eq!(app.ws.settings.dark_mode, !dark);
        app.run_palette_target(
            palette::Target::Command(palette::Command::ToggleLayout),
            &ctx,
        );
        assert_eq!(app.ws.settings.layout, PaneLayout::SideBySide);
        app.run_palette_target(
            palette::Target::Command(palette::Command::ToggleLayout),
            &ctx,
        );
        assert_eq!(app.ws.settings.layout, PaneLayout::Stacked);
        app.run_palette_target(palette::Target::Command(palette::Command::Cookies), &ctx);
        assert!(app.cookie_win.open);
        app.run_palette_target(palette::Target::Command(palette::Command::Settings), &ctx);
        assert!(app.settings_open);
        app.run_palette_target(
            palette::Target::Command(palette::Command::Environments),
            &ctx,
        );
        assert!(app.env_win.open);
        app.run_palette_target(palette::Target::Command(palette::Command::ImportCurl), &ctx);
        assert!(app.curl_import.open);
        app.history.push(HistoryEntry::default());
        app.run_palette_target(
            palette::Target::Command(palette::Command::ClearHistory),
            &ctx,
        );
        // Clearing from the palette also needs an explicit confirmation.
        assert_eq!(app.history.len(), 1);
        assert!(!app.history_dirty);
        app.handle_sidebar(SidebarAction::HistoryClear, &ctx);
        assert!(app.history.is_empty());
        assert!(app.history_dirty);
        let before = app.ws.collections[0].items.len();
        app.run_palette_target(palette::Target::Command(palette::Command::NewRequest), &ctx);
        assert!(app.ws.open_tabs.len() > requests.len());
        assert!(!app.ws.collections.is_empty() && app.ws.collections[0].items.len() >= before);
        app.run_palette_target(palette::Target::Request(requests[0]), &ctx);
        assert_eq!(app.ws.active_tab, Some(requests[0]));
    }

    #[test]
    fn reordering_tabs_keeps_the_active_tab() {
        let (mut app, requests) = sample_app_with_tabs("reorder");
        assert!(requests.len() >= 3);
        let active = app.ws.active_tab;
        let first = app.ws.open_tabs[0];
        assert!(tabs::move_tab(&mut app.ws.open_tabs, 0, 3));
        assert_eq!(app.ws.open_tabs[2], first);
        assert_eq!(app.ws.active_tab, active);
    }
}
