//! Shared look and widgets: theme, icons, buttons, tabs, key/value tables, auth editor, code views.

pub mod auth;
pub mod code;
pub mod fonts;
pub mod icons;
pub mod kv;
pub mod theme;
pub mod widgets;

pub use auth::auth_editor;
pub use code::{
    code_editor, code_view, code_view_matches, highlight_json, CodeMatches, HIGHLIGHT_LIMIT,
};
pub use fonts::{
    font_definitions, install_fonts, semibold_family, semibold_font, strong_text, title_text,
    SEMIBOLD,
};
pub use icons::{icon, icon_button, paint_icon, paint_icon_button, small_icon_button, Icon};
pub use kv::{count_active, kv_columns, kv_table, KvColumns, KvOptions};
pub use theme::{
    apply_theme, method_color, mix, muted, pal, palette, readable, status_color, Palette, ACCENT,
    DANGER, HEIGHT_LG, HEIGHT_MD, HEIGHT_SM, INFO, PURPLE, RADIUS_LG, RADIUS_MD, RADIUS_SM,
    SUCCESS, WARNING,
};
pub use widgets::{
    accent_button, accent_button_sized, caption, card, checkbox, checkbox_at, danger_button,
    divider, elided, empty_state, file_label, ghost_button, hover_amount, human_duration,
    human_size, icon_text_button, icon_text_button_width, input, keycap, method_badge,
    method_short, paint_method_tag, pick_file, pill, radio, segmented, segmented_full, send_button,
    tab_bar, tab_bar_min_width, METHOD_TAG_WIDTH,
};

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::{Auth, AuthKind, KeyValue, Method};

    #[test]
    fn headless_smoke() {
        let ctx = egui::Context::default();
        let mut tab = 0u8;
        let mut rows = vec![KeyValue::new("a", "1"), KeyValue::default()];
        let mut code = String::from("{\"a\": [1, true, null]}");
        let kinds = [
            AuthKind::Inherit,
            AuthKind::None,
            AuthKind::Bearer,
            AuthKind::Basic,
            AuthKind::ApiKey,
        ];
        for dark in [true, false] {
            apply_theme(&ctx, dark);
            for kind in kinds {
                let mut auth = Auth {
                    kind,
                    ..Auth::default()
                };
                for _ in 0..2 {
                    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                        method_badge(ui, Method::Patch, true);
                        let tabs = [(0u8, "A".to_owned()), (1u8, "B (2)".to_owned())];
                        assert!(!tab_bar(ui, &mut tab, &tabs));
                        let _ = accent_button(ui, "Send");
                        let _ = ghost_button(ui, "Copy");
                        card(ui).show(ui, |ui| ui.label("in card"));
                        let opts = KvOptions {
                            show_description: true,
                            ..KvOptions::default()
                        };
                        assert!(!kv_table(ui, "kv", &mut rows, &opts));
                        assert!(!kv_table(ui, "kv2", &mut rows, &KvOptions::default()));
                        assert!(!auth_editor(
                            ui,
                            "auth",
                            &mut auth,
                            true,
                            "Using parent auth"
                        ));
                        assert!(!code_editor(ui, "code", &mut code, true, 4));
                        code_view(ui, "view", &code, true);
                        code_view(ui, "plain", "plain text", false);
                        empty_state(ui, Icon::Send, "Title", "Subtitle");
                    });
                }
            }
        }
        assert_eq!(rows.len(), 2);
        assert_eq!(count_active(&rows), 1);
        assert_eq!(status_color(201), SUCCESS);
        assert_eq!(status_color(404), WARNING);
        assert_eq!(method_color(Method::Get), SUCCESS);
    }

    #[test]
    fn new_widgets_and_fonts_render_in_both_themes() {
        let ctx = egui::Context::default();
        for dark in [true, false] {
            apply_theme(&ctx, dark);
            for _ in 0..2 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let _ = keycap(ui, "Ctrl");
                    divider(ui);
                    ui.label(strong_text(ui, "Strong"));
                    ui.label(title_text(ui, "Title", 20.0));
                    let response = icon_button(ui, Icon::Gear, "Settings");
                    assert!(hover_amount(ui, &response) <= 1.0);
                    assert_eq!(palette(dark).window == palette(dark).bg, !dark);
                });
            }
        }
    }
}
