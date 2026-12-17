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

/// A row of a key/value table: query param, header, form field or variable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyValue {
    pub enabled: bool,
    pub key: String,
    pub value: String,
    pub description: String,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self {
            enabled: true,
            key: String::new(),
            value: String::new(),
            description: String::new(),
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
}

impl BodyKind {
    pub const ALL: [BodyKind; 4] = [
        BodyKind::None,
        BodyKind::FormData,
        BodyKind::UrlEncoded,
        BodyKind::Raw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BodyKind::None => "none",
            BodyKind::FormData => "form-data",
            BodyKind::UrlEncoded => "x-www-form-urlencoded",
            BodyKind::Raw => "raw",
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whole-request timeout in seconds; 0 means no timeout.
    pub timeout_secs: u64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
    pub dark_mode: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            follow_redirects: true,
            verify_tls: true,
            dark_mode: true,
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
