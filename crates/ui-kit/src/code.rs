//! Monospace code editor and viewer with JSON highlighting.

use std::hash::Hash;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Frame, Galley, Margin, TextBuffer, TextEdit, TextStyle, Ui};

/// Texts longer than this are shown without highlighting.
pub const HIGHLIGHT_LIMIT: usize = 200_000;

struct Palette {
    key: Color32,
    string: Color32,
    number: Color32,
    keyword: Color32,
    punct: Color32,
    plain: Color32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            key: Color32::from_rgb(0x7A, 0xB8, 0xFF),
            string: Color32::from_rgb(0xA8, 0xD8, 0x8A),
            number: Color32::from_rgb(0xF2, 0xB6, 0x6B),
            keyword: Color32::from_rgb(0xD7, 0x9B, 0xF2),
            punct: Color32::from_rgb(0x7C, 0x84, 0x93),
            plain: Color32::from_rgb(0xCB, 0xCF, 0xD6),
        }
    } else {
        Palette {
            key: Color32::from_rgb(0x1D, 0x5F, 0xD1),
            string: Color32::from_rgb(0x2A, 0x7A, 0x3B),
            number: Color32::from_rgb(0xB5, 0x56, 0x0C),
            keyword: Color32::from_rgb(0x8A, 0x3F, 0xD1),
            punct: Color32::from_rgb(0x6B, 0x72, 0x80),
            plain: Color32::from_rgb(0x2F, 0x34, 0x3B),
        }
    }
}

/// Lexes `text` as JSON (tolerating invalid input) into a coloured layout job.
pub fn highlight_json(text: &str, dark: bool, font: FontId) -> LayoutJob {
    let p = palette(dark);
    let bytes = text.as_bytes();
    let mut job = LayoutJob::default();
    let mut run_start = 0;
    let mut run_color = p.plain;
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        let start = i;
        let color = match b {
            b' ' | b'\t' | b'\n' | b'\r' => {
                i += 1;
                None
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i = (i + 2).min(bytes.len()),
                        b'"' => {
                            i += 1;
                            break;
                        }
                        b'\n' => break,
                        _ => i += 1,
                    }
                }
                while !text.is_char_boundary(i) {
                    i += 1;
                }
                let mut j = i;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                    j += 1;
                }
                Some(if j < bytes.len() && bytes[j] == b':' {
                    p.key
                } else {
                    p.string
                })
            }
            b'-' | b'0'..=b'9' => {
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                Some(p.number)
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                Some(match &text[start..i] {
                    "true" | "false" | "null" => p.keyword,
                    _ => p.plain,
                })
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                i += 1;
                Some(p.punct)
            }
            _ => {
                i += text[i..].chars().next().map_or(1, char::len_utf8);
                Some(p.plain)
            }
        };
        if let Some(color) = color {
            if color != run_color {
                if start > run_start {
                    job.append(
                        &text[run_start..start],
                        0.0,
                        TextFormat::simple(font.clone(), run_color),
                    );
                }
                run_start = start;
                run_color = color;
            }
        }
    }
    if run_start < text.len() || job.sections.is_empty() {
        job.append(&text[run_start..], 0.0, TextFormat::simple(font, run_color));
    }
    job
}

#[derive(Default)]
struct Highlighter;

impl egui::cache::ComputerMut<(&str, bool, &FontId), LayoutJob> for Highlighter {
    fn compute(&mut self, (text, dark, font): (&str, bool, &FontId)) -> LayoutJob {
        highlight_json(text, dark, font.clone())
    }
}

type HighlightCache = egui::cache::FrameCache<LayoutJob, Highlighter>;

fn json_layouter(ui: &Ui, buf: &dyn TextBuffer, wrap_width: f32) -> Arc<Galley> {
    let font = TextStyle::Monospace.resolve(ui.style());
    let dark = ui.visuals().dark_mode;
    let text = buf.as_str();
    let mut job = if text.len() <= HIGHLIGHT_LIMIT {
        ui.memory_mut(|m| {
            m.caches
                .cache::<HighlightCache>()
                .get((text, dark, &font))
                .clone()
        })
    } else {
        LayoutJob::simple(text.to_owned(), font, ui.visuals().text_color(), wrap_width)
    };
    job.wrap.max_width = wrap_width;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Editable monospace text area, JSON-highlighted when `json`. Returns true when edited.
pub fn code_editor(
    ui: &mut Ui,
    id_salt: impl Hash,
    text: &mut String,
    json: bool,
    min_rows: usize,
) -> bool {
    let mut layouter = json_layouter;
    let mut edit = TextEdit::multiline(text)
        .id_salt(id_salt)
        .font(TextStyle::Monospace)
        .code_editor()
        .margin(Margin::symmetric(10, 8))
        .desired_rows(min_rows)
        .desired_width(f32::INFINITY)
        .lock_focus(true);
    if json {
        edit = edit.layouter(&mut layouter);
    }
    ui.add(edit).changed()
}

/// Read-only, selectable monospace text without a frame, highlighted when `json` and not too long.
pub fn code_view(ui: &mut Ui, id_salt: impl Hash, text: &str, json: bool) {
    let mut view: &str = text;
    let mut layouter = json_layouter;
    let mut edit = TextEdit::multiline(&mut view)
        .id_salt(id_salt)
        .font(TextStyle::Monospace)
        .code_editor()
        .frame(Frame::NONE)
        .desired_rows(1)
        .desired_width(f32::INFINITY);
    if json && text.len() <= HIGHLIGHT_LIMIT {
        edit = edit.layouter(&mut layouter);
    }
    ui.add(edit);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored(job: &LayoutJob) -> Vec<(String, Color32)> {
        job.sections
            .iter()
            .map(|s| (job.text[s.byte_range.clone()].to_owned(), s.format.color))
            .collect()
    }

    #[test]
    fn highlights_tokens() {
        let p = palette(true);
        let job = highlight_json(
            "{\"k\": \"v\", \"n\": -1.5e3, \"b\": true}",
            true,
            FontId::monospace(12.0),
        );
        assert_eq!(job.text, "{\"k\": \"v\", \"n\": -1.5e3, \"b\": true}");
        let parts = colored(&job);
        assert!(parts.contains(&("\"k\"".to_owned(), p.key)));
        assert!(parts.contains(&("\"v\"".to_owned(), p.string)));
        assert!(parts
            .iter()
            .any(|(t, c)| t.contains("-1.5e3") && *c == p.number));
        assert!(parts
            .iter()
            .any(|(t, c)| t.contains("true") && *c == p.keyword));
    }

    #[test]
    fn tolerates_broken_and_unicode_input() {
        for text in [
            "",
            "{\"unterminated",
            "\"é\\",
            "привет: [1, 2",
            "{\"a\"\n:1}",
        ] {
            let job = highlight_json(text, false, FontId::monospace(12.0));
            assert_eq!(job.text, text);
        }
    }
}
