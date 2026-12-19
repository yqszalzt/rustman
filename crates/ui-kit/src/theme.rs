//! Colours and global style.

use egui::epaint::Shadow;
use egui::{
    Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Stroke, TextStyle, Theme, Ui,
    Visuals,
};
use rustman_core::Method;

/// Postman-like orange.
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x6C, 0x37);
pub const SUCCESS: Color32 = Color32::from_rgb(0x2F, 0xA8, 0x66);
pub const WARNING: Color32 = Color32::from_rgb(0xE0, 0x9A, 0x00);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x53, 0x4B);
pub const INFO: Color32 = Color32::from_rgb(0x3B, 0x8E, 0xEA);
pub const PURPLE: Color32 = Color32::from_rgb(0xA3, 0x71, 0xF7);
const GREY: Color32 = Color32::from_rgb(0x8B, 0x94, 0x9E);

/// Control heights: compact rows and icon buttons, default controls, hero controls.
pub const HEIGHT_SM: f32 = 28.0;
pub const HEIGHT_MD: f32 = 32.0;
pub const HEIGHT_LG: f32 = 36.0;

/// Corner radii: chips and checkboxes, buttons and fields, cards and windows.
pub const RADIUS_SM: u8 = 5;
pub const RADIUS_MD: u8 = 7;
pub const RADIUS_LG: u8 = 10;

/// Colour tokens of one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Top bar, sidebar and tab strip.
    pub chrome: Color32,
    /// Content area.
    pub bg: Color32,
    /// Cards, buttons and table headers.
    pub raised: Color32,
    /// Text fields and code areas.
    pub input: Color32,
    /// Hovered rows and ghost buttons.
    pub hover: Color32,
    /// The current row of a list (the open request in the sidebar).
    pub selected: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub strong: Color32,
    pub muted: Color32,
    /// Opaque accent tint behind selected items.
    pub accent_soft: Color32,
    /// Accent that stays readable as text.
    pub accent_text: Color32,
    /// Windows, popups and the command palette.
    pub window: Color32,
    /// Barely visible dividers and zebra rows.
    pub subtle: Color32,
}

/// Colour tokens of the dark or the light theme.
pub fn palette(dark: bool) -> Palette {
    if dark {
        let bg = Color32::from_rgb(0x1B, 0x1C, 0x20);
        Palette {
            chrome: Color32::from_rgb(0x14, 0x15, 0x18),
            bg,
            raised: Color32::from_rgb(0x23, 0x25, 0x2A),
            input: Color32::from_rgb(0x14, 0x15, 0x18),
            hover: Color32::from_rgb(0x2A, 0x2C, 0x32),
            selected: Color32::from_rgb(0x30, 0x33, 0x3B),
            border: Color32::from_rgb(0x2A, 0x2C, 0x32),
            border_strong: Color32::from_rgb(0x3A, 0x3D, 0x46),
            text: Color32::from_rgb(0xCB, 0xCF, 0xD6),
            strong: Color32::from_rgb(0xF4, 0xF5, 0xF7),
            muted: Color32::from_rgb(0x8A, 0x90, 0x9B),
            accent_soft: mix(bg, ACCENT, 0.18),
            accent_text: Color32::from_rgb(0xFF, 0x8A, 0x5C),
            window: Color32::from_rgb(0x22, 0x24, 0x29),
            subtle: Color32::from_rgb(0x20, 0x22, 0x26),
        }
    } else {
        let bg = Color32::WHITE;
        Palette {
            chrome: Color32::from_rgb(0xF5, 0xF6, 0xF8),
            bg,
            raised: Color32::from_rgb(0xF7, 0xF8, 0xFA),
            input: Color32::WHITE,
            hover: Color32::from_rgb(0xEC, 0xEE, 0xF2),
            selected: mix(bg, ACCENT, 0.13),
            border: Color32::from_rgb(0xE4, 0xE6, 0xEB),
            border_strong: Color32::from_rgb(0xD0, 0xD4, 0xDB),
            text: Color32::from_rgb(0x2F, 0x34, 0x3B),
            strong: Color32::from_rgb(0x0F, 0x12, 0x17),
            muted: Color32::from_rgb(0x6B, 0x72, 0x80),
            accent_soft: mix(bg, ACCENT, 0.13),
            accent_text: Color32::from_rgb(0xD4, 0x49, 0x0F),
            window: Color32::WHITE,
            subtle: Color32::from_rgb(0xF1, 0xF2, 0xF5),
        }
    }
}

/// Colour tokens of the theme `ui` is drawn in.
pub fn pal(ui: &Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

/// Opaque blend: `t = 0` gives `a`, `t = 1` gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// A signal colour (method, status) adjusted to stay readable as text on the current theme.
pub fn readable(ui: &Ui, color: Color32) -> Color32 {
    if ui.visuals().dark_mode {
        mix(color, Color32::WHITE, 0.10)
    } else {
        mix(color, Color32::BLACK, 0.22)
    }
}

/// Applies the Rustman look and switches between dark and light.
pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    crate::fonts::install_fonts(ctx);
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.12;
        style.interaction.tooltip_delay = 0.35;
        style.spacing.tooltip_width = 380.0;
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size = egui::vec2(40.0, HEIGHT_SM);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.window_margin = Margin::same(10);
        style.spacing.icon_width = 16.0;
        style.spacing.icon_width_inner = 8.0;
        style.spacing.combo_height = 320.0;
        style.spacing.scroll.bar_width = 8.0;
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(11.5, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(13.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(19.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(12.5, FontFamily::Monospace),
            ),
        ]
        .into();
    });
    ctx.style_mut_of(Theme::Dark, |style| tune(&mut style.visuals, true));
    ctx.style_mut_of(Theme::Light, |style| tune(&mut style.visuals, false));
    ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
}

fn tune(v: &mut Visuals, dark: bool) {
    *v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let p = palette(dark);

    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = p.accent_text;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    v.interact_cursor = Some(CursorIcon::PointingHand);
    v.window_highlight_topmost = false;

    v.panel_fill = p.bg;
    v.faint_bg_color = p.raised;
    v.extreme_bg_color = p.input;
    v.text_edit_bg_color = Some(p.input);
    v.code_bg_color = p.input;

    v.window_fill = p.window;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = CornerRadius::same(RADIUS_LG);
    v.menu_corner_radius = CornerRadius::same(RADIUS_MD + 1);
    let (window_alpha, popup_alpha) = if dark { (150, 120) } else { (44, 34) };
    v.window_shadow = Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(window_alpha),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(popup_alpha),
    };

    let radius = CornerRadius::same(6);
    let w = &mut v.widgets;
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    w.noninteractive.bg_fill = p.bg;
    w.noninteractive.weak_bg_fill = p.bg;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);

    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, mix(p.border_strong, p.text, 0.30));
    w.hovered.fg_stroke = Stroke::new(1.0, p.strong);

    w.active.bg_fill = mix(p.hover, p.text, 0.10);
    w.active.weak_bg_fill = mix(p.hover, p.text, 0.10);
    w.active.bg_stroke = Stroke::new(1.0, mix(p.border_strong, p.text, 0.45));
    w.active.fg_stroke = Stroke::new(1.0, p.strong);

    w.open.bg_fill = p.raised;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = Stroke::new(1.0, mix(p.border_strong, p.text, 0.30));
    w.open.fg_stroke = Stroke::new(1.0, p.strong);
}

/// Colour of a method label.
pub fn method_color(m: Method) -> Color32 {
    match m {
        Method::Get => SUCCESS,
        Method::Post => WARNING,
        Method::Put => INFO,
        Method::Patch => PURPLE,
        Method::Delete => DANGER,
        Method::Head | Method::Options => GREY,
    }
}

/// Colour of an HTTP status code.
pub fn status_color(code: u16) -> Color32 {
    match code {
        200..=299 => SUCCESS,
        300..=399 => INFO,
        400..=499 => WARNING,
        500..=599 => DANGER,
        _ => GREY,
    }
}

/// Weak text colour of the current theme.
pub fn muted(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_blends_between_both_ends() {
        let a = Color32::from_rgb(0, 100, 200);
        let b = Color32::from_rgb(100, 200, 0);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(50, 150, 100));
        assert_eq!(mix(a, b, 7.0), b);
    }

    #[test]
    fn palettes_differ_and_keep_text_contrast() {
        let dark = palette(true);
        let light = palette(false);
        assert_ne!(dark, light);
        let luma = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        assert!(luma(dark.text) > luma(dark.bg) + 300);
        assert!(luma(light.bg) > luma(light.text) + 300);
    }
}
