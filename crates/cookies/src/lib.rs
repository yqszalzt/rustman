//! Cookie jar: parsing Set-Cookie headers and choosing cookies for a request (RFC 6265).

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use rustman_core::Cookie;
use url::{Host, Url};

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Current time as unix seconds (0 when the clock is before the epoch).
pub fn now_secs() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

/// Lower-case host of the URL (IPv6 without brackets) and whether it is an IP address.
fn host_of(url: &Url) -> Option<(String, bool)> {
    match url.host()? {
        Host::Domain(d) => Some((d.to_ascii_lowercase(), false)),
        Host::Ipv4(a) => Some((a.to_string(), true)),
        Host::Ipv6(a) => Some((a.to_string(), true)),
    }
}

fn is_local_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// RFC 6265 §5.1.4 default path.
fn default_path(url: &Url) -> String {
    let path = url.path();
    if !path.starts_with('/') {
        return "/".to_string();
    }
    match path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(i) => path[..i].to_string(),
    }
}

/// Parses one Set-Cookie header value received from `url`. None if invalid or rejected.
pub fn parse_set_cookie(header: &str, url: &url::Url, now: i64) -> Option<Cookie> {
    let (host, is_ip) = host_of(url)?;
    let mut parts = header.split(';');
    let pair = parts.next()?;
    let (name, value) = pair.split_once('=')?;
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() {
        return None;
    }
    let bad = |c: char| matches!(c, '\r' | '\n' | '\0');
    if name.contains(bad) || value.contains(bad) {
        return None;
    }

    let mut expires_attr: Option<i64> = None;
    let mut max_age: Option<i64> = None;
    let mut domain_attr: Option<String> = None;
    let mut path_attr: Option<String> = None;
    let mut secure = false;
    let mut http_only = false;
    let mut same_site = String::new();

    for attr in parts {
        let (key, val) = match attr.split_once('=') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (attr.trim(), ""),
        };
        match key.to_ascii_lowercase().as_str() {
            "expires" => {
                if let Some(t) = parse_cookie_date(val) {
                    expires_attr = Some(t);
                }
            }
            "max-age" => {
                if let Some(n) = parse_max_age(val) {
                    max_age = Some(if n <= 0 { 0 } else { now.saturating_add(n) });
                }
            }
            "domain" => {
                let d = val.strip_prefix('.').unwrap_or(val).to_ascii_lowercase();
                if !d.is_empty() {
                    domain_attr = Some(d);
                }
            }
            "path" => {
                if val.starts_with('/') {
                    path_attr = Some(val.to_string());
                }
            }
            "secure" => secure = true,
            "httponly" => http_only = true,
            "samesite" => same_site = val.to_string(),
            _ => {}
        }
    }

    let (domain, host_only) = match domain_attr {
        None => (host.clone(), true),
        Some(d) if d == host => (d, is_ip),
        Some(d) => {
            if is_ip || !d.contains('.') || !host.ends_with(&format!(".{d}")) {
                return None;
            }
            (d, false)
        }
    };

    if secure && url.scheme() != "https" && !is_local_host(&host) {
        return None;
    }

    Some(Cookie {
        enabled: true,
        name: name.to_string(),
        value: value.to_string(),
        domain,
        host_only,
        path: path_attr.unwrap_or_else(|| default_path(url)),
        expires: max_age.or(expires_attr),
        secure,
        http_only,
        same_site,
    })
}

/// RFC 6265 §5.2.2: an optional '-' and digits; values out of range are clamped.
fn parse_max_age(val: &str) -> Option<i64> {
    let (negative, digits) = match val.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, val),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(match digits.parse::<i64>() {
        Ok(n) if negative => -n,
        Ok(n) => n,
        Err(_) if negative => i64::MIN,
        Err(_) => i64::MAX,
    })
}

fn is_expired(cookie: &Cookie, now: i64) -> bool {
    cookie.expires.is_some_and(|e| e <= now)
}

/// Inserts or replaces (same name, domain, path). An expired cookie removes the stored one.
/// A replaced cookie keeps its position and its `enabled` flag. Returns true if the jar changed.
pub fn store(jar: &mut Vec<Cookie>, cookie: Cookie, now: i64) -> bool {
    let pos = jar
        .iter()
        .position(|c| c.name == cookie.name && c.domain == cookie.domain && c.path == cookie.path);
    if is_expired(&cookie, now) {
        return match pos {
            Some(i) => {
                jar.remove(i);
                true
            }
            None => false,
        };
    }
    match pos {
        Some(i) => {
            let mut new = cookie;
            new.enabled = jar[i].enabled;
            if jar[i] == new {
                false
            } else {
                jar[i] = new;
                true
            }
        }
        None => {
            jar.push(cookie);
            true
        }
    }
}

fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    let request_path = if request_path.is_empty() {
        "/"
    } else {
        request_path
    };
    if request_path == cookie_path {
        return true;
    }
    request_path.starts_with(cookie_path)
        && (cookie_path.ends_with('/') || request_path[cookie_path.len()..].starts_with('/'))
}

/// True when `cookie` is sent to `url`: enabled, unexpired, domain, path and Secure match.
pub fn matches(cookie: &Cookie, url: &url::Url, now: i64) -> bool {
    if !cookie.enabled || is_expired(cookie, now) {
        return false;
    }
    let Some((host, is_ip)) = host_of(url) else {
        return false;
    };
    let domain_ok = if cookie.host_only || is_ip {
        host == cookie.domain
    } else {
        host == cookie.domain || host.ends_with(&format!(".{}", cookie.domain))
    };
    if !domain_ok || !path_matches(url.path(), &cookie.path) {
        return false;
    }
    !cookie.secure || url.scheme() == "https" || is_local_host(&host)
}

/// `Cookie` header value ("a=1; b=2"), longer paths first, else jar order. None if nothing matches.
pub fn cookie_header(jar: &[Cookie], url: &url::Url, now: i64) -> Option<String> {
    let mut found: Vec<&Cookie> = jar.iter().filter(|c| matches(c, url, now)).collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
    Some(
        found
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; "),
    )
}

pub fn purge_expired(jar: &mut Vec<Cookie>, now: i64) -> bool {
    let before = jar.len();
    jar.retain(|c| !is_expired(c, now));
    jar.len() != before
}

fn is_date_delimiter(c: char) -> bool {
    matches!(c, '\x09' | '\x20'..='\x2F' | '\x3B'..='\x40' | '\x5B'..='\x60' | '\x7B'..='\x7E')
}

/// Leading run of ASCII digits and the rest of the token.
fn split_digits(token: &str) -> (&str, &str) {
    let end = token
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(token.len());
    token.split_at(end)
}

fn parse_time_token(token: &str) -> Option<(i64, i64, i64)> {
    let mut it = token.splitn(3, ':');
    let h = it.next()?;
    let m = it.next()?;
    let s = it.next()?;
    let field = |f: &str| -> Option<i64> {
        if (1..=2).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit()) {
            f.parse().ok()
        } else {
            None
        }
    };
    let (s_digits, _) = split_digits(s);
    Some((field(h)?, field(m)?, field(s_digits)?))
}

/// RFC 6265 §5.1.1 cookie-date (RFC 1123, RFC 850, asctime and their variants).
pub fn parse_cookie_date(s: &str) -> Option<i64> {
    let mut time: Option<(i64, i64, i64)> = None;
    let mut day: Option<i64> = None;
    let mut month: Option<i64> = None;
    let mut year: Option<i64> = None;

    for token in s.split(is_date_delimiter).filter(|t| !t.is_empty()) {
        if time.is_none() {
            if let Some(t) = parse_time_token(token) {
                time = Some(t);
                continue;
            }
        }
        let (digits, _) = split_digits(token);
        if day.is_none() && (1..=2).contains(&digits.len()) {
            day = digits.parse().ok();
            continue;
        }
        if month.is_none() {
            let prefix: String = token
                .chars()
                .take(3)
                .collect::<String>()
                .to_ascii_lowercase();
            if let Some(i) = MONTHS.iter().position(|m| *m == prefix) {
                month = Some(i as i64 + 1);
                continue;
            }
        }
        if year.is_none() && (2..=4).contains(&digits.len()) {
            year = digits.parse().ok();
        }
    }

    let (hour, minute, second) = time?;
    let day = day?;
    let month = month?;
    let mut year = year?;
    if (70..=99).contains(&year) {
        year += 1900;
    } else if (0..=69).contains(&year) {
        year += 2000;
    }
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 || year < 1601 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86400 + hour * 3600 + minute * 60 + second)
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Proleptic Gregorian date (year, month, day) of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// "Wed, 21 Oct 2015 07:28:00 GMT".
pub fn format_cookie_date(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    let weekday = (days + 4).rem_euclid(7) as usize;
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        WEEKDAY_NAMES[weekday],
        d,
        MONTH_NAMES[(m - 1) as usize],
        y,
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Domains sorted alphabetically with the indices of their cookies in jar order.
pub fn group_by_domain(jar: &[Cookie]) -> Vec<(String, Vec<usize>)> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, c) in jar.iter().enumerate() {
        groups.entry(c.domain.clone()).or_default().push(i);
    }
    groups.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).expect("test url")
    }

    fn parse(header: &str, from: &str) -> Option<Cookie> {
        parse_set_cookie(header, &url(from), 1_000_000)
    }

    fn cookie(name: &str, value: &str, domain: &str, host_only: bool, path: &str) -> Cookie {
        Cookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: domain.to_string(),
            host_only,
            path: path.to_string(),
            ..Cookie::default()
        }
    }

    #[test]
    fn parses_basic_cookie() {
        let c = parse("sid=abc; Path=/; HttpOnly", "https://example.com/login").unwrap();
        assert_eq!(c.name, "sid");
        assert_eq!(c.value, "abc");
        assert_eq!(c.domain, "example.com");
        assert!(c.host_only);
        assert_eq!(c.path, "/");
        assert!(c.http_only);
        assert!(!c.secure);
        assert_eq!(c.expires, None);
        assert!(c.enabled);
    }

    #[test]
    fn domain_attribute_is_normalised() {
        let c = parse("a=1; Domain=.Example.COM", "http://api.example.com/").unwrap();
        assert_eq!(c.domain, "example.com");
        assert!(!c.host_only);
    }

    #[test]
    fn foreign_and_public_suffix_domains_are_rejected() {
        assert!(parse("a=1; Domain=other.com", "https://example.com").is_none());
        assert!(parse("a=1; Domain=com", "https://example.com").is_none());
    }

    #[test]
    fn ip_hosts_are_host_only() {
        let c = parse("a=1", "http://127.0.0.1:8080/x").unwrap();
        assert_eq!(c.domain, "127.0.0.1");
        assert!(c.host_only);
        assert!(parse("a=1; Domain=0.1", "http://127.0.0.1:8080/x").is_none());
    }

    #[test]
    fn default_path_follows_rfc() {
        let p = |from: &str, header: &str| parse(header, from).unwrap().path;
        assert_eq!(p("https://e.com/api/v1/login", "a=1"), "/api/v1");
        assert_eq!(p("https://e.com/login", "a=1"), "/");
        assert_eq!(p("https://e.com", "a=1"), "/");
        assert_eq!(p("https://e.com/x/y", "a=1; Path=foo"), "/x");
    }

    #[test]
    fn max_age_and_expires() {
        let e = |h: &str| parse(h, "https://e.com/").unwrap().expires;
        assert_eq!(e("a=1; Max-Age=3600"), Some(1_003_600));
        assert_eq!(e("a=1; Max-Age=0"), Some(0));
        assert_eq!(e("a=1; Max-Age=-5"), Some(0));
        assert_eq!(
            e("a=1; Max-Age=10; Expires=Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1_000_010)
        );
        assert_eq!(
            e("a=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT; Max-Age=10"),
            Some(1_000_010)
        );
        assert_eq!(
            e("a=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1_445_412_480)
        );
        assert_eq!(e("a=1; Max-Age=abc"), None);
        assert_eq!(e("a=1; Max-Age=+5"), None);
        assert_eq!(e("a=1; Max-Age=-99999999999999999999"), Some(0));
        assert_eq!(e("a=1; Max-Age=99999999999999999999"), Some(i64::MAX));
        assert_eq!(e("a=1; Expires=soon"), None);
    }

    #[test]
    fn parses_cookie_dates() {
        assert_eq!(
            parse_cookie_date("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1_445_412_480)
        );
        assert_eq!(
            parse_cookie_date("Sunday, 06-Nov-94 08:49:37 GMT"),
            Some(784_111_777)
        );
        assert_eq!(
            parse_cookie_date("Sun Nov  6 08:49:37 1994"),
            Some(784_111_777)
        );
        assert_eq!(parse_cookie_date("soon"), None);
        assert_eq!(parse_cookie_date("Wed, 32 Oct 2015 07:28:00 GMT"), None);
    }

    #[test]
    fn formats_cookie_dates() {
        assert_eq!(
            format_cookie_date(1_445_412_480),
            "Wed, 21 Oct 2015 07:28:00 GMT"
        );
        for x in [0, 951_782_400, 4_102_444_800] {
            assert_eq!(parse_cookie_date(&format_cookie_date(x)), Some(x));
        }
    }

    #[test]
    fn secure_cookies_need_https_or_localhost() {
        assert!(parse("a=1; Secure", "http://example.com").is_none());
        let c = parse("a=1; Secure", "http://localhost:3000").unwrap();
        assert!(c.secure);
        assert!(parse("a=1; Secure", "https://example.com").is_some());
    }

    #[test]
    fn malformed_pairs_and_values() {
        assert!(parse("noequals", "https://e.com").is_none());
        assert!(parse("=v", "https://e.com").is_none());
        let c = parse("  a = b  ;", "https://e.com").unwrap();
        assert_eq!((c.name.as_str(), c.value.as_str()), ("a", "b"));
        assert_eq!(parse("t=a=b==", "https://e.com").unwrap().value, "a=b==");
        assert_eq!(
            parse("a=1; SameSite=Lax", "https://e.com")
                .unwrap()
                .same_site,
            "Lax"
        );
    }

    #[test]
    fn store_inserts_replaces_and_removes() {
        let now = 1_000;
        let mut jar = Vec::new();
        let a = cookie("a", "1", "e.com", true, "/");
        assert!(store(&mut jar, a.clone(), now));
        assert_eq!(jar.len(), 1);

        let mut a2 = a.clone();
        a2.value = "2".to_string();
        assert!(store(&mut jar, a2.clone(), now));
        assert_eq!(jar.len(), 1);
        assert_eq!(jar[0].value, "2");

        assert!(!store(&mut jar, a2.clone(), now));

        let b = cookie("b", "1", "e.com", true, "/");
        assert!(store(&mut jar, b, now));
        let mut a3 = a2.clone();
        a3.value = "3".to_string();
        assert!(store(&mut jar, a3, now));
        assert_eq!(jar[0].name, "a");
        assert_eq!(jar[0].value, "3");
        assert_eq!(jar[1].name, "b");

        jar[0].enabled = false;
        let mut a4 = a2.clone();
        a4.value = "4".to_string();
        assert!(store(&mut jar, a4, now));
        assert_eq!(jar[0].value, "4");
        assert!(!jar[0].enabled);

        let mut gone = a2.clone();
        gone.expires = Some(now);
        assert!(store(&mut jar, gone, now));
        assert_eq!(jar.len(), 1);
        assert_eq!(jar[0].name, "b");

        let mut missing = cookie("zzz", "1", "e.com", true, "/");
        missing.expires = Some(0);
        assert!(!store(&mut jar, missing, now));
        assert_eq!(jar.len(), 1);
    }

    #[test]
    fn cookie_header_selection_and_order() {
        let now = 1_000;
        let a = cookie("a", "1", "e.com", true, "/");
        let b = cookie("b", "2", "e.com", false, "/api");
        let jar = vec![a.clone(), b.clone()];

        assert_eq!(
            cookie_header(&jar, &url("https://sub.e.com/api/x"), now).as_deref(),
            Some("b=2")
        );
        assert_eq!(
            cookie_header(&jar, &url("https://e.com/api/x"), now).as_deref(),
            Some("b=2; a=1")
        );
        assert_eq!(
            cookie_header(&jar, &url("https://e.com/apix"), now).as_deref(),
            Some("a=1")
        );
        assert_eq!(cookie_header(&jar, &url("https://other.com/"), now), None);

        let mut disabled = jar.clone();
        disabled[0].enabled = false;
        assert_eq!(
            cookie_header(&disabled, &url("https://e.com/api/x"), now).as_deref(),
            Some("b=2")
        );

        let mut expired = jar.clone();
        expired[1].expires = Some(now);
        assert_eq!(
            cookie_header(&expired, &url("https://e.com/api/x"), now).as_deref(),
            Some("a=1")
        );

        let mut secure = a.clone();
        secure.secure = true;
        assert_eq!(
            cookie_header(&[secure.clone()], &url("http://e.com/"), now),
            None
        );
        assert_eq!(
            cookie_header(&[secure], &url("https://e.com/"), now).as_deref(),
            Some("a=1")
        );
    }

    #[test]
    fn domain_cookies_never_match_ip_suffixes() {
        let c = cookie("a", "1", "0.1", false, "/");
        assert!(!matches(&c, &url("http://127.0.0.1/"), 0));
    }

    #[test]
    fn purge_expired_removes_only_expired() {
        let now = 1_000;
        let mut old = cookie("old", "1", "e.com", true, "/");
        old.expires = Some(999);
        let mut fresh = cookie("fresh", "1", "e.com", true, "/");
        fresh.expires = Some(2_000);
        let session = cookie("session", "1", "e.com", true, "/");
        let mut jar = vec![old, fresh, session];
        assert!(purge_expired(&mut jar, now));
        let names: Vec<&str> = jar.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["fresh", "session"]);
        assert!(!purge_expired(&mut jar, now));
    }

    #[test]
    fn group_by_domain_is_sorted_with_indices() {
        let jar = vec![
            cookie("a", "1", "z.com", true, "/"),
            cookie("b", "1", "a.com", true, "/"),
            cookie("c", "1", "z.com", true, "/x"),
        ];
        assert_eq!(
            group_by_domain(&jar),
            vec![
                ("a.com".to_string(), vec![1]),
                ("z.com".to_string(), vec![0, 2])
            ]
        );
        assert!(group_by_domain(&[]).is_empty());
    }
}
