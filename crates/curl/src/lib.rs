//! Parses `curl` command lines into requests.

use rustman_core::model::{
    Auth, AuthKind, Body, BodyKind, FieldKind, KeyValue, Method, RawLang, RequestData,
};

const UNTERMINATED: &str = "Unterminated quote in the curl command";
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// Result of parsing a `curl` command line.
pub struct ParsedCurl {
    /// `params` is left empty: callers run `urlparams::params_from_url`.
    pub request: RequestData,
    /// Suggested request name: the URL path ("/api/login"), or the host when the path is "/".
    pub name: String,
    /// Human-readable notes about options that were ignored.
    pub warnings: Vec<String>,
}

/// True when the text looks like a `curl` command (optionally prefixed with `$ `).
pub fn looks_like_curl(text: &str) -> bool {
    let t = text.trim();
    let t = t.strip_prefix("$ ").map_or(t, str::trim_start);
    t.starts_with("curl ")
        || t.starts_with("curl\t")
        || t.starts_with("curl\\\n")
        || t.starts_with("curl\\\r\n")
}

/// Splits a command line into arguments the way a POSIX shell (or Windows cmd) would.
pub fn split_args(text: &str) -> Result<Vec<String>, String> {
    let unescaped;
    let text = if is_cmd_style(text) {
        unescaped = unescape_cmd(text);
        unescaped.as_str()
    } else {
        text
    };
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
                i += 1;
            }
            '\\' => match chars.get(i + 1) {
                Some('\n') => i += 2,
                Some('\r') if chars.get(i + 2) == Some(&'\n') => i += 3,
                Some(&next) => {
                    cur.push(next);
                    in_token = true;
                    i += 2;
                }
                None => {
                    cur.push('\\');
                    in_token = true;
                    i += 1;
                }
            },
            '\'' => {
                in_token = true;
                i += 1;
                loop {
                    let Some(&ch) = chars.get(i) else {
                        return Err(UNTERMINATED.to_string());
                    };
                    i += 1;
                    if ch == '\'' {
                        break;
                    }
                    cur.push(ch);
                }
            }
            '"' => {
                in_token = true;
                i += 1;
                loop {
                    let Some(&ch) = chars.get(i) else {
                        return Err(UNTERMINATED.to_string());
                    };
                    if ch == '"' {
                        i += 1;
                        break;
                    }
                    if ch == '\\' {
                        match chars.get(i + 1) {
                            Some(&next) if matches!(next, '"' | '\\' | '$' | '`') => {
                                cur.push(next);
                                i += 2;
                            }
                            Some('\n') => i += 2,
                            Some('\r') if chars.get(i + 2) == Some(&'\n') => i += 3,
                            _ => {
                                cur.push('\\');
                                i += 1;
                            }
                        }
                        continue;
                    }
                    cur.push(ch);
                    i += 1;
                }
            }
            '$' if chars.get(i + 1) == Some(&'\'') => {
                in_token = true;
                i += 2;
                let mut bytes: Vec<u8> = Vec::new();
                loop {
                    let Some(&ch) = chars.get(i) else {
                        return Err(UNTERMINATED.to_string());
                    };
                    i += 1;
                    match ch {
                        '\'' => break,
                        '\\' => {
                            let Some(&next) = chars.get(i) else {
                                return Err(UNTERMINATED.to_string());
                            };
                            i += 1;
                            match next {
                                'n' => bytes.push(b'\n'),
                                't' => bytes.push(b'\t'),
                                'r' => bytes.push(b'\r'),
                                '\\' => bytes.push(b'\\'),
                                '\'' => bytes.push(b'\''),
                                '"' => bytes.push(b'"'),
                                'x' => {
                                    let (value, used) = hex_run(&chars[i..], 2);
                                    if used == 0 {
                                        bytes.extend_from_slice(b"\\x");
                                    } else {
                                        // At most two hex digits, so the value fits a byte.
                                        bytes.push(value as u8);
                                        i += used;
                                    }
                                }
                                'u' => {
                                    let (value, used) = hex_run(&chars[i..], 4);
                                    match char::from_u32(value).filter(|_| used > 0) {
                                        Some(decoded) => {
                                            push_char(&mut bytes, decoded);
                                            i += used;
                                        }
                                        None => bytes.extend_from_slice(b"\\u"),
                                    }
                                }
                                other => {
                                    bytes.push(b'\\');
                                    push_char(&mut bytes, other);
                                }
                            }
                        }
                        other => push_char(&mut bytes, other),
                    }
                }
                cur.push_str(&String::from_utf8_lossy(&bytes));
            }
            _ => {
                cur.push(c);
                in_token = true;
                i += 1;
            }
        }
    }
    if in_token {
        out.push(cur);
    }
    Ok(out)
}

fn push_char(bytes: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

/// Reads up to `max` hex digits; returns the value and the number of digits used.
fn hex_run(chars: &[char], max: usize) -> (u32, usize) {
    let mut value = 0u32;
    let mut used = 0;
    for c in chars.iter().take(max) {
        let Some(d) = c.to_digit(16) else { break };
        value = value * 16 + d;
        used += 1;
    }
    (value, used)
}

/// Windows cmd style: `^"` quotes or lines continued with a trailing `^`.
fn is_cmd_style(text: &str) -> bool {
    text.contains("^\"") || text.lines().any(|l| l.trim_end().ends_with('^'))
}

fn unescape_cmd(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '^' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        match chars.get(i + 1) {
            Some('\r') if chars.get(i + 2) == Some(&'\n') => i += 3,
            Some(&next) => {
                if next != '\n' {
                    out.push(next);
                }
                i += 2;
            }
            None => i += 1,
        }
    }
    out
}

/// Parses a `curl` command into a request.
pub fn parse_curl(text: &str) -> Result<ParsedCurl, String> {
    let trimmed = text.trim();
    let trimmed = trimmed.strip_prefix("$ ").map_or(trimmed, str::trim_start);
    let tokens = split_args(trimmed)?;
    if tokens.first().map(String::as_str) != Some("curl") {
        return Err("Not a curl command".to_string());
    }
    let mut st = State::default();
    let mut i = 1;
    let mut only_positional = false;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        i += 1;
        if only_positional || !tok.starts_with('-') || tok == "-" {
            st.positional(tok);
            continue;
        }
        if tok == "--" {
            only_positional = true;
            continue;
        }
        if let Some(long) = tok.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let display = format!("--{name}");
            if takes_value(name) {
                let value = match inline.or_else(|| take_next(&tokens, &mut i)) {
                    Some(v) => v,
                    None => {
                        st.warnings
                            .push(format!("Option {display} needs a value; ignored"));
                        continue;
                    }
                };
                st.apply(name, &display, Some(&value));
            } else {
                st.apply(name, &display, None);
            }
        } else {
            let cluster: Vec<char> = tok.chars().skip(1).collect();
            for (idx, &c) in cluster.iter().enumerate() {
                let display = format!("-{c}");
                let Some(name) = short_to_long(c) else {
                    st.warnings.push(format!("Ignored option {display}"));
                    continue;
                };
                if takes_value(name) {
                    let rest: String = cluster[idx + 1..].iter().collect();
                    let value = if rest.is_empty() {
                        take_next(&tokens, &mut i)
                    } else {
                        Some(rest)
                    };
                    match value {
                        Some(v) => st.apply(name, &display, Some(&v)),
                        None => st
                            .warnings
                            .push(format!("Option {display} needs a value; ignored")),
                    }
                    break;
                }
                st.apply(name, &display, None);
            }
        }
    }
    st.finish()
}

fn take_next(tokens: &[String], i: &mut usize) -> Option<String> {
    let value = tokens.get(*i).cloned();
    if value.is_some() {
        *i += 1;
    }
    value
}

fn short_to_long(c: char) -> Option<&'static str> {
    Some(match c {
        'X' => "request",
        'H' => "header",
        'd' => "data",
        'F' => "form",
        'u' => "user",
        'b' => "cookie",
        'A' => "user-agent",
        'e' => "referer",
        'T' => "upload-file",
        'o' => "output",
        'm' => "max-time",
        'w' => "write-out",
        'x' => "proxy",
        'c' => "cookie-jar",
        'r' => "range",
        'I' => "head",
        'G' => "get",
        's' => "silent",
        'S' => "show-error",
        'L' => "location",
        'k' => "insecure",
        'v' => "verbose",
        'i' => "include",
        'N' => "no-buffer",
        'g' => "globoff",
        _ => return None,
    })
}

fn takes_value(name: &str) -> bool {
    matches!(
        name,
        "request"
            | "header"
            | "data"
            | "data-ascii"
            | "data-raw"
            | "data-binary"
            | "data-urlencode"
            | "json"
            | "form"
            | "form-string"
            | "user"
            | "cookie"
            | "user-agent"
            | "referer"
            | "upload-file"
            | "url"
            | "output"
            | "max-time"
            | "connect-timeout"
            | "retry"
            | "write-out"
            | "proxy"
            | "cacert"
            | "cert"
            | "key"
            | "cookie-jar"
            | "resolve"
            | "range"
    )
}

#[derive(Default)]
struct State {
    method: Option<Method>,
    url: Option<String>,
    headers: Vec<KeyValue>,
    data: Vec<String>,
    data_file: Option<String>,
    upload: Option<String>,
    form: Vec<KeyValue>,
    auth: Option<Auth>,
    head: bool,
    get: bool,
    json: bool,
    warnings: Vec<String>,
}

impl State {
    fn positional(&mut self, token: &str) {
        if self.url.is_none() {
            self.url = Some(token.to_string());
        } else {
            self.warnings.push(format!(
                "Ignored extra URL {token}; only the first one is used"
            ));
        }
    }

    fn apply(&mut self, name: &str, display: &str, value: Option<&str>) {
        let v = value.unwrap_or("");
        match name {
            "request" => match Method::parse(v) {
                Some(m) => self.method = Some(m),
                None => self
                    .warnings
                    .push(format!("Unsupported method {v}; ignored")),
            },
            "header" => self.add_header(v),
            "data" | "data-ascii" => match v.strip_prefix('@') {
                Some(path) => {
                    self.data_file = Some(path.to_string());
                    self.warnings.push(
                        "curl strips newlines from -d @file; the file is sent as is".to_string(),
                    );
                }
                None => self.data.push(v.to_string()),
            },
            "data-raw" => self.data.push(v.to_string()),
            "data-binary" => match v.strip_prefix('@') {
                Some(path) => self.data_file = Some(path.to_string()),
                None => self.data.push(v.to_string()),
            },
            "data-urlencode" => self.add_urlencoded(v),
            "json" => {
                self.json = true;
                match v.strip_prefix('@') {
                    Some(path) => self.data_file = Some(path.to_string()),
                    None => self.data.push(v.to_string()),
                }
            }
            "form" => self.add_form(v, false),
            "form-string" => self.add_form(v, true),
            "user" => {
                let (user, pass) = v.split_once(':').unwrap_or((v, ""));
                self.auth = Some(Auth {
                    kind: AuthKind::Basic,
                    basic_username: user.to_string(),
                    basic_password: pass.to_string(),
                    ..Auth::default()
                });
            }
            "cookie" => {
                if v.contains('=') {
                    self.headers.push(KeyValue::new("Cookie", v));
                } else {
                    self.warnings
                        .push("Ignored cookie file; only inline cookies are imported".to_string());
                }
            }
            "user-agent" => self.headers.push(KeyValue::new("User-Agent", v)),
            "referer" => self.headers.push(KeyValue::new("Referer", v)),
            "upload-file" => self.upload = Some(v.to_string()),
            "url" => self.positional(v),
            "head" => self.head = true,
            "get" => self.get = true,
            "silent"
            | "show-error"
            | "location"
            | "insecure"
            | "verbose"
            | "include"
            | "no-buffer"
            | "globoff"
            | "compressed"
            | "http1.1"
            | "http2"
            | "http2-prior-knowledge" => {}
            _ => self.warnings.push(format!("Ignored option {display}")),
        }
    }

    fn add_header(&mut self, v: &str) {
        match v.split_once(':') {
            Some((name, value)) => {
                let name = name.trim();
                if name.is_empty() {
                    self.warnings
                        .push(format!("Ignored malformed header \"{v}\""));
                } else {
                    self.headers.push(KeyValue::new(name, value.trim()));
                }
            }
            None => match v.trim().strip_suffix(';') {
                Some(name) if !name.trim().is_empty() => {
                    self.headers.push(KeyValue::new(name.trim(), ""));
                }
                _ => self
                    .warnings
                    .push(format!("Ignored malformed header \"{v}\"")),
            },
        }
    }

    fn add_urlencoded(&mut self, v: &str) {
        match v.find(['=', '@']) {
            Some(pos) if v.as_bytes()[pos] == b'=' => {
                let (name, content) = (&v[..pos], &v[pos + 1..]);
                if name.is_empty() {
                    self.data.push(percent_encode(content));
                } else {
                    self.data
                        .push(format!("{name}={}", percent_encode(content)));
                }
            }
            Some(_) => self
                .warnings
                .push("--data-urlencode with a file is not supported; skipped".to_string()),
            None => self.data.push(percent_encode(v)),
        }
    }

    fn add_form(&mut self, v: &str, string_only: bool) {
        let Some((name, rest)) = v.split_once('=') else {
            self.warnings
                .push(format!("Ignored malformed form field \"{v}\""));
            return;
        };
        if !string_only {
            if let Some(path) = rest.strip_prefix('@').or_else(|| rest.strip_prefix('<')) {
                self.form.push(KeyValue {
                    kind: FieldKind::File,
                    ..KeyValue::new(name, form_path(path))
                });
                return;
            }
        }
        self.form.push(KeyValue::new(name, rest));
    }

    fn header_value(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }

    fn finish(mut self) -> Result<ParsedCurl, String> {
        let mut url = self
            .url
            .take()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "No URL in the curl command".to_string())?;

        if self.json {
            if self.header_value("content-type").is_none() {
                self.headers
                    .push(KeyValue::new("Content-Type", "application/json"));
            }
            if self.header_value("accept").is_none() {
                self.headers
                    .push(KeyValue::new("Accept", "application/json"));
            }
        }

        let joined = self.data.join("&");
        if self.get && !joined.is_empty() {
            url = append_query(&url, &joined);
        }
        if self.data_file.is_some() && !self.data.is_empty() && !self.get {
            self.warnings
                .push("Inline data was ignored because a file is sent as the body".to_string());
        }

        let has_body_input =
            !self.data.is_empty() || self.data_file.is_some() || !self.form.is_empty();
        let method = self.method.unwrap_or(if self.head {
            Method::Head
        } else if self.upload.is_some() {
            Method::Put
        } else if has_body_input && !self.get {
            Method::Post
        } else {
            Method::Get
        });

        let body = if self.get {
            Body::default()
        } else if let Some(path) = self.data_file.take().or_else(|| self.upload.take()) {
            Body {
                kind: BodyKind::Binary,
                binary_path: path,
                ..Body::default()
            }
        } else if !self.form.is_empty() {
            Body {
                kind: BodyKind::FormData,
                form_data: std::mem::take(&mut self.form),
                ..Body::default()
            }
        } else if !self.data.is_empty() && !joined.is_empty() {
            self.data_body(joined)
        } else {
            Body::default()
        };

        let name = name_from_url(&url);
        Ok(ParsedCurl {
            request: RequestData {
                method,
                url,
                params: Vec::new(),
                headers: self.headers,
                auth: self.auth.unwrap_or_default(),
                body,
                extract: Vec::new(),
                checks: Vec::new(),
            },
            name,
            warnings: self.warnings,
        })
    }

    fn data_body(&mut self, joined: String) -> Body {
        let content_type = self.header_value("content-type").map(str::to_lowercase);
        let ct = content_type.as_deref().unwrap_or("");
        let form_ct = ct.contains("x-www-form-urlencoded");
        let xml_ct = ct.contains("xml");
        let raw = |lang: RawLang, raw: String| Body {
            kind: BodyKind::Raw,
            raw,
            raw_lang: lang,
            ..Body::default()
        };

        if ct.contains("json") || (!form_ct && !xml_ct && is_json_container(&joined)) {
            return raw(RawLang::Json, joined);
        }
        if xml_ct {
            return raw(RawLang::Xml, joined);
        }
        if form_ct || (content_type.is_none() && is_key_value_pairs(&joined)) {
            return Body {
                kind: BodyKind::UrlEncoded,
                urlencoded: parse_pairs(&joined),
                ..Body::default()
            };
        }
        if content_type.is_none() {
            self.headers
                .push(KeyValue::new("Content-Type", FORM_CONTENT_TYPE));
        }
        raw(RawLang::Text, joined)
    }
}

/// `url` with `query` added before any `#fragment`, joined with `?` or `&` as needed.
fn append_query(url: &str, query: &str) -> String {
    let (base, fragment) = match url.find('#') {
        Some(pos) => url.split_at(pos),
        None => (url, ""),
    };
    let sep = if !base.contains('?') {
        "?"
    } else if base.ends_with('?') || base.ends_with('&') {
        ""
    } else {
        "&"
    };
    format!("{base}{sep}{query}{fragment}")
}

/// Path of an `-F name=@path;type=...` value: quoted or cut at the first `;`.
fn form_path(value: &str) -> String {
    if let Some(quoted) = value.strip_prefix('"') {
        if let Some(end) = quoted.find('"') {
            return quoted[..end].to_string();
        }
    }
    value.split(';').next().unwrap_or("").to_string()
}

fn is_json_container(s: &str) -> bool {
    rustman_core::serde_json::from_str::<rustman_core::serde_json::Value>(s.trim())
        .is_ok_and(|v| v.is_object() || v.is_array())
}

fn is_key_value_pairs(s: &str) -> bool {
    !s.is_empty()
        && s.split('&')
            .all(|seg| seg.split_once('=').is_some_and(|(k, _)| !k.is_empty()))
}

fn parse_pairs(s: &str) -> Vec<KeyValue> {
    s.split('&')
        .filter(|seg| !seg.is_empty())
        .map(|seg| {
            let (k, v) = seg.split_once('=').unwrap_or((seg, ""));
            KeyValue::new(percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    // Two hex digits always fit a byte.
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn name_from_url(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split('#').next().unwrap_or("");
    let rest = rest.split('?').next().unwrap_or("");
    let (authority, path) = match rest.find('/') {
        Some(pos) => (&rest[..pos], &rest[pos..]),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    if path.is_empty() || path == "/" {
        host.to_string()
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> ParsedCurl {
        parse_curl(text).expect("curl command should parse")
    }

    fn header<'a>(p: &'a ParsedCurl, name: &str) -> Option<&'a str> {
        p.request
            .headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }

    #[test]
    fn simple_get() {
        let p = parse("curl https://api.example.com/users");
        assert_eq!(p.request.method, Method::Get);
        assert_eq!(p.request.url, "https://api.example.com/users");
        assert!(p.request.headers.is_empty());
        assert_eq!(p.request.body.kind, BodyKind::None);
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn post_json_with_header() {
        let p = parse(
            "curl -X POST https://e.com/api -H 'Content-Type: application/json' -d '{\"a\":1}'",
        );
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(p.request.headers.len(), 1);
        assert_eq!(header(&p, "Content-Type"), Some("application/json"));
        assert_eq!(p.request.body.kind, BodyKind::Raw);
        assert_eq!(p.request.body.raw_lang, RawLang::Json);
        assert_eq!(p.request.body.raw, "{\"a\":1}");
    }

    #[test]
    fn chrome_bash_copy() {
        let text = "curl 'https://e.com/api/items?page=2' \\\n  -H 'accept: application/json' \\\n  -H 'authorization: Bearer abc.def' \\\n  --compressed";
        let p = parse(text);
        assert_eq!(p.request.method, Method::Get);
        assert_eq!(p.request.url, "https://e.com/api/items?page=2");
        assert_eq!(p.request.headers.len(), 2);
        assert_eq!(header(&p, "accept"), Some("application/json"));
        assert_eq!(header(&p, "authorization"), Some("Bearer abc.def"));
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn urlencoded_data_becomes_rows() {
        let p = parse("curl https://e.com/f -d 'a=1&b=two+words'");
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(p.request.body.kind, BodyKind::UrlEncoded);
        assert_eq!(
            p.request.body.urlencoded,
            vec![KeyValue::new("a", "1"), KeyValue::new("b", "two words")]
        );
        assert!(p.request.headers.is_empty());
    }

    #[test]
    fn get_with_data_urlencode_goes_to_query() {
        let p = parse("curl -G https://e.com/search --data-urlencode 'q=hello world'");
        assert_eq!(p.request.method, Method::Get);
        assert_eq!(p.request.url, "https://e.com/search?q=hello%20world");
        assert_eq!(p.request.body.kind, BodyKind::None);
    }

    #[test]
    fn get_query_joins_existing_query_and_fragment() {
        let url = |cmd: &str| parse(cmd).request.url;
        assert_eq!(
            url("curl -G 'https://e.com/p?x=1' -d a=1"),
            "https://e.com/p?x=1&a=1"
        );
        assert_eq!(
            url("curl -G 'https://e.com/p?' -d a=1"),
            "https://e.com/p?a=1"
        );
        assert_eq!(
            url("curl -G 'https://e.com/p#top' -d a=1"),
            "https://e.com/p?a=1#top"
        );
        assert_eq!(url("curl -G https://e.com -d ''"), "https://e.com");
    }

    #[test]
    fn inline_data_next_to_a_file_body_is_reported() {
        let p = parse("curl https://e.com -d a=1 --data-binary @f.bin");
        assert_eq!(p.request.body.kind, BodyKind::Binary);
        assert_eq!(p.request.body.binary_path, "f.bin");
        assert_eq!(p.warnings.len(), 1);
    }

    #[test]
    fn form_with_file() {
        let p =
            parse("curl https://e.com/up -F 'file=@\"/tmp/my file.png\";type=image/png' -F name=x");
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(p.request.body.kind, BodyKind::FormData);
        let rows = &p.request.body.form_data;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].key, "file");
        assert_eq!(rows[0].value, "/tmp/my file.png");
        assert_eq!(rows[0].kind, FieldKind::File);
        assert_eq!(rows[1], KeyValue::new("name", "x"));
    }

    #[test]
    fn form_file_without_quotes_and_read_from_file() {
        let p = parse("curl https://e.com/up -F 'a=@a.txt;filename=b.txt' -F 'c=<c.txt'");
        let rows = &p.request.body.form_data;
        assert_eq!(rows[0].value, "a.txt");
        assert_eq!(rows[0].kind, FieldKind::File);
        assert_eq!(rows[1].value, "c.txt");
        assert_eq!(rows[1].kind, FieldKind::File);
    }

    #[test]
    fn basic_auth() {
        let p = parse("curl -u user:pa:ss https://e.com");
        assert_eq!(p.request.auth.kind, AuthKind::Basic);
        assert_eq!(p.request.auth.basic_username, "user");
        assert_eq!(p.request.auth.basic_password, "pa:ss");
        let p = parse("curl -u user https://e.com");
        assert_eq!(p.request.auth.basic_username, "user");
        assert_eq!(p.request.auth.basic_password, "");
        let p = parse("curl https://e.com");
        assert_eq!(p.request.auth.kind, AuthKind::Inherit);
    }

    #[test]
    fn cookie_option_becomes_header() {
        let p = parse("curl -b 'sid=1; x=2' https://e.com");
        assert_eq!(header(&p, "Cookie"), Some("sid=1; x=2"));
        let p = parse("curl -b cookies.txt https://e.com");
        assert!(p.request.headers.is_empty());
        assert_eq!(p.warnings.len(), 1);
    }

    #[test]
    fn data_binary_file() {
        let p = parse(
            "curl https://e.com --data-binary @body.json -H 'Content-Type: application/json'",
        );
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(p.request.body.kind, BodyKind::Binary);
        assert_eq!(p.request.body.binary_path, "body.json");
        assert_eq!(header(&p, "Content-Type"), Some("application/json"));
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn data_at_file_warns() {
        let p = parse("curl https://e.com -d @body.txt");
        assert_eq!(p.request.body.kind, BodyKind::Binary);
        assert_eq!(p.request.body.binary_path, "body.txt");
        assert_eq!(
            p.warnings,
            vec!["curl strips newlines from -d @file; the file is sent as is".to_string()]
        );
    }

    #[test]
    fn method_flags() {
        assert_eq!(parse("curl -I https://e.com").request.method, Method::Head);
        assert_eq!(
            parse("curl -XPUT https://e.com").request.method,
            Method::Put
        );
        let p = parse("curl -sSL https://e.com");
        assert_eq!(p.request.method, Method::Get);
        assert!(p.warnings.is_empty());
        assert_eq!(
            parse("curl -X DELETE https://e.com").request.method,
            Method::Delete
        );
    }

    #[test]
    fn short_value_attached() {
        let p = parse("curl -HAccept:x https://e.com");
        assert_eq!(header(&p, "Accept"), Some("x"));
    }

    #[test]
    fn windows_cmd_style() {
        let p = parse("curl ^\"https://e.com/x^\" ^\n  -H ^\"accept: */*^\"");
        assert_eq!(p.request.url, "https://e.com/x");
        assert_eq!(header(&p, "accept"), Some("*/*"));
        assert_eq!(p.request.headers.len(), 1);
    }

    #[test]
    fn windows_cmd_crlf_continuation() {
        let p = parse("curl ^\"https://e.com/x^\" ^\r\n  -H ^\"accept: */*^\"");
        assert_eq!(p.request.url, "https://e.com/x");
        assert_eq!(header(&p, "accept"), Some("*/*"));
    }

    #[test]
    fn ansi_c_quoting() {
        let p = parse("curl https://e.com -d $'line1\\nline2'");
        assert_eq!(p.request.body.kind, BodyKind::Raw);
        assert_eq!(p.request.body.raw_lang, RawLang::Text);
        assert_eq!(p.request.body.raw, "line1\nline2");
        assert_eq!(header(&p, "Content-Type"), Some(FORM_CONTENT_TYPE));
    }

    #[test]
    fn ansi_c_hex_and_unicode_escapes() {
        let args = split_args("a $'\\x41\\u00e9\\'' b").unwrap();
        assert_eq!(args, vec!["a", "A\u{e9}'", "b"]);
    }

    #[test]
    fn errors() {
        assert_eq!(parse_curl("wget x").err().unwrap(), "Not a curl command");
        assert_eq!(
            parse_curl("curl").err().unwrap(),
            "No URL in the curl command"
        );
        assert_eq!(
            parse_curl("curl ''").err().unwrap(),
            "No URL in the curl command"
        );
        assert_eq!(
            parse_curl("curl 'abc").err().unwrap(),
            "Unterminated quote in the curl command"
        );
        assert_eq!(
            split_args("a \"b").err().unwrap(),
            "Unterminated quote in the curl command"
        );
    }

    #[test]
    fn ignored_options_warn() {
        let p = parse("curl --foo https://e.com");
        assert_eq!(p.request.url, "https://e.com");
        assert!(p.warnings.iter().any(|w| w.contains("--foo")));
        let p = parse("curl -o out.txt https://e.com");
        assert_eq!(p.request.url, "https://e.com");
        assert_eq!(p.warnings.len(), 1);
        assert!(p.warnings[0].contains("-o"));
    }

    #[test]
    fn long_option_with_equals() {
        let p = parse("curl --request=POST --header='X-A: 1' --url=https://e.com");
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(header(&p, "X-A"), Some("1"));
        assert_eq!(p.request.url, "https://e.com");
    }

    #[test]
    fn json_option() {
        let p = parse("curl https://e.com --json '{\"a\":1}'");
        assert_eq!(p.request.method, Method::Post);
        assert_eq!(p.request.body.kind, BodyKind::Raw);
        assert_eq!(p.request.body.raw_lang, RawLang::Json);
        assert_eq!(p.request.body.raw, "{\"a\":1}");
        assert_eq!(header(&p, "Content-Type"), Some("application/json"));
        assert_eq!(header(&p, "Accept"), Some("application/json"));
    }

    #[test]
    fn upload_file() {
        let p = parse("curl -T a.bin https://e.com/u");
        assert_eq!(p.request.method, Method::Put);
        assert_eq!(p.request.body.kind, BodyKind::Binary);
        assert_eq!(p.request.body.binary_path, "a.bin");
    }

    #[test]
    fn looks_like_curl_cases() {
        assert!(looks_like_curl("  curl https://x"));
        assert!(looks_like_curl("$ curl x"));
        assert!(looks_like_curl("curl\thttps://x"));
        assert!(looks_like_curl("curl \\\n  https://x"));
        assert!(!looks_like_curl("curly"));
        assert!(!looks_like_curl("https://x"));
    }

    #[test]
    fn names_from_url() {
        assert_eq!(
            parse("curl 'https://e.com/api/login?x=1'").name,
            "/api/login"
        );
        assert_eq!(parse("curl https://e.com").name, "e.com");
        assert_eq!(parse("curl https://e.com/").name, "e.com");
        assert_eq!(parse("curl '{{base}}/api/users'").name, "/api/users");
    }

    #[test]
    fn extra_url_warns() {
        let p = parse("curl https://a.com https://b.com");
        assert_eq!(p.request.url, "https://a.com");
        assert_eq!(p.warnings.len(), 1);
    }

    #[test]
    fn xml_and_text_bodies() {
        let p = parse("curl https://e.com -H 'Content-Type: application/xml' -d '<a/>'");
        assert_eq!(p.request.body.raw_lang, RawLang::Xml);
        let p = parse("curl https://e.com -H 'Content-Type: text/plain' -d 'hello'");
        assert_eq!(p.request.body.raw_lang, RawLang::Text);
        assert_eq!(p.request.headers.len(), 1);
    }

    #[test]
    fn data_joined_and_sniffed_json() {
        let p = parse("curl https://e.com -d a=1 -d b=2");
        assert_eq!(
            p.request.body.urlencoded,
            vec![KeyValue::new("a", "1"), KeyValue::new("b", "2")]
        );
        let p = parse("curl https://e.com -d '[1,2]'");
        assert_eq!(p.request.body.raw_lang, RawLang::Json);
        assert!(p.request.headers.is_empty());
    }

    #[test]
    fn percent_helpers() {
        assert_eq!(percent_encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(percent_decode("a%20b+c%C3%A9%zz%"), "a b c\u{e9}%zz%");
    }

    #[test]
    fn split_args_quotes_and_continuations() {
        let args = split_args("a 'b c' \"d \\\" e\" f\\ g '' x\\\ny").unwrap();
        assert_eq!(args, vec!["a", "b c", "d \" e", "f g", "", "xy"]);
        let args = split_args("curl \\\r\n  url").unwrap();
        assert_eq!(args, vec!["curl", "url"]);
    }
}
