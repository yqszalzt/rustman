//! HTTP engine: variables, auth resolution, request preparation, execution and cURL export.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::prelude::BASE64_STANDARD;
use base64::Engine as _;
use rustman_core::model::{
    ApiKeyLocation, Auth, AuthKind, BodyKind, KeyValue, Method, RequestData, ResponseData, Settings,
};
use ureq::ResponseExt;

pub type Vars = HashMap<String, String>;

pub const MAX_BODY_BYTES: u64 = 100 * 1024 * 1024;
pub const USER_AGENT: &str = "Rustman/0.1";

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
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreparedBody {
    None,
    Bytes(Vec<u8>),
    Multipart(Vec<(String, String)>),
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
            let rows = substituted_rows(&req.body.form_data, vars);
            if rows.is_empty() {
                PreparedBody::None
            } else {
                PreparedBody::Multipart(rows)
            }
        }
    };

    add_unless_present(&mut headers, "User-Agent", USER_AGENT);
    add_unless_present(&mut headers, "Accept", "*/*");

    Ok(Prepared {
        method: req.method,
        url: parsed.to_string(),
        headers,
        body,
    })
}

pub fn encode_multipart(fields: &[(String, String)], boundary: &str) -> Vec<u8> {
    let mut out = String::new();
    for (name, value) in fields {
        let name = name.replace('"', "%22");
        out.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    out.push_str(&format!("--{boundary}--\r\n"));
    out.into_bytes()
}

pub fn execute(p: &Prepared, settings: &Settings) -> Result<ResponseData, String> {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(if settings.timeout_secs == 0 {
            None
        } else {
            Some(Duration::from_secs(settings.timeout_secs))
        })
        .max_redirects(if settings.follow_redirects { 10 } else { 0 })
        .max_redirects_will_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .disable_verification(!settings.verify_tls)
                .build(),
        )
        .build()
        .new_agent();

    let mut headers = p.headers.clone();
    let payload = match &p.body {
        PreparedBody::None => None,
        PreparedBody::Bytes(bytes) => Some(bytes.clone()),
        PreparedBody::Multipart(fields) => {
            let boundary = boundary();
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
            headers.push((
                "Content-Type".to_string(),
                format!("multipart/form-data; boundary={boundary}"),
            ));
            Some(encode_multipart(fields, &boundary))
        }
    };

    let started = Instant::now();
    let mut response =
        send_with(&agent, p.method, &p.url, &headers, payload).map_err(|e| describe(&e))?;
    let status = response.status();
    let final_url = response.get_uri().to_string();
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
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_vec()
        .map_err(|e| describe(&e))?;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(ResponseData {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        headers: response_headers,
        body,
        elapsed_ms,
        final_url,
    })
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
        PreparedBody::Multipart(fields) => {
            for (name, value) in fields {
                out.push_str(&format!(
                    " \\\n  --form {}",
                    shell_quote(&format!("{name}={value}"))
                ));
            }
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
    payload: Option<Vec<u8>>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    match method {
        Method::Post | Method::Put | Method::Patch => {
            let request = match method {
                Method::Put => agent.put(url),
                Method::Patch => agent.patch(url),
                _ => agent.post(url),
            };
            let request = add_headers(request, headers);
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
            let request = add_headers(request, headers);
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
        String::from_utf8_lossy(&data).into_owned()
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
                pair("User-Agent", "Rustman/0.1"),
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
        assert_eq!(p.body, PreparedBody::Multipart(vec![pair("a", "1")]));
        assert_eq!(count_header(&p, "content-type"), 0);
    }

    #[test]
    fn prepare_adds_user_agent_and_accept_once() {
        let p =
            prepare(&req("http://h/"), &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "User-Agent"), 1);
        assert_eq!(count_header(&p, "Accept"), 1);
        assert!(p.headers.contains(&pair("User-Agent", "Rustman/0.1")));
        assert!(p.headers.contains(&pair("Accept", "*/*")));
    }

    #[test]
    fn prepare_user_agent_not_added_when_user_sets_it() {
        let mut r = req("http://h/");
        r.headers = vec![KeyValue::new("user-agent", "mine")];
        let p = prepare(&r, &Auth::default(), &Vars::new()).expect("prepare succeeds");
        assert_eq!(count_header(&p, "User-Agent"), 1);
        assert!(!p.headers.contains(&pair("User-Agent", "Rustman/0.1")));
    }

    #[test]
    fn encode_multipart_builds_expected_bytes() {
        let fields = [pair("a", "1")];
        assert_eq!(
            encode_multipart(&fields, "B"),
            b"--B\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--B--\r\n".to_vec()
        );
    }

    #[test]
    fn to_curl_simple_get() {
        let p = Prepared {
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
            method: Method::Post,
            url: "http://h/".to_string(),
            headers: vec![],
            body: PreparedBody::Multipart(vec![pair("a", "1")]),
        };
        assert!(to_curl(&p).contains("--form 'a=1'"));
    }

    #[test]
    fn execute_post_returns_response_and_sends_body() {
        let (port, rx) =
            serve_once("HTTP/1.1 201 Created\r\nX-Test: yes\r\nContent-Length: 5\r\n\r\nhello");
        let p = Prepared {
            method: Method::Post,
            url: format!("http://127.0.0.1:{port}/path"),
            headers: vec![],
            body: PreparedBody::Bytes(b"abc".to_vec()),
        };
        let resp = execute(&p, &Settings::default()).expect("execute succeeds");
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
            method: Method::Delete,
            url: format!("http://127.0.0.1:{port}/item"),
            headers: vec![],
            body: PreparedBody::Bytes(b"x".to_vec()),
        };
        let resp = execute(&p, &Settings::default()).expect("execute succeeds");
        assert_eq!(resp.status, 200);
        let request = rx.recv().expect("captured request");
        assert!(request.starts_with("DELETE /item HTTP/1.1"));
        assert!(request.ends_with("\r\n\r\nx"));
    }

    #[test]
    fn execute_error_status_is_ok() {
        let (port, _rx) = serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        let p = Prepared {
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/missing"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let resp = execute(&p, &Settings::default()).expect("execute succeeds");
        assert_eq!(resp.status, 404);
    }

    #[test]
    fn execute_redirect_not_followed_when_disabled() {
        let (port, _rx) =
            serve_once("HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n");
        let p = Prepared {
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/start"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let settings = Settings {
            follow_redirects: false,
            ..Settings::default()
        };
        let resp = execute(&p, &settings).expect("execute succeeds");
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
        let resp = execute(&p, &Settings::default()).expect("execute succeeds");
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
            method: Method::Get,
            url: format!("http://127.0.0.1:{port}/"),
            headers: vec![],
            body: PreparedBody::None,
        };
        let err = execute(&p, &Settings::default()).expect_err("execute fails");
        assert!(!err.is_empty());
    }
}
