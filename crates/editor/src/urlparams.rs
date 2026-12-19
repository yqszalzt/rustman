//! Two-way sync between the URL text and the query params table.

use rustman_core::KeyValue;

/// Splits `url` at the first `#`: (part before the fragment, fragment including `#` or "").
fn split_fragment(url: &str) -> (&str, &str) {
    match url.find('#') {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    }
}

/// Enabled query params found in `url`, in order, without percent-decoding.
pub fn parse_query(url: &str) -> Vec<KeyValue> {
    let (before_fragment, _) = split_fragment(url);
    let Some((_, query)) = before_fragment.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let (key, value) = segment.split_once('=').unwrap_or((segment, ""));
            KeyValue::new(key, value)
        })
        .collect()
}

/// Params parsed from `url`. Each keeps the description of the first old enabled
/// param with the same key; old disabled params are kept at the end.
pub fn params_from_url(url: &str, old: &[KeyValue]) -> Vec<KeyValue> {
    let mut params = parse_query(url);
    for param in &mut params {
        if let Some(previous) = old.iter().find(|o| o.enabled && o.key == param.key) {
            param.description = previous.description.clone();
        }
    }
    params.extend(old.iter().filter(|o| !o.enabled).cloned());
    params
}

/// Rebuilds `url` from the enabled params; the fragment is kept at the end.
pub fn url_with_params(url: &str, params: &[KeyValue]) -> String {
    let (before_fragment, fragment) = split_fragment(url);
    let base = match before_fragment.split_once('?') {
        Some((base, _)) => base,
        None => before_fragment,
    };
    let pairs: Vec<String> = params
        .iter()
        .filter(|p| p.is_active())
        .map(|p| {
            if p.value.is_empty() {
                p.key.clone()
            } else {
                format!("{}={}", p.key, p.value)
            }
        })
        .collect();
    let mut out = base.to_owned();
    if !pairs.is_empty() {
        out.push('?');
        out.push_str(&pairs.join("&"));
    }
    out.push_str(fragment);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv(enabled: bool, key: &str, value: &str, description: &str) -> KeyValue {
        KeyValue {
            enabled,
            key: key.to_owned(),
            value: value.to_owned(),
            description: description.to_owned(),
            ..KeyValue::default()
        }
    }

    #[test]
    fn parse_query_reads_pairs_in_order() {
        assert_eq!(
            parse_query("http://h/p?a=1&b=&c"),
            vec![
                kv(true, "a", "1", ""),
                kv(true, "b", "", ""),
                kv(true, "c", "", "")
            ]
        );
    }

    #[test]
    fn parse_query_without_query_is_empty() {
        assert_eq!(parse_query("http://h/p"), Vec::new());
    }

    #[test]
    fn parse_query_stops_at_fragment() {
        assert_eq!(
            parse_query("http://h/p?a=1#frag"),
            vec![kv(true, "a", "1", "")]
        );
    }

    #[test]
    fn parse_query_splits_at_first_equals_only() {
        assert_eq!(
            parse_query("http://h/p?x=1=2"),
            vec![kv(true, "x", "1=2", "")]
        );
    }

    #[test]
    fn parse_query_skips_empty_segments() {
        assert_eq!(
            parse_query("http://h/?a=1&&b=2"),
            vec![kv(true, "a", "1", ""), kv(true, "b", "2", "")]
        );
    }

    #[test]
    fn params_from_url_keeps_description_and_disabled_rows() {
        let old = vec![kv(true, "a", "0", "d"), kv(false, "z", "9", "")];
        assert_eq!(
            params_from_url("http://h?a=1", &old),
            vec![kv(true, "a", "1", "d"), kv(false, "z", "9", "")]
        );
    }

    #[test]
    fn url_with_params_keeps_fragment_and_skips_disabled() {
        let params = vec![
            KeyValue::new("a", "1"),
            KeyValue::new("b", ""),
            kv(false, "c", "3", ""),
        ];
        assert_eq!(
            url_with_params("http://h/p?old=1#f", &params),
            "http://h/p?a=1&b#f"
        );
    }

    #[test]
    fn url_with_params_without_active_rows_drops_query() {
        assert_eq!(url_with_params("http://h/p?x=1", &[]), "http://h/p");
        assert_eq!(
            url_with_params("http://h/p", &[KeyValue::new("", "v")]),
            "http://h/p"
        );
    }

    #[test]
    fn url_with_params_roundtrips_parse_query() {
        let u = "http://h/p?a=1&b=2";
        assert_eq!(url_with_params(u, &parse_query(u)), u);
    }
}
