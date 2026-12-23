//! Open the encrypted workspace off the UI thread. The main app (and therefore
//! autosave) only exists after both workspace and history have been authenticated.

use super::*;
use storage::{OpenError, Opened, Unlock};
use zeroize::{Zeroize, Zeroizing};

pub struct Desktop {
    path: PathBuf,
    opening: Option<Receiver<Result<Opened, OpenError>>>,
    prompt: Prompt,
    app: Option<App>,
}

enum Attempt {
    Auto,
    System,
    Password(Zeroizing<String>),
}

#[derive(Default)]
pub(super) struct Prompt {
    pub(super) reason: Option<OpenError>,
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    validation: Option<&'static str>,
    focus: bool,
}

impl Desktop {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        kit::apply_theme(&cc.egui_ctx, true);
        let mut desktop = Self {
            path: storage::default_path(),
            opening: None,
            prompt: Prompt::default(),
            app: None,
        };
        desktop.start(&cc.egui_ctx, Attempt::Auto);
        desktop
    }

    fn start(&mut self, ctx: &egui::Context, attempt: Attempt) {
        let path = self.path.clone();
        let repaint = ctx.clone();
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("rustman-unlock".into())
            .spawn(move || {
                let mode = match &attempt {
                    Attempt::Auto => Unlock::Auto,
                    Attempt::System => Unlock::System,
                    Attempt::Password(pass) => Unlock::Password(pass),
                };
                let result = storage::open(&path, mode);
                let _ = tx.send(result);
                repaint.request_repaint();
            });
        self.prompt = Prompt::default();
        match spawned {
            Ok(_) => self.opening = Some(rx),
            Err(e) => {
                self.prompt.reason = Some(OpenError::Blocked(format!(
                    "Could not start the workspace reader. {e}"
                )))
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.opening else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(OpenError::Blocked(
                "The workspace reader stopped. Try again.".into(),
            )),
        };
        self.opening = None;
        match result {
            Ok(data) => {
                let mut app = App::unlocked(
                    data.workspace,
                    self.path.clone(),
                    data.history,
                    data.vault,
                    Some(data.lock),
                );
                app.apply_theme(ctx);
                self.app = Some(app);
            }
            Err(error) => {
                self.prompt.reason = Some(error);
                self.prompt.focus = true;
            }
        }
    }
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll(ui.ctx());
        if let Some(app) = &mut self.app {
            app.frame(ui);
        } else if let Some(attempt) = self.prompt.show(ui, &self.path) {
            self.start(ui.ctx(), attempt);
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(app) = &mut self.app {
            app.cancel_all();
            if app.save_at.is_some() && !app.discard_on_exit {
                app.save_now(false);
            }
        }
    }
}

impl Prompt {
    fn submit(&mut self, setup: bool) -> Option<Attempt> {
        self.validation = None;
        if setup {
            if let Err(message) = storage::Vault::validate_password(&self.password) {
                self.validation = Some(message);
                self.focus = true;
                return None;
            }
            if self.password.as_str() != self.confirm.as_str() {
                self.validation = Some("The two passphrases do not match.");
                return None;
            }
        }
        self.confirm.zeroize();
        Some(Attempt::Password(std::mem::take(&mut self.password)))
    }

    #[cfg(test)]
    pub(super) fn preview(&mut self, ui: &mut Ui) {
        let _ = self.show(ui, std::path::Path::new("Rustman/workspace.vault.json"));
    }

    fn show(&mut self, ui: &mut Ui, path: &std::path::Path) -> Option<Attempt> {
        let p = kit::pal(ui);
        let mut action = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.chrome))
            .show_inside(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    let height = ui.available_height();
                    let width = (ui.available_width() - 64.0).clamp(240.0, 416.0);
                    let estimated = match self.reason {
                        Some(OpenError::Setup { .. }) => 510.0,
                        Some(OpenError::Password { .. }) => 272.0,
                        Some(OpenError::Blocked(_)) => 240.0,
                        None => 156.0,
                    };
                    ui.add_space(((height - estimated) * 0.46).max(12.0));
                    ui.vertical_centered(|ui| {
                        ui.set_width(width + 48.0);
                        Frame::new()
                            .fill(p.bg)
                            .corner_radius(16)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .inner_margin(24)
                            .show(ui, |ui| {
                                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.set_width(width);
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui
                                            .allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                                        ui.painter().rect_filled(rect, 9, p.accent_soft);
                                        kit::paint_icon(
                                            ui.painter(),
                                            rect.shrink(7.0),
                                            Icon::Lock,
                                            p.accent_text,
                                        );
                                        ui.label(kit::title_text(ui, "Rustman", 16.0));
                                    });
                                    ui.add_space(12.0);
                                    action = self.controls(ui, width);
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(path.display().to_string())
                                            .small()
                                            .color(p.muted),
                                    );
                                });
                            });
                    });
                });
            });
        action
    }

    fn controls(&mut self, ui: &mut Ui, width: f32) -> Option<Attempt> {
        let p = kit::pal(ui);
        let warn = kit::readable(ui, kit::DANGER);
        let setup = match &self.reason {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Opening your workspace…");
                });
                return None;
            }
            Some(OpenError::Blocked(reason)) => {
                ui.label(kit::title_text(ui, "Workspace unavailable", 22.0));
                ui.label(reason);
                ui.add_space(6.0);
                return kit::accent_button(ui, "Retry")
                    .clicked()
                    .then_some(Attempt::Auto);
            }
            Some(OpenError::Setup { existing, error }) => {
                ui.label(kit::title_text(ui, "Protect your workspace", 22.0));
                if *existing {
                    ui.label("Encrypt your existing requests, cookies and history on this device. Older versions of Rustman cannot read the encrypted files.");
                } else {
                    ui.label("Choose how to unlock your encrypted requests, cookies and history.");
                }
                ui.add_space(5.0);
                if kit::accent_button_sized(ui, "Use system keyring", vec2(width, 38.0)).clicked() {
                    return Some(Attempt::System);
                }
                ui.label(RichText::new("Unlock automatically with this OS account. You need the original system key to move or restore these files.").color(p.muted).small());
                if let Some(reason) = error {
                    ui.label(RichText::new(reason).color(warn).small());
                }
                ui.add_space(4.0);
                kit::divider(ui);
                ui.add_space(4.0);
                ui.label(kit::strong_text(ui, "Or use a passphrase"));
                ui.label(RichText::new("Enter at least 12 characters. Keep a safe copy. A forgotten passphrase cannot be recovered.").color(p.muted).small());
                true
            }
            Some(OpenError::Password { failed }) => {
                ui.label(kit::title_text(ui, "Unlock your workspace", 22.0));
                ui.label("Enter the passphrase you chose for this workspace.");
                if *failed {
                    ui.label(
                        RichText::new(
                            "Incorrect passphrase or damaged file. Your files are unchanged.",
                        )
                        .color(warn),
                    );
                }
                false
            }
        };
        let first = ui.add_sized(
            [width, 36.0],
            egui::TextEdit::singleline(&mut *self.password)
                .password(true)
                .margin(Margin::symmetric(10, 9))
                .hint_text("Passphrase"),
        );
        if std::mem::take(&mut self.focus) {
            first.request_focus();
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let submitted = if setup {
            let second = ui.add_sized(
                [width, 36.0],
                egui::TextEdit::singleline(&mut *self.confirm)
                    .password(true)
                    .margin(Margin::symmetric(10, 9))
                    .hint_text("Repeat passphrase"),
            );
            if first.lost_focus() && enter {
                second.request_focus();
            }
            if first.changed() || second.changed() {
                self.validation = None;
            }
            if let Some(message) = self.validation {
                ui.colored_label(warn, message);
            }
            second.lost_focus() && enter
        } else {
            first.lost_focus() && enter
        };
        let clicked = if setup {
            ui.add_sized([width, 36.0], egui::Button::new("Encrypt with passphrase"))
                .clicked()
        } else {
            kit::accent_button_sized(ui, "Unlock", vec2(width, 38.0)).clicked()
        };
        if clicked || submitted {
            return self.submit(setup);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mismatch_prevents_setup_and_matching_credentials_leave_no_form_values() {
        let mut prompt = Prompt::default();
        prompt.password.push_str("example password");
        assert!(prompt.submit(true).is_none());
        assert!(prompt.validation.is_some());
        prompt.confirm.push_str("example password");
        assert!(matches!(prompt.submit(true), Some(Attempt::Password(_))));
        assert!(prompt.confirm.is_empty() && prompt.password.is_empty());
    }

    #[test]
    fn short_passphrase_stays_in_the_form_for_correction() {
        let mut prompt = Prompt::default();
        prompt.password.push_str("коротко");
        prompt.confirm.push_str("коротко");
        assert!(prompt.submit(true).is_none());
        assert!(prompt.validation.unwrap().contains("12"));
        assert_eq!(prompt.password.as_str(), "коротко");
        assert!(prompt.focus);
    }

    #[test]
    fn desktop_opens_migrates_saves_and_reopens_a_real_legacy_workspace() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.vault.json");
        let history_path = storage::history_path(&path);
        let legacy = dir.path().join("workspace.json");
        let legacy_history = storage::history_path(&legacy);
        std::fs::write(
            &legacy,
            br#"{"collections":[], "settings":{"dark_mode":false}}"#,
        )
        .unwrap();
        std::fs::write(&legacy_history, b"[]").unwrap();
        let new_desktop = || Desktop {
            path: path.clone(),
            opening: None,
            prompt: Prompt::default(),
            app: None,
        };
        let open = |desktop: &mut Desktop, attempt: Attempt| {
            desktop.start(&ctx, attempt);
            let deadline = Instant::now() + Duration::from_secs(8);
            while desktop.opening.is_some() {
                desktop.poll(&ctx);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let mut desktop = new_desktop();
        open(&mut desktop, Attempt::Auto);
        assert!(matches!(
            desktop.prompt.reason,
            Some(OpenError::Setup { existing: true, .. })
        ));
        assert!(desktop.app.is_none());
        assert!(legacy.exists() && legacy_history.exists());
        assert!(!path.exists() && !history_path.exists());
        let password =
            || Attempt::Password(Zeroizing::new("temporary test passphrase".to_string()));
        open(&mut desktop, password());
        assert!(!legacy.exists() && !legacy_history.exists());
        let app = desktop.app.as_mut().unwrap();
        assert!(!app.ws.settings.dark_mode);
        app.ws
            .collections
            .push(Folder::new_collection("private marker"));
        app.mark_dirty();
        app.history.push(HistoryEntry {
            status: Some(200),
            name: "history marker".into(),
            ..Default::default()
        });
        app.mark_history_dirty();
        drop(desktop);
        for file in [&path, &history_path] {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(text.contains("rustman_vault") && !text.contains("marker"));
        }
        let mut desktop = new_desktop();
        open(&mut desktop, Attempt::Auto);
        assert!(matches!(
            desktop.prompt.reason,
            Some(OpenError::Password { failed: false })
        ));
        open(&mut desktop, password());
        let app = desktop.app.as_ref().unwrap();
        assert_eq!(app.ws.collections[0].name, "private marker");
        assert_eq!(app.history[0].name, "history marker");
    }
}
