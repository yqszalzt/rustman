//! Request-level checks. A row is a single assertion, with only the inputs it needs.
use super::Recheck;
use egui::{vec2, ComboBox, Frame, Layout, Margin, RichText, Ui};
use rustman_core::{Check, CheckKind};
use rustman_ui_kit as kit;

pub(super) fn checks_tab(
    ui: &mut Ui,
    checks: &mut Vec<Check>,
    state: Recheck,
    run: &mut bool,
) -> bool {
    let p = kit::pal(ui);
    let mut add = None;
    let mut remove = None;
    let mut edited = false;
    let wide = ui.available_width() >= 520.0;
    ui.horizontal_wrapped(|ui| {
        let button = kit::icon_text_button(ui, kit::Icon::Plus, "Add check");
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(166.0);
            for kind in CheckKind::ALL {
                if ui.button(kind.label()).clicked() {
                    add = Some(kind);
                    ui.close();
                }
            }
        });
        if state == Recheck::Running {
            ui.spinner();
            ui.label(RichText::new("Checking…").color(p.muted));
        } else if state == Recheck::Ready && checks.iter().any(|c| c.enabled) {
            let label = if wide {
                "Run on last response"
            } else {
                "Recheck"
            };
            *run = kit::icon_text_button(ui, kit::Icon::Refresh, label)
                .on_hover_text(
                    "Check the last response again without sending a request or changing history",
                )
                .clicked();
        }
        if !checks.is_empty() && wide {
            ui.label(
                RichText::new("Runs automatically after each response")
                    .small()
                    .color(p.muted),
            );
        }
        if checks.is_empty() {
            for (kind, title) in [
                (CheckKind::Status, "2xx status"),
                (CheckKind::Latency, "Within 500 ms"),
                (CheckKind::HeaderContains, "JSON content type"),
            ] {
                if ui.button(title).clicked() {
                    add = Some(kind);
                }
            }
        }
    });
    if checks.is_empty() {
        ui.label(RichText::new("Choose a preset or add a check for a JSON path, header or body text. Results appear next to Cookies in the response.").color(p.muted));
    }
    for (i, check) in checks.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            Frame::new()
                .fill(p.subtle)
                .corner_radius(8)
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let stacked = (!wide && check.kind.uses_path()) || ui.available_width() < 325.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        edited |= kit::checkbox(ui, &mut check.enabled).changed();
                        let before = check.kind;
                        ComboBox::from_id_salt("kind")
                            .width(151.0)
                            .selected_text(check.kind.label())
                            .show_ui(ui, |ui| {
                                for kind in CheckKind::ALL {
                                    ui.selectable_value(&mut check.kind, kind, kind.label());
                                }
                            });
                        if check.kind != before {
                            *check = Check {
                                enabled: check.enabled,
                                ..Check::new(check.kind)
                            };
                            edited = true;
                        }
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if kit::icon_button(ui, kit::Icon::Trash, "Remove check").clicked() {
                                remove = Some(i);
                            }
                            if !stacked {
                                ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                                    edited |= fields(ui, check);
                                });
                            }
                        });
                    });
                    if stacked {
                        ui.horizontal(|ui| edited |= fields(ui, check));
                    }
                });
        });
    }
    if let Some(i) = remove {
        checks.remove(i);
        edited = true;
    }
    if let Some(kind) = add {
        checks.push(Check::new(kind));
        edited = true;
    }
    edited
}

fn fields(ui: &mut Ui, check: &mut Check) -> bool {
    let kind = check.kind;
    let width = ui.available_width();
    let mut changed = false;
    if kind.uses_path() {
        let hint = if kind == CheckKind::HeaderContains {
            "Header name"
        } else {
            "data.items[0].id"
        };
        let size = if kind == CheckKind::JsonExists {
            width
        } else {
            (width - ui.spacing().item_spacing.x) * 0.46
        };
        changed |= ui
            .add_sized(
                vec2(size, 28.0),
                kit::input(&mut check.path).hint_text(hint),
            )
            .changed();
    }
    if kind != CheckKind::JsonExists {
        let hint = match kind {
            CheckKind::Status => "200 or 2xx",
            CheckKind::Latency => "500",
            CheckKind::JsonValue => "Expected value",
            _ => "Text to find",
        };
        changed |= ui
            .add_sized(
                vec2(ui.available_width().max(40.0), 28.0),
                kit::input(&mut check.expected).hint_text(hint),
            )
            .changed();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_render_at_different_widths_without_mutation() {
        let mut checks: Vec<_> = CheckKind::ALL.into_iter().map(Check::new).collect();
        let original = checks.clone();
        let ctx = egui::Context::default();
        for width in [300.0, 430.0, 950.0] {
            for _ in 0..2 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_max_width(width);
                    let mut run = false;
                    assert!(!checks_tab(ui, &mut checks, Recheck::Ready, &mut run));
                    assert!(!run);
                    assert!(
                        ui.min_rect().width() <= width + 1.0,
                        "{width}: {:?}",
                        ui.min_rect()
                    );
                });
            }
        }
        assert_eq!(checks, original);
    }
}
