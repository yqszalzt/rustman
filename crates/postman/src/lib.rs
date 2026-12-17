//! Postman Collection v2.1 import and export.

use rustman_core::{
    new_id, ApiKeyLocation, Auth, AuthKind, Body, BodyKind, Folder, KeyValue, Method, Node,
    RawLang, RequestData, RequestItem,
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

/// Form rows, skipping file rows (files cannot be stored).
fn form_rows(value: Option<&Value>) -> Vec<KeyValue> {
    match value {
        Some(Value::Array(rows)) => rows
            .iter()
            .filter(|row| str_field(row, "type") != Some("file"))
            .map(kv_entry)
            .collect(),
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
            })
        }
        _ => None,
    }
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
    let request = import_request(item.get("request")?)?;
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

fn export_form_data(rows: &[KeyValue]) -> Value {
    Value::Array(
        rows.iter()
            .map(|kv| {
                let mut map = kv_map(kv);
                map.insert("type".into(), "text".into());
                Value::Object(map)
            })
            .collect(),
    )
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
    if let Some(body) = export_body(&req.body) {
        map.insert("body".into(), body);
    }
    Value::Object(map)
}

fn export_items(items: &[Node]) -> Value {
    Value::Array(items.iter().map(export_node).collect())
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
        Node::Request(item) => json!({
            "name": item.name,
            "request": export_request(&item.request),
        }),
    }
}
