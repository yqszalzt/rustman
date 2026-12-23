//! Postman Collection v2.1 import and export.

use rustman_core::{
    new_id, ApiKeyLocation, Auth, AuthKind, Body, BodyKind, ExtractSource, Extraction, FieldKind,
    Folder, KeyValue, Method, Node, RawLang, RequestData, RequestItem,
};
use serde_json::{json, Map, Value};

const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";
const NOT_POSTMAN: &str = "Not a Postman collection (v2.0/v2.1)";

pub fn import_collection(json: &str) -> Result<Folder, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("Not valid JSON: {e}"))?;
    let info = root.get("info").filter(|info| info.is_object());
    let items = root.get("item").and_then(Value::as_array);
    let (Some(info), Some(items)) = (info, items) else {
        return Err(NOT_POSTMAN.to_string());
    };
    Ok(Folder {
        id: new_id(),
        name: str_field(info, "name")
            .unwrap_or("Imported collection")
            .to_string(),
        auth: root.get("auth").map(map_auth).unwrap_or_else(Auth::none),
        variables: kv_list(root.get("variable")),
        items: items.iter().filter_map(import_node).collect(),
        expanded: true,
    })
}

pub fn export_collection(col: &Folder) -> String {
    let mut root = Map::new();
    root.insert(
        "info".into(),
        json!({"_postman_id": col.id.to_string(), "name": col.name, "schema": SCHEMA}),
    );
    root.insert("item".into(), export_items(&col.items));
    set_auth(&mut root, &col.auth);
    if !col.variables.is_empty() {
        root.insert("variable".into(), export_kvs(&col.variables));
    }
    to_pretty(&Value::Object(root))
}

fn to_pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("serializing a JSON value cannot fail")
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn description(item: &Value) -> String {
    match item.get("description") {
        Some(Value::String(s)) => s.clone(),
        Some(obj) if obj.is_object() => str_field(obj, "content").unwrap_or_default().to_string(),
        _ => String::new(),
    }
}

fn kv_entry(item: &Value) -> KeyValue {
    KeyValue {
        enabled: !item
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        key: item.get("key").map(text).unwrap_or_default(),
        value: item.get("value").map(text).unwrap_or_default(),
        description: description(item),
        kind: FieldKind::Text,
    }
}

/// Array of `{key, value}` objects (v2.1) or an object map (v2.0).
fn kv_list(value: Option<&Value>) -> Vec<KeyValue> {
    match value {
        Some(Value::Array(items)) => items.iter().map(kv_entry).collect(),
        Some(Value::Object(map)) => map
            .iter()
            .map(|(k, v)| KeyValue::new(k.as_str(), text(v)))
            .collect(),
        _ => Vec::new(),
    }
}

/// File source of a file row or file body: a string, the first element of an array, else "".
fn src_of(holder: &Value) -> String {
    match holder.get("src") {
        Some(Value::String(src)) => src.clone(),
        Some(Value::Array(items)) => items
            .first()
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    }
}

fn form_row(row: &Value) -> KeyValue {
    if str_field(row, "type") == Some("file") {
        KeyValue {
            kind: FieldKind::File,
            value: src_of(row),
            ..kv_entry(row)
        }
    } else {
        kv_entry(row)
    }
}

/// Form rows. File rows keep their source path as the value.
fn form_rows(value: Option<&Value>) -> Vec<KeyValue> {
    match value {
        Some(Value::Array(rows)) => rows.iter().map(form_row).collect(),
        other => kv_list(other),
    }
}

fn parse_query(url: &str) -> Vec<KeyValue> {
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => KeyValue::new(key, value),
            None => KeyValue::new(pair, ""),
        })
        .collect()
}

fn join_parts(value: Option<&Value>, sep: &str) -> String {
    match value {
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| match part {
                Value::Object(_) => part.get("value").map(text).unwrap_or_default(),
                other => text(other),
            })
            .collect::<Vec<_>>()
            .join(sep),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn build_url(url: &Value) -> String {
    let mut out = str_field(url, "protocol")
        .map(|protocol| format!("{protocol}://"))
        .unwrap_or_default();
    out.push_str(&join_parts(url.get("host"), "."));
    if let Some(port) = url.get("port").map(text).filter(|port| !port.is_empty()) {
        out.push(':');
        out.push_str(&port);
    }
    let path = join_parts(url.get("path"), "/");
    if !path.is_empty() {
        out.push('/');
        out.push_str(&path);
    }
    let query: Vec<String> = kv_list(url.get("query"))
        .into_iter()
        .filter(KeyValue::is_active)
        .map(|kv| format!("{}={}", kv.key, kv.value))
        .collect();
    if !query.is_empty() {
        out.push('?');
        out.push_str(&query.join("&"));
    }
    out
}

fn import_url(value: Option<&Value>) -> (String, Vec<KeyValue>) {
    match value {
        Some(Value::String(raw)) => (raw.clone(), parse_query(raw)),
        Some(url) if url.is_object() => {
            let raw = match str_field(url, "raw") {
                Some(raw) => raw.to_string(),
                None => build_url(url),
            };
            let params = match url.get("query") {
                Some(query) => kv_list(Some(query)),
                None => parse_query(&raw),
            };
            (raw, params)
        }
        _ => (String::new(), Vec::new()),
    }
}

fn auth_field(block: Option<&Value>, key: &str) -> String {
    kv_list(block)
        .into_iter()
        .find(|kv| kv.key == key)
        .map(|kv| kv.value)
        .unwrap_or_default()
}

fn map_auth(auth: &Value) -> Auth {
    let field = |block: &str, key: &str| auth_field(auth.get(block), key);
    match str_field(auth, "type") {
        Some("bearer") => Auth {
            kind: AuthKind::Bearer,
            bearer_token: field("bearer", "token"),
            ..Auth::default()
        },
        Some("basic") => Auth {
            kind: AuthKind::Basic,
            basic_username: field("basic", "username"),
            basic_password: field("basic", "password"),
            ..Auth::default()
        },
        Some("apikey") => Auth {
            kind: AuthKind::ApiKey,
            api_key_name: field("apikey", "key"),
            api_key_value: field("apikey", "value"),
            api_key_location: if field("apikey", "in") == "query" {
                ApiKeyLocation::Query
            } else {
                ApiKeyLocation::Header
            },
            ..Auth::default()
        },
        _ => Auth::none(),
    }
}

fn import_raw_lang(body: &Value, raw: &str) -> RawLang {
    let language = body
        .get("options")
        .and_then(|options| options.get("raw"))
        .and_then(|raw_options| str_field(raw_options, "language"));
    match language.map(str::to_ascii_lowercase).as_deref() {
        Some("json") => RawLang::Json,
        Some("text") => RawLang::Text,
        Some("xml") => RawLang::Xml,
        Some("html") => RawLang::Html,
        Some("javascript") => RawLang::JavaScript,
        _ => {
            if raw.trim().starts_with(['{', '[']) {
                RawLang::Json
            } else {
                RawLang::Text
            }
        }
    }
}

fn graphql_json(graphql: Option<&Value>) -> String {
    let query = graphql
        .and_then(|g| str_field(g, "query"))
        .unwrap_or_default();
    let variables = match graphql.and_then(|g| g.get("variables")) {
        Some(Value::String(s)) => match serde_json::from_str::<Value>(s) {
            Ok(parsed) => parsed,
            Err(_) => json!({}),
        },
        Some(Value::Null) | None => json!({}),
        Some(other) => other.clone(),
    };
    to_pretty(&json!({"query": query, "variables": variables}))
}

fn import_body(body: &Value) -> Body {
    match str_field(body, "mode") {
        Some("raw") => {
            let raw = str_field(body, "raw").unwrap_or_default().to_string();
            let raw_lang = import_raw_lang(body, &raw);
            Body {
                kind: BodyKind::Raw,
                raw,
                raw_lang,
                ..Body::default()
            }
        }
        Some("urlencoded") => Body {
            kind: BodyKind::UrlEncoded,
            urlencoded: kv_list(body.get("urlencoded")),
            ..Body::default()
        },
        Some("formdata") => Body {
            kind: BodyKind::FormData,
            form_data: form_rows(body.get("formdata")),
            ..Body::default()
        },
        Some("graphql") => Body {
            kind: BodyKind::Raw,
            raw: graphql_json(body.get("graphql")),
            raw_lang: RawLang::Json,
            ..Body::default()
        },
        Some("file") => Body {
            kind: BodyKind::Binary,
            binary_path: body.get("file").map(src_of).unwrap_or_default(),
            ..Body::default()
        },
        _ => Body::default(),
    }
}

fn import_request(request: &Value) -> Option<RequestData> {
    match request {
        Value::String(url) => Some(RequestData {
            url: url.clone(),
            params: parse_query(url),
            ..RequestData::default()
        }),
        Value::Object(_) => {
            let (url, params) = import_url(request.get("url"));
            Some(RequestData {
                method: str_field(request, "method")
                    .and_then(Method::parse)
                    .unwrap_or_default(),
                url,
                params,
                headers: kv_list(request.get("header")),
                auth: request.get("auth").map(map_auth).unwrap_or_default(),
                body: request.get("body").map(import_body).unwrap_or_default(),
                extract: Vec::new(),
                checks: request
                    .get("x-rustman-checks")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default(),
            })
        }
        _ => None,
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Leading single- or double-quoted string, unescaped (`\` takes the next char literally),
/// and the rest of the input after the closing quote.
fn quoted(s: &str) -> Option<(String, &str)> {
    let quote = s.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let body = &s[1..];
    let mut value = String::new();
    let mut chars = body.char_indices();
    while let Some((index, c)) = chars.next() {
        if c == '\\' {
            let (_, escaped) = chars.next()?;
            value.push(escaped);
        } else if c == quote {
            return Some((value, &body[index + 1..]));
        } else {
            value.push(c);
        }
    }
    None
}

/// Escapes `\` and `"` for a double-quoted script argument.
fn escape_arg(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

const SETTERS: [&str; 4] = [
    "pm.environment.set(",
    "pm.collectionVariables.set(",
    "pm.globals.set(",
    "postman.setEnvironmentVariable(",
];

/// Name and expression of a supported variable-setting call.
fn set_args(line: &str) -> Option<(String, &str)> {
    let args = SETTERS
        .iter()
        .find_map(|prefix| line.strip_prefix(prefix))?;
    let args = args.strip_suffix(')')?;
    let (name, rest) = quoted(args.trim_start())?;
    let expr = rest.trim_start().strip_prefix(',')?.trim();
    Some((name, expr))
}

/// Name of `var|let|const <alias> = pm.response.json()` (or `JSON.parse(responseBody)`).
fn alias_name(line: &str) -> Option<&str> {
    let rest = ["var ", "let ", "const "]
        .iter()
        .find_map(|keyword| line.strip_prefix(keyword))?;
    let (name, rhs) = rest.split_once('=')?;
    let name = name.trim();
    let json = matches!(
        rhs.trim(),
        "pm.response.json()" | "JSON.parse(responseBody)"
    );
    (json && !name.is_empty() && name.chars().all(is_ident_char)).then_some(name)
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Remainder after one `[n]`, `["key"]` or `['key']` segment at the start of `s`.
fn bracket_rest(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('[')?;
    let after = match inner.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let body = &inner[1..];
            let end = body.find(quote)?;
            &body[end + 1..]
        }
        _ => {
            let end = inner.find(|c: char| !c.is_ascii_digit())?;
            if end == 0 {
                return None;
            }
            &inner[end..]
        }
    };
    after.strip_prefix(']')
}

/// Path after `pm.response.json()` or a JSON alias, without the leading dot: "" for none.
/// Only `.name`, `[n]`, `["key"]` and `['key']` segments are accepted; anything else is None.
fn json_path(suffix: &str) -> Option<String> {
    if suffix.is_empty() {
        return Some(String::new());
    }
    if !suffix.starts_with(['.', '[']) {
        return None;
    }
    let mut rest = suffix;
    while !rest.is_empty() {
        rest = match rest.strip_prefix('.') {
            Some(after) => {
                let end = after
                    .find(|c: char| !is_name_char(c))
                    .unwrap_or(after.len());
                if end == 0 {
                    return None;
                }
                &after[end..]
            }
            None => bracket_rest(rest)?,
        };
    }
    Some(suffix.strip_prefix('.').unwrap_or(suffix).to_string())
}

/// Name argument of `get("name")`.
fn call_name(args: &str) -> Option<String> {
    let (name, rest) = quoted(args)?;
    (rest == ")").then_some(name)
}

/// Source and path of a supported response expression.
fn expression_source(expr: &str, aliases: &[String]) -> Option<(ExtractSource, String)> {
    if let Some(suffix) = expr.strip_prefix("pm.response.json()") {
        return json_path(suffix).map(|path| (ExtractSource::JsonBody, path));
    }
    if let Some(args) = expr.strip_prefix("pm.response.headers.get(") {
        return call_name(args).map(|name| (ExtractSource::Header, name));
    }
    if let Some(args) = expr.strip_prefix("pm.cookies.get(") {
        return call_name(args).map(|name| (ExtractSource::Cookie, name));
    }
    if expr == "pm.response.code" || expr == "responseCode.code" {
        return Some((ExtractSource::Status, String::new()));
    }
    let end = expr.find(|c: char| !is_ident_char(c)).unwrap_or(expr.len());
    if end == 0 {
        return None;
    }
    let (alias, suffix) = expr.split_at(end);
    if aliases.iter().any(|known| known == alias) {
        return json_path(suffix).map(|path| (ExtractSource::JsonBody, path));
    }
    None
}

fn script_lines(exec: &Value) -> Vec<String> {
    match exec {
        Value::Array(lines) => lines.iter().map(text).collect(),
        Value::String(script) => script.lines().map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

/// Lines of the `test` event of a request item.
fn test_script(events: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(events)) = events else {
        return Vec::new();
    };
    events
        .iter()
        .find(|event| str_field(event, "listen") == Some("test"))
        .and_then(|event| event.get("script"))
        .and_then(|script| script.get("exec"))
        .map(script_lines)
        .unwrap_or_default()
}

/// Extraction rules recognised in the `test` script; other lines are ignored.
fn import_extractions(events: Option<&Value>) -> Vec<Extraction> {
    let mut aliases: Vec<String> = Vec::new();
    let mut rules = Vec::new();
    for raw in test_script(events) {
        let line = raw.trim();
        let line = line.strip_suffix(';').unwrap_or(line).trim_end();
        if let Some(alias) = alias_name(line) {
            aliases.push(alias.to_string());
            continue;
        }
        let Some((variable, expr)) = set_args(line) else {
            continue;
        };
        let Some((source, path)) = expression_source(expr, &aliases) else {
            continue;
        };
        rules.push(Extraction {
            variable,
            source,
            path,
            ..Extraction::default()
        });
    }
    rules
}

fn import_node(item: &Value) -> Option<Node> {
    let name = str_field(item, "name").unwrap_or("Untitled").to_string();
    if let Some(children) = item.get("item").and_then(Value::as_array) {
        return Some(Node::Folder(Folder {
            id: new_id(),
            name,
            auth: item.get("auth").map(map_auth).unwrap_or_default(),
            variables: Vec::new(),
            items: children.iter().filter_map(import_node).collect(),
            expanded: false,
        }));
    }
    let mut request = import_request(item.get("request")?)?;
    request.extract = import_extractions(item.get("event"));
    Some(Node::Request(RequestItem {
        id: new_id(),
        name,
        request,
    }))
}

fn kv_map(kv: &KeyValue) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("key".into(), Value::from(kv.key.as_str()));
    map.insert("value".into(), Value::from(kv.value.as_str()));
    if !kv.enabled {
        map.insert("disabled".into(), Value::Bool(true));
    }
    if !kv.description.is_empty() {
        map.insert("description".into(), Value::from(kv.description.as_str()));
    }
    map
}

fn export_kvs(rows: &[KeyValue]) -> Value {
    Value::Array(rows.iter().map(|kv| Value::Object(kv_map(kv))).collect())
}

fn export_form_row(kv: &KeyValue) -> Value {
    let mut map = kv_map(kv);
    match kv.kind {
        FieldKind::Text => {
            map.insert("type".into(), "text".into());
        }
        FieldKind::File => {
            map.remove("value");
            map.insert("type".into(), "file".into());
            map.insert("src".into(), Value::from(kv.value.as_str()));
        }
    }
    Value::Object(map)
}

fn export_form_data(rows: &[KeyValue]) -> Value {
    Value::Array(rows.iter().map(export_form_row).collect())
}

fn auth_param(key: &str, value: &str) -> Value {
    json!({"key": key, "value": value, "type": "string"})
}

fn export_auth(auth: &Auth) -> Option<Value> {
    match auth.kind {
        AuthKind::Inherit => None,
        AuthKind::None => Some(json!({"type": "noauth"})),
        AuthKind::Bearer => Some(json!({
            "type": "bearer",
            "bearer": [auth_param("token", &auth.bearer_token)],
        })),
        AuthKind::Basic => Some(json!({
            "type": "basic",
            "basic": [
                auth_param("username", &auth.basic_username),
                auth_param("password", &auth.basic_password),
            ],
        })),
        AuthKind::ApiKey => {
            let location = match auth.api_key_location {
                ApiKeyLocation::Header => "header",
                ApiKeyLocation::Query => "query",
            };
            Some(json!({
                "type": "apikey",
                "apikey": [
                    auth_param("key", &auth.api_key_name),
                    auth_param("value", &auth.api_key_value),
                    auth_param("in", location),
                ],
            }))
        }
    }
}

fn set_auth(map: &mut Map<String, Value>, auth: &Auth) {
    if let Some(value) = export_auth(auth) {
        map.insert("auth".into(), value);
    }
}

fn raw_lang_name(lang: RawLang) -> &'static str {
    match lang {
        RawLang::Json => "json",
        RawLang::Text => "text",
        RawLang::Xml => "xml",
        RawLang::Html => "html",
        RawLang::JavaScript => "javascript",
    }
}

fn export_body(body: &Body) -> Option<Value> {
    match body.kind {
        BodyKind::None => None,
        BodyKind::Raw => Some(json!({
            "mode": "raw",
            "raw": body.raw,
            "options": {"raw": {"language": raw_lang_name(body.raw_lang)}},
        })),
        BodyKind::UrlEncoded => Some(json!({
            "mode": "urlencoded",
            "urlencoded": export_kvs(&body.urlencoded),
        })),
        BodyKind::FormData => Some(json!({
            "mode": "formdata",
            "formdata": export_form_data(&body.form_data),
        })),
        BodyKind::Binary => Some(json!({
            "mode": "file",
            "file": {"src": body.binary_path},
        })),
    }
}

fn export_request(req: &RequestData) -> Value {
    let mut map = Map::new();
    map.insert("method".into(), Value::from(req.method.as_str()));
    map.insert("header".into(), export_kvs(&req.headers));
    map.insert(
        "url".into(),
        json!({"raw": req.url, "query": export_kvs(&req.params)}),
    );
    set_auth(&mut map, &req.auth);
    if !req.checks.is_empty() {
        map.insert("x-rustman-checks".into(), json!(req.checks));
    }
    if let Some(body) = export_body(&req.body) {
        map.insert("body".into(), body);
    }
    Value::Object(map)
}

fn export_items(items: &[Node]) -> Value {
    Value::Array(items.iter().map(export_node).collect())
}

fn export_rule_line(rule: &Extraction) -> String {
    let expr = match rule.source {
        ExtractSource::JsonBody => {
            let path = rule.path.as_str();
            if path.is_empty() {
                "pm.response.json()".to_string()
            } else if path.starts_with('[') {
                format!("pm.response.json(){path}")
            } else {
                format!("pm.response.json().{path}")
            }
        }
        ExtractSource::Header => format!("pm.response.headers.get(\"{}\")", escape_arg(&rule.path)),
        ExtractSource::Cookie => format!("pm.cookies.get(\"{}\")", escape_arg(&rule.path)),
        ExtractSource::Status => "pm.response.code".to_string(),
    };
    format!(
        "pm.environment.set(\"{}\", {expr});",
        escape_arg(&rule.variable)
    )
}

/// One `test` event with a line per enabled rule that has a variable; None when there is none.
fn export_test_events(rules: &[Extraction]) -> Option<Value> {
    let lines: Vec<String> = rules
        .iter()
        .filter(|rule| rule.enabled && !rule.variable.trim().is_empty())
        .map(export_rule_line)
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(Value::Array(vec![json!({
        "listen": "test",
        "script": {"type": "text/javascript", "exec": lines},
    })]))
}

fn export_node(node: &Node) -> Value {
    match node {
        Node::Folder(folder) => {
            let mut map = Map::new();
            map.insert("name".into(), Value::from(folder.name.as_str()));
            map.insert("item".into(), export_items(&folder.items));
            set_auth(&mut map, &folder.auth);
            Value::Object(map)
        }
        Node::Request(item) => {
            let mut map = Map::new();
            map.insert("name".into(), Value::from(item.name.as_str()));
            map.insert("request".into(), export_request(&item.request));
            if let Some(events) = export_test_events(&item.request.extract) {
                map.insert("event".into(), events);
            }
            Value::Object(map)
        }
    }
}
