//! "Extract" tab: rules that save values of the response into variables.

use egui::{ComboBox, RichText, Ui};
use rustman_core::{ExtractSource, Extraction};
use rustman_ui_kit::{checkbox, input, muted, small_icon_button, Icon};

const ROW_H: f32 = 28.0;
const CHECK_W: f32 = 20.0;
const DELETE_W: f32 = 22.0;
const SOURCE_W: f32 = 120.0;
const GAP: f32 = 8.0;
const MIN_FLEX_W: f32 = 160.0;

/// Number of enabled rules that have a variable or a path.
pub fn count_active_rules(rules: &[Extraction]) -> usize {
    rules.iter().filter(|r| r.enabled && !r.is_blank()).count()
}

fn path_hint(source: ExtractSource) -> &'static str {
    match source {
        ExtractSource::JsonBody => "data.token",
        ExtractSource::Header => "Header name",
        ExtractSource::Cookie => "Cookie name",
        ExtractSource::Status => "Not used",
    }
}

/// Draws the rules table. A trailing empty row turns into a real rule as soon as something is
/// typed in it. Returns true when anything changed.
pub fn extract_tab(ui: &mut Ui, rules: &mut Vec<Extraction>) -> bool {
    let mut changed = false;
    let mut remove = None;

    ui.label(
        RichText::new(
            "Save values from the response into variables (active environment, or collection \
             variables when no environment is active)",
        )
        .small()
        .color(muted(ui)),
    );
    ui.add_space(6.0);

    let free = ui.available_width() - CHECK_W - DELETE_W - SOURCE_W - 4.0 * GAP;
    let flex = if free.is_finite() {
        free.max(MIN_FLEX_W)
    } else {
        MIN_FLEX_W
    };
    let variable_w = (flex * 0.4).floor();
    let path_w = flex - variable_w;

    let count = rules.len();
    for i in 0..=count {
        let placeholder = i == count;
        let mut scratch = Extraction::default();
        let rule = if placeholder {
            &mut scratch
        } else {
            &mut rules[i]
        };
        ui.push_id(("extract_row", i), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.set_height(ROW_H);
                if placeholder {
                    ui.add_space(CHECK_W);
                } else {
                    changed |= checkbox(ui, &mut rule.enabled).changed();
                }

                changed |= ui
                    .add_sized(
                        [variable_w, ROW_H - 2.0],
                        input(&mut rule.variable).hint_text("Variable"),
                    )
                    .changed();

                let before = rule.source;
                ComboBox::from_id_salt("source")
                    .width(SOURCE_W)
                    .selected_text(rule.source.label())
                    .show_ui(ui, |ui| {
                        for source in ExtractSource::ALL {
                            ui.selectable_value(&mut rule.source, source, source.label());
                        }
                    });
                changed |= rule.source != before;

                let uses_path = rule.source != ExtractSource::Status;
                let hint = path_hint(rule.source);
                ui.add_enabled_ui(uses_path, |ui| {
                    changed |= ui
                        .add_sized([path_w, ROW_H - 2.0], input(&mut rule.path).hint_text(hint))
                        .changed();
                });

                if placeholder {
                    ui.add_space(DELETE_W);
                } else if small_icon_button(ui, Icon::Trash, "Remove").clicked() {
                    remove = Some(i);
                }
            });
        });
        if placeholder && (!scratch.is_blank() || scratch.source != ExtractSource::JsonBody) {
            rules.push(scratch);
        }
    }

    if let Some(i) = remove {
        if i < rules.len() {
            rules.remove(i);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(variable: &str, path: &str, enabled: bool) -> Extraction {
        Extraction {
            enabled,
            variable: variable.to_owned(),
            path: path.to_owned(),
            ..Extraction::default()
        }
    }

    #[test]
    fn count_skips_disabled_and_blank_rules() {
        let rules = vec![
            rule("token", "data.token", true),
            rule("off", "x", false),
            rule("", "", true),
            rule("only_var", "", true),
        ];
        assert_eq!(count_active_rules(&rules), 2);
    }

    #[test]
    fn hints_follow_the_source() {
        assert_eq!(path_hint(ExtractSource::JsonBody), "data.token");
        assert_eq!(path_hint(ExtractSource::Header), "Header name");
        assert_eq!(path_hint(ExtractSource::Cookie), "Cookie name");
    }

    #[test]
    fn frames_with_every_source_do_not_change_rules() {
        let ctx = egui::Context::default();
        let mut rules: Vec<Extraction> = ExtractSource::ALL
            .iter()
            .map(|&source| Extraction {
                variable: "v".to_owned(),
                source,
                path: "p".to_owned(),
                ..Extraction::default()
            })
            .collect();
        let before = rules.clone();
        for _ in 0..3 {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(!extract_tab(ui, &mut rules));
            });
        }
        assert_eq!(rules, before);
    }
}
