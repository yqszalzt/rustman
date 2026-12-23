//! Colours and global style.

use egui::epaint::Shadow;
use egui::{
    Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Stroke, TextStyle, Theme, Ui,
    Visuals,
};
use rustman_core::Method;

/// Rustman orange, reserved for the primary action and selection indicators.
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x87, 0x52);
pub const SUCCESS: Color32 = Color32::from_rgb(0x39, 0xCC, 0x9B);
pub const WARNING: Color32 = Color32::from_rgb(0xF7, 0xB6, 0x54);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x72, 0x7D);
pub const INFO: Color32 = Color32::from_rgb(0x5C, 0x9F, 0xFF);
pub const PURPLE: Color32 = Color32::from_rgb(0xB3, 0x8B, 0xFF);
const GREY: Color32 = Color32::from_rgb(0xA1, 0xB3, 0xC9);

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
        let bg = Color32::from_rgb(0x16, 0x1F, 0x2E);
        Palette {
            chrome: Color32::from_rgb(0x10, 0x18, 0x27),
            bg,
            raised: Color32::from_rgb(0x1E, 0x2B, 0x3F),
            input: Color32::from_rgb(0x0F, 0x17, 0x25),
            hover: Color32::from_rgb(0x26, 0x34, 0x49),
            selected: Color32::from_rgb(0x26, 0x39, 0x53),
            border: Color32::from_rgb(0x28, 0x36, 0x4B),
            border_strong: Color32::from_rgb(0x35, 0x48, 0x61),
            text: Color32::from_rgb(0xD7, 0xE1, 0xF0),
            strong: Color32::from_rgb(0xF5, 0xF8, 0xFF),
            muted: Color32::from_rgb(0x9E, 0xAD, 0xC4),
            accent_soft: mix(bg, ACCENT, 0.18),
            accent_text: Color32::from_rgb(0xFF, 0x9D, 0x71),
            window: Color32::from_rgb(0x1D, 0x29, 0x3C),
            subtle: Color32::from_rgb(0x19, 0x24, 0x37),
        }
    } else {
        let bg = Color32::WHITE;
        Palette {
            chrome: Color32::from_rgb(0xF2, 0xF5, 0xFB),
            bg,
            raised: Color32::from_rgb(0xF3, 0xF6, 0xFB),
            input: Color32::WHITE,
            hover: Color32::from_rgb(0xE5, 0xEC, 0xF6),
            selected: Color32::from_rgb(0xDF, 0xE9, 0xFC),
            border: Color32::from_rgb(0xE0, 0xE6, 0xF0),
            border_strong: Color32::from_rgb(0xC7, 0xD2, 0xE4),
            text: Color32::from_rgb(0x33, 0x41, 0x5A),
            strong: Color32::from_rgb(0x10, 0x1D, 0x35),
            muted: Color32::from_rgb(0x58, 0x69, 0x84),
            accent_soft: mix(bg, ACCENT, 0.13),
            accent_text: Color32::from_rgb(0xB2, 0x3D, 0x11),
            window: Color32::WHITE,
            subtle: Color32::from_rgb(0xF7, 0xF9, 0xFD),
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
        mix(color, Color32::BLACK, 0.41)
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
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(19.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.5, FontFamily::Monospace),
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
    v.selection.bg_fill = mix(p.bg, INFO, if dark { 0.42 } else { 0.28 });
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    v.interact_cursor = Some(CursorIcon::PointingHand);
    v.window_highlight_topmost = false;

    v.panel_fill = p.bg;
    v.faint_bg_color = p.raised;
    v.extreme_bg_color = p.input;
    v.text_edit_bg_color = Some(p.input);
    v.code_bg_color = p.input;

    v.window_fill = p.window;
    v.window_stroke = Stroke::new(1.0_f32, p.border_strong);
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
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, mix(p.border_strong, p.text, 0.30));
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.strong);

    w.active.bg_fill = mix(p.hover, p.text, 0.10);
    w.active.weak_bg_fill = mix(p.hover, p.text, 0.10);
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent_text);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.strong);

    w.open.bg_fill = p.raised;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = Stroke::new(1.0_f32, mix(p.border_strong, p.text, 0.30));
    w.open.fg_stroke = Stroke::new(1.0_f32, p.strong);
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
