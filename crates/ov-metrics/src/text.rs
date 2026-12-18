//! Read text against reference text: edit distance, character and word
//! error rates, exact matches.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Ratio, reason};

/// The least number of insertions, deletions and substitutions that turn
/// one sequence into the other.
pub fn edit_distance<T: PartialEq>(first: &[T], second: &[T]) -> usize {
    // One row of the table; `before` is the entry diagonally above.
    let mut row: Vec<usize> = (0..=second.len()).collect();
    for (i, a) in first.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, b) in second.iter().enumerate() {
            let replaced = before + usize::from(a != b);
            before = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(before + 1);
        }
    }
    row[second.len()]
}

/// Levenshtein distance over Unicode scalar values. A letter and the same
/// letter with a separate combining accent differ; bring both texts to one
/// Unicode normal form first if that matters.
pub fn levenshtein(first: &str, second: &str) -> usize {
    let characters = |s: &str| s.chars().collect::<Vec<char>>();
    edit_distance(&characters(first), &characters(second))
}

/// A text as it is and as it was read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TextPair {
    pub reference: String,
    pub read: String,
}

/// The errors over all pairs. The rates are totals over totals, so long
/// texts weigh more than short ones, and can exceed 1 when more is read
/// than is there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TextReport {
    /// Pairs that are equal, out of all pairs.
    pub exact_match: Ratio,
    /// Edit distance in Unicode scalar values, white space included, over
    /// the number of them in the references.
    pub character_error_rate: Ratio,
    /// Edit distance in words (separated by white space), over the number
    /// of words in the references.
    pub word_error_rate: Ratio,
    /// What was changed in both texts before they were compared; none when
    /// they were compared as they are.
    pub normalisation: Option<TextNormalisation>,
}

/// Changes made to reference and read text alike, in this order. Every one
/// hides errors: report the raw result beside the normalised one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TextNormalisation {
    pub remove_white_space: bool,
    /// To upper case, as Unicode defines it.
    pub upper_case: bool,
    /// Characters and what stands for them, such as O by 0. One pass: what
    /// was put in is not replaced again.
    pub replacements: BTreeMap<char, String>,
}

impl TextNormalisation {
    pub fn apply(&self, text: &str) -> String {
        let kept = text
            .chars()
            .filter(|c| !(self.remove_white_space && c.is_whitespace()));
        let cased: String = if self.upper_case {
            kept.flat_map(char::to_uppercase).collect()
        } else {
            kept.collect()
        };
        let mut result = String::with_capacity(cased.len());
        for c in cased.chars() {
            match self.replacements.get(&c) {
                Some(other) => result.push_str(other),
                None => result.push(c),
            }
        }
        result
    }
}

/// Compares the texts exactly as they are.
pub fn text_report(pairs: &[TextPair]) -> TextReport {
    let (mut exact, mut edits, mut characters) = (0, 0, 0);
    let (mut word_edits, mut words) = (0, 0);
    for pair in pairs {
        exact += u64::from(pair.reference == pair.read);
        edits += levenshtein(&pair.reference, &pair.read) as u64;
        characters += pair.reference.chars().count() as u64;
        let reference: Vec<&str> = pair.reference.split_whitespace().collect();
        let read: Vec<&str> = pair.read.split_whitespace().collect();
        word_edits += edit_distance(&reference, &read) as u64;
        words += reference.len() as u64;
    }
    TextReport {
        exact_match: Ratio::new(exact, pairs.len() as u64, reason::NO_ITEMS),
        character_error_rate: Ratio::new(edits, characters, reason::EMPTY_REFERENCE),
        word_error_rate: Ratio::new(word_edits, words, reason::EMPTY_REFERENCE),
        normalisation: None,
    }
}

/// Compares the texts after changing both the same way. The result says
/// what was changed.
pub fn normalised_text_report(pairs: &[TextPair], normalisation: &TextNormalisation) -> TextReport {
    let changed: Vec<TextPair> = pairs
        .iter()
        .map(|pair| TextPair {
            reference: normalisation.apply(&pair.reference),
            read: normalisation.apply(&pair.read),
        })
        .collect();
    TextReport {
        normalisation: Some(normalisation.clone()),
        ..text_report(&changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(reference: &str, read: &str) -> TextPair {
        TextPair {
            reference: reference.to_owned(),
            read: read.to_owned(),
        }
    }

    #[test]
    fn known_distances() {
        // The classical examples: kitten to sitting 3, Saturday to Sunday 3.
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("Saturday", "Sunday"), 3);
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("abc", ""), 3);
        // Characters, not bytes: ö for o, and ß for ss is two edits.
        assert_eq!(levenshtein("größe", "grosse"), 3);
        assert_eq!(levenshtein("日本", "日木"), 1);
    }

    #[test]
    fn rates_are_totals() {
        let report = text_report(&[
            pair("LOT 1234", "LOT 1Z34"),
            pair("AB", "AB"),
            pair("cat sat", "cats at"),
        ]);
        assert_eq!(report.exact_match, Ratio::new(1, 3, ""));
        // One letter wrong; two changed places, which is two edits; of
        // 8 + 2 + 7 characters.
        assert_eq!(report.character_error_rate, Ratio::new(3, 17, ""));
        // Words: 1, 0 and 2 wrong of 2 + 1 + 2.
        assert_eq!(report.word_error_rate, Ratio::new(3, 5, ""));
    }

    #[test]
    fn normalisation_is_told() {
        let mut table = TextNormalisation {
            remove_white_space: true,
            upper_case: true,
            replacements: [('O', "0".to_owned()), ('0', "X".to_owned())].into(),
        };
        // One pass: the 0 that came from O stays.
        assert_eq!(table.apply("o 1ß0"), "01SSX");
        let pairs = [pair("AO1", "a 01")];
        assert_eq!(text_report(&pairs).exact_match.value(), Some(0.0));
        table.replacements.remove(&'0');
        let report = normalised_text_report(&pairs, &table);
        assert_eq!(report.exact_match.value(), Some(1.0));
        assert_eq!(report.character_error_rate, Ratio::new(0, 3, ""));
        assert_eq!(report.normalisation, Some(table));
        // The table survives JSON, whose keys are text.
        let json = serde_json::to_string(&report).unwrap();
        assert!(json.contains(r#""replacements":{"O":"0"}"#), "{json}");
        assert_eq!(serde_json::from_str::<TextReport>(&json).unwrap(), report);
    }

    #[test]
    fn empty_references() {
        let report = text_report(&[pair("", "x")]);
        let rate = &report.character_error_rate;
        assert_eq!(rate.numerator, 1);
        assert_eq!(rate.metric.reason(), Some(reason::EMPTY_REFERENCE));
        let none = text_report(&[]).exact_match;
        assert_eq!(none.metric.reason(), Some(reason::NO_ITEMS));
    }
}
