//! A conformity study: the decisions of an inspection on parts whose true
//! state a reference has established.

use serde::{Deserialize, Serialize};

use crate::{Ratio, reason};

/// What the inspection decided about a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ConformityDecision {
    Pass,
    Fail,
    /// Measured, but too close to a limit for the stated uncertainty.
    Indeterminate,
    /// There is no valid measurement.
    Invalid,
}

/// One part: conforming or not by the reference, none if that is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConformityCase {
    pub conforming: Option<bool>,
    pub decision: ConformityDecision,
}

/// Decisions counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DecisionCounts {
    pub pass: u64,
    pub fail: u64,
    pub indeterminate: u64,
    pub invalid: u64,
}

impl DecisionCounts {
    fn add(&mut self, decision: ConformityDecision) {
        match decision {
            ConformityDecision::Pass => self.pass += 1,
            ConformityDecision::Fail => self.fail += 1,
            ConformityDecision::Indeterminate => self.indeterminate += 1,
            ConformityDecision::Invalid => self.invalid += 1,
        }
    }

    /// Passed or failed.
    pub fn decided(&self) -> u64 {
        self.pass + self.fail
    }

    pub fn total(&self) -> u64 {
        self.decided() + self.indeterminate + self.invalid
    }
}

/// What the study says. Every rate names what it is out of, since the same
/// count is small or large depending on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConformityReport {
    /// Decisions on conforming parts, on nonconforming parts, and on parts
    /// without a reference, which are in no rate.
    pub conforming: DecisionCounts,
    pub nonconforming: DecisionCounts,
    pub without_reference: DecisionCounts,
    /// Nonconforming parts that passed, out of all nonconforming parts:
    /// indeterminate and invalid ones were not accepted.
    pub false_acceptance: Ratio,
    /// Conforming parts that failed, out of all conforming parts.
    pub false_rejection: Ratio,
    /// The same counts out of the parts that passed or failed only.
    pub false_acceptance_of_decided: Ratio,
    pub false_rejection_of_decided: Ratio,
    /// Nonconforming parts among all that passed: what the receiver of the
    /// passed parts sees. Depends on the mix of parts in the study.
    pub nonconforming_of_passed: Ratio,
    /// Out of all parts with a reference.
    pub indeterminate: Ratio,
    pub invalid: Ratio,
}

/// Evaluates the study.
pub fn conformity_report(cases: &[ConformityCase]) -> ConformityReport {
    let mut good = DecisionCounts::default();
    let mut bad = DecisionCounts::default();
    let mut without_reference = DecisionCounts::default();
    for case in cases {
        match case.conforming {
            Some(true) => good.add(case.decision),
            Some(false) => bad.add(case.decision),
            None => without_reference.add(case.decision),
        }
    }
    let all = good.total() + bad.total();
    let passed = bad.pass + good.pass;
    let indeterminate = good.indeterminate + bad.indeterminate;
    ConformityReport {
        conforming: good,
        nonconforming: bad,
        without_reference,
        false_acceptance: Ratio::new(bad.pass, bad.total(), reason::NO_POSITIVES),
        false_rejection: Ratio::new(good.fail, good.total(), reason::NO_NEGATIVES),
        false_acceptance_of_decided: Ratio::new(bad.pass, bad.decided(), reason::NO_DECISIONS),
        false_rejection_of_decided: Ratio::new(good.fail, good.decided(), reason::NO_DECISIONS),
        nonconforming_of_passed: Ratio::new(bad.pass, passed, reason::NO_DECISIONS),
        indeterminate: Ratio::new(indeterminate, all, reason::NO_ITEMS),
        invalid: Ratio::new(good.invalid + bad.invalid, all, reason::NO_ITEMS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConformityDecision::{Fail, Indeterminate, Invalid, Pass};

    #[test]
    fn rates_by_hand() {
        let mut cases = Vec::new();
        for (conforming, decision, count) in [
            (Some(true), Pass, 90),
            (Some(true), Fail, 4),
            (Some(true), Indeterminate, 5),
            (Some(true), Invalid, 1),
            (Some(false), Pass, 1),
            (Some(false), Fail, 7),
            (Some(false), Indeterminate, 2),
            (None, Pass, 3),
        ] {
            let case = ConformityCase {
                conforming,
                decision,
            };
            cases.extend(std::iter::repeat_n(case, count));
        }
        let r = conformity_report(&cases);
        let of = |r: &Ratio| (r.numerator, r.denominator);
        assert_eq!(of(&r.false_acceptance), (1, 10));
        assert_eq!(of(&r.false_acceptance_of_decided), (1, 8));
        assert_eq!(of(&r.false_rejection), (4, 100));
        assert_eq!(of(&r.false_rejection_of_decided), (4, 94));
        assert_eq!(of(&r.nonconforming_of_passed), (1, 91));
        assert_eq!(of(&r.indeterminate), (7, 110));
        assert_eq!(of(&r.invalid), (1, 110));
        assert_eq!(r.without_reference.total(), 3);
        assert_eq!(r.false_acceptance.value(), Some(0.1));
    }

    #[test]
    fn missing_kinds_are_undefined() {
        let r = conformity_report(&[ConformityCase {
            conforming: Some(true),
            decision: Invalid,
        }]);
        let why = |r: &Ratio| r.metric.reason().map(str::to_owned);
        assert_eq!(why(&r.false_acceptance).as_deref(), Some("no-positives"));
        let decided = why(&r.false_rejection_of_decided);
        assert_eq!(decided.as_deref(), Some("no-decisions"));
        // Nothing failed, but one part was there to fail: 0, not undefined.
        assert_eq!(r.false_rejection.value(), Some(0.0));
        let none = conformity_report(&[]);
        assert_eq!(why(&none.invalid).as_deref(), Some("no-items"));
    }
}
