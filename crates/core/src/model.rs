//! Persisted data model shared by every crate.

use serde::{Deserialize, Serialize};
pub use uuid::Uuid;

/// Identifier of a collection, folder, request or environment.
pub type NodeId = Uuid;

/// A fresh random identifier.
pub fn new_id() -> NodeId {
    Uuid::new_v4()
}

/// HTTP method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl Method {
    pub const ALL: [Method; 7] = [
        Method::Get,
        Method::Post,
        Method::Put,
        Method::Patch,
        Method::Delete,
        Method::Head,
        Method::Options,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
            Method::Head => "HEAD",
            Method::Options => "OPTIONS",
        }
    }

    /// Parses a method name, ignoring surrounding whitespace and case.
    pub fn parse(s: &str) -> Option<Method> {
        let s = s.trim();
        Self::ALL
            .into_iter()
            .find(|m| m.as_str().eq_ignore_ascii_case(s))
    }
}

impl std::fmt::Display for Method {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Kind of a form-data field. `File` rows keep the file path in `KeyValue::value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    File,
}

impl FieldKind {
    pub fn is_text(&self) -> bool {
        *self == FieldKind::Text
    }
}

/// A row of a key/value table: query param, header, form field or variable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyValue {
    pub enabled: bool,
    pub key: String,
    pub value: String,
    pub description: String,
    /// Only form-data rows use `File`.
    #[serde(skip_serializing_if = "FieldKind::is_text")]
    pub kind: FieldKind,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self {
            enabled: true,
            key: String::new(),
            value: String::new(),
            description: String::new(),
            kind: FieldKind::Text,
        }
    }
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            ..Self::default()
        }
    }

    /// Key, value and description are all empty.
    pub fn is_blank(&self) -> bool {
        self.key.is_empty() && self.value.is_empty() && self.description.is_empty()
    }

    /// Enabled and has a non-blank key.
    pub fn is_active(&self) -> bool {
        self.enabled && !self.key.trim().is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    #[default]
    Inherit,
    None,
    Bearer,
    Basic,
    ApiKey,
}

impl AuthKind {
    pub const ALL: [AuthKind; 5] = [
        AuthKind::Inherit,
        AuthKind::None,
        AuthKind::Bearer,
        AuthKind::Basic,
        AuthKind::ApiKey,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AuthKind::Inherit => "Inherit auth from parent",
            AuthKind::None => "No Auth",
            AuthKind::Bearer => "Bearer Token",
            AuthKind::Basic => "Basic Auth",
            AuthKind::ApiKey => "API Key",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyLocation {
    #[default]
    Header,
    Query,
}

impl ApiKeyLocation {
    pub const ALL: [ApiKeyLocation; 2] = [ApiKeyLocation::Header, ApiKeyLocation::Query];

    pub fn label(self) -> &'static str {
        match self {
            ApiKeyLocation::Header => "Header",
            ApiKeyLocation::Query => "Query Params",
        }
    }
}

/// Authorization settings. Flat on purpose: switching `kind` keeps the other fields.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Auth {
    pub kind: AuthKind,
    pub bearer_token: String,
    pub basic_username: String,
    pub basic_password: String,
    pub api_key_name: String,
    pub api_key_value: String,
    pub api_key_location: ApiKeyLocation,
}

impl Auth {
    /// Auth with kind `None`.
    pub fn none() -> Auth {
        Auth {
            kind: AuthKind::None,
            ..Auth::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    #[default]
    None,
    FormData,
    UrlEncoded,
    Raw,
    Binary,
}

impl BodyKind {
    pub const ALL: [BodyKind; 5] = [
        BodyKind::None,
        BodyKind::FormData,
        BodyKind::UrlEncoded,
        BodyKind::Raw,
        BodyKind::Binary,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BodyKind::None => "none",
            BodyKind::FormData => "form-data",
            BodyKind::UrlEncoded => "x-www-form-urlencoded",
            BodyKind::Raw => "raw",
            BodyKind::Binary => "binary",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RawLang {
    #[default]
    Json,
    Text,
    Xml,
    Html,
    JavaScript,
}

impl RawLang {
    pub const ALL: [RawLang; 5] = [
        RawLang::Json,
        RawLang::Text,
        RawLang::Xml,
        RawLang::Html,
        RawLang::JavaScript,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RawLang::Json => "JSON",
            RawLang::Text => "Text",
            RawLang::Xml => "XML",
            RawLang::Html => "HTML",
            RawLang::JavaScript => "JavaScript",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            RawLang::Json => "application/json",
            RawLang::Text => "text/plain",
            RawLang::Xml => "application/xml",
            RawLang::Html => "text/html",
            RawLang::JavaScript => "application/javascript",
        }
    }
}

/// Request body. Flat on purpose: switching `kind` keeps the other fields.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
    pub kind: BodyKind,
    pub raw: String,
    pub raw_lang: RawLang,
    pub urlencoded: Vec<KeyValue>,
    pub form_data: Vec<KeyValue>,
    /// File sent as the whole body when `kind == Binary`.
    pub binary_path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractSource {
    #[default]
    JsonBody,
    Header,
    Cookie,
    Status,
}

impl ExtractSource {
    pub const ALL: [ExtractSource; 4] = [
        ExtractSource::JsonBody,
        ExtractSource::Header,
        ExtractSource::Cookie,
        ExtractSource::Status,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ExtractSource::JsonBody => "JSON body",
            ExtractSource::Header => "Header",
            ExtractSource::Cookie => "Cookie",
            ExtractSource::Status => "Status code",
        }
    }
}

/// Saves a value of the response into a variable after each successful send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extraction {
    pub enabled: bool,
    /// Variable name without braces.
    pub variable: String,
    pub source: ExtractSource,
    /// JSON path (`data.items[0].id`), header name or cookie name; unused for Status.
    pub path: String,
}

impl Default for Extraction {
    fn default() -> Self {
        Self {
            enabled: true,
            variable: String::new(),
            source: ExtractSource::JsonBody,
            path: String::new(),
        }
    }
}

impl Extraction {
    /// Variable and path are both empty.
    pub fn is_blank(&self) -> bool {
        self.variable.is_empty() && self.path.is_empty()
    }
}

/// A declarative assertion evaluated once for each received HTTP response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    #[default]
    Status,
    Latency,
    JsonValue,
    JsonExists,
    HeaderContains,
    BodyContains,
}

impl CheckKind {
    pub const ALL: [Self; 6] = [
        Self::Status,
        Self::Latency,
        Self::JsonValue,
        Self::JsonExists,
        Self::HeaderContains,
        Self::BodyContains,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "Status is",
            Self::Latency => "Time ≤ (ms)",
            Self::JsonValue => "JSON equals",
            Self::JsonExists => "JSON exists",
            Self::HeaderContains => "Header contains",
            Self::BodyContains => "Body contains",
        }
    }

    pub fn uses_path(self) -> bool {
        matches!(
            self,
            Self::JsonValue | Self::JsonExists | Self::HeaderContains
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub enabled: bool,
    pub kind: CheckKind,
    pub path: String,
    pub expected: String,
}

impl Check {
    pub fn new(kind: CheckKind) -> Self {
        let expected = match kind {
            CheckKind::Status => "2xx",
            CheckKind::Latency => "500",
            CheckKind::HeaderContains => "application/json",
            _ => "",
        };
        Self {
            enabled: true,
            kind,
            path: if kind == CheckKind::HeaderContains {
                "Content-Type".into()
            } else {
                String::new()
            },
            expected: expected.into(),
        }
    }
}

/// Kept only in memory. An actual value might contain a secret from the response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckResult {
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

/// Everything needed to send a request. Query params live inside `url`;
/// `params` mirrors the enabled ones and also keeps the disabled ones.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestData {
    pub method: Method,
    pub url: String,
    pub params: Vec<KeyValue>,
    pub headers: Vec<KeyValue>,
    pub auth: Auth,
    pub body: Body,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extract: Vec<Extraction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestItem {
    #[serde(default = "new_id")]
    pub id: NodeId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub request: RequestData,
}

impl RequestItem {
    /// A request with a fresh id and default request data.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            request: RequestData::default(),
        }
    }
}

/// A folder. A "collection" is a top-level folder in `Workspace::collections`;
/// `variables` is only used on collections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    #[serde(default = "new_id")]
    pub id: NodeId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub auth: Auth,
    #[serde(default)]
    pub variables: Vec<KeyValue>,
    #[serde(default)]
    pub items: Vec<Node>,
    #[serde(default)]
    pub expanded: bool,
}

impl Folder {
    /// A collection: auth `None`, expanded.
    pub fn new_collection(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            auth: Auth::none(),
            variables: Vec::new(),
            items: Vec::new(),
            expanded: true,
        }
    }

    /// A folder: auth `Inherit`, expanded.
    pub fn new_folder(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            auth: Auth::default(),
            variables: Vec::new(),
            items: Vec::new(),
            expanded: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    Folder(Folder),
    Request(RequestItem),
}

impl Node {
    pub fn id(&self) -> NodeId {
        match self {
            Node::Folder(f) => f.id,
            Node::Request(r) => r.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Node::Folder(f) => &f.name,
            Node::Request(r) => &r.name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    #[serde(default = "new_id")]
    pub id: NodeId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub variables: Vec<KeyValue>,
}

impl Environment {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            variables: Vec::new(),
        }
    }
}

/// A stored cookie (RFC 6265 storage model).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cookie {
    /// Disabled cookies are kept but not sent.
    pub enabled: bool,
    pub name: String,
    pub value: String,
    /// Lower-case host or domain, no leading dot.
    pub domain: String,
    /// true: only for exactly `domain`; false: also for its subdomains.
    pub host_only: bool,
    /// Starts with '/'.
    pub path: String,
    /// Unix seconds; None = session cookie (kept until deleted).
    pub expires: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
    /// "", "Strict", "Lax" or "None" as received (display only).
    pub same_site: String,
}

impl Default for Cookie {
    fn default() -> Self {
        Self {
            enabled: true,
            name: String::new(),
            value: String::new(),
            domain: String::new(),
            host_only: true,
            path: "/".to_string(),
            expires: None,
            secure: false,
            http_only: false,
            same_site: String::new(),
        }
    }
}

/// One sent request in the encrypted history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
    pub id: NodeId,
    pub sent_at_ms: i64,
    /// Request in the tree it was sent from.
    pub source: Option<NodeId>,
    pub name: String,
    /// URL after variable substitution (display and search).
    pub url: String,
    /// Snapshot before variable substitution.
    pub request: RequestData,
    /// None while pending or on error.
    pub status: Option<u16>,
    pub error: Option<String>,
    pub elapsed_ms: u64,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<CheckSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckSummary {
    pub passed: usize,
    pub total: usize,
}

impl CheckSummary {
    pub fn from_results(results: &[CheckResult]) -> Option<Self> {
        (!results.is_empty()).then(|| Self {
            passed: results.iter().filter(|r| r.passed).count(),
            total: results.len(),
        })
    }
}

impl Default for HistoryEntry {
    fn default() -> Self {
        Self {
            id: new_id(),
            sent_at_ms: 0,
            source: None,
            name: String::new(),
            url: String::new(),
            request: RequestData::default(),
            status: None,
            error: None,
            elapsed_ms: 0,
            size: 0,
            checks: None,
        }
    }
}

/// How the request and response panes are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneLayout {
    #[default]
    Stacked,
    SideBySide,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whole-request timeout in seconds; 0 means no timeout.
    pub timeout_secs: u64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
    pub dark_mode: bool,
    /// Send matching cookies from the jar with every request.
    pub send_cookies: bool,
    /// Store cookies set by responses in the jar.
    pub store_cookies: bool,
    /// Record sent requests in the history.
    pub save_history: bool,
    pub layout: PaneLayout,
    pub sidebar_hidden: bool,
    /// UI zoom in percent, valid 50..=200.
    pub zoom_percent: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            follow_redirects: true,
            verify_tls: true,
            dark_mode: true,
            send_cookies: true,
            store_cookies: true,
            save_history: true,
            layout: PaneLayout::Stacked,
            sidebar_hidden: false,
            zoom_percent: 100,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub collections: Vec<Folder>,
    pub environments: Vec<Environment>,
    pub active_environment: Option<NodeId>,
    pub settings: Settings,
    pub open_tabs: Vec<NodeId>,
    pub active_tab: Option<NodeId>,
    pub cookies: Vec<Cookie>,
}

impl Workspace {
    pub fn active_env(&self) -> Option<&Environment> {
        let id = self.active_environment?;
        self.environments.iter().find(|e| e.id == id)
    }
}

/// A received response (runtime only, not persisted).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResponseData {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub elapsed_ms: u64,
    pub final_url: String,
    /// Every Set-Cookie received, including redirect hops, parsed against the hop URL.
    pub set_cookies: Vec<Cookie>,
    /// Number of redirects followed.
    pub redirects: u32,
    pub checks: Vec<CheckResult>,
}

impl ResponseData {
    /// Value of the first header with this name, case-insensitive.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn content_type(&self) -> Option<&str> {
        self.header("content-type")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_parse_and_serde() {
        assert_eq!(Method::parse(" post "), Some(Method::Post));
        assert_eq!(Method::parse("Options"), Some(Method::Options));
        assert_eq!(Method::parse("FETCH"), None);
        assert_eq!(
            serde_json::to_string(&Method::Delete).ok().as_deref(),
            Some("\"DELETE\"")
        );
    }

    #[test]
    fn key_value_rules() {
        let kv = KeyValue::default();
        assert!(kv.enabled && kv.is_blank() && !kv.is_active());
        assert!(KeyValue::new("a", "1").is_active());
        assert!(!KeyValue::new("  ", "1").is_active());
        let off = KeyValue {
            enabled: false,
            ..KeyValue::new("a", "1")
        };
        assert!(!off.is_active());
    }

    #[test]
    fn workspace_roundtrip_and_defaults() {
        let mut col = Folder::new_collection("C");
        let mut folder = Folder::new_folder("F");
        let mut req = RequestItem::new("R");
        req.request.method = Method::Post;
        req.request.body.kind = BodyKind::Raw;
        folder.items.push(Node::Request(req));
        col.items.push(Node::Folder(folder));
        let env = Environment::new("E");
        let ws = Workspace {
            active_environment: Some(env.id),
            environments: vec![env],
            collections: vec![col],
            ..Workspace::default()
        };
        let text = serde_json::to_string(&ws).unwrap_or_default();
        let back: Workspace = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, ws);
        assert_eq!(back.active_env().map(|e| e.name.as_str()), Some("E"));

        let minimal: Workspace = serde_json::from_str("{}").unwrap_or_default();
        assert_eq!(minimal.settings, Settings::default());
        assert!(minimal.settings.follow_redirects && minimal.settings.verify_tls);
        assert_eq!(minimal.settings.timeout_secs, 30);

        let node: Node = serde_json::from_str(r#"{"type":"request","name":"x"}"#)
            .unwrap_or(Node::Folder(Folder::new_folder("bad")));
        assert_eq!(node.name(), "x");
        assert!(matches!(node, Node::Request(_)));
    }

    #[test]
    fn old_json_without_new_fields_loads() {
        let text = r#"{
            "collections": [{
                "name": "C",
                "items": [{
                    "type": "request",
                    "name": "R",
                    "request": {
                        "method": "POST",
                        "url": "https://e.com",
                        "body": {"kind": "form_data", "form_data": [{"key": "a", "value": "1"}]}
                    }
                }]
            }],
            "settings": {"timeout_secs": 5, "follow_redirects": false, "verify_tls": true, "dark_mode": false}
        }"#;
        let ws: Workspace = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(ws.collections.len(), 1);
        assert!(ws.cookies.is_empty());
        assert_eq!(ws.settings.timeout_secs, 5);
        assert!(!ws.settings.follow_redirects);
        assert!(ws.settings.send_cookies && ws.settings.store_cookies && ws.settings.save_history);
        assert_eq!(ws.settings.layout, PaneLayout::Stacked);
        assert_eq!(ws.settings.zoom_percent, 100);
        let Some(Node::Request(req)) = ws.collections[0].items.first() else {
            panic!("request expected");
        };
        assert!(req.request.extract.is_empty());
        assert_eq!(req.request.body.binary_path, "");
        assert_eq!(req.request.body.form_data[0].kind, FieldKind::Text);
        assert_eq!(req.request.body.form_data[0].value, "1");
    }

    #[test]
    fn key_value_kind_serialisation() {
        let text = serde_json::to_string(&KeyValue::new("a", "1")).unwrap_or_default();
        assert!(!text.contains("kind"), "{text}");
        let file = KeyValue {
            kind: FieldKind::File,
            ..KeyValue::new("f", "/tmp/a.png")
        };
        let text = serde_json::to_string(&file).unwrap_or_default();
        assert!(text.contains(r#""kind":"file""#), "{text}");
        let back: KeyValue = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, file);
        let empty = serde_json::to_string(&RequestData::default()).unwrap_or_default();
        assert!(!empty.contains("extract"), "{empty}");
    }

    #[test]
    fn new_defaults() {
        let s = Settings::default();
        assert!(s.send_cookies && s.store_cookies && s.save_history);
        assert_eq!(s.layout, PaneLayout::Stacked);
        assert_eq!(s.zoom_percent, 100);
        let c = Cookie::default();
        assert!(c.enabled && c.host_only);
        assert_eq!(c.path, "/");
        assert_eq!(c.expires, None);
        let e = Extraction::default();
        assert!(e.enabled && e.is_blank());
        assert_eq!(e.source, ExtractSource::JsonBody);
        assert_eq!(BodyKind::ALL.len(), 5);
        assert_eq!(BodyKind::Binary.label(), "binary");
        assert_eq!(ExtractSource::Status.label(), "Status code");
        assert_ne!(HistoryEntry::default().id, HistoryEntry::default().id);
    }

    #[test]
    fn cookie_and_history_roundtrip() {
        let cookie = Cookie {
            name: "sid".into(),
            value: "abc".into(),
            domain: "example.com".into(),
            host_only: false,
            path: "/api".into(),
            expires: Some(1_445_412_480),
            secure: true,
            http_only: true,
            same_site: "Lax".into(),
            ..Cookie::default()
        };
        let text = serde_json::to_string(&cookie).unwrap_or_default();
        let back: Cookie = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, cookie);

        let mut request = RequestData {
            method: Method::Post,
            url: "{{base}}/login".into(),
            ..RequestData::default()
        };
        request.extract.push(Extraction {
            variable: "token".into(),
            path: "data.token".into(),
            ..Extraction::default()
        });
        let entry = HistoryEntry {
            sent_at_ms: 1_700_000_000_000,
            source: Some(new_id()),
            name: "Login".into(),
            url: "https://e.com/login".into(),
            request,
            status: Some(201),
            error: None,
            elapsed_ms: 12,
            size: 34,
            ..HistoryEntry::default()
        };
        let text = serde_json::to_string(&entry).unwrap_or_default();
        let back: HistoryEntry = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, entry);
    }

    #[test]
    fn response_header_lookup() {
        let r = ResponseData {
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("content-type".into(), "text/plain".into()),
            ],
            ..ResponseData::default()
        };
        assert_eq!(r.content_type(), Some("application/json"));
        assert_eq!(r.header("x-missing"), None);
    }
}
