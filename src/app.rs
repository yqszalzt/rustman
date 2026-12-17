//! Application state and top-level layout.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align2, Color32, ComboBox, CornerRadius, FontId, Frame, Id, Key, Margin, Modifiers,
    Order, Rect, RichText, ScrollArea, Sense, Spinner, Stroke, StrokeKind, TextStyle,
    TextureFilter, TextureHandle, TextureOptions, Ui, Vec2,
};
use rustman_core::{AuthKind, Folder, Node, NodeId, RequestItem, ResponseData, Workspace};
use rustman_editor::EditorOutput;
use rustman_engine as engine;
use rustman_response::{ResponseOutput, ResponseView};
use rustman_sidebar::SidebarAction;
use rustman_store::{storage, tree};
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

#[cfg(test)]
mod screenshots;

type SendResult = Result<ResponseData, String>;
type SendMessage = (NodeId, u64, SendResult);

const SAVE_DELAY: Duration = Duration::from_secs(1);
const SAVE_RETRY: Duration = Duration::from_secs(10);
const TOAST_INFO: Duration = Duration::from_secs(3);
const TOAST_ERROR: Duration = Duration::from_secs(7);
const MAX_TOASTS: usize = 4;
const SIDEBAR_WIDTH: f32 = 290.0;
const TAB_STRIP_HEIGHT: f32 = 36.0;
const REQUEST_PANE_ID: &str = "rustman_request_pane";

/// Per-tab runtime state (not persisted).
#[derive(Default)]
struct TabRuntime {
    editor: rustman_editor::EditorState,
    response: rustman_response::ResponseState,
    result: Option<SendResult>,
    generation: u64,
    in_flight: Option<u64>,
}

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

pub struct App {
    ws: Workspace,
    path: PathBuf,
    sidebar: rustman_sidebar::SidebarState,
    env_win: rustman_panels::EnvWindowState,
    settings_open: bool,
    tabs: HashMap<NodeId, TabRuntime>,
    tx: Sender<SendMessage>,
    rx: Receiver<SendMessage>,
    next_gen: u64,
    /// When the next autosave is due; `None` when everything is saved.
    save_at: Option<Instant>,
    /// The last save failed (errors are toasted once per failure streak).
    save_failed: bool,
    toasts: Vec<Toast>,
    applied_dark: Option<bool>,
    /// App logo for the top bar and the welcome screen; `None` when it could not be decoded.
    logo: Option<TextureHandle>,
    logo_loaded: bool,
    /// Width the sidebar starts with.
    sidebar_width: f32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let path = storage::default_path();
        let (ws, warning) = storage::load(&path);
        let mut app = Self::with_workspace(ws, path);
        if let Some(warning) = warning {
            app.toast_error(warning);
        }
        app.apply_theme(&cc.egui_ctx);
        app
    }

    fn with_workspace(mut ws: Workspace, path: PathBuf) -> Self {
        sanitize_tabs(&mut ws);
        let (tx, rx) = channel();
        Self {
            ws,
            path,
            sidebar: Default::default(),
            env_win: Default::default(),
            settings_open: false,
            tabs: HashMap::new(),
            tx,
            rx,
            next_gen: 0,
            save_at: None,
            save_failed: false,
            toasts: Vec::new(),
            applied_dark: None,
            logo: None,
            logo_loaded: false,
            sidebar_width: SIDEBAR_WIDTH,
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        self.load_logo(&ctx);
        self.poll_responses();
        self.handle_shortcuts(&ctx);
        let p = kit::pal(ui);

        egui::Panel::top("rustman_top_bar")
            .frame(
                Frame::new()
                    .fill(p.chrome)
                    .inner_margin(Margin::symmetric(12, 7)),
            )
            .show_inside(ui, |ui| self.top_bar(ui));

        egui::Panel::left("rustman_sidebar")
            .resizable(true)
            .default_size(self.sidebar_width)
            .size_range(220.0..=520.0)
            .frame(Frame::new().fill(p.chrome).inner_margin(Margin::same(8)))
            .show_inside(ui, |ui| {
                let actions = rustman_sidebar::show(
                    ui,
                    &self.ws.collections,
                    &mut self.sidebar,
                    self.ws.active_tab,
                );
                for action in actions {
                    self.handle_sidebar(action);
                }
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg))
            .show_inside(ui, |ui| self.central(ui));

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

        self.show_toasts(&ctx);
        self.autosave(&ctx);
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
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(logo) = &logo {
                    paint_logo(ui, logo, 24.0);
                }
                ui.label(
                    RichText::new("Rustman")
                        .size(16.0)
                        .color(kit::pal(ui).strong),
                );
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
                    .width(190.0)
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

    fn tab_strip(&mut self, ui: &mut Ui) {
        if self.ws.open_tabs.is_empty() {
            return;
        }
        let mut activate = None;
        let mut close = None;
        let mut close_others = None;
        let mut close_all = false;
        let p = kit::pal(ui);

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
                ScrollArea::horizontal()
                    .id_salt("rustman_tab_strip")
                    .auto_shrink([false, false])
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
                                let (tab, x) = tab_button(ui, lead, name, active, loading);
                                if tab.clicked() {
                                    activate = Some(id);
                                }
                                if tab.middle_clicked() || x.clicked() {
                                    close = Some(id);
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
                    });
            });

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

    fn request_view(&mut self, ui: &mut Ui, id: NodeId) {
        let ctx = ui.ctx().clone();
        let hint = inherit_hint(&self.ws.collections, id);
        let mut editor_out = EditorOutput::default();
        let mut response_out = ResponseOutput::default();

        let available = ui.available_height();
        let default_height = (available * 0.55).clamp(240.0, 400.0);
        let max_height = (available - 140.0).max(170.0);
        let pane = egui::Panel::top(REQUEST_PANE_ID)
            .resizable(true)
            .default_size(default_height)
            .size_range(160.0..=max_height)
            .frame(Frame::new().inner_margin(Margin {
                left: 14,
                right: 14,
                top: 10,
                bottom: 8,
            }))
            .show_inside(ui, |ui| {
                let rt = self.tabs.entry(id).or_default();
                if let Some(item) = tree::find_request_mut(&mut self.ws.collections, id) {
                    // Scope widget ids per request so focus and undo history stay in their tab.
                    editor_out = ui
                        .push_id(id, |ui| {
                            rustman_editor::show(
                                ui,
                                item,
                                &mut rt.editor,
                                rt.in_flight.is_some(),
                                &hint,
                            )
                        })
                        .inner;
                }
            });
        let split = pane.response.rect;

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin {
                left: 14,
                right: 14,
                top: 8,
                bottom: 10,
            }))
            .show_inside(ui, |ui| {
                let rt = self.tabs.entry(id).or_default();
                let view = if rt.in_flight.is_some() {
                    ResponseView::Loading
                } else {
                    match &rt.result {
                        None => ResponseView::Empty,
                        Some(Ok(resp)) => ResponseView::Done(resp),
                        Some(Err(e)) => ResponseView::Error(e),
                    }
                };
                response_out = ui
                    .push_id(id, |ui| {
                        rustman_response::show(ui, &mut rt.response, view, rt.generation)
                    })
                    .inner;
            });
        paint_split_grip(ui, split);

        if editor_out.changed {
            self.mark_dirty();
        }
        if editor_out.send {
            self.send(id, &ctx);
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

    fn welcome(&mut self, ui: &mut Ui) {
        let p = kit::pal(ui);
        let logo = self.logo.clone();
        let mut create = false;
        let cmd = if ui.ctx().os() == egui::os::OperatingSystem::Mac {
            "⌘"
        } else {
            "Ctrl+"
        };
        ui.vertical_centered(|ui| {
            let top = (ui.available_height() * 0.16).clamp(12.0, 110.0);
            ui.add_space(top);
            if let Some(logo) = &logo {
                paint_logo(ui, logo, 72.0);
                ui.add_space(8.0);
            }
            ui.label(
                RichText::new("Welcome to Rustman")
                    .size(22.0)
                    .color(p.strong),
            );
            ui.label(
                RichText::new("Pick a request in the sidebar or create a new one").color(p.muted),
            );
            ui.add_space(14.0);
            if kit::accent_button(ui, "New request").clicked() {
                create = true;
            }
            ui.add_space(22.0);
            for (keys, what) in [
                ("Enter", "Send request"),
                ("N", "New request"),
                ("S", "Save now"),
                ("W", "Close tab"),
            ] {
                shortcut_row(ui, &format!("{cmd}{keys}"), what);
            }
            ui.add_space(18.0);
            ui.label(
                RichText::new(format!("Workspace file: {}", self.path.display()))
                    .small()
                    .color(p.muted),
            );
        });
        if create {
            self.new_request_shortcut();
        }
    }

    // ---- requests ------------------------------------------------------------------------

    fn prepare_request(&self, id: NodeId) -> Result<engine::Prepared, String> {
        let cols = &self.ws.collections;
        let item = tree::find_request(cols, id).ok_or("Request not found")?;
        let ancestors = tree::ancestors(cols, id).unwrap_or_default();
        let chain: Vec<&rustman_core::Auth> = ancestors.iter().rev().map(|f| &f.auth).collect();
        let auth = engine::resolve_auth(&item.request.auth, &chain);
        let collection_vars = tree::collection_of(cols, id).map_or(&[][..], |c| &c.variables[..]);
        let env_vars = self.ws.active_env().map(|e| &e.variables[..]);
        let vars = engine::collect_vars(collection_vars, env_vars);
        engine::prepare(&item.request, &auth, &vars)
    }

    fn send(&mut self, id: NodeId, ctx: &egui::Context) {
        if self.tabs.get(&id).is_some_and(|t| t.in_flight.is_some()) {
            return;
        }
        let prepared = self.prepare_request(id);
        self.next_gen += 1;
        let generation = self.next_gen;
        let settings = self.ws.settings.clone();
        let rt = self.tabs.entry(id).or_default();
        rt.generation = generation;
        match prepared {
            Err(e) => {
                rt.in_flight = None;
                rt.result = Some(Err(e));
            }
            Ok(prepared) => {
                let tx = self.tx.clone();
                let repaint = ctx.clone();
                let spawned = std::thread::Builder::new()
                    .name("rustman-request".into())
                    .spawn(move || {
                        let result = engine::execute(&prepared, &settings);
                        // The receiver only disappears when the app is closing.
                        let _ = tx.send((id, generation, result));
                        repaint.request_repaint();
                    });
                match spawned {
                    Ok(_) => {
                        rt.in_flight = Some(generation);
                        rt.result = None;
                    }
                    Err(e) => {
                        rt.in_flight = None;
                        rt.result = Some(Err(format!("Could not start the request: {e}")));
                    }
                }
            }
        }
    }

    fn cancel(&mut self, id: NodeId) {
        if let Some(rt) = self.tabs.get_mut(&id) {
            rt.in_flight = None;
        }
    }

    fn poll_responses(&mut self) {
        while let Ok((id, generation, result)) = self.rx.try_recv() {
            if let Some(rt) = self.tabs.get_mut(&id) {
                if rt.in_flight == Some(generation) {
                    rt.in_flight = None;
                    rt.generation = generation;
                    rt.result = Some(result);
                }
            }
        }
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
            std::fs::write(&path, &resp.body)
                .map(|()| {
                    format!(
                        "Saved {} to {}",
                        kit::human_size(resp.body.len()),
                        path.display()
                    )
                })
                .map_err(|e| format!("Could not save the file: {e}"))
        };
        match outcome {
            Ok(msg) => self.toast_info(msg),
            Err(msg) => self.toast_error(msg),
        }
    }

    // ---- tree and tabs -------------------------------------------------------------------

    fn handle_sidebar(&mut self, action: SidebarAction) {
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
        let cols = &self.ws.collections;
        let parent = self
            .ws
            .active_tab
            .and_then(|a| tree::collection_of(cols, a))
            .or_else(|| cols.first())
            .map(|c| c.id);
        let parent = match parent {
            Some(id) => id,
            None => {
                let col = Folder::new_collection("My Collection");
                let id = col.id;
                self.ws.collections.push(col);
                id
            }
        };
        self.new_request_in(parent);
    }

    fn open_tab(&mut self, id: NodeId) {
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
            .set_title("Export collection")
            .add_filter("Postman collection", &["json"])
            .set_file_name(file_name)
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, json) {
            Ok(()) => self.toast_info(format!("Exported to {}", path.display())),
            Err(e) => self.toast_error(format!("Could not write the file: {e}")),
        }
    }

    // ---- shortcuts, theme, toasts, saving ------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (send, save, close, new) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::Enter),
                i.consume_key(Modifiers::COMMAND, Key::S),
                i.consume_key(Modifiers::COMMAND, Key::W),
                i.consume_key(Modifiers::COMMAND, Key::N),
            )
        });
        if send {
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
        self.toasts.push(Toast {
            text,
            error,
            until: Instant::now() + ttl,
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until).min() else {
            return;
        };
        egui::Area::new(Id::new("rustman_toasts"))
            .anchor(Align2::RIGHT_BOTTOM, [-16.0, -16.0])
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
                    Frame::new()
                        .fill(ui.visuals().window_fill)
                        .stroke(Stroke::new(1.0, kit::mix(p.border_strong, color, 0.55)))
                        .corner_radius(CornerRadius::same(8))
                        .shadow(ui.visuals().popup_shadow)
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.horizontal(|ui| {
                                kit::icon(ui, icon, 15.0, color);
                                ui.label(RichText::new(&toast.text).color(p.text));
                            });
                        });
                    ui.add_space(6.0);
                }
            });
        ctx.request_repaint_after(next.saturating_duration_since(now));
    }

    /// Schedules an autosave `SAVE_DELAY` after the latest change.
    fn mark_dirty(&mut self) {
        self.save_at = Some(Instant::now() + SAVE_DELAY);
    }

    /// Saves now. On failure the changes stay pending and the save is retried later.
    fn save_now(&mut self, announce: bool) {
        match storage::save(&self.path, &self.ws) {
            Ok(()) => {
                self.save_at = None;
                self.save_failed = false;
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
        let Some(due) = self.save_at else {
            return;
        };
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_now(false);
            return;
        }
        let now = Instant::now();
        if now >= due {
            self.save_now(false);
        } else {
            ctx.request_repaint_after(due - now);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

// ---- helpers -----------------------------------------------------------------------------

/// What a tab shows in front of its name.
#[derive(Clone, Copy)]
enum TabLead {
    Method(rustman_core::Method),
    Folder { collection: bool },
}

/// One tab of the strip: lead, name and a close button (a spinner while the request runs).
/// Returns the responses of the tab itself and of its close button.
fn tab_button(
    ui: &mut Ui,
    lead: TabLead,
    name: &str,
    active: bool,
    loading: bool,
) -> (egui::Response, egui::Response) {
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
    let (rect, tab) = ui.allocate_exact_size(vec2(width, TAB_STRIP_HEIGHT), Sense::click());
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - 8.0 - CLOSE / 2.0, rect.center().y),
        Vec2::splat(CLOSE),
    );
    let x = ui.interact(close_rect, tab.id.with("close"), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = tab.hovered() || x.hovered();
        let painter = ui.painter();
        if active {
            painter.rect_filled(rect, CornerRadius::ZERO, p.bg);
            painter.hline(
                rect.x_range(),
                rect.top() + 1.0,
                Stroke::new(2.0, kit::ACCENT),
            );
        } else if hovered {
            painter.rect_filled(rect.shrink2(vec2(2.0, 5.0)), CornerRadius::same(6), p.hover);
        }
        painter.vline(
            rect.right() - 0.5,
            rect.y_range().shrink(10.0),
            Stroke::new(1.0, p.border),
        );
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
        painter.galley(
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
            kit::paint_icon_button(ui, close_rect, &x, Icon::Close, 10.0);
        }
    }
    (tab.on_hover_text(name), x.on_hover_text("Close tab"))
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
        Stroke::new(1.0, p.bg),
        StrokeKind::Outside,
    );
}

/// One line of the shortcut list: a keycap and what it does.
fn shortcut_row(ui: &mut Ui, keys: &str, what: &str) {
    const KEYS_COLUMN: f32 = 118.0;
    let p = kit::pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(280.0, 28.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(keys.to_owned(), FontId::monospace(12.0), p.text);
    let cap = Rect::from_min_size(
        pos2(
            rect.left() + KEYS_COLUMN - galley.size().x - 16.0,
            rect.center().y - 11.0,
        ),
        vec2(galley.size().x + 16.0, 22.0),
    );
    painter.rect(
        cap,
        CornerRadius::same(5),
        p.raised,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
    painter.galley(cap.center() - galley.size() / 2.0, galley, p.text);
    painter.text(
        pos2(rect.left() + KEYS_COLUMN + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        what,
        TextStyle::Body.resolve(ui.style()),
        p.muted,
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
    use rustman_core::{Auth, Settings};

    fn temp_path(name: &str) -> PathBuf {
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
        let mut app = App::with_workspace(Workspace::default(), dir);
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
    fn headless_frames_do_not_panic() {
        let path = temp_path("headless");
        let mut ws = rustman_store::sample::sample_workspace();
        ws.settings = Settings::default();
        let ids = tree::descendant_ids(&Node::Folder(ws.collections[0].clone()));
        let mut app = App::with_workspace(ws, path.clone());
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
        run(&mut app);
        let request = app.active_request().or_else(|| {
            ids.iter()
                .copied()
                .find(|id| tree::find_request(&app.ws.collections, *id).is_some())
        });
        if let Some(id) = request {
            app.open_tab(id);
            let rt = app.tabs.entry(id).or_default();
            rt.result = Some(Ok(ResponseData {
                status: 200,
                status_text: "OK".into(),
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: br#"{"ok":true}"#.to_vec(),
                elapsed_ms: 12,
                final_url: "http://h/".into(),
            }));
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
}
