//! JSON helpers that keep key order and number precision.

/// Re-indents valid JSON with 2 spaces. Returns `None` for invalid JSON.
///
/// Works on tokens, so strings and numbers are copied verbatim.
pub fn pretty(input: &str) -> Option<String> {
    if !is_valid(input) {
        return None;
    }
    // Valid JSON is ASCII outside strings, so every structural byte is a char boundary.
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len() + input.len() / 2);
    let mut indent = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                out.push_str(&input[start..i.min(bytes.len())]);
                continue;
            }
            b'{' | b'[' => {
                let close = if b == b'{' { b'}' } else { b']' };
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == close {
                    out.push(char::from(b));
                    out.push(char::from(close));
                    i = j + 1;
                    continue;
                }
                indent += 1;
                out.push(char::from(b));
                newline(&mut out, indent);
            }
            b'}' | b']' => {
                indent = indent.saturating_sub(1);
                newline(&mut out, indent);
                out.push(char::from(b));
            }
            b',' => {
                out.push(',');
                newline(&mut out, indent);
            }
            b':' => out.push_str(": "),
            b' ' | b'\t' | b'\n' | b'\r' => {}
            _ => {
                let start = i;
                while i < bytes.len()
                    && !matches!(
                        bytes[i],
                        b',' | b'}'
                            | b']'
                            | b':'
                            | b'"'
                            | b'{'
                            | b'['
                            | b' '
                            | b'\t'
                            | b'\n'
                            | b'\r'
                    )
                {
                    i += 1;
                }
                out.push_str(&input[start..i]);
                continue;
            }
        }
        i += 1;
    }
    Some(out)
}

/// Body is valid UTF-8 JSON and either the content type mentions JSON
/// or the trimmed body starts with `{` or `[`.
pub fn is_json(content_type: Option<&str>, body: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    let declared = content_type.is_some_and(|ct| ct.to_ascii_lowercase().contains("json"));
    let looks = matches!(text.trim_start().as_bytes().first(), Some(b'{' | b'['));
    (declared || looks) && is_valid(text)
}

fn is_valid(text: &str) -> bool {
    serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

fn newline(out: &mut String, indent: usize) {
    out.push('\n');
    for _ in 0..indent {
        out.push_str("  ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_reindents() {
        assert_eq!(
            pretty(r#"{"a":1,"b":[1,2],"c":{}}"#).as_deref(),
            Some("{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ],\n  \"c\": {}\n}")
        );
    }

    #[test]
    fn pretty_keeps_strings_numbers_and_order() {
        let input =
            "{ \"z\" : \"a, b: {c}\\\" [x]\", \"a\":1.000000000000000000001e10,\n\"ключ\":[ ] }";
        assert_eq!(
            pretty(input).as_deref(),
            Some(
                "{\n  \"z\": \"a, b: {c}\\\" [x]\",\n  \"a\": 1.000000000000000000001e10,\n  \"ключ\": []\n}"
            )
        );
    }

    #[test]
    fn pretty_scalars_and_nesting() {
        assert_eq!(pretty(" 42 ").as_deref(), Some("42"));
        assert_eq!(pretty("\"s\"").as_deref(), Some("\"s\""));
        assert_eq!(pretty("[]").as_deref(), Some("[]"));
        assert_eq!(
            pretty("[{\"a\":null},true]").as_deref(),
            Some("[\n  {\n    \"a\": null\n  },\n  true\n]")
        );
    }

    #[test]
    fn pretty_rejects_invalid() {
        assert_eq!(pretty("{bad"), None);
        assert_eq!(pretty(""), None);
        assert_eq!(pretty("{\"a\":1,}"), None);
    }

    #[test]
    fn is_json_rules() {
        assert!(is_json(Some("application/json; charset=utf-8"), b"1"));
        assert!(is_json(Some("application/vnd.api+JSON"), b"{\"a\":1}"));
        assert!(is_json(None, b"  [1, 2]"));
        assert!(is_json(Some("text/plain"), b"{}"));
        assert!(!is_json(None, b"1"));
        assert!(!is_json(Some("application/json"), b"{bad"));
        assert!(!is_json(Some("application/json"), &[0xff, 0xfe]));
        assert!(!is_json(Some("text/html"), b"<html>"));
    }
}
