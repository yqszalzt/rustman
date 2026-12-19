//! Bundled fonts: Inter for the UI, Inter SemiBold for emphasis, JetBrains Mono for code.

use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId, Id, RichText, Ui};

use crate::theme::pal;

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");

/// Name of the font family that renders Inter SemiBold.
pub const SEMIBOLD: &str = "semibold";

/// The semibold family. Only usable after [`install_fonts`] took effect; prefer [`semibold_font`].
pub fn semibold_family() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

/// The font set: Inter first for proportional text, JetBrains Mono first for monospace,
/// a "semibold" family; egui's own fonts stay behind them as fallbacks for missing glyphs.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 3] = [
        ("Inter", INTER_REGULAR),
        ("Inter-SemiBold", INTER_SEMIBOLD),
        ("JetBrainsMono", JETBRAINS_MONO),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "Inter".to_owned());
    let mut semibold = proportional.clone();
    semibold[0] = "Inter-SemiBold".to_owned();
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "JetBrainsMono".to_owned());
    fonts.families.insert(semibold_family(), semibold);
    fonts
}

/// Installs the fonts once per context. They become active at the start of the next pass.
pub fn install_fonts(ctx: &Context) {
    let flag = Id::new("rustman_fonts_installed");
    if ctx.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false) {
        return;
    }
    ctx.set_fonts(font_definitions());
    ctx.data_mut(|d| d.insert_temp(flag, true));
}

/// Inter SemiBold at `size`; plain Inter while the fonts are not active yet.
pub fn semibold_font(ui: &Ui, size: f32) -> FontId {
    let family = semibold_family();
    let ready = ui.fonts(|f| f.definitions().families.contains_key(&family));
    if ready {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

/// Body-sized semibold text in the strong colour: headings of small groups, active labels.
pub fn strong_text(ui: &Ui, text: impl Into<String>) -> RichText {
    title_text(ui, text, 14.0)
}

/// Semibold text of `size` in the strong colour.
pub fn title_text(ui: &Ui, text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .font(semibold_font(ui, size))
        .color(pal(ui).strong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_bind_every_family_to_existing_fonts() {
        let fonts = font_definitions();
        for family in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            semibold_family(),
        ] {
            let names = fonts.families.get(&family).expect("family is defined");
            assert!(!names.is_empty());
            for name in names {
                assert!(fonts.font_data.contains_key(name), "{name} has no data");
            }
        }
        assert_eq!(fonts.families[&FontFamily::Proportional][0], "Inter");
        assert_eq!(fonts.families[&FontFamily::Monospace][0], "JetBrainsMono");
        assert_eq!(fonts.families[&semibold_family()][0], "Inter-SemiBold");
    }

    #[test]
    fn semibold_falls_back_until_the_fonts_are_active() {
        let ctx = Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(semibold_font(ui, 14.0).family, FontFamily::Proportional);
        });
        install_fonts(&ctx);
        let mut second = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            second = Some(semibold_font(ui, 14.0).family);
            let _ = strong_text(ui, "x");
        });
        assert_eq!(second, Some(semibold_family()));
    }
}
