//! Declarative response checks. All outcomes belong to the snapshot captured at send time.

use crate::extract::{self, Inspector, Outcomes};
use rustman_core::{Check, CheckKind, CheckResult, Extraction, ResponseData};

/// Evaluate the full body, even if the viewer later truncates its preview.
pub fn evaluate(response: &mut ResponseData, checks: &[Check], rules: &[Extraction]) -> Outcomes {
    let inspector = Inspector::new(response);
    let outcomes = extract::inspect(rules, &inspector);
    response.checks = evaluate_all(&inspector, checks);
    outcomes
}

/// Evaluate edited assertions on the last response without applying any extractions.
pub fn recheck(response: &ResponseData, checks: &[Check]) -> Vec<CheckResult> {
    evaluate_all(&Inspector::new(response), checks)
}

fn evaluate_all(inspector: &Inspector<'_>, checks: &[Check]) -> Vec<CheckResult> {
    checks
        .iter()
        .filter(|c| c.enabled)
        .map(|check| {
            let (passed, detail) =
                evaluate_one(check, inspector).unwrap_or_else(|reason| (false, reason));
            let mut label = check.kind.label().to_owned();
            if check.kind.uses_path() {
                label.push_str(&format!("  {}", check.path.trim()));
            }
            if check.kind != CheckKind::JsonExists {
                label.push_str(&format!("  {}", check.expected));
            }
            CheckResult {
                passed,
                label: preview(&label),
                detail: preview(&detail),
            }
        })
        .collect()
}

fn preview(text: &str) -> String {
    if text.chars().nth(140).is_none() {
        return text.to_owned();
    }
    text.chars().take(139).chain(['…']).collect()
}

fn evaluate_one(check: &Check, inspector: &Inspector<'_>) -> Result<(bool, String), String> {
    let response = inspector.response;
    let expected = check.expected.as_str();
    let path = check.path.trim();
    if check.kind.uses_path() && path.is_empty() {
        return Err(if check.kind == CheckKind::HeaderContains {
            "Enter a header name"
        } else {
            "Enter a JSON path, or $ for the whole body"
        }
        .into());
    }
    match check.kind {
        CheckKind::Status => {
            let code = expected.trim().to_ascii_lowercase();
            let matches = match code.as_bytes() {
                [class @ b'1'..=b'5', b'x', b'x'] => {
                    response.status / 100 == u16::from(class - b'0')
                }
                [b'1'..=b'5', b'0'..=b'9', b'0'..=b'9'] => code == response.status.to_string(),
                _ => return Err("Use an HTTP status or a range such as 2xx".into()),
            };
            Ok((matches, format!("Received {}", response.status)))
        }
        CheckKind::Latency => {
            let ms = expected
                .trim()
                .parse::<u64>()
                .map_err(|_| "Enter a whole number of milliseconds")?;
            Ok((
                response.elapsed_ms <= ms,
                format!("Took {} ms", response.elapsed_ms),
            ))
        }
        CheckKind::JsonValue => {
            let actual = extract::value_text(inspector.select(path)?);
            Ok((actual == expected, format!("Received {}", preview(&actual))))
        }
        CheckKind::JsonExists => {
            inspector.select(path)?;
            Ok((true, "Path found".into()))
        }
        CheckKind::BodyContains | CheckKind::HeaderContains if expected.is_empty() => {
            Err("Enter the text to find".into())
        }
        CheckKind::HeaderContains => {
            let mut matching = response
                .headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(path));
            let (_, first) = matching.next().ok_or("Header missing")?;
            let found = first.contains(expected) || matching.any(|(_, v)| v.contains(expected));
            Ok((
                found,
                if found {
                    "Text found".into()
                } else {
                    format!("Received {}", preview(first))
                },
            ))
        }
        CheckKind::BodyContains => {
            let body = std::str::from_utf8(&response.body).map_err(|_| "Body is not UTF-8 text")?;
            let found = body.contains(expected);
            Ok((
                found,
                if found { "Text found" } else { "Text missing" }.into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustman_core::{CheckSummary, ExtractSource};

    fn check(kind: CheckKind, path: &str, expected: &str) -> Check {
        Check {
            kind,
            path: path.into(),
            expected: expected.into(),
            enabled: true,
        }
    }

    #[test]
    fn checks_and_extractions_share_a_response_and_report_all_failures() {
        let mut response = ResponseData {
            status: 201,
            elapsed_ms: 500,
            body: r#"{"data":[{"name":"Иван","email":null}]}"#.as_bytes().to_vec(),
            headers: vec![
                ("x-tag".into(), "one".into()),
                ("X-Tag".into(), "two".into()),
            ],
            ..Default::default()
        };
        let checks = [
            check(CheckKind::Status, "", "2XX"),
            check(CheckKind::Status, "", "200"),
            check(CheckKind::Latency, "", "500"),
            check(CheckKind::Latency, "", "499"),
            check(CheckKind::HeaderContains, "x-TAG", "two"),
            check(CheckKind::JsonValue, "data[0].name", "Иван"),
            check(CheckKind::JsonExists, "data[0].email", ""),
            check(CheckKind::JsonExists, "data[1]", ""),
            check(CheckKind::BodyContains, "", "Ива"),
            Check {
                enabled: false,
                ..Check::new(CheckKind::Status)
            },
        ];
        let rules = [Extraction {
            source: ExtractSource::JsonBody,
            variable: "name".into(),
            path: "data[0].name".into(),
            enabled: true,
        }];
        let updated = evaluate(&mut response, &checks, &rules);
        assert_eq!(updated, [Ok(("name".into(), "Иван".into()))]);
        let results: Vec<_> = response.checks.iter().map(|r| r.passed).collect();
        assert_eq!(
            results,
            [true, false, true, false, true, true, true, false, true]
        );
        assert_eq!(
            CheckSummary::from_results(&response.checks),
            Some(CheckSummary {
                passed: 6,
                total: 9
            })
        );
    }

    #[test]
    fn invalid_or_empty_inputs_fail_with_a_reason() {
        let mut response = ResponseData {
            body: vec![255, 0],
            ..Default::default()
        };
        let checks = [
            check(CheckKind::Status, "", "xx"),
            check(CheckKind::Latency, "", "-1"),
            check(CheckKind::JsonExists, "a", ""),
            check(CheckKind::JsonValue, "", ""),
            check(CheckKind::HeaderContains, "missing", "x"),
            check(CheckKind::BodyContains, "", ""),
            check(CheckKind::BodyContains, "", "x"),
        ];
        evaluate(&mut response, &checks, &[]);
        assert_eq!(response.checks.len(), checks.len());
        assert!(response
            .checks
            .iter()
            .all(|r| !r.passed && !r.detail.is_empty()));
        evaluate(&mut response, &[], &[]);
        assert!(response.checks.is_empty());
    }
}
