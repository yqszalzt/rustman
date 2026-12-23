//! Per-tab search in the visible representation of a response. Reindex only when the
//! query, case sensitivity, response generation or Pretty/Raw representation changes.

use std::ops::Range;

use egui::{vec2, Key, Margin, Modifiers, RichText, TextEdit, Ui};
use regex::RegexBuilder;
use rustman_ui_kit::{icon_button, muted, pal, CodeMatches, Icon};

#[derive(Default)]
pub(super) struct Find {
    pub open: bool,
    focus: bool,
    query: String,
    exact_case: bool,
    indexed: Option<(u64, bool)>,
    hits: Vec<Range<usize>>,
    current: usize,
    reveal: bool,
}

impl Find {
    pub fn invalidate(&mut self) {
        self.indexed = None;
        self.hits = Vec::new();
        self.current = 0;
    }

    pub fn start(&mut self, query: Option<String>) {
        self.open = true;
        self.focus = true;
        self.reveal = true;
        if let Some(query) = query {
            self.query = query;
            self.indexed = None;
        }
    }

    fn update(&mut self, text: &str, generation: u64, pretty: bool) {
        if self.indexed != Some((generation, pretty)) {
            self.indexed = Some((generation, pretty));
            self.hits = matches(text, &self.query, self.exact_case);
            self.current = 0;
            self.reveal = true;
        }
    }

    fn step(&mut self, backward: bool) {
        let n = self.hits.len();
        if n != 0 {
            self.current = (self.current + if backward { n - 1 } else { 1 }) % n;
            self.reveal = true;
        }
    }

    pub fn highlights(&mut self) -> CodeMatches<'_> {
        if !self.open {
            return CodeMatches::default();
        }
        CodeMatches {
            ranges: &self.hits,
            current: self.current,
            reveal: std::mem::take(&mut self.reveal),
        }
    }

    pub fn bar(&mut self, ui: &mut Ui, text: &str, generation: u64, pretty: bool) {
        ui.spacing_mut().item_spacing.x = 3.0;
        let id = ui.make_persistent_id("find_body");
        let focused = ui.memory(|m| m.has_focus(id));
        let (escape, mut prev, mut next) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::SHIFT, Key::F3)
                    || (focused && i.consume_key(Modifiers::SHIFT, Key::Enter)),
                i.consume_key(Modifiers::NONE, Key::F3)
                    || (focused && i.consume_key(Modifiers::NONE, Key::Enter)),
            )
        });
        let width = ui.available_width();
        let show_count = width >= 264.0;
        let reserved = if show_count { 208.0 } else { 140.0 };
        let mut output = TextEdit::singleline(&mut self.query)
            .id(id)
            .hint_text("Find in body")
            .margin(Margin::symmetric(8, 5))
            .char_limit(4096)
            .desired_width((width - reserved).clamp(54.0, 320.0))
            .show(ui);
        if std::mem::take(&mut self.focus) {
            output.response.request_focus();
            output
                .state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(self.query.chars().count()),
                )));
            output.state.store(ui.ctx(), id);
        }
        if output.response.changed() {
            self.indexed = None;
        }
        let toggle = ui.add_sized(
            vec2(32.0, 26.0),
            egui::Button::selectable(self.exact_case, "Aa"),
        );
        if toggle.on_hover_text("Match case").clicked() {
            self.exact_case = !self.exact_case;
            self.indexed = None;
            output.response.request_focus();
        }
        self.update(text, generation, pretty);
        if show_count {
            let count = if self.query.is_empty() {
                String::new()
            } else if self.hits.is_empty() {
                "No hits".into()
            } else {
                format!("{} / {}", self.current + 1, self.hits.len())
            };
            let color = if !self.query.is_empty() && self.hits.is_empty() {
                pal(ui).accent_text
            } else {
                muted(ui)
            };
            ui.add_sized(
                [65.0, 24.0],
                egui::Label::new(RichText::new(&count).small().color(color)).truncate(),
            )
            .on_hover_text(count);
        }
        prev |= icon_button(ui, Icon::ChevronUp, "Previous match  Shift+Enter").clicked();
        next |= icon_button(ui, Icon::ChevronDown, "Next match  Enter").clicked();
        if prev || next {
            self.step(prev);
            output.response.request_focus();
        }
        if icon_button(ui, Icon::Close, "Close search  Esc").clicked() || escape {
            self.open = false;
            output.response.surrender_focus();
        }
    }
}

/// Convert the sorted, non-overlapping byte matches into galley character offsets
/// in one pass. A case fold can change the number of bytes, e.g. ‘K’ and ‘k’.
fn matches(text: &str, query: &str, exact_case: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let Ok(regex) = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!exact_case)
        .build()
    else {
        return Vec::new();
    };
    let (mut bytes, mut chars) = (0, 0);
    regex
        .find_iter(text)
        .map(|m| {
            let start = chars + text[bytes..m.start()].chars().count();
            chars = start + m.as_str().chars().count();
            bytes = m.end();
            start..chars
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_matches_are_literal_and_use_character_offsets() {
        assert_eq!(matches("🧡 Ёж, ёж", "ёж", false), [2..4, 6..8]);
        assert_eq!(matches("🧡 Ёж, ёж", "ёж", true), vec![6..8]);
        assert_eq!(matches("K.k", "k", false), [0..1, 2..3]);
        assert_eq!(matches("a.b.c", ".", false), [1..2, 3..4]);
        assert!(matches("abc", "", true).is_empty());
    }
    #[test]
    fn moving_wraps_and_representation_or_generation_resets_results() {
        let mut f = Find::default();
        f.start(Some("test".into()));
        f.update("Test test TEST", 4, true);
        assert!(f.highlights().reveal);
        assert!(!f.highlights().reveal);
        f.step(true);
        assert_eq!(f.current, 2);
        f.step(false);
        assert_eq!(f.current, 0);
        f.step(false);
        f.update("Test test TEST", 4, true);
        assert_eq!(f.current, 1);
        f.update("test", 4, false);
        assert_eq!(f.current, 0);
        assert_eq!(f.hits.len(), 1);
        f.update("another response", 5, false);
        f.step(true);
        assert!(f.hits.is_empty());
        assert_eq!(f.current, 0);
    }
    #[test]
    fn focused_bar_supports_keyboard_navigation_and_escape() {
        let ctx = egui::Context::default();
        let mut find = Find::default();
        find.start(Some("ёж".to_owned()));
        let draw = |find: &mut Find, key: Option<Key>, modifiers: Modifiers| {
            let mut input = egui::RawInput {
                modifiers,
                ..Default::default()
            };
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
            let _ = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| find.bar(ui, "ёж ЁЖ ёж", 1, false));
            });
        };
        draw(&mut find, None, Modifiers::NONE);
        assert_eq!(find.hits, [0..2, 3..5, 6..8]);
        draw(&mut find, Some(Key::Enter), Modifiers::NONE);
        assert_eq!(find.current, 1);
        draw(&mut find, Some(Key::Enter), Modifiers::SHIFT);
        assert_eq!(find.current, 0);
        draw(&mut find, Some(Key::F3), Modifiers::SHIFT);
        assert_eq!(find.current, 2);
        draw(&mut find, Some(Key::Escape), Modifiers::NONE);
        assert!(!find.open);
        assert!(find.highlights().ranges.is_empty());
        find.invalidate();
        assert!(find.hits.is_empty());
    }
}
