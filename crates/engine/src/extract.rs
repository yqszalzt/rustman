//! Response extraction: pulls values out of a response into variables.

use rustman_core::model::{ExtractSource, Extraction, KeyValue, ResponseData};
use rustman_core::serde_json::Value;
use std::cell::OnceCell;

enum Segment {
    Key(String),
    Index(usize),
}

/// Selects a value from a JSON document by a dotted path (`data.items[0].id`).
pub fn json_select(json: &str, path: &str) -> Result<String, String> {
    let doc: Value = rustman_core::serde_json::from_str(json)
        .map_err(|_| "Response body is not JSON".to_string())?;
    path_value(&doc, path).map(value_text)
}

pub(crate) fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Parse the JSON body lazily, at most once across Checks and Extract, on the request worker.
pub(crate) struct Inspector<'a> {
    pub(crate) response: &'a ResponseData,
    json: OnceCell<Option<Value>>,
}

impl<'a> Inspector<'a> {
    pub(crate) fn new(response: &'a ResponseData) -> Self {
        Self {
            response,
            json: OnceCell::new(),
        }
    }

    pub(crate) fn select(&self, path: &str) -> Result<&Value, String> {
        let doc = self
            .json
            .get_or_init(|| rustman_core::serde_json::from_slice(&self.response.body).ok())
            .as_ref()
            .ok_or("Response body is not JSON")?;
        path_value(doc, path)
    }
}

fn path_value<'a>(doc: &'a Value, path: &str) -> Result<&'a Value, String> {
    let segments = parse_path(path).ok_or_else(|| format!("Invalid JSON path: {path}"))?;
    let mut current = doc;
    for segment in &segments {
        let next = match (segment, current) {
            (Segment::Key(key), Value::Object(map)) => map.get(key),
            (Segment::Index(i), Value::Array(items)) => items.get(*i),
            _ => None,
        };
        current = next.ok_or_else(|| format!("Path not found: {path}"))?;
    }
    Ok(current)
}

fn parse_path(path: &str) -> Option<Vec<Segment>> {
    let path = path.trim();
    let rest = path.strip_prefix('$').unwrap_or(path);
    let rest = rest.strip_prefix('.').unwrap_or(rest);
    let chars: Vec<char> = rest.chars().collect();
    let mut segments = Vec::new();
    let mut i = 0;
    if chars.is_empty() {
        return Some(segments);
    }
    loop {
        if chars.get(i) == Some(&'[') {
            i += 1;
            match chars.get(i) {
                Some(&quote) if quote == '"' || quote == '\'' => {
                    i += 1;
                    let start = i;
                    while i < chars.len() && chars[i] != quote {
                        i += 1;
                    }
                    if i >= chars.len() {
                        return None;
                    }
                    segments.push(Segment::Key(chars[start..i].iter().collect()));
                    i += 1;
                }
                _ => {
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == start {
                        return None;
                    }
                    let digits: String = chars[start..i].iter().collect();
                    segments.push(Segment::Index(digits.parse().ok()?));
                }
            }
            if chars.get(i) != Some(&']') {
                return None;
            }
            i += 1;
        } else {
            let start = i;
            while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                i += 1;
            }
            if i == start {
                return None;
            }
            segments.push(Segment::Key(chars[start..i].iter().collect()));
        }
        match chars.get(i) {
            None => return Some(segments),
            Some('.') => {
                i += 1;
                if chars.get(i).is_none_or(|c| *c == '[') {
                    return None;
                }
            }
            Some('[') => {}
            Some(_) => return None,
        }
    }
}

pub type Outcomes = Vec<Result<(String, String), String>>;

/// One result per enabled rule with a non-blank variable, in rule order:
/// `Ok((variable, value))` or `Err(message)`.
pub fn run_extractions(rules: &[Extraction], resp: &ResponseData) -> Outcomes {
    inspect(rules, &Inspector::new(resp))
}

pub(crate) fn inspect(rules: &[Extraction], inspector: &Inspector<'_>) -> Outcomes {
    let resp = inspector.response;
    rules
        .iter()
        .filter(|r| r.enabled && !r.variable.trim().is_empty())
        .map(|rule| {
            let variable = rule.variable.trim().to_string();
            let value = match rule.source {
                ExtractSource::JsonBody => value_text(inspector.select(&rule.path)?),
                ExtractSource::Header => {
                    let name = rule.path.trim();
                    resp.header(name)
                        .map(str::to_string)
                        .ok_or_else(|| format!("Header {name} not found"))?
                }
                ExtractSource::Cookie => {
                    let name = rule.path.trim();
                    resp.set_cookies
                        .iter()
                        .rev()
                        .find(|c| c.name == name)
                        .map(|c| c.value.clone())
                        .ok_or_else(|| format!("Cookie {name} was not set by the response"))?
                }
                ExtractSource::Status => resp.status.to_string(),
            };
            Ok((variable, value))
        })
        .collect()
}

/// Sets the first row whose trimmed key equals the variable (and enables it),
/// else appends a row. Returns true only if something changed.
pub fn set_variables(vars: &mut Vec<KeyValue>, updates: &[(String, String)]) -> bool {
    let mut changed = false;
    for (name, value) in updates {
        let name = name.trim();
        match vars.iter_mut().find(|kv| kv.key.trim() == name) {
            Some(row) => {
                if row.value != *value || !row.enabled {
                    row.value = value.clone();
                    row.enabled = true;
                    changed = true;
                }
            }
            None => {
                vars.push(KeyValue::new(name, value.clone()));
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::model::Cookie;

    const DOC: &str =
        r#"{"data":{"items":[{"id":7}],"n":5,"nil":null,"obj":{"x":1},"ok":true,"token":"abc"}}"#;

    fn sel(path: &str) -> Result<String, String> {
        json_select(DOC, path)
    }

    fn response() -> ResponseData {
        ResponseData {
            status: 201,
            status_text: "Created".into(),
            headers: vec![("X-Auth-Token".into(), "hdr-value".into())],
            body: br#"{"token":"from-body"}"#.to_vec(),
            elapsed_ms: 1,
            final_url: "http://e.com/".into(),
            set_cookies: vec![
                Cookie {
                    name: "sid".into(),
                    value: "first".into(),
                    ..Cookie::default()
                },
                Cookie {
                    name: "sid".into(),
                    value: "last".into(),
                    ..Cookie::default()
                },
            ],
            redirects: 0,
            checks: Vec::new(),
        }
    }

    fn rule(variable: &str, source: ExtractSource, path: &str) -> Extraction {
        Extraction {
            enabled: true,
            variable: variable.into(),
            source,
            path: path.into(),
        }
    }

    #[test]
    fn json_select_values() {
        assert_eq!(sel("data.token"), Ok("abc".to_string()));
        assert_eq!(sel("$.data.n"), Ok("5".to_string()));
        assert_eq!(sel("data.ok"), Ok("true".to_string()));
        assert_eq!(sel("data.items[0].id"), Ok("7".to_string()));
        assert_eq!(sel("data.obj"), Ok("{\"x\":1}".to_string()));
        assert_eq!(sel("data.nil"), Ok("null".to_string()));
        assert_eq!(sel("data[\"token\"]"), Ok("abc".to_string()));
        assert_eq!(sel("data['token']"), Ok("abc".to_string()));
        assert_eq!(sel(".data.token"), Ok("abc".to_string()));
    }

    #[test]
    fn json_select_whole_document() {
        assert_eq!(sel(""), Ok(DOC.to_string()));
        assert_eq!(sel("$"), Ok(DOC.to_string()));
    }

    #[test]
    fn json_select_errors() {
        assert_eq!(
            sel("data.items[3]"),
            Err("Path not found: data.items[3]".to_string())
        );
        assert_eq!(
            sel("data.missing"),
            Err("Path not found: data.missing".to_string())
        );
        assert_eq!(
            sel("data..x"),
            Err("Invalid JSON path: data..x".to_string())
        );
        assert_eq!(
            sel("data.items[x]"),
            Err("Invalid JSON path: data.items[x]".to_string())
        );
        assert_eq!(
            sel("data.items[0"),
            Err("Invalid JSON path: data.items[0".to_string())
        );
        assert_eq!(
            json_select("not json", "a"),
            Err("Response body is not JSON".to_string())
        );
    }

    #[test]
    fn json_select_root_array() {
        assert_eq!(json_select(r#"[{"a":1}]"#, "[0].a"), Ok("1".to_string()));
    }

    #[test]
    fn run_extractions_skips_disabled_and_blank() {
        let mut disabled = rule("a", ExtractSource::Status, "");
        disabled.enabled = false;
        let blank = rule("  ", ExtractSource::Status, "");
        let results = run_extractions(&[disabled, blank], &response());
        assert!(results.is_empty());
    }

    #[test]
    fn run_extractions_sources_in_order() {
        let rules = [
            rule(" token ", ExtractSource::JsonBody, "token"),
            rule("hdr", ExtractSource::Header, "x-auth-token"),
            rule("sid", ExtractSource::Cookie, "sid"),
            rule("code", ExtractSource::Status, ""),
        ];
        let results = run_extractions(&rules, &response());
        assert_eq!(
            results,
            vec![
                Ok(("token".to_string(), "from-body".to_string())),
                Ok(("hdr".to_string(), "hdr-value".to_string())),
                Ok(("sid".to_string(), "last".to_string())),
                Ok(("code".to_string(), "201".to_string())),
            ]
        );
    }

    #[test]
    fn run_extractions_reports_errors() {
        let rules = [
            rule("a", ExtractSource::Header, "X-Missing"),
            rule("b", ExtractSource::Cookie, "nope"),
            rule("c", ExtractSource::JsonBody, "missing"),
        ];
        let results = run_extractions(&rules, &response());
        assert_eq!(
            results,
            vec![
                Err("Header X-Missing not found".to_string()),
                Err("Cookie nope was not set by the response".to_string()),
                Err("Path not found: missing".to_string()),
            ]
        );
    }

    #[test]
    fn set_variables_updates_appends_and_detects_no_change() {
        let mut disabled = KeyValue::new("token", "old");
        disabled.enabled = false;
        let mut vars = vec![KeyValue::new("host", "e.com"), disabled];
        let updates = vec![
            ("token".to_string(), "new".to_string()),
            ("fresh".to_string(), "1".to_string()),
        ];
        assert!(set_variables(&mut vars, &updates));
        assert_eq!(vars.len(), 3);
        assert_eq!(vars[1].value, "new");
        assert!(vars[1].enabled);
        assert_eq!(vars[2].key, "fresh");
        assert_eq!(vars[2].value, "1");
        assert!(!set_variables(&mut vars, &updates));
        assert_eq!(vars.len(), 3);
    }
}
