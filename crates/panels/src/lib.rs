//! Folder settings, environments, settings, cookie manager and cURL import windows.

mod common;
pub mod cookies;

use egui::{
    vec2, Align, DragValue, Frame, Grid, Id, Layout, Margin, Modal, RichText, ScrollArea, Sense,
    Sides, TextEdit, TextStyle, Window,
};
use rustman_core::{new_id, Environment, Folder, NodeId, PaneLayout, Settings};
use rustman_curl::{parse_curl, ParsedCurl};
use rustman_ui_kit::{
    accent_button, accent_button_sized, auth_editor, caption, checkbox, danger_button, divider,
    empty_state, ghost_button, icon, input, kv_table, mix, muted, pal, pill, readable, segmented,
    semibold_font, tab_bar, Icon, KvOptions, DANGER, HEIGHT_MD, HEIGHT_SM, RADIUS_MD, SUCCESS,
    WARNING,
};

use common::{cancel_button, check_row, list_row, modal_title, Trailing};

pub use cookies::{cookies_window, parse_expires_input, CookieWindowState};

const ENV_WINDOW_SIZE: egui::Vec2 = vec2(760.0, 440.0);
const ENV_LIST_WIDTH: f32 = 200.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FolderTab {
    #[default]
    Authorization,
    Variables,
}

pub fn folder_editor(
    ui: &mut egui::Ui,
    folder: &mut Folder,
    is_collection: bool,
    inherit_hint: &str,
) -> bool {
    let mut changed = false;
    let tab_id = Id::new(("folder_tab", folder.id));

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (glyph, label) = if is_collection {
            (Icon::Collection, "COLLECTION")
        } else {
            (Icon::Folder, "FOLDER")
        };
        icon(ui, glyph, 13.0, muted(ui));
        caption(ui, label);
    });
    changed |= ui
        .add(
            TextEdit::singleline(&mut folder.name)
                .id_salt(("rustman_folder_name", folder.id))
                .font(semibold_font(ui, 19.0))
                .text_color(pal(ui).strong)
                .frame(Frame::NONE)
                .desired_width(ui.available_width()),
        )
        .changed();
    ui.add_space(2.0);

    let mut tab = ui.data_mut(|d| *d.get_temp_mut_or_default::<FolderTab>(tab_id));
    let mut tabs = vec![(FolderTab::Authorization, "Authorization".to_owned())];
    if is_collection {
        tabs.push((FolderTab::Variables, "Variables".to_owned()));
    }
    tab_bar(ui, &mut tab, &tabs);
    ui.data_mut(|d| d.insert_temp(tab_id, tab));

    match tab {
        FolderTab::Authorization => {
            ui.label(
                RichText::new(
                    "This auth is used by every request inside that is set to “Inherit auth from parent”.",
                )
                .color(muted(ui)),
            );
            changed |= auth_editor(
                ui,
                ("folder_auth", folder.id),
                &mut folder.auth,
                !is_collection,
                inherit_hint,
            );
        }
        FolderTab::Variables => {
            ui.label(
                RichText::new(
                    "Use as {{name}} anywhere in requests. Environment variables with the same name win.",
                )
                .color(muted(ui)),
            );
            let opts = KvOptions {
                key_hint: "Variable",
                value_hint: "Initial value",
                ..KvOptions::default()
            };
            changed |= kv_table(ui, ("folder_vars", folder.id), &mut folder.variables, &opts);
        }
    }
    changed
}

#[derive(Default)]
pub struct EnvWindowState {
    pub open: bool,
    selected: Option<NodeId>,
    confirm_delete: Option<NodeId>,
}

enum EnvAction {
    New,
    Select(NodeId),
    SetActive(NodeId),
    Duplicate(NodeId),
    Delete(NodeId),
}

fn env_list(
    ui: &mut egui::Ui,
    state: &EnvWindowState,
    envs: &[Environment],
    active: Option<NodeId>,
    compact: bool,
) -> Option<EnvAction> {
    let mut action = None;

    if compact {
        ui.horizontal(|ui| {
            let selected = state
                .selected
                .and_then(|id| envs.iter().find(|e| e.id == id))
                .map_or("Select environment", |e| e.name.as_str());
            egui::ComboBox::from_id_salt("env_selector")
                .selected_text(selected)
                .truncate()
                .width((ui.available_width() - 108.).max(96.))
                .show_ui(ui, |ui| {
                    for env in envs.iter() {
                        if ui
                            .selectable_label(state.selected == Some(env.id), &env.name)
                            .clicked()
                        {
                            action = Some(EnvAction::Select(env.id));
                        }
                    }
                });
            if accent_button(ui, "+ New").clicked() {
                action = Some(EnvAction::New);
            }
        });
        ui.add_space(4.);
    } else {
        egui::Panel::left("rustman_env_list")
            .resizable(false)
            .exact_size(ENV_LIST_WIDTH)
            .frame(Frame::new().inner_margin(Margin {
                left: 0,
                right: 10,
                top: 2,
                bottom: 0,
            }))
            .show_inside(ui, |ui| {
                let new_size = vec2(ui.available_width(), HEIGHT_MD);
                if accent_button_sized(ui, "+ New environment", new_size).clicked() {
                    action = Some(EnvAction::New);
                }
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("rustman_env_list_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for env in envs.iter() {
                                let id = env.id;
                                let trailing = if active == Some(id) {
                                    Trailing::Dot(SUCCESS)
                                } else {
                                    Trailing::None
                                };
                                let response =
                                    list_row(ui, state.selected == Some(id), &env.name, &trailing);
                                if response.clicked() {
                                    action = Some(EnvAction::Select(id));
                                }
                                response.context_menu(|ui| {
                                    if ui.button("Set active").clicked() {
                                        action = Some(EnvAction::SetActive(id));
                                        ui.close();
                                    }
                                    if ui.button("Duplicate").clicked() {
                                        action = Some(EnvAction::Duplicate(id));
                                        ui.close();
                                    }
                                    if ui.button("Delete").clicked() {
                                        action = Some(EnvAction::Delete(id));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
            });
    }

    action
}

pub fn environments_window(
    ctx: &egui::Context,
    state: &mut EnvWindowState,
    envs: &mut Vec<Environment>,
    active: &mut Option<NodeId>,
) -> bool {
    let mut changed = false;
    let mut open = state.open;

    let screen = ctx.content_rect();
    let size = ENV_WINDOW_SIZE.min(screen.size() - vec2(32.0, 96.0));
    let default_pos = (screen.center() - size / 2.0 - vec2(0.0, 24.0)).max(screen.min);
    Window::new("Environments")
        .open(&mut open)
        .default_size(size)
        .default_pos(default_pos)
        .min_size(vec2(520.0, 260.0).min(size))
        .resizable(true)
        .collapsible(false)
        .show(ctx, |ui| {
            let selected_exists = state
                .selected
                .is_some_and(|id| envs.iter().any(|e| e.id == id));
            if !selected_exists {
                state.selected = match *active {
                    Some(id) if envs.iter().any(|e| e.id == id) => Some(id),
                    _ => envs.first().map(|e| e.id),
                };
            }
            let compact = ui.available_width() < 550.0;
            let mut action = env_list(ui, state, envs, *active, compact);
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(Margin {
                    left: if compact { 0 } else { 12 },
                    right: 2,
                    top: 2,
                    bottom: 0,
                }))
                .show_inside(ui, |ui| {
                    let selected = state
                        .selected
                        .and_then(|id| envs.iter().position(|e| e.id == id));
                    match selected {
                        None => empty_state(
                            ui,
                            Icon::Globe,
                            "No environment selected",
                            "Create one to switch between dev / staging / prod",
                        ),
                        Some(index) => {
                            let env = &mut envs[index];
                            let env_id = env.id;
                            changed |= ui
                                .add(
                                    input(&mut env.name)
                                        .id_salt(("rustman_env_name", env_id))
                                        .hint_text("Name")
                                        .desired_width(ui.available_width()),
                                )
                                .changed();
                            ui.add_space(2.0);
                            let (set_active, (duplicate, delete)) = Sides::new().show(
                                ui,
                                |ui| {
                                    if *active == Some(env_id) {
                                        pill(ui, "Active", SUCCESS);
                                        false
                                    } else {
                                        ghost_button(ui, "Set active").clicked()
                                    }
                                },
                                |ui| {
                                    ui.horizontal(|ui| {
                                        let duplicate = ghost_button(ui, "Duplicate").clicked();
                                        let delete = ghost_button_colored(ui, "Delete").clicked();
                                        (duplicate, delete)
                                    })
                                    .inner
                                },
                            );
                            if set_active {
                                action = Some(EnvAction::SetActive(env_id));
                            }
                            if duplicate {
                                action = Some(EnvAction::Duplicate(env_id));
                            }
                            if delete {
                                action = Some(EnvAction::Delete(env_id));
                            }
                            ui.add_space(2.0);
                            if ui.available_height() >= 150.0 {
                                let hint =
                                    "Use {{name}} in the URL, headers, authorization or body.";
                                ui.label(RichText::new(hint).color(muted(ui)));
                            }
                            ui.add_space(2.0);
                            let opts = KvOptions {
                                key_hint: "Variable",
                                ..KvOptions::default()
                            };
                            ScrollArea::vertical()
                                .id_salt("rustman_env_vars_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    changed |= kv_table(
                                        ui,
                                        ("env_vars", env_id),
                                        &mut env.variables,
                                        &opts,
                                    );
                                });
                        }
                    }
                });

            if let Some(action) = action {
                match action {
                    EnvAction::New => {
                        let env = Environment::new("New Environment");
                        state.selected = Some(env.id);
                        envs.push(env);
                        changed = true;
                    }
                    EnvAction::Select(id) => state.selected = Some(id),
                    EnvAction::SetActive(id) => {
                        *active = Some(id);
                        changed = true;
                    }
                    EnvAction::Duplicate(id) => {
                        changed |= duplicate_env(envs, id).is_some();
                    }
                    EnvAction::Delete(id) => state.confirm_delete = Some(id),
                }
            }
        });
    state.open = open;

    if let Some(id) = state.confirm_delete {
        match envs.iter().find(|e| e.id == id).map(|e| e.name.clone()) {
            None => state.confirm_delete = None,
            Some(name) => {
                let answer = Modal::new(Id::new("rustman_env_delete")).show(ctx, |ui| {
                    ui.set_width(320.0);
                    modal_title(ui, &format!("Delete environment “{name}”?"));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Requests that use its variables will no longer resolve them.",
                        )
                        .color(muted(ui)),
                    );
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
                    changed |= delete_env(envs, active, id);
                    if state.selected == Some(id) {
                        state.selected = None;
                    }
                    state.confirm_delete = None;
                } else if cancel || answer.should_close() {
                    state.confirm_delete = None;
                }
            }
        }
    }
    changed
}

const SETTINGS_LABEL_WIDTH: f32 = 150.0;

/// A settings section: a small caption above a two-column grid.
fn settings_section(ui: &mut egui::Ui, title: &str, first: bool, rows: impl FnOnce(&mut egui::Ui)) {
    if !first {
        ui.add_space(8.0);
        divider(ui);
        ui.add_space(8.0);
    }
    caption(ui, title);
    ui.add_space(4.0);
    Grid::new(("rustman_settings", title))
        .num_columns(2)
        .spacing([20.0, 8.0])
        .min_col_width(SETTINGS_LABEL_WIDTH)
        .min_row_height(HEIGHT_SM)
        .show(ui, rows);
}

pub fn settings_window(ctx: &egui::Context, open: &mut bool, settings: &mut Settings) -> bool {
    let mut changed = false;
    let screen = ctx.content_rect();
    let default_pos = (screen.center() - vec2(214.0, 253.0)).max(screen.min);
    Window::new("Settings")
        .open(open)
        .max_height((screen.height() - 80.).max(140.))
        .vscroll(true)
        .default_pos(default_pos)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            settings_section(ui, "REQUESTS", true, |ui| {
                ui.label("Request timeout");
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(
                            DragValue::new(&mut settings.timeout_secs)
                                .range(0..=600)
                                .suffix(" s"),
                        )
                        .changed();
                    ui.label(RichText::new("0 = no overall limit").color(muted(ui)))
                        .on_hover_text(
                            "DNS resolution and connection setup keep their own time limits.",
                        );
                });
                ui.end_row();

                ui.label("Follow redirects");
                changed |= checkbox(ui, &mut settings.follow_redirects).changed();
                ui.end_row();

                ui.label("Verify TLS certificates");
                ui.horizontal(|ui| {
                    changed |= checkbox(ui, &mut settings.verify_tls).changed();
                    if !settings.verify_tls {
                        ui.label(
                            RichText::new("Insecure: certificates are not checked")
                                .color(readable(ui, WARNING)),
                        );
                    }
                });
                ui.end_row();
            });

            settings_section(ui, "DATA", false, |ui| {
                ui.label("Cookies");
                ui.vertical(|ui| {
                    changed |=
                        check_row(ui, &mut settings.send_cookies, "Send cookies from the jar");
                    changed |= check_row(
                        ui,
                        &mut settings.store_cookies,
                        "Save cookies from responses",
                    );
                });
                ui.end_row();

                ui.label("History");
                changed |= check_row(ui, &mut settings.save_history, "Save sent requests");
                ui.end_row();
            });

            settings_section(ui, "APPEARANCE", false, |ui| {
                ui.label("Theme");
                let themes = [
                    (true, Some(Icon::Moon), "Dark"),
                    (false, Some(Icon::Sun), "Light"),
                ];
                changed |= segmented(ui, &mut settings.dark_mode, &themes);
                ui.end_row();

                ui.label("Layout");
                let layouts = [
                    (PaneLayout::Stacked, Some(Icon::Rows), "Stacked"),
                    (PaneLayout::SideBySide, Some(Icon::Columns), "Side by side"),
                ];
                changed |= segmented(ui, &mut settings.layout, &layouts);
                ui.end_row();

                ui.label("Zoom");
                changed |= ui
                    .add(
                        DragValue::new(&mut settings.zoom_percent)
                            .range(50..=200)
                            .speed(10.0)
                            .suffix(" %"),
                    )
                    .changed();
                ui.end_row();
            });
            ui.allocate_exact_size(vec2(400.0, 0.0), Sense::hover());
        });
    changed
}

#[derive(Default)]
pub struct CurlImportState {
    pub open: bool,
    text: String,
    error: Option<String>,
}

impl CurlImportState {
    /// Fills the text box and the error line, as if the user had typed and imported it.
    pub fn prefill(&mut self, text: &str, error: Option<&str>) {
        self.text = text.to_owned();
        self.error = error.map(str::to_owned);
    }
}

/// Clears the parse error once the pasted text changes, so the message always matches the text.
fn after_curl_text_edit(state: &mut CurlImportState, changed: bool) {
    if changed {
        state.error = None;
    }
}

/// "Import cURL" modal. Returns the parsed request when the user imports a valid command;
/// an invalid command keeps the window open and shows the error.
pub fn curl_import_window(ctx: &egui::Context, state: &mut CurlImportState) -> Option<ParsedCurl> {
    if !state.open {
        return None;
    }
    let answer = Modal::new(Id::new("rustman_curl_import")).show(ctx, |ui| {
        let screen = ctx.content_rect();
        ui.set_width((screen.width() - 48.).clamp(280., 540.));
        let p = pal(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            icon(ui, Icon::Terminal, 16.0, p.accent_text);
            modal_title(ui, "Import cURL");
        });
        ui.add_space(2.0);
        ScrollArea::vertical()
            .id_salt("import_curl_content")
            .max_height((screen.height() - 126.).max(60.))
            .show(ui, |ui| {
                ui.label(
            RichText::new(
                "Paste a curl command, for example from “Copy as cURL” in the browser DevTools.",
            )
            .color(p.muted),
        );
                ui.add_space(8.0);
                let text = ui.add(
                    TextEdit::multiline(&mut state.text)
                        .font(TextStyle::Monospace)
                        .margin(Margin::same(10))
                        .desired_rows(10)
                        .desired_width(f32::INFINITY)
                        .hint_text("Paste a curl command"),
                );
                after_curl_text_edit(state, text.changed());
                if let Some(error) = &state.error {
                    ui.add_space(8.0);
                    let color = readable(ui, DANGER);
                    Frame::new()
                        .fill(mix(p.window, DANGER, 0.10))
                        .stroke(egui::Stroke::new(1.0_f32, mix(p.window, DANGER, 0.40)))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                icon(ui, Icon::Warning, 14.0, color);
                                ui.label(RichText::new(error).color(color));
                            });
                        });
                }
            });
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let import = accent_button(ui, "Import").clicked();
            let cancel = cancel_button(ui).clicked();
            (cancel, import)
        })
        .inner
    });
    let (cancel, import) = answer.inner;
    if import {
        match parse_curl(&state.text) {
            Ok(parsed) => {
                state.open = false;
                state.text.clear();
                state.error = None;
                return Some(parsed);
            }
            Err(error) => state.error = Some(error),
        }
    } else if cancel || answer.should_close() {
        state.open = false;
        state.error = None;
    }
    None
}

/// Frameless button with red text for destructive actions that still ask for confirmation.
pub(crate) fn ghost_button_colored(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let color = readable(ui, DANGER);
    ui.add(egui::Button::new(RichText::new(text).color(color)).frame_when_inactive(false))
}

pub fn duplicate_env(envs: &mut Vec<Environment>, id: NodeId) -> Option<NodeId> {
    let index = envs.iter().position(|e| e.id == id)?;
    let mut copy = envs[index].clone();
    copy.id = new_id();
    copy.name = format!("{} Copy", copy.name);
    let copy_id = copy.id;
    envs.insert(index + 1, copy);
    Some(copy_id)
}

pub fn delete_env(envs: &mut Vec<Environment>, active: &mut Option<NodeId>, id: NodeId) -> bool {
    let Some(index) = envs.iter().position(|e| e.id == id) else {
        return false;
    };
    envs.remove(index);
    if *active == Some(id) {
        *active = None;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::KeyValue;

    #[test]
    fn delete_active_env_clears_active() {
        let a = Environment::new("A");
        let b = Environment::new("B");
        let (a_id, b_id) = (a.id, b.id);
        let mut envs = vec![a, b];
        let mut active = Some(a_id);
        assert!(delete_env(&mut envs, &mut active, a_id));
        assert_eq!(active, None);
        assert_eq!(envs.len(), 1);
        assert_eq!(envs[0].id, b_id);
    }

    #[test]
    fn delete_other_env_keeps_active() {
        let a = Environment::new("A");
        let b = Environment::new("B");
        let (a_id, b_id) = (a.id, b.id);
        let mut envs = vec![a, b];
        let mut active = Some(a_id);
        assert!(delete_env(&mut envs, &mut active, b_id));
        assert_eq!(active, Some(a_id));
        assert_eq!(envs.len(), 1);
    }

    #[test]
    fn delete_unknown_env_returns_false() {
        let a = Environment::new("A");
        let mut envs = vec![a];
        let mut active = None;
        assert!(!delete_env(&mut envs, &mut active, new_id()));
        assert_eq!(envs.len(), 1);
        assert_eq!(active, None);
    }

    #[test]
    fn duplicate_env_inserts_copy_after_original() {
        let mut a = Environment::new("A");
        a.variables.push(KeyValue::new("host", "x"));
        let b = Environment::new("B");
        let (a_id, b_id) = (a.id, b.id);
        let mut envs = vec![a, b];
        let copy_id = duplicate_env(&mut envs, a_id).unwrap_or(a_id);
        assert_ne!(copy_id, a_id);
        assert_eq!(envs.len(), 3);
        assert_eq!(envs[1].id, copy_id);
        assert_eq!(envs[1].name, "A Copy");
        assert_eq!(envs[1].variables, envs[0].variables);
        assert_eq!(envs[2].id, b_id);
    }

    #[test]
    fn duplicate_unknown_env_returns_none() {
        let mut envs = vec![Environment::new("A")];
        assert_eq!(duplicate_env(&mut envs, new_id()), None);
        assert_eq!(envs.len(), 1);
    }

    fn run_window_frame(
        ctx: &egui::Context,
        state: &mut EnvWindowState,
        envs: &mut Vec<Environment>,
        active: &mut Option<NodeId>,
    ) {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            environments_window(ui.ctx(), state, envs, active);
        });
    }

    #[test]
    fn environments_window_selects_active_env_when_none_selected() {
        let ctx = egui::Context::default();
        let a = Environment::new("A");
        let b = Environment::new("B");
        let b_id = b.id;
        let mut envs = vec![a, b];
        let mut active = Some(b_id);
        let mut state = EnvWindowState {
            open: true,
            ..EnvWindowState::default()
        };
        run_window_frame(&ctx, &mut state, &mut envs, &mut active);
        assert_eq!(state.selected, Some(b_id));
    }

    #[test]
    fn environments_window_selects_first_env_when_no_active() {
        let ctx = egui::Context::default();
        let a = Environment::new("A");
        let b = Environment::new("B");
        let a_id = a.id;
        let mut envs = vec![a, b];
        let mut active = None;
        let mut state = EnvWindowState {
            open: true,
            ..EnvWindowState::default()
        };
        run_window_frame(&ctx, &mut state, &mut envs, &mut active);
        assert_eq!(state.selected, Some(a_id));
    }

    #[test]
    fn environments_window_replaces_unknown_selection() {
        let ctx = egui::Context::default();
        let a = Environment::new("A");
        let b = Environment::new("B");
        let a_id = a.id;
        let mut envs = vec![a, b];
        let mut active = None;
        let mut state = EnvWindowState {
            open: true,
            selected: Some(new_id()),
            ..EnvWindowState::default()
        };
        run_window_frame(&ctx, &mut state, &mut envs, &mut active);
        assert_eq!(state.selected, Some(a_id));
    }

    #[test]
    fn environments_window_keeps_no_selection_without_envs() {
        let ctx = egui::Context::default();
        let mut envs: Vec<Environment> = Vec::new();
        let mut active = None;
        let mut state = EnvWindowState {
            open: true,
            ..EnvWindowState::default()
        };
        run_window_frame(&ctx, &mut state, &mut envs, &mut active);
        assert_eq!(state.selected, None);
    }

    #[test]
    fn folder_editor_headless_smoke() {
        let ctx = egui::Context::default();
        let mut collection = Folder::new_collection("C");
        collection.variables.push(KeyValue::new("host", "x"));
        let mut folder = Folder::new_folder("F");
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                folder_editor(ui, &mut collection, true, "Using parent auth");
                folder_editor(ui, &mut folder, false, "No auth set on parent folders");
            });
        }
    }

    #[test]
    fn environments_window_headless_smoke() {
        let ctx = egui::Context::default();
        let mut envs = vec![Environment::new("dev"), Environment::new("prod")];
        let mut active = Some(envs[0].id);
        let mut state = EnvWindowState {
            open: true,
            ..EnvWindowState::default()
        };
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                environments_window(ui.ctx(), &mut state, &mut envs, &mut active);
            });
        }
        state.selected = Some(envs[1].id);
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                environments_window(ui.ctx(), &mut state, &mut envs, &mut active);
            });
        }
        state.confirm_delete = Some(envs[1].id);
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                environments_window(ui.ctx(), &mut state, &mut envs, &mut active);
            });
        }
        assert_eq!(envs.len(), 2);
    }

    #[test]
    fn settings_window_headless_smoke() {
        let ctx = egui::Context::default();
        let mut open = true;
        let mut settings = Settings::default();
        let mut changed = true;
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                changed = settings_window(ui.ctx(), &mut open, &mut settings);
            });
        }
        assert!(!changed);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn curl_import_window_closed_returns_none() {
        let ctx = egui::Context::default();
        let mut state = CurlImportState::default();
        let mut parsed = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            parsed = curl_import_window(ui.ctx(), &mut state);
        });
        assert!(parsed.is_none());
        assert!(!state.open);
    }

    #[test]
    fn curl_import_error_clears_only_when_text_changes() {
        let mut state = CurlImportState {
            open: true,
            error: Some("No URL in the curl command".to_string()),
            ..CurlImportState::default()
        };
        after_curl_text_edit(&mut state, false);
        assert_eq!(state.error.as_deref(), Some("No URL in the curl command"));
        after_curl_text_edit(&mut state, true);
        assert_eq!(state.error, None);
    }

    #[test]
    fn curl_import_window_open_headless_keeps_state() {
        let ctx = egui::Context::default();
        let mut state = CurlImportState {
            open: true,
            ..CurlImportState::default()
        };
        let mut parsed = None;
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                parsed = curl_import_window(ui.ctx(), &mut state);
            });
        }
        assert!(parsed.is_none());
        assert!(state.open);
        assert_eq!(state.error, None);
    }

    #[test]
    fn curl_window_shows_a_prefilled_error_and_keeps_the_text() {
        let ctx = egui::Context::default();
        let mut state = CurlImportState {
            open: true,
            ..CurlImportState::default()
        };
        state.prefill("wget x", Some("Not a curl command"));
        for _ in 0..2 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(curl_import_window(ui.ctx(), &mut state).is_none());
            });
        }
        assert!(state.open);
        assert_eq!(state.text, "wget x");
        assert_eq!(state.error.as_deref(), Some("Not a curl command"));
    }
}
