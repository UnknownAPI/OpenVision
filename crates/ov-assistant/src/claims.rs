//! Numbers in answers, against the evidence (spec section 9): a number the
//! assistant states is backed when a tool result it received in this
//! conversation contains the same value, to the precision the answer wrote
//! it with; otherwise it is unverified, and the window says so. The
//! model's wording never makes a number verified.

use serde::{Deserialize, Serialize};

use crate::conversation::Evidence;

/// One number of an answer and what backs it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct NumberCheck {
    /// As written, e.g. `12.5`.
    pub text: String,
    /// Where in the answer, in characters (not bytes).
    pub start: usize,
    pub end: usize,
    /// The call whose result contains it, the newest first; `None`:
    /// unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub call: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub evidence: Option<Evidence>,
}

/// A tool result the model received: its call, tool, evidence and text.
pub struct Result<'a> {
    pub call: &'a str,
    pub tool: &'a str,
    pub evidence: Evidence,
    pub text: &'a str,
}

/// A number found in text: its place (characters), its text, its value
/// and how many decimals it was written with.
struct Found {
    start: usize,
    end: usize,
    text: String,
    value: f64,
    decimals: i32,
}

fn numbers(text: &str, in_words: bool) -> Vec<Found> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while i < chars.len() {
        let starts = chars[i].is_ascii_digit()
            || (chars[i] == '-' && chars.get(i + 1).is_some_and(char::is_ascii_digit));
        // A number glued to a word (`d1`, `v0001`, `s12`) is a name.
        let glued = i > 0 && (word(chars[i - 1]) || chars[i - 1] == '.');
        if !starts || (glued && in_words) {
            i += 1;
            continue;
        }
        let begin = i;
        if chars[i] == '-' {
            i += 1;
        }
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let mut decimals = 0;
        if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
                decimals += 1;
            }
        }
        if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
            let mut j = i + 1;
            if j < chars.len() && (chars[j] == '-' || chars[j] == '+') {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_digit() {
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let text: String = chars[begin..i].iter().collect();
        if let Ok(value) = text.parse::<f64>() {
            out.push(Found {
                start: begin,
                end: i,
                text,
                value,
                decimals,
            });
        }
    }
    out
}

/// Small whole numbers in prose (`2 regions`, `step 3`) are counted words,
/// not claims to check.
fn checked(found: &Found) -> bool {
    found.decimals > 0 || found.value.abs() > 10.0 || found.text.contains(['e', 'E'])
}

/// The numbers `answer` states, each with the newest result that backs it.
pub fn check_numbers(answer: &str, results: &[Result<'_>]) -> Vec<NumberCheck> {
    let known: Vec<(usize, Vec<f64>)> = results
        .iter()
        .enumerate()
        .map(|(i, r)| {
            (
                i,
                numbers(r.text, false)
                    .into_iter()
                    .map(|f| f.value)
                    .collect(),
            )
        })
        .collect();
    numbers(answer, true)
        .into_iter()
        .filter(checked)
        .map(|f| {
            // Within half a unit of the last digit written; a percentage may
            // stand for a ratio.
            let tolerance = 0.5 * 10f64.powi(-f.decimals) + 1e-9;
            let percent = answer
                .chars()
                .skip(f.end)
                .take(2)
                .collect::<String>()
                .trim_start()
                .starts_with('%');
            let matches = |v: f64| {
                (v - f.value).abs() <= tolerance
                    || (percent && (v * 100.0 - f.value).abs() <= tolerance)
            };
            let source = known
                .iter()
                .rev()
                .find(|(_, values)| values.iter().any(|v| matches(*v)))
                .map(|(i, _)| &results[*i]);
            NumberCheck {
                text: f.text,
                start: f.start,
                end: f.end,
                call: source.map(|r| r.call.to_owned()),
                tool: source.map(|r| r.tool.to_owned()),
                evidence: source.map(|r| r.evidence),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result<'a>(call: &'a str, tool: &'a str, evidence: Evidence, text: &'a str) -> Result<'a> {
        Result {
            call,
            tool,
            evidence,
            text,
        }
    }

    #[test]
    fn numbers_are_backed_by_results_to_their_precision_and_the_rest_is_unverified() {
        let results = [
            result(
                "c1",
                "run_workflow",
                Evidence::Executed,
                r#"{"outputs":{"ratio":{"value":0.83412},"count":{"value":37}}}"#,
            ),
            result(
                "c2",
                "measure_image",
                Evidence::Measured,
                r#"{"width_mm":12.4987,"angle":-3.25}"#,
            ),
        ];
        let answer = "The width is 12.5 mm and the ratio 83 %; 37 parts, an angle of -3.25°. \
                      Version v0001 of d1 has 2 regions. It would take 120 ms and 0.91 of them pass.";
        let checks = check_numbers(answer, &results);
        let by: Vec<(&str, Option<&str>)> = checks
            .iter()
            .map(|c| (c.text.as_str(), c.call.as_deref()))
            .collect();
        assert_eq!(
            by,
            [
                ("12.5", Some("c2")),
                ("83", Some("c1")),
                ("37", Some("c1")),
                ("-3.25", Some("c2")),
                ("120", None),
                ("0.91", None),
            ]
        );
        assert_eq!(checks[0].evidence, Some(Evidence::Measured));
        // Places are characters of the answer.
        let c = &checks[3];
        assert_eq!(
            answer
                .chars()
                .skip(c.start)
                .take(c.end - c.start)
                .collect::<String>(),
            "-3.25"
        );
        // A precision the result does not support is not backed.
        assert_eq!(
            check_numbers("12.50 mm", &results)[0].call.as_deref(),
            Some("c2")
        );
        assert_eq!(check_numbers("12.500 mm", &results)[0].call, None);
    }
}
