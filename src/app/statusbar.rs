//! Bottom status bar: environment, cookies, save state, zoom and layout.

use std::time::Instant;

use egui::{pos2, vec2, Color32, CornerRadius, FontId, Rect, Response, Sense, Ui};
use rustman_core::PaneLayout;
use rustman_ui_kit as kit;
use rustman_ui_kit::Icon;

use super::App;

pub(super) const STATUS_BAR_HEIGHT: f32 = 29.0;
const ITEM_HEIGHT: f32 = 20.0;

/// Whether the workspace is safely on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveState {
    Saved,
    Saving,
    Failed,
}

impl SaveState {
    pub(super) fn label(self) -> &'static str {
        match self {
            SaveState::Saved => "Saved",
            SaveState::Saving => "Saving…",
            SaveState::Failed => "Save failed",
        }
    }

    fn color(self) -> Color32 {
        match self {
            SaveState::Saved => kit::SUCCESS,
            SaveState::Saving => kit::WARNING,
            SaveState::Failed => kit::DANGER,
        }
    }
}

/// `save_at` is the pending autosave time, `failed` whether the last save failed.
pub(super) fn save_state(save_at: Option<Instant>, failed: bool) -> SaveState {
    if failed {
        SaveState::Failed
    } else if save_at.is_some() {
        SaveState::Saving
    } else {
        SaveState::Saved
    }
}

/// "1 cookie" / "3 cookies".
pub(super) fn cookie_label(count: usize) -> String {
    if count == 1 {
        "1 cookie".to_owned()
    } else {
        format!("{count} cookies")
    }
}

/// What a status bar item shows in front of its text.
#[derive(Clone, Copy)]
enum Lead {
    Icon(Icon),
    Dot(Color32),
    None,
}

/// A small clickable label of the status bar.
fn status_item(ui: &mut Ui, lead: Lead, text: &str, tooltip: &str) -> Response {
    const PAD: f32 = 7.0;
    const GLYPH: f32 = 12.0;
    const GAP: f32 = 5.0;
    let p = kit::pal(ui);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.0), p.muted);
    let lead_width = match lead {
        Lead::Icon(_) | Lead::Dot(_) => GLYPH + GAP,
        Lead::None => 0.0,
    };
    let size = vec2(PAD + lead_width + galley.size().x + PAD, ITEM_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hover = kit::hover_amount(ui, &response);
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(kit::RADIUS_SM),
            p.hover.gamma_multiply(hover),
        );
        let color = kit::mix(p.muted, p.strong, hover);
        let mid = rect.center().y;
        let mut x = rect.left() + PAD;
        match lead {
            Lead::Icon(icon) => {
                let glyph = Rect::from_center_size(pos2(x + GLYPH / 2.0, mid), vec2(GLYPH, GLYPH));
                kit::paint_icon(ui.painter(), glyph, icon, color);
            }
            Lead::Dot(dot) => {
                ui.painter()
                    .circle_filled(pos2(x + GLYPH / 2.0, mid), 3.0, dot);
            }
            Lead::None => {}
        }
        x += lead_width;
        ui.painter()
            .galley(pos2(x, mid - galley.size().y / 2.0), galley, color);
    }
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

impl App {
    pub(super) fn status_bar(&mut self, ui: &mut Ui) {
        let env = self
            .ws
            .active_env()
            .map_or("No environment", |e| e.name.as_str())
            .to_owned();
        let cookies = cookie_label(self.ws.cookies.len());
        let protection = match self.vault.protection() {
            rustman_store::storage::Protection::System => "system keyring",
            rustman_store::storage::Protection::Password => "passphrase",
        };
        let details = format!(
            "Workspace and history encrypted with {protection}\n{}\nClick to copy the path",
            self.path.display()
        );
        let width = ui.available_width();
        let state = save_state(self.save_at, self.save_failed);
        let zoom = self.ws.settings.zoom_percent;
        let layout = self.ws.settings.layout;

        let mut open_env = false;
        let mut open_cookies = false;
        let mut reset_zoom = false;
        let mut toggle_layout = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let vault = status_item(ui, Lead::Icon(Icon::Lock), "Encrypted", &details);
            if vault.clicked() {
                ui.ctx().copy_text(self.path.display().to_string());
                self.toast_info("Workspace path copied");
            }
            if width > 740.0 {
                let name = if env.chars().count() > 19 {
                    format!("{}…", env.chars().take(18).collect::<String>())
                } else {
                    env.clone()
                };
                open_env |= status_item(
                    ui,
                    Lead::Icon(Icon::Globe),
                    &name,
                    &format!("{env}\nManage environments"),
                )
                .clicked();
            }
            if width > 555.0 {
                open_cookies |= status_item(
                    ui,
                    Lead::Icon(Icon::Cookie),
                    &cookies,
                    "Open the cookie manager",
                )
                .clicked();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (icon, tip) = match layout {
                    PaneLayout::Stacked => (Icon::Rows, "Stacked layout: click for side by side"),
                    PaneLayout::SideBySide => {
                        (Icon::Columns, "Side by side layout: click for stacked")
                    }
                };
                let window = ui.ctx().content_rect().size();
                let sidebar = if self.ws.settings.sidebar_hidden || window.x < super::COMPACT_WINDOW
                {
                    0.
                } else {
                    self.sidebar_width
                };
                let fallback = layout == PaneLayout::SideBySide
                    && window.x - sidebar < 2. * super::MIN_SIDE_PANE;
                let compact = (fallback || layout == PaneLayout::Stacked)
                    && window.y
                        < super::MIN_STACK_HEIGHT
                            + super::TAB_STRIP_HEIGHT
                            + STATUS_BAR_HEIGHT
                            + 52.;
                let (icon, label, tip) = if compact {
                    (
                        Icon::Rows,
                        "Compact",
                        "Request and response share one pane at this window size",
                    )
                } else if fallback {
                    (
                        Icon::Rows,
                        "Stacked",
                        "Widen the window or hide the sidebar to use side by side",
                    )
                } else {
                    (
                        icon,
                        match layout {
                            PaneLayout::Stacked => "Stacked",
                            PaneLayout::SideBySide => "Side by side",
                        },
                        tip,
                    )
                };
                toggle_layout |= status_item(
                    ui,
                    Lead::Icon(icon),
                    if width > 460.0 { label } else { "" },
                    tip,
                )
                .clicked();
                reset_zoom |= status_item(
                    ui,
                    Lead::None,
                    &format!("{zoom}%"),
                    "Zoom: click to reset to 100%",
                )
                .clicked();
                status_item(ui, Lead::Dot(state.color()), state.label(), "");
            });
        });

        if open_env {
            self.env_win.open = true;
        }
        if open_cookies {
            self.cookie_win.open = true;
        }
        if reset_zoom && zoom != 100 {
            self.ws.settings.zoom_percent = 100;
            self.mark_dirty();
        }
        if toggle_layout {
            self.toggle_layout();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn save_state_follows_the_pending_save_and_failures() {
        let later = Some(Instant::now() + Duration::from_secs(1));
        assert_eq!(save_state(None, false), SaveState::Saved);
        assert_eq!(save_state(later, false), SaveState::Saving);
        assert_eq!(save_state(later, true), SaveState::Failed);
        assert_eq!(save_state(None, true), SaveState::Failed);
        assert_eq!(SaveState::Saving.label(), "Saving…");
    }

    #[test]
    fn cookie_labels_pluralise() {
        assert_eq!(cookie_label(0), "0 cookies");
        assert_eq!(cookie_label(1), "1 cookie");
        assert_eq!(cookie_label(12), "12 cookies");
    }
}
