//! HTTP engine: variables, auth resolution, request preparation, execution and cURL export.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::prelude::BASE64_STANDARD;
use base64::Engine as _;
use rustman_core::model::{
    ApiKeyLocation, Auth, AuthKind, BodyKind, Cookie, FieldKind, KeyValue, Method, RequestData,
    ResponseData, Settings,
};
use ureq::unversioned::{
    resolver::DefaultResolver,
    transport::{ConnectProxyConnector, Connector as _, RustlsConnector},
};

pub mod checks;
pub mod extract;
mod transport;

pub type Vars = HashMap<String, String>;

pub const MAX_BODY_BYTES: u64 = 100 * 1024 * 1024;
pub const USER_AGENT: &str = concat!("Rustman/", env!("CARGO_PKG_VERSION"));
const MAX_REDIRECTS: u32 = 10;

pub fn collect_vars(collection_vars: &[KeyValue], env_vars: Option<&[KeyValue]>) -> Vars {
    let env = env_vars.unwrap_or_default();
    collection_vars
        .iter()
        .chain(env)
        .filter(|kv| kv.is_active())
        .map(|kv| (kv.key.trim().to_string(), kv.value.clone()))
        .collect()
}

pub fn substitute(input: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        let name = after_open[..end].trim();
        match vars.get(name) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[start..start + end + 4]),
        }
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

pub fn resolve_auth(own: &Auth, ancestors_nearest_first: &[&Auth]) -> Auth {
    if own.kind != AuthKind::Inherit {
        return own.clone();
    }
    ancestors_nearest_first
        .iter()
        .find(|a| a.kind != AuthKind::Inherit)
        .map(|a| (*a).clone())
        .unwrap_or_else(Auth::none)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: PreparedBody,
    /// A custom Auth API key name after variable expansion. Never forward it across origins.
    pub api_key_header: Option<String>,
}

/// One field of a multipart body.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text { name: String, value: String },
    File { name: String, path: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreparedBody {
    None,
    Bytes(Vec<u8>),
    Multipart(Vec<Part>),
    /// The whole body is the content of this file, read at send time.
    File(String),
}

pub fn prepare(req: &RequestData, auth: &Auth, vars: &Vars) -> Result<Prepared, String> {
    let text = substitute(req.url.trim(), vars);
    let text = text.trim();
    if text.is_empty() {
        return Err("Enter a request URL".to_string());
    }
    let with_scheme = if has_scheme(text) {
        text.to_string()
    } else {
        format!("http://{text}")
    };
    let mut parsed = url::Url::parse(&with_scheme).map_err(|e| format!("Invalid URL: {e}"))?;

    if auth.kind == AuthKind::ApiKey && auth.api_key_location == ApiKeyLocation::Query {
        let name = substitute(&auth.api_key_name, vars).trim().to_string();
        if !name.is_empty() {
            let value = substitute(&auth.api_key_value, vars);
            parsed.query_pairs_mut().append_pair(&name, &value);
        }
    }

    let mut headers: Vec<(String, String)> = req
        .headers
        .iter()
        .filter(|h| h.is_active())
        .map(|h| {
            (
                substitute(&h.key, vars).trim().to_string(),
                substitute(&h.value, vars),
            )
        })
        .collect();

    let mut api_key_header = None;
    match auth.kind {
        AuthKind::Bearer => {
            let token = substitute(&auth.bearer_token, vars);
            if !token.is_empty() {
                add_unless_present(&mut headers, "Authorization", format!("Bearer {token}"));
            }
        }
        AuthKind::Basic => {
            let user = substitute(&auth.basic_username, vars);
            let pass = substitute(&auth.basic_password, vars);
            if !user.is_empty() || !pass.is_empty() {
                let encoded = BASE64_STANDARD.encode(format!("{user}:{pass}"));
                add_unless_present(&mut headers, "Authorization", format!("Basic {encoded}"));
            }
        }
        AuthKind::ApiKey if auth.api_key_location == ApiKeyLocation::Header => {
            let name = substitute(&auth.api_key_name, vars).trim().to_string();
            if !name.is_empty() {
                let value = substitute(&auth.api_key_value, vars);
                add_unless_present(&mut headers, &name, value);
                api_key_header = Some(name);
            }
        }
        _ => {}
    }

    let body = match req.body.kind {
        BodyKind::None => PreparedBody::None,
        BodyKind::Raw => {
            let raw = substitute(&req.body.raw, vars);
            if raw.is_empty() {
                PreparedBody::None
            } else {
                add_unless_present(
                    &mut headers,
                    "Content-Type",
                    req.body.raw_lang.content_type(),
                );
                PreparedBody::Bytes(raw.into_bytes())
            }
        }
        BodyKind::UrlEncoded => {
            let rows = substituted_rows(&req.body.urlencoded, vars);
            if rows.is_empty() {
                PreparedBody::None
            } else {
                let mut serializer = url::form_urlencoded::Serializer::new(String::new());
                for (key, value) in &rows {
                    serializer.append_pair(key, value);
                }
                add_unless_present(
                    &mut headers,
                    "Content-Type",
                    "application/x-www-form-urlencoded",
                );
                PreparedBody::Bytes(serializer.finish().into_bytes())
            }
        }
        BodyKind::FormData => {
            let parts: Vec<Part> = req
                .body
                .form_data
                .iter()
                .filter(|kv| kv.is_active())
                .map(|kv| {
                    let name = substitute(&kv.key, vars);
                    let value = substitute(&kv.value, vars);
                    match kv.kind {
                        FieldKind::Text => Part::Text { name, value },
                        FieldKind::File => Part::File { name, path: value },
                    }
                })
                .collect();
            if parts.is_empty() {
                PreparedBody::None
            } else {
                PreparedBody::Multipart(parts)
            }
        }
        BodyKind::Binary => {
            let path = substitute(&req.body.binary_path, vars).trim().to_string();
            if path.is_empty() {
                PreparedBody::None
            } else {
                add_unless_present(&mut headers, "Content-Type", mime_for_path(&path));
                PreparedBody::File(path)
            }
        }
    };

    add_unless_present(&mut headers, "User-Agent", USER_AGENT);
    add_unless_present(&mut headers, "Accept", "*/*");

    Ok(Prepared {
        api_key_header,
        method: req.method,
        url: parsed.to_string(),
        headers,
        body,
    })
}

/// Content type guessed from the file extension, case-insensitive.
pub fn mime_for_path(path: &str) -> &'static str {
    let name = file_name(path);
    let Some((_, ext)) = name.rsplit_once('.') else {
        return "application/octet-stream";
    };
    match ext.to_ascii_lowercase().as_str() {
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        "csv" => "text/csv",
        "js" => "text/javascript",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub fn encode_multipart(parts: &[Part], boundary: &str) -> Result<Vec<u8>, String> {
    multipart_with_progress(parts, boundary, &|| Ok(()))
}

fn multipart_with_progress(
    parts: &[Part],
    boundary: &str,
    check: &impl Fn() -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    for part in parts {
        check()?;
        match part {
            Part::Text { name, value } => {
                let name = name.replace('"', "%22");
                out.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                    )
                    .as_bytes(),
                );
            }
            Part::File { name, path } => {
                let name = name.replace('"', "%22");
                let filename = file_name(path).replace('"', "%22");
                let mime = mime_for_path(path);
                out.extend_from_slice(
                    format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
                    )
                    .as_bytes(),
                );
                append_file(path, &mut out, check)?;
                out.extend_from_slice(b"\r\n");
            }
        }
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(out)
}

/// A dedicated agent per send. Clones share a connection pool only within this send,
/// so aborting one tab can never close another tab's connections.
#[derive(Clone)]
pub struct RequestTask {
    agent: ureq::Agent,
    settings: Settings,
    cancelled: Arc<AtomicBool>,
}

impl RequestTask {
    pub fn new(settings: &Settings) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // Shutdown can interrupt established sockets, but not an OS connect or DNS lookup.
            .timeout_resolve(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(30)))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .disable_verification(!settings.verify_tls)
                    .build(),
            )
            .build();
        // ureq's default chain with a socket that can be interrupted on every platform.
        let connector =
            ().chain(ConnectProxyConnector::default())
                .chain(transport::SocketConnector)
                .chain(RustlsConnector::default());
        let agent = ureq::Agent::with_parts(config, connector, DefaultResolver::default());

        Self {
            agent,
            settings: settings.clone(),
            cancelled: Arc::default(),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.agent.clone().shutdown();
    }

    pub fn execute(&self, p: &Prepared, jar: &[Cookie]) -> Result<ResponseData, String> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        let result = self.run(p, jar);
        // A socket shutdown can look like successful EOF for a close-delimited body.
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        result
    }

    fn remaining(&self, started: Instant) -> Result<Option<Duration>, String> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        match self.settings.timeout_secs {
            0 => Ok(None),
            seconds => Duration::from_secs(seconds)
                .checked_sub(started.elapsed())
                .filter(|t| !t.is_zero())
                .map(Some)
                .ok_or_else(|| "Request timed out".into()),
        }
    }

    fn run(&self, p: &Prepared, jar: &[Cookie]) -> Result<ResponseData, String> {
        let started = Instant::now();
        let check = || self.remaining(started).map(|_| ());
        let settings = &self.settings;
        let mut hop_url = url::Url::parse(&p.url).map_err(|e| format!("Invalid URL: {e}"))?;

        let mut headers = p.headers.clone();
        let mut payload: Option<Cow<'_, [u8]>> = match &p.body {
            PreparedBody::None => None,
            PreparedBody::Bytes(bytes) => Some(Cow::Borrowed(bytes)),
            PreparedBody::Multipart(parts) => {
                let boundary = boundary();
                let encoded = multipart_with_progress(parts, &boundary, &check)?;
                headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
                headers.push((
                    "Content-Type".to_string(),
                    format!("multipart/form-data; boundary={boundary}"),
                ));
                Some(Cow::Owned(encoded))
            }
            PreparedBody::File(path) => {
                let mut bytes = Vec::new();
                append_file(path, &mut bytes, &check)?;
                Some(Cow::Owned(bytes))
            }
        };

        let mut method = p.method;
        let mut local_jar = jar.to_vec();
        let mut set_cookies: Vec<Cookie> = Vec::new();
        let mut redirects: u32 = 0;

        loop {
            let now = rustman_cookies::now_secs();
            // Each hop is a new ureq request. Only give it what remains of the original budget.
            let remaining = self.remaining(started)?;
            let mut hop_headers = headers.clone();
            if settings.send_cookies {
                add_jar_cookies(&mut hop_headers, &local_jar, &hop_url, now);
            }
            let mut response = send_with(
                &self.agent,
                method,
                hop_url.as_str(),
                &hop_headers,
                payload.as_deref(),
                remaining,
            )
            .map_err(|e| describe(&e))?;
            let status = response.status();
            let response_headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .map(|(name, value)| {
                    (
                        name.as_str().to_string(),
                        String::from_utf8_lossy(value.as_bytes()).into_owned(),
                    )
                })
                .collect();
            for (name, value) in &response_headers {
                if !name.eq_ignore_ascii_case("set-cookie") {
                    continue;
                }
                if let Some(cookie) = rustman_cookies::parse_set_cookie(value, &hop_url, now) {
                    set_cookies.push(cookie.clone());
                    rustman_cookies::store(&mut local_jar, cookie, now);
                }
            }

            let code = status.as_u16();
            if settings.follow_redirects
                && matches!(code, 301 | 302 | 303 | 307 | 308)
                && redirects < MAX_REDIRECTS
            {
                let next = response_headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("location"))
                    .and_then(|(_, v)| hop_url.join(v.trim()).ok())
                    .filter(|u| matches!(u.scheme(), "http" | "https"));
                if let Some(next) = next {
                    let drop_body =
                        code == 303 || (matches!(code, 301 | 302) && method == Method::Post);
                    if drop_body {
                        if method != Method::Head {
                            method = Method::Get;
                        }
                        payload = None;
                        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
                    }
                    if origin(&next) != origin(&hop_url) {
                        headers.retain(|(k, _)| {
                            ![
                                "authorization",
                                "proxy-authorization",
                                "cookie",
                                "x-api-key",
                                "api-key",
                                "host",
                            ]
                            .iter()
                            .any(|name| k.eq_ignore_ascii_case(name))
                                && !p
                                    .api_key_header
                                    .as_deref()
                                    .is_some_and(|name| k.eq_ignore_ascii_case(name))
                        });
                    }
                    hop_url = next;
                    redirects += 1;
                    continue;
                }
            }

            let body = response
                .body_mut()
                .with_config()
                .limit(MAX_BODY_BYTES)
                .read_to_vec()
                .map_err(|e| describe(&e))?;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

            return Ok(ResponseData {
                status: code,
                status_text: status.canonical_reason().unwrap_or("").to_string(),
                headers: response_headers,
                body,
                elapsed_ms,
                final_url: hop_url.to_string(),
                set_cookies,
                redirects,
                checks: Vec::new(),
            });
        }
    }
}

pub fn execute(p: &Prepared, settings: &Settings, jar: &[Cookie]) -> Result<ResponseData, String> {
    RequestTask::new(settings).execute(p, jar)
}

pub fn to_curl(p: &Prepared) -> String {
    let url = shell_quote(&p.url);
    let mut out = if p.method == Method::Head {
        format!("curl --head {url}")
    } else {
        format!("curl --request {} {url}", p.method.as_str())
    };
    for (name, value) in &p.headers {
        out.push_str(&format!(
            " \\\n  --header {}",
            shell_quote(&format!("{name}: {value}"))
        ));
    }
    match &p.body {
        PreparedBody::None => {}
        PreparedBody::Bytes(bytes) => {
            out.push_str(&format!(
                " \\\n  --data-raw {}",
                shell_quote(&String::from_utf8_lossy(bytes))
            ));
        }
        PreparedBody::Multipart(parts) => {
            for part in parts {
                let (option, field) = match part {
                    Part::Text { name, value } if value.starts_with(['@', '<']) => {
                        ("--form-string", format!("{name}={value}"))
                    }
                    Part::Text { name, value } => ("--form", format!("{name}={value}")),
                    Part::File { name, path } if path.contains([';', ',']) => {
                        let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
                        ("--form", format!("{name}=@\"{escaped}\""))
                    }
                    Part::File { name, path } => ("--form", format!("{name}=@{path}")),
                };
                out.push_str(&format!(" \\\n  {option} {}", shell_quote(&field)));
            }
        }
        PreparedBody::File(path) => {
            out.push_str(&format!(
                " \\\n  --data-binary {}",
                shell_quote(&format!("@{path}"))
            ));
        }
    }
    out
}

fn has_scheme(url: &str) -> bool {
    let Some(i) = url.find("://") else {
        return false;
    };
    let scheme = &url[..i];
    scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

fn add_unless_present(headers: &mut Vec<(String, String)>, name: &str, value: impl Into<String>) {
    if !has_header(headers, name) {
        headers.push((name.to_string(), value.into()));
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Append directly to the outgoing payload. Check cancellation between reads so a
/// cancelled multipart upload doesn't keep loading every remaining file into RAM.
fn append_file(
    path: &str,
    out: &mut Vec<u8>,
    check: &impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    use std::io::Read;
    let error = |e| format!("Cannot read file {path}: {e}");
    check()?;
    let mut file = std::fs::File::open(path).map_err(error)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        check()?;
        match file.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => out.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(error(e)),
        }
    }
}

fn origin(url: &url::Url) -> (String, Option<String>, Option<u16>) {
    (
        url.scheme().to_string(),
        url.host_str().map(str::to_ascii_lowercase),
        url.port_or_known_default(),
    )
}

/// Adds the jar cookies matching `url` to the `Cookie` header, keeping an explicit one first.
fn add_jar_cookies(headers: &mut Vec<(String, String)>, jar: &[Cookie], url: &url::Url, now: i64) {
    let Some(jar_header) = rustman_cookies::cookie_header(jar, url, now) else {
        return;
    };
    let Some((_, explicit)) = headers
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
    else {
        headers.push(("Cookie".to_string(), jar_header));
        return;
    };
    let names: Vec<&str> = explicit
        .split(';')
        .map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name).trim())
        .collect();
    let extra: Vec<&str> = jar_header
        .split("; ")
        .filter(|pair| {
            let name = pair.split_once('=').map_or(*pair, |(name, _)| name);
            !names.contains(&name)
        })
        .collect();
    if extra.is_empty() {
        return;
    }
    let extra = extra.join("; ");
    if explicit.trim().is_empty() {
        *explicit = extra;
    } else {
        explicit.push_str("; ");
        explicit.push_str(&extra);
    }
}

fn substituted_rows(rows: &[KeyValue], vars: &Vars) -> Vec<(String, String)> {
    rows.iter()
        .filter(|kv| kv.is_active())
        .map(|kv| (substitute(&kv.key, vars), substitute(&kv.value, vars)))
        .collect()
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn boundary() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("----RustmanBoundary{:016x}", nanos as u64)
}

fn add_headers<B>(
    mut request: ureq::RequestBuilder<B>,
    headers: &[(String, String)],
) -> ureq::RequestBuilder<B> {
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    request
}

fn send_with(
    agent: &ureq::Agent,
    method: Method,
    url: &str,
    headers: &[(String, String)],
    payload: Option<&[u8]>,
    remaining: Option<Duration>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    match method {
        Method::Post | Method::Put | Method::Patch => {
            let request = match method {
                Method::Put => agent.put(url),
                Method::Patch => agent.patch(url),
                _ => agent.post(url),
            };
            let request = add_headers(request, headers)
                .config()
                .timeout_global(remaining)
                .build();
            match payload {
                Some(bytes) => request.send(bytes),
                None => request.send_empty(),
            }
        }
        Method::Get | Method::Head | Method::Delete | Method::Options => {
            let request = match method {
                Method::Head => agent.head(url),
                Method::Delete => agent.delete(url),
                Method::Options => agent.options(url),
                _ => agent.get(url),
            };
            let request = add_headers(request, headers)
                .config()
                .timeout_global(remaining)
                .build();
            match payload {
                Some(bytes) => request.force_send_body().send(bytes),
                None => request.call(),
            }
        }
    }
}

fn describe(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "Request timed out".to_string(),
        ureq::Error::HostNotFound => "Could not resolve host".to_string(),
        ureq::Error::ConnectionFailed => "Could not connect to server".to_string(),
        ureq::Error::Io(err) => format!("Connection error: {err}"),
        ureq::Error::BodyExceedsLimit(_) => "Response is larger than 100 MB".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::model::{Body, RawLang};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread;

    fn req(url: &str) -> RequestData {
        RequestData {
            url: url.to_string(),
            ..RequestData::default()
        }
    }

    fn vars(pairs: &[(&str, &str)]) -> Vars {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn pair(k: &str, v: &str) -> (String, String) {
        (k.to_string(), v.to_string())
    }

    fn count_header(p: &Prepared, name: &str) -> usize {
        p.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .count()
    }

    fn read_request(stream: &mut TcpStream) -> String {
        String::from_utf8_lossy(&read_request_bytes(stream)).into_owned()
    }

    fn read_request_bytes(stream: &mut TcpStream) -> Vec<u8> {
        let mut data = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            let n = stream.read(&mut buf).expect("read request");
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n]);
            if let Some(head_end) = data
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|p| p + 4)
            {
                let head = String::from_utf8_lossy(&data[..head_end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if data.len() >= head_end + length {
                    break;
                }
            }
        }
        data
    }

    fn serve_once(canned: &'static str) -> (u16, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let request = read_request(&mut stream);
            tx.send(request).expect("send captured request");
            stream.write_all(canned.as_bytes()).expect("write response");
        });
        (port, rx)
    }

    fn bind() -> (TcpListener, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        (listener, port)
    }

    /// Answers one connection per canned response, in order; yields every raw request.
    fn serve_script(listener: TcpListener, responses: Vec<String>) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for canned in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let request = read_request_bytes(&mut stream);
                tx.send(request).expect("send captured request");
                stream.write_all(canned.as_bytes()).expect("write response");
            }
        });
        rx
    }

    fn redirect(code: &str, location: &str, extra: &str) -> String {
        format!(
            "HTTP/1.1 {code} Redirect\r\nLocation: {location}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn ok_response() -> String {
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()
    }

    fn text(raw: Vec<u8>) -> String {
        String::from_utf8_lossy(&raw).into_owned()
    }

    fn prepared(method: Method, url: String, body: PreparedBody) -> Prepared {
        Prepared {
            api_key_header: None,
            method,
            url,
            headers: vec![],
            body,
        }
    }

    fn jar_cookie(name: &str, value: &str) -> Cookie {
        Cookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: "127.0.0.1".to_string(),
            host_only: true,
            path: "/".to_string(),
            ..Cookie::default()
        }
    }

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustman-engine-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write temp file");
        path
    }

    fn cleanup(path: &std::path::Path) {
        if let Some(dir) = path.parent() {
            std::fs::remove_dir_all(dir).expect("remove temp dir");
        }
    }

    #[test]
    fn substitute_replaces_known_variables() {
        let v = vars(&[("host", "x")]);
        assert_eq!(substitute("{{host}}/a", &v), "x/a");
        assert_eq!(substitute("{{ host }}", &v), "x");
    }

    #[test]
    fn substitute_keeps_unknown_and_unterminated() {
        let v = vars(&[]);
        assert_eq!(substitute("{{missing}}", &v), "{{missing}}");
        assert_eq!(substitute("abc {{", &v), "abc {{");
    }

    #[test]
    fn substitute_adjacent_and_single_pass() {
        let v = vars(&[("a", "1"), ("b", "2")]);
        assert_eq!(substitute("{{a}}{{b}}", &v), "12");
        let v = vars(&[("a", "{{b}}"), ("b", "1")]);
        assert_eq!(substitute("{{a}}", &v), "{{b}}");
    }

    #[test]
    fn collect_vars_environment_overrides_collection() {
        let coll = [KeyValue::new("base", "c")];
        let env = [KeyValue::new("base", "e")];
        let v = collect_vars(&coll, Some(&env[..]));
        assert_eq!(v.get("base").map(String::as_str), Some("e"));
    }

    #[test]
    fn collect_vars_disabled_environment_row_is_ignored() {
        let coll = [KeyValue::new("base", "c")];
        let env = [KeyValue {
            enabled: false,
            ..KeyValue::new("base", "e")
        }];
        let v = collect_vars(&coll, Some(&env[..]));
        assert_eq!(v.get("base").map(String::as_str), Some("c"));
    }

    #[test]
    fn collect_vars_ignores_blank_keys() {
        let coll = [KeyValue::new("  ", "x")];
        assert!(collect_vars(&coll, None).is_empty());
    }

    #[test]
    fn collect_vars_without_environment_uses_collection_only() {
        let coll = [KeyValue::new("a", "1")];
        let v = collect_vars(&coll, None);
        assert_eq!(v.len(), 1);
        assert_eq!(v.get("a").map(String::as_str), Some("1"));
    }

    #[test]
    fn resolve_auth_own_auth_wins() {
        let own = Auth {
            kind: AuthKind::Bearer,
            bearer_token: "t".to_string(),
            ..Auth::default()
        };
        assert_eq!(resolve_auth(&own, &[]), own);
    }

    #[test]
    fn resolve_auth_inherits_nearest_non_inherit() {
        let inherit = Auth::default();
        let basic = Auth {
            kind: AuthKind::Basic,
            ..Auth::default()
        };
        let resolved = resolve_auth(&inherit, &[&inherit, &basic]);
        assert_eq!(resolved.kind, AuthKind::Basic);
        assert_eq!(resolved, basic);
    }

    #[test]
    fn resolve_auth_all_inherit_gives_none() {
        let inherit = Auth::default();
        assert_eq!(resolve_auth(&inherit, &[&inherit]).kind, AuthKind::None);
    }

    #[test]
    fn has_scheme_requires_valid_scheme_before_separator() {
        assert!(has_scheme("ftp+x://h"));
        assert!(!has_scheme("://h"));
        assert!(!has_scheme("example.com?next=http://x"));
        assert!(!has_scheme("localhost:3000/a?r=https://b"));
    }

    #[test]
    fn prepare_keeps_scheme_free_url_with_scheme_in_query() {
        let p = prepare(
            &req("example.com?next=http://x"),
            &Auth::default(),
            &Vars::new(),
        )
        .expect("prepare succeeds");
        assert!(p.url.starts_with("http://example.com/?next="));
    }

    #[test]
    fn prepare_port_with_scheme_in_query_gets_http_prefix() {
        let p = prepare(
            &req("localhost:3000/a?r=https://b"),
            &Auth::default(),
            &Vars::new(),
        )
        .expect("prepare succeeds");
        assert!(p.url.starts_with("http://localhost:3000/a"));
    }

    #[test]
    fn prepare_keeps_existing_https_scheme() {
        let p =
            prepare(&req("https://h/p"), &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.url, "https://h/p");
    }

    #[test]
    fn prepare_adds_http_scheme_when_missing() {
        let p = prepare(&req("example.com/a"), &Auth::default(), &Vars::new())
            .expect("prepare succeeds");
        assert_eq!(p.url, "http://example.com/a");
    }

    #[test]
    fn prepare_empty_url_is_error() {
        assert_eq!(
            prepare(&req(""), &Auth::default(), &Vars::new()),
            Err("Enter a request URL".to_string())
        );
    }

    #[test]
    fn prepare_invalid_url_is_error() {
        let err = prepare(&req("http://exa mple.com"), &Auth::default(), &Vars::new())
            .expect_err("prepare fails");
        assert!(err.starts_with("Invalid URL"));
    }

    #[test]
    fn prepare_skips_disabled_and_blank_headers() {
        let mut r = req("http://h/");
        r.headers = vec![
            KeyValue {
                enabled: false,
                ..KeyValue::new("X-Off", "1")
            },
            KeyValue::new("  ", "v"),
            KeyValue::new("X-On", "2"),
        ];
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(
            p.headers,
            vec![
                pair("X-On", "2"),
                pair("User-Agent", USER_AGENT),
                pair("Accept", "*/*"),
            ]
        );
    }

    #[test]
    fn prepare_substitutes_header_value() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("X-Token", "{{tok}}")];
        let v = vars(&[("tok", "abc")]);
        let p = prepare(&r, &Auth::default(), &v).expect("prepare succeeds");
        assert!(p.headers.contains(&pair("X-Token", "abc")));
    }

    #[test]
    fn prepare_bearer_auth_header() {
        let auth = Auth {
            kind: AuthKind::Bearer,
            bearer_token: "{{tok}}".to_string(),
            ..Auth::default()
        };
        let v = vars(&[("tok", "abc")]);
        let p = prepare(&req("http://h/"), &auth, &v).expect("prepare succeeds");
        assert!(p.headers.contains(&pair("Authorization", "Bearer abc")));
    }

    #[test]
    fn prepare_user_authorization_header_wins_over_bearer() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("authorization", "X")];
        let auth = Auth {
            kind: AuthKind::Bearer,
            bearer_token: "abc".to_string(),
            ..Auth::default()
        };
        let p = prepare(&r, &auth, &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "authorization"), 1);
        assert!(p.headers.contains(&pair("authorization", "X")));
    }

    #[test]
    fn prepare_basic_auth_header() {
        let auth = Auth {
            kind: AuthKind::Basic,
            basic_username: "user".to_string(),
            basic_password: "pass".to_string(),
            ..Auth::default()
        };
        let p = prepare(&req("http://h/"), &auth, &Vars::new()).expect("prepare succeeds");
        assert!(p
            .headers
            .contains(&pair("Authorization", "Basic dXNlcjpwYXNz")));
    }

    #[test]
    fn prepare_api_key_header_auth() {
        let auth = Auth {
            kind: AuthKind::ApiKey,
            api_key_name: "X-Key".to_string(),
            api_key_value: "1".to_string(),
            api_key_location: ApiKeyLocation::Header,
            ..Auth::default()
        };
        let p = prepare(&req("http://h/"), &auth, &Vars::new()).expect("prepare succeeds");
        assert!(p.headers.contains(&pair("X-Key", "1")));
    }

    #[test]
    fn prepare_api_key_query_auth() {
        let auth = Auth {
            kind: AuthKind::ApiKey,
            api_key_name: "k".to_string(),
            api_key_value: "v".to_string(),
            api_key_location: ApiKeyLocation::Query,
            ..Auth::default()
        };
        let p = prepare(&req("http://h/p?a=1"), &auth, &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.url, "http://h/p?a=1&k=v");
        assert_eq!(count_header(&p, "X-Key"), 0);
    }

    #[test]
    fn prepare_raw_json_body() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::Raw,
            raw: r#"{"a":1}"#.to_string(),
            raw_lang: RawLang::Json,
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.body, PreparedBody::Bytes(b"{\"a\":1}".to_vec()));
        assert!(p
            .headers
            .contains(&pair("Content-Type", "application/json")));
    }

    #[test]
    fn prepare_raw_body_keeps_user_content_type() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("content-type", "text/plain")];
        r.body = Body {
            kind: BodyKind::Raw,
            raw: "{}".to_string(),
            raw_lang: RawLang::Json,
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "content-type"), 1);
    }

    #[test]
    fn prepare_empty_raw_body_is_none_without_content_type() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::Raw,
            raw: String::new(),
            raw_lang: RawLang::Json,
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.body, PreparedBody::None);
        assert_eq!(count_header(&p, "content-type"), 0);
    }

    #[test]
    fn prepare_urlencoded_body() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::UrlEncoded,
            urlencoded: vec![KeyValue::new("a", "1"), KeyValue::new("b", "x y")],
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.body, PreparedBody::Bytes(b"a=1&b=x+y".to_vec()));
        assert!(p
            .headers
            .contains(&pair("Content-Type", "application/x-www-form-urlencoded")));
    }

    #[test]
    fn prepare_form_data_body() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::FormData,
            form_data: vec![KeyValue::new("a", "1")],
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(
            p.body,
            PreparedBody::Multipart(vec![Part::Text {
                name: "a".to_string(),
                value: "1".to_string()
            }])
        );
        assert_eq!(count_header(&p, "content-type"), 0);
    }

    #[test]
    fn prepare_adds_user_agent_and_accept_once() {
        let p =
            prepare(&req("http://h/"), &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "User-Agent"), 1);
        assert_eq!(count_header(&p, "Accept"), 1);
        assert!(p.headers.contains(&pair("User-Agent", USER_AGENT)));
        assert!(p.headers.contains(&pair("Accept", "*/*")));
    }

    #[test]
    fn prepare_user_agent_not_added_when_user_sets_it() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("user-agent", "mine")];
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "User-Agent"), 1);
        assert!(!p.headers.contains(&pair("User-Agent", USER_AGENT)));
    }

    #[test]
    fn encode_multipart_builds_expected_bytes() {
        let parts = [Part::Text {
            name: "a".to_string(),
            value: "1".to_string(),
        }];
        assert_eq!(
            encode_multipart(&parts, "B"),
            Ok(b"--B\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--B--\r\n".to_vec())
        );
    }

    #[test]
    fn to_curl_simple_get() {
        let p = Prepared {
            api_key_header: None,
            method: Method::Get,
            url: "http://h/".to_string(),
            headers: vec![],
            body: PreparedBody::None,
        };
        assert_eq!(to_curl(&p), "curl --request GET 'http://h/'");
    }

    #[test]
    fn to_curl_post_with_header_and_escaped_body() {
        let p = Prepared {
            api_key_header: None,
            method: Method::Post,
            url: "http://h/".to_string(),
            headers: vec![pair("A", "b")],
            body: PreparedBody::Bytes(b"it's".to_vec()),
        };
        assert_eq!(
            to_curl(&p),
            "curl --request POST 'http://h/' \\\n  --header 'A: b' \\\n  --data-raw 'it'\\''s'"
        );
    }

    #[test]
    fn to_curl_head() {
        let p = Prepared {
            api_key_header: None,
            method: Method::Head,
            url: "http://h/".to_string(),
            headers: vec![],
            body: PreparedBody::None,
        };
        assert_eq!(to_curl(&p), "curl --head 'http://h/'");
    }

    #[test]
    fn to_curl_multipart_fields() {
        let p = Prepared {
            api_key_header: None,
            method: Method::Post,
            url: "http://h/".to_string(),
            headers: vec![],
            body: PreparedBody::Multipart(vec![Part::Text {
                name: "a".to_string(),
                value: "1".to_string(),
            }]),
        };
        assert!(to_curl(&p).contains("--form 'a=1'"));
    }

    #[test]
    fn execute_post_returns_response_and_sends_body() {
        let (port, rx) =
            serve_once("HTTP/1.1 201 Created\r\nX-Test: yes\r\nContent-Length: 5\r\n\r\nhello");
        let p = Prepared {
            api_key_header: None,
            method: Method::Post,
            url: format!("http://127.0.0.1:{port}/path"),
            headers: vec![],
            body: PreparedBody::Bytes(b"abc".to_vec()),
        };
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 201);
        assert_eq!(resp.status_text, "Created");
        assert_eq!(resp.header("x-test"), Some("yes"));
        assert_eq!(resp.body, b"hello".to_vec());
        let request = rx.recv().expect("captured request");
        assert!(request.starts_with("POST /path HTTP/1.1"));
        assert!(request.ends_with("abc"));
    }

    #[test]
    fn execute_delete_with_raw_body_sends_body() {
        let (port, rx) = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        let p = Prepared {
            api_key_header: None,
            method: Method::Delete,
            url: format!("http://127.0.0.1:{port}/item"),
            headers: vec![],
            body: PreparedBody::Bytes(b"x".to_vec()),
        };
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        let request = rx.recv().expect("captured request");
        assert!(request.starts_with("DELETE /item HTTP/1.1"));
        assert!(request.ends_with("\r\n\r\nx"));
    }

    #[test]
    fn execute_error_status_is_ok() {
        let (port, _rx) = serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        let p = Prepared {
            api_key_header: None,
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/missing"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 404);
    }

    #[test]
    fn execute_redirect_not_followed_when_disabled() {
        let (port, _rx) =
            serve_once("HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n");
        let p = Prepared {
            api_key_header: None,
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/start"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let settings = Settings {
            follow_redirects: false,
            ..Settings::default()
        };
        let resp = execute(&p, &settings, &[]).expect("execute succeeds");
        assert_eq!(resp.status, 302);
    }

    #[test]
    fn execute_multipart_sends_single_content_type() {
        let (port, rx) = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        let mut r = req(&format!("http://127.0.0.1:{port}/upload"));
        r.method = Method::Post;
        r.headers = vec![KeyValue::new("Content-Type", "multipart/form-data")];
        r.body = Body {
            kind: BodyKind::FormData,
            form_data: vec![KeyValue::new("a", "1")],
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        let request = rx.recv().expect("captured request");
        let content_types: Vec<&str> = request
            .lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("content-type:"))
            .collect();
        assert_eq!(content_types.len(), 1);
        assert!(content_types[0].contains("boundary=----RustmanBoundary"));
        assert!(request.contains("name=\"a\""));
    }

    #[test]
    fn execute_connection_refused_is_error() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("local addr").port()
        };
        let p = Prepared {
            api_key_header: None,
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let err = execute(&p, &Settings::default(), &[]).expect_err("execute fails");
        assert!(!err.is_empty());
    }

    #[test]
    fn cancelling_interrupts_an_open_socket_even_without_a_timeout() {
        for partial_body in [false, true] {
            let (listener, port) = bind();
            let task = RequestTask::new(&Settings {
                timeout_secs: 0,
                ..Settings::default()
            });
            let worker = task.clone();
            let (tx, rx) = mpsc::channel();
            let handle = thread::spawn(move || {
                let p = prepared(
                    Method::Get,
                    format!("http://127.0.0.1:{port}/slow"),
                    PreparedBody::None,
                );
                tx.send(worker.execute(&p, &[])).unwrap();
            });
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            assert!(read_request(&mut socket).contains("/slow"));
            if partial_body {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nabc")
                    .unwrap();
            }
            task.cancel();
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(3)).unwrap(),
                Err("Cancelled".into())
            );
            // The server is still alive and never sent the rest of the response.
            match socket.read(&mut [0]) {
                Ok(0) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) => {}
                other => panic!("socket was not closed: {other:?}"),
            }
            handle.join().unwrap();
        }
    }

    #[test]
    fn pre_cancelled_request_never_connects() {
        let (listener, port) = bind();
        let task = RequestTask::new(&Settings::default());
        task.cancel();
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/"),
            PreparedBody::None,
        );
        assert_eq!(task.execute(&p, &[]), Err("Cancelled".into()));
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn prepare_form_data_file_and_text_parts() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::FormData,
            form_data: vec![
                KeyValue::new("a", "1"),
                KeyValue {
                    kind: FieldKind::File,
                    ..KeyValue::new("doc", "{{dir}}/x.png")
                },
            ],
            ..Body::default()
        };
        let v = vars(&[("dir", "/data")]);
        let p = prepare(&r, &Auth::default(), &v).expect("prepare succeeds");
        assert_eq!(
            p.body,
            PreparedBody::Multipart(vec![
                Part::Text {
                    name: "a".to_string(),
                    value: "1".to_string()
                },
                Part::File {
                    name: "doc".to_string(),
                    path: "/data/x.png".to_string()
                },
            ])
        );
    }

    #[test]
    fn prepare_binary_body_sets_file_and_content_type() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::Binary,
            binary_path: " {{dir}}/a.json ".to_string(),
            ..Body::default()
        };
        let v = vars(&[("dir", "/data")]);
        let p = prepare(&r, &Auth::default(), &v).expect("prepare succeeds");
        assert_eq!(p.body, PreparedBody::File("/data/a.json".to_string()));
        assert!(p
            .headers
            .contains(&pair("Content-Type", "application/json")));
    }

    #[test]
    fn prepare_binary_body_keeps_user_content_type() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("content-type", "text/plain")];
        r.body = Body {
            kind: BodyKind::Binary,
            binary_path: "/data/a.json".to_string(),
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "content-type"), 1);
        assert!(p.headers.contains(&pair("content-type", "text/plain")));
    }

    #[test]
    fn prepare_binary_body_empty_path_is_none() {
        let mut r = req("http://h/");
        r.body = Body {
            kind: BodyKind::Binary,
            binary_path: "   ".to_string(),
            ..Body::default()
        };
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(p.body, PreparedBody::None);
        assert_eq!(count_header(&p, "content-type"), 0);
    }

    #[test]
    fn mime_for_path_by_extension() {
        assert_eq!(mime_for_path("a.JSON"), "application/json");
        assert_eq!(mime_for_path("a.xml"), "application/xml");
        assert_eq!(mime_for_path("a.txt"), "text/plain");
        assert_eq!(mime_for_path("a.html"), "text/html");
        assert_eq!(mime_for_path("a.htm"), "text/html");
        assert_eq!(mime_for_path("a.csv"), "text/csv");
        assert_eq!(mime_for_path("a.js"), "text/javascript");
        assert_eq!(mime_for_path("a.png"), "image/png");
        assert_eq!(mime_for_path("a.jpg"), "image/jpeg");
        assert_eq!(mime_for_path("a.JPEG"), "image/jpeg");
        assert_eq!(mime_for_path("a.gif"), "image/gif");
        assert_eq!(mime_for_path("a.webp"), "image/webp");
        assert_eq!(mime_for_path("a.svg"), "image/svg+xml");
        assert_eq!(mime_for_path("a.pdf"), "application/pdf");
        assert_eq!(mime_for_path("a.zip"), "application/zip");
        assert_eq!(mime_for_path("a.bin"), "application/octet-stream");
        assert_eq!(mime_for_path("noext"), "application/octet-stream");
        assert_eq!(
            mime_for_path("C:\\dir.d\\noext"),
            "application/octet-stream"
        );
    }

    #[test]
    fn encode_multipart_file_part() {
        let path = temp_file("a.txt", b"file-bytes");
        let parts = [Part::File {
            name: "up\"x".to_string(),
            path: path.to_string_lossy().into_owned(),
        }];
        let encoded = encode_multipart(&parts, "B").expect("encode succeeds");
        cleanup(&path);
        assert_eq!(
            text(encoded),
            "--B\r\nContent-Disposition: form-data; name=\"up%22x\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nfile-bytes\r\n--B--\r\n"
        );
    }

    #[test]
    fn encode_multipart_missing_file_is_error() {
        let parts = [Part::File {
            name: "f".to_string(),
            path: "/definitely/not/here.txt".to_string(),
        }];
        let err = encode_multipart(&parts, "B").expect_err("encode fails");
        assert!(err.starts_with("Cannot read file /definitely/not/here.txt: "));
    }

    #[test]
    fn to_curl_file_part_and_binary_body() {
        let multipart = prepared(
            Method::Post,
            "http://h/".to_string(),
            PreparedBody::Multipart(vec![Part::File {
                name: "doc".to_string(),
                path: "/tmp/a b.png".to_string(),
            }]),
        );
        assert!(to_curl(&multipart).contains("--form 'doc=@/tmp/a b.png'"));
        let binary = prepared(
            Method::Put,
            "http://h/".to_string(),
            PreparedBody::File("/tmp/a.bin".to_string()),
        );
        assert!(to_curl(&binary).ends_with("--data-binary '@/tmp/a.bin'"));
    }

    #[test]
    fn execute_missing_file_fails_before_network() {
        let (listener, port) = bind();
        let p = prepared(
            Method::Post,
            format!("http://127.0.0.1:{port}/"),
            PreparedBody::File("/definitely/not/here.bin".to_string()),
        );
        let err = execute(&p, &Settings::default(), &[]).expect_err("execute fails");
        assert!(err.starts_with("Cannot read file /definitely/not/here.bin: "));
        listener.set_nonblocking(true).expect("nonblocking");
        assert!(listener.accept().is_err());
    }

    #[test]
    fn execute_binary_file_body_is_sent_byte_exact() {
        let content: Vec<u8> = vec![0, 159, 146, 150, 255, 10, 13, 0, 1];
        let path = temp_file("blob.bin", &content);
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![ok_response()]);
        let p = prepared(
            Method::Post,
            format!("http://127.0.0.1:{port}/up"),
            PreparedBody::File(path.to_string_lossy().into_owned()),
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        cleanup(&path);
        assert_eq!(resp.status, 200);
        let request = rx.recv().expect("captured request");
        let head_end = request
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("head end")
            + 4;
        assert_eq!(&request[head_end..], content.as_slice());
    }

    #[test]
    fn execute_multipart_sends_file_part() {
        let path = temp_file("a.txt", b"hello file");
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![ok_response()]);
        let p = prepared(
            Method::Post,
            format!("http://127.0.0.1:{port}/up"),
            PreparedBody::Multipart(vec![Part::File {
                name: "doc".to_string(),
                path: path.to_string_lossy().into_owned(),
            }]),
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        cleanup(&path);
        assert_eq!(resp.status, 200);
        let request = text(rx.recv().expect("captured request"));
        assert!(request.contains("filename=\"a.txt\""));
        assert!(request.contains("Content-Type: text/plain"));
        assert!(request.contains("hello file"));
    }

    #[test]
    fn execute_follows_redirect_and_applies_cookies() {
        let (listener, port) = bind();
        let rx = serve_script(
            listener,
            vec![
                redirect("302", "/next", "Set-Cookie: sid=1; Path=/\r\n"),
                ok_response(),
            ],
        );
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::None,
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.redirects, 1);
        assert_eq!(resp.set_cookies.len(), 1);
        assert_eq!(resp.set_cookies[0].name, "sid");
        assert_eq!(resp.set_cookies[0].value, "1");
        assert!(resp.final_url.ends_with("/next"));
        let first = text(rx.recv().expect("first request"));
        let second = text(rx.recv().expect("second request"));
        assert!(first.starts_with("GET /start HTTP/1.1"));
        assert!(!first.to_ascii_lowercase().contains("cookie:"));
        assert!(second.starts_with("GET /next HTTP/1.1"));
        assert!(second.to_ascii_lowercase().contains("cookie: sid=1\r\n"));
    }

    #[test]
    fn execute_303_after_post_becomes_get_without_body() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![redirect("303", "/next", ""), ok_response()]);
        let mut p = prepared(
            Method::Post,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::Bytes(b"payload".to_vec()),
        );
        p.headers = vec![pair("Content-Type", "text/plain")];
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        let _first = rx.recv().expect("first request");
        let second = text(rx.recv().expect("second request"));
        assert!(second.starts_with("GET /next HTTP/1.1"));
        assert!(!second.contains("payload"));
        assert!(!second.to_ascii_lowercase().contains("content-type:"));
    }

    #[test]
    fn execute_307_after_post_keeps_method_and_body() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![redirect("307", "/next", ""), ok_response()]);
        let p = prepared(
            Method::Post,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::Bytes(b"payload".to_vec()),
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        let _first = rx.recv().expect("first request");
        let second = text(rx.recv().expect("second request"));
        assert!(second.starts_with("POST /next HTTP/1.1"));
        assert!(second.ends_with("payload"));
    }

    #[test]
    fn redirect_keeps_custom_api_key_locally_but_never_forwards_it_to_another_origin() {
        let (a, port_a) = bind();
        let (b, port_b) = bind();
        let rx_a = serve_script(
            a,
            vec![
                redirect("302", "/local", ""),
                redirect("307", &format!("http://127.0.0.1:{port_b}/remote"), ""),
            ],
        );
        let rx_b = serve_script(b, vec![ok_response()]);
        let mut request = req(&format!("http://127.0.0.1:{port_a}/start"));
        request.headers = vec![
            KeyValue::new("x-api-key", "another-key"),
            KeyValue::new("X-Trace", "trace-id"),
        ];
        let auth = Auth {
            kind: AuthKind::ApiKey,
            api_key_location: ApiKeyLocation::Header,
            api_key_name: "{{header}}".into(),
            api_key_value: "test-key".into(),
            ..Auth::default()
        };
        let prepared = prepare(&request, &auth, &vars(&[("header", "X-Workspace-Key")])).unwrap();
        let resp = execute(&prepared, &Settings::default(), &[]).unwrap();
        assert_eq!(resp.redirects, 2);
        for _ in 0..2 {
            let local = text(rx_a.recv().unwrap()).to_ascii_lowercase();
            assert!(
                local.contains("x-workspace-key: test-key")
                    && local.contains("x-api-key: another-key")
            );
        }
        let remote = text(rx_b.recv().unwrap()).to_ascii_lowercase();
        assert!(!remote.contains("test-key") && !remote.contains("another-key"));
        assert!(remote.contains("x-trace: trace-id"));
    }

    #[test]
    fn redirects_and_uploads_share_one_request_timeout() {
        let task = RequestTask::new(&Settings {
            timeout_secs: 5,
            ..Settings::default()
        });
        let start = Instant::now() - Duration::from_secs(3);
        assert!(task.remaining(start).unwrap().unwrap() <= Duration::from_secs(2));
        assert_eq!(
            task.remaining(start - Duration::from_secs(2)),
            Err("Request timed out".into())
        );
        let no_timeout = RequestTask::new(&Settings {
            timeout_secs: 0,
            ..Settings::default()
        });
        assert_eq!(no_timeout.remaining(start), Ok(None));
        no_timeout.cancel();
        assert_eq!(no_timeout.remaining(start), Err("Cancelled".into()));
    }

    #[test]
    fn file_upload_observes_cancellation_between_reads() {
        use std::cell::Cell;
        let path = temp_file("cancel-binary", &vec![0x43; 256 * 1024]);
        let mut payload = Vec::new();
        let calls = Cell::new(0);
        let read = append_file(path.to_str().unwrap(), &mut payload, &|| {
            calls.set(calls.get() + 1);
            if calls.get() >= 3 {
                Err("Cancelled".to_owned())
            } else {
                Ok(())
            }
        });
        cleanup(&path);
        assert_eq!(read, Err("Cancelled".into()));
        assert!(!payload.is_empty() && payload.len() < 256 * 1024);
    }

    #[test]
    fn execute_cross_origin_redirect_drops_credentials() {
        let (listener_a, port_a) = bind();
        let (listener_b, port_b) = bind();
        let rx_a = serve_script(
            listener_a,
            vec![redirect("302", &format!("http://127.0.0.1:{port_b}/x"), "")],
        );
        let rx_b = serve_script(listener_b, vec![ok_response()]);
        let mut p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port_a}/start"),
            PreparedBody::None,
        );
        p.headers = vec![
            pair("Authorization", "Bearer secret"),
            pair("Cookie", "x=9"),
            pair("X-Keep", "yes"),
        ];
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.redirects, 1);
        let first = text(rx_a.recv().expect("first request")).to_ascii_lowercase();
        assert!(first.contains("authorization: bearer secret"));
        assert!(first.contains("cookie: x=9"));
        let second = text(rx_b.recv().expect("second request")).to_ascii_lowercase();
        assert!(second.starts_with("get /x http/1.1"));
        assert!(!second.contains("authorization:"));
        assert!(!second.contains("cookie:"));
        assert!(second.contains("x-keep: yes"));
    }

    #[test]
    fn execute_same_origin_redirect_keeps_authorization() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![redirect("302", "/next", ""), ok_response()]);
        let mut p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::None,
        );
        p.headers = vec![pair("Authorization", "Bearer secret")];
        execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        let _first = rx.recv().expect("first request");
        let second = text(rx.recv().expect("second request")).to_ascii_lowercase();
        assert!(second.contains("authorization: bearer secret"));
    }

    #[test]
    fn execute_without_following_returns_redirect_and_its_cookies() {
        let (listener, port) = bind();
        let _rx = serve_script(
            listener,
            vec![redirect("302", "/other", "Set-Cookie: a=b; Path=/\r\n")],
        );
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::None,
        );
        let settings = Settings {
            follow_redirects: false,
            ..Settings::default()
        };
        let resp = execute(&p, &settings, &[]).expect("execute succeeds");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.redirects, 0);
        assert_eq!(resp.set_cookies.len(), 1);
        assert_eq!(resp.set_cookies[0].name, "a");
        assert!(resp.final_url.ends_with("/start"));
    }

    #[test]
    fn execute_redirect_without_location_is_returned() {
        let (listener, port) = bind();
        let _rx = serve_script(
            listener,
            vec![
                "HTTP/1.1 302 Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
            ],
        );
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::None,
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.redirects, 0);
    }

    #[test]
    fn execute_endless_redirect_stops_after_ten() {
        let (listener, port) = bind();
        let _rx = serve_script(
            listener,
            (0..11).map(|_| redirect("302", "/loop", "")).collect(),
        );
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/loop"),
            PreparedBody::None,
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.redirects, 10);
    }

    #[test]
    fn execute_sends_jar_cookies() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![ok_response()]);
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/"),
            PreparedBody::None,
        );
        let jar = [jar_cookie("a", "1")];
        execute(&p, &Settings::default(), &jar).expect("execute succeeds");
        let request = text(rx.recv().expect("captured request")).to_ascii_lowercase();
        assert!(request.contains("cookie: a=1\r\n"));
    }

    #[test]
    fn execute_send_cookies_off_sends_no_cookie_header() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![ok_response()]);
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/"),
            PreparedBody::None,
        );
        let settings = Settings {
            send_cookies: false,
            ..Settings::default()
        };
        let jar = [jar_cookie("a", "1")];
        execute(&p, &settings, &jar).expect("execute succeeds");
        let request = text(rx.recv().expect("captured request")).to_ascii_lowercase();
        assert!(!request.contains("cookie:"));
    }

    #[test]
    fn execute_explicit_cookie_header_is_extended_by_jar() {
        let (listener, port) = bind();
        let rx = serve_script(listener, vec![ok_response()]);
        let mut p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/"),
            PreparedBody::None,
        );
        p.headers = vec![pair("Cookie", "x=9")];
        let jar = [jar_cookie("a", "1"), jar_cookie("x", "jar")];
        execute(&p, &Settings::default(), &jar).expect("execute succeeds");
        let request = text(rx.recv().expect("captured request")).to_ascii_lowercase();
        assert!(request.contains("cookie: x=9; a=1\r\n"));
    }

    #[test]
    fn to_curl_text_part_starting_with_at_or_lt_uses_form_string() {
        let p = prepared(
            Method::Post,
            "http://h/".to_string(),
            PreparedBody::Multipart(vec![
                Part::Text {
                    name: "a".to_string(),
                    value: "@secret".to_string(),
                },
                Part::Text {
                    name: "b".to_string(),
                    value: "<file".to_string(),
                },
                Part::Text {
                    name: "c".to_string(),
                    value: "plain@".to_string(),
                },
            ]),
        );
        let curl = to_curl(&p);
        assert!(curl.contains("--form-string 'a=@secret'"));
        assert!(curl.contains("--form-string 'b=<file'"));
        assert!(curl.contains("--form 'c=plain@'"));
    }

    #[test]
    fn to_curl_file_path_with_separator_is_quoted() {
        let p = prepared(
            Method::Post,
            "http://h/".to_string(),
            PreparedBody::Multipart(vec![
                Part::File {
                    name: "a".to_string(),
                    path: "/tmp/x;y\"z\\w.bin".to_string(),
                },
                Part::File {
                    name: "b".to_string(),
                    path: "/tmp/p,q.bin".to_string(),
                },
                Part::File {
                    name: "c".to_string(),
                    path: "/tmp/plain.bin".to_string(),
                },
            ]),
        );
        let curl = to_curl(&p);
        assert!(curl.contains("--form 'a=@\"/tmp/x;y\\\"z\\\\w.bin\"'"));
        assert!(curl.contains("--form 'b=@\"/tmp/p,q.bin\"'"));
        assert!(curl.contains("--form 'c=@/tmp/plain.bin'"));
    }

    #[test]
    fn execute_redirect_to_non_http_scheme_is_returned() {
        let (listener, port) = bind();
        let _rx = serve_script(listener, vec![redirect("302", "myapp://cb?code=1", "")]);
        let p = prepared(
            Method::Get,
            format!("http://127.0.0.1:{port}/start"),
            PreparedBody::None,
        );
        let resp = execute(&p, &Settings::default(), &[]).expect("execute succeeds");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.redirects, 0);
        assert_eq!(resp.header("location"), Some("myapp://cb?code=1"));
    }
}
