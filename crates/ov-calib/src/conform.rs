//! Deciding whether a measured value conforms to its limits, and what
//! repeated measurements say (ADR 0065).
//!
//! A rule says what happens near a limit, where the uncertainty leaves the
//! answer open. `indeterminate` is an answer of its own: what is done with
//! such a part is for the workflow to say, not for this module.

use ov_core::Literal;

use crate::measure::{AngleResult, AreaResult, Body, LengthResult, Measured, ResultStatus};
use crate::record::{Angle, Area, Length, Part, choice, record};

choice! {
    /// What happens near a limit.
    Rule = "calib.decision_rule", "Decision Rule", "How a measured value with an uncertainty is compared with its limits." {
        Simple = "simple", "Simple Acceptance", "The value alone decides; the uncertainty is reported and not used.";
        Guarded = "guarded_acceptance", "Guarded Acceptance", "Pass only inside limits moved inwards by the guard band; everything else fails.";
        Lenient = "guarded_rejection", "Guarded Rejection", "Fail only outside limits moved outwards by the guard band; everything else passes.";
        Interval = "uncertainty_interval", "Uncertainty Interval", "Pass when the value is inside by more than the guard band, fail when outside by more, indeterminate between.";
    }
}

choice! {
    /// What a rule that needs an uncertainty does without one.
    Missing = "calib.missing_uncertainty", "Missing Uncertainty", "What a rule that needs an uncertainty answers when none is known." {
        Indeterminate = "indeterminate", "Indeterminate", "The question cannot be answered.";
        Simple = "simple", "Simple Acceptance", "Decide by the value alone, and say so.";
    }
}

choice! {
    /// The answer.
    Outcome = "calib.outcome", "Conformance", "Whether a measured value conforms to its limits." {
        Indeterminate = "indeterminate", "Indeterminate", "The uncertainty leaves it open. Not a rejected part.";
        Pass = "pass", "Pass", "It conforms, by the rule used.";
        Fail = "fail", "Fail", "It does not conform, by the rule used.";
        Invalid = "invalid", "Invalid", "There is no valid measurement to judge.";
    }
}

record! {
    /// A decision with how it was made.
    Decision = "calib.decision", "Conformance Decision",
        "Whether a measurement conforms to its limits, by which rule and why." {
        measurand: String, "Measurand", "What was judged.";
        outcome: Outcome, "Outcome", "The answer.";
        reason: String, "Reason", "A stable code, then text.";
        rule: Rule, "Rule", "The rule used.";
        boundary_inclusive: bool, "Limits Belong", "A value exactly at a limit conforms.", Literal::Bool(true);
        guard_factor: f64, "Guard Factor", "The guard band in expanded uncertainties.", Literal::Float(1.0);
        uncertainty_used: bool, "Uncertainty Used", "The uncertainty took part in the decision.", Literal::Bool(false);
        value: String, "Value", "As shown to people, with its expanded uncertainty.", Literal::String(String::new());
        limits: String, "Limits", "As shown to people.", Literal::String(String::new());
        acceptance: String, "Acceptance Limits", "The limits after the guard band, as shown to people.", Literal::String(String::new());
    }
}

choice! {
    /// What changed between repeated measurements.
    Repeat = "calib.repeat_kind", "Repeated Condition", "What was the same and what changed between repeated measurements: they say different things." {
        SameImage = "same_image", "Same Image", "The same image again: shows whether the computation is deterministic, nothing about accuracy.";
        SamePart = "same_part", "Same Part", "The same part and set-up in new images: repeatability.";
        DifferentParts = "different_parts", "Different Parts", "Nominally equal parts: their variation and the repeatability together.";
        ChangedConditions = "changed_conditions", "Changed Conditions", "Another operator, day, station or lighting: reproducibility.";
    }
}

/// How a value is compared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Judging {
    pub rule: Rule,
    pub inclusive: bool,
    /// Guard band in expanded uncertainties.
    pub guard_factor: f64,
    pub missing: Missing,
    /// An uncertainty that lists something as not evaluated decides nothing.
    pub complete: bool,
}

impl Default for Judging {
    fn default() -> Self {
        Self {
            rule: Rule::Simple,
            inclusive: true,
            guard_factor: 1.0,
            missing: Missing::Indeterminate,
            complete: false,
        }
    }
}

/// An answer with its reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    pub outcome: Outcome,
    pub reason: String,
    pub guard: f64,
    pub used: bool,
}

/// Numbers this close, relative to their size, are the same: 25.05 mm and
/// 25 050 µm must not differ by a rounding of their conversion.
const SAME: f64 = 1e-12;

/// Judges `value` by limits in the same unit, at least one of them given.
pub fn judge(
    value: f64,
    expanded: Option<f64>,
    lower: Option<f64>,
    upper: Option<f64>,
    how: &Judging,
) -> Judged {
    let size = [Some(value), lower, upper]
        .into_iter()
        .flatten()
        .fold(0.0f64, |a, v| a.max(v.abs()));
    let eps = SAME * size;
    // How far inside the nearer limit; negative outside.
    let margin = [lower.map(|l| value - l), upper.map(|u| u - value)]
        .into_iter()
        .flatten()
        .fold(f64::INFINITY, f64::min);
    let at_least = |m: f64, g: f64| {
        if (m - g).abs() <= eps {
            how.inclusive
        } else {
            m > g
        }
    };
    let simple = |used: bool, note: &str| Judged {
        outcome: if at_least(margin, 0.0) {
            Outcome::Pass
        } else {
            Outcome::Fail
        },
        reason: if at_least(margin, 0.0) {
            format!("within-limits: the value lies within the limits{note}")
        } else {
            format!("outside-limits: the value lies outside the limits{note}")
        },
        guard: 0.0,
        used,
    };
    if how.rule == Rule::Simple {
        return simple(false, "");
    }
    let Some(expanded) = expanded else {
        return match how.missing {
            Missing::Simple => simple(
                false,
                "; its uncertainty is not known and the rule was not applied",
            ),
            Missing::Indeterminate => Judged {
                outcome: Outcome::Indeterminate,
                reason: "uncertainty-unknown: the rule needs an uncertainty and none is known"
                    .into(),
                guard: 0.0,
                used: false,
            },
        };
    };
    let guard = how.guard_factor * expanded;
    let empty = match (lower, upper) {
        (Some(l), Some(u)) => u - l < 2.0 * guard - eps,
        _ => false,
    };
    let sure_in = at_least(margin, guard);
    // Outside by more than the guard band: the limit itself is open.
    let sure_out = margin < -guard - eps || (guard <= eps && !at_least(margin, 0.0));
    let (outcome, reason) = match (how.rule, sure_in, sure_out) {
        (_, true, _) => (
            Outcome::Pass,
            "within-limits: inside by at least the guard band".to_owned(),
        ),
        (_, _, true) => (
            Outcome::Fail,
            "outside-limits: outside by more than the guard band".to_owned(),
        ),
        (Rule::Guarded, ..) => (
            Outcome::Fail,
            "within-guard-band: conformance is not shown, which this rule counts as a failure"
                .to_owned(),
        ),
        (Rule::Lenient, ..) => (
            Outcome::Pass,
            "within-guard-band: non-conformance is not shown, which this rule counts as a pass"
                .to_owned(),
        ),
        _ => (
            Outcome::Indeterminate,
            "within-guard-band: the uncertainty reaches across a limit".to_owned(),
        ),
    };
    Judged {
        outcome,
        reason: if empty {
            format!(
                "{reason}; the guard bands leave no acceptance zone: the measurement is too uncertain for these limits"
            )
        } else {
            reason
        },
        guard,
        used: true,
    }
}

/// A number with the digits its uncertainty deserves, at most 9 decimals.
fn digits(v: f64, resolution: f64) -> String {
    let d = if resolution > 0.0 {
        (1.0 - resolution.log10().floor()).clamp(0.0, 9.0) as usize
    } else {
        6
    };
    let text = format!("{v:.d$}");
    if text.contains('.') && resolution <= 0.0 {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// `25.013 ± 0.004 mm`.
pub fn shown<Q: Measured>(b: &Body<Q>, unit: &str) -> String {
    let (si, symbol) = Q::shown(unit);
    let Some(v) = &b.value else {
        return b.status.id().replace('_', " ");
    };
    let v = v.si() / si;
    match &b.expanded {
        Some(e) => {
            let e = e.si() / si;
            format!("{} ± {} {symbol}", digits(v, e), digits(e, e))
        }
        None => format!("{} {symbol}", digits(v, 0.0)),
    }
}

/// `24.95 to 25.05 mm`, `at most 3 mm`.
fn range<Q: Measured>(lower: Option<f64>, upper: Option<f64>, unit: &str) -> String {
    let (si, symbol) = Q::shown(unit);
    let t = |v: f64| digits(v / si, 0.0);
    match (lower, upper) {
        (Some(l), Some(u)) if l > u => "none".into(),
        (Some(l), Some(u)) => format!("{} to {} {symbol}", t(l), t(u)),
        (Some(l), None) => format!("at least {} {symbol}", t(l)),
        (None, Some(u)) => format!("at most {} {symbol}", t(u)),
        (None, None) => String::new(),
    }
}

/// Judges a measurement. An error when the limits are not limits:
/// `no-limits`, `invalid-limits`.
pub fn conform<Q: Measured>(
    m: &Body<Q>,
    lower: Option<&Q>,
    upper: Option<&Q>,
    how: &Judging,
    unit: &str,
) -> Result<(Decision, Option<f64>), (&'static str, String)> {
    let (l, u) = (lower.map(Q::si), upper.map(Q::si));
    if l.is_none() && u.is_none() {
        return Err(("no-limits", "neither a lower nor an upper limit".into()));
    }
    if [l, u].into_iter().flatten().any(|v| !v.is_finite())
        || matches!((l, u), (Some(l), Some(u)) if l > u)
    {
        return Err((
            "invalid-limits",
            "the lower limit must be finite and not above the upper one".into(),
        ));
    }
    if !(how.guard_factor.is_finite() && how.guard_factor >= 0.0) {
        return Err((
            "invalid-limits",
            format!("a guard factor of {}", how.guard_factor),
        ));
    }
    let mut decision = Decision {
        measurand: m.measurand.clone(),
        outcome: Outcome::Invalid,
        reason: m.reason.clone(),
        rule: how.rule,
        boundary_inclusive: how.inclusive,
        guard_factor: how.guard_factor,
        uncertainty_used: false,
        value: shown(m, unit),
        limits: range::<Q>(l, u, unit),
        acceptance: String::new(),
    };
    let value = match (&m.value, m.status) {
        (Some(v), ResultStatus::Valid) => v.si(),
        _ => {
            if decision.reason.is_empty() {
                decision.reason = format!("{}: no valid measurement", m.status.id());
            }
            return Ok((decision, None));
        }
    };
    let judged = judge(value, m.expanded.as_ref().map(Q::si), l, u, how);
    decision.outcome = judged.outcome;
    decision.reason = judged.reason;
    if m.extrapolated {
        decision.reason += "; measured outside the calibrated region";
    }
    if judged.used && !m.not_evaluated.is_empty() {
        let missing = m.not_evaluated.join(", ");
        if how.complete {
            decision.outcome = Outcome::Indeterminate;
            decision.reason = format!(
                "uncertainty-incomplete: nothing is known about {missing}, and a complete \
                 uncertainty is required"
            );
        } else {
            decision.reason += &format!("; not in the uncertainty: {missing}");
        }
    }
    decision.uncertainty_used = judged.used;
    let g = match how.rule {
        Rule::Lenient => -judged.guard,
        _ => judged.guard,
    };
    decision.acceptance = range::<Q>(l.map(|l| l + g), u.map(|u| u - g), unit);
    let margin = [l.map(|l| value - l), u.map(|u| u - value)]
        .into_iter()
        .flatten()
        .fold(f64::INFINITY, f64::min);
    Ok((decision, Some(margin)))
}

macro_rules! repeatability_record {
    ($(#[$m:meta])* $name:ident = $id:literal, $title:literal, $q:ty, $result:ident) => {
        record! {
            $(#[$m])*
            $name = $id, $title,
                "What repeated measurements of one quantity say. Bias needs a reference value; its own uncertainty is not in these numbers." {
                measurand: String, "Measurand", "What was measured.";
                condition: Repeat, "Condition", "What changed between the measurements.";
                count: i64, "Count", "Valid measurements.";
                invalid: i64, "Invalid", "Measurements without a value; they are in no other number here.";
                mean: $q, "Mean", "Of the valid measurements.";
                deviation: Option<$q>, "Standard Deviation", "Of one measurement (n − 1). None for fewer than two.";
                mean_deviation: Option<$q>, "Deviation of the Mean", "Standard deviation ÷ √count.";
                low: $q, "Smallest", "The smallest value.";
                high: $q, "Largest", "The largest value.";
                range: $q, "Range", "Largest less smallest.";
                reference: Option<$q>, "Reference", "The value an independent instrument or certificate gives.";
                reference_source: String, "Reference Source", "The instrument or certificate, with its uncertainty.", Literal::String(String::new());
                bias: Option<$q>, "Bias", "Mean less reference.";
                max_error: Option<$q>, "Largest Error", "The largest distance of one measurement from the reference.";
            }
        }
        impl $name {
            /// Of `results`; `unit` is the length unit they are shown in.
            pub fn of(
                results: &[$result],
                condition: Repeat,
                reference: Option<&$q>,
                reference_source: &str,
                unit: &str,
            ) -> Result<Self, String> {
                let v: Vec<f64> = results
                    .iter()
                    .filter_map(|r| r.value.as_ref().map(Measured::si))
                    .collect();
                if v.is_empty() {
                    return Err("there is no valid measurement".into());
                }
                let q = |si: f64| <$q as Measured>::of(si, unit);
                let n = v.len() as f64;
                let mean = v.iter().sum::<f64>() / n;
                let sd = (v.len() > 1).then(|| {
                    (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
                });
                let low = v.iter().copied().fold(f64::INFINITY, f64::min);
                let high = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let r = reference.map(Measured::si);
                Ok(Self {
                    measurand: results[0].measurand.clone(),
                    condition,
                    count: v.len() as i64,
                    invalid: (results.len() - v.len()) as i64,
                    mean: q(mean),
                    deviation: sd.map(q),
                    mean_deviation: sd.map(|s| q(s / n.sqrt())),
                    low: q(low),
                    high: q(high),
                    range: q(high - low),
                    reference: reference.cloned(),
                    reference_source: reference_source.to_owned(),
                    bias: r.map(|r| q(mean - r)),
                    max_error: r.map(|r| {
                        q(v.iter().map(|x| (x - r).abs()).fold(0.0, f64::max))
                    }),
                })
            }
        }
    };
}
repeatability_record! {
    /// Repeated lengths.
    LengthRepeatability = "calib.length_repeatability", "Length Repeatability", Length, LengthResult
}
repeatability_record! {
    /// Repeated areas.
    AreaRepeatability = "calib.area_repeatability", "Area Repeatability", Area, AreaResult
}
repeatability_record! {
    /// Repeated angles.
    AngleRepeatability = "calib.angle_repeatability", "Angle Repeatability", Angle, AngleResult
}

/// A measurement's record and what is done with it, by quantity.
pub trait Recorded: Measured {
    type Repeated: Part;
    fn body(record: &Self::Record) -> Body<Self>;
    fn repeated(
        results: &[Self::Record],
        condition: Repeat,
        reference: Option<&Self>,
        source: &str,
        unit: &str,
    ) -> Result<Self::Repeated, String>;
}
macro_rules! recorded {
    ($q:ty, $result:ident, $repeated:ident) => {
        impl Recorded for $q {
            type Repeated = $repeated;
            fn body(record: &$result) -> Body<Self> {
                record.body()
            }
            fn repeated(
                results: &[$result],
                condition: Repeat,
                reference: Option<&Self>,
                source: &str,
                unit: &str,
            ) -> Result<$repeated, String> {
                $repeated::of(results, condition, reference, source, unit)
            }
        }
    };
}
recorded!(Length, LengthResult, LengthRepeatability);
recorded!(Area, AreaResult, AreaRepeatability);
recorded!(Angle, AngleResult, AngleRepeatability);

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(v: f64, u: Option<f64>, how: &Judging) -> Outcome {
        judge(v, u, Some(24.9), Some(25.1), how).outcome
    }

    #[test]
    fn rules_differ_only_near_the_limits() {
        let with = |rule| Judging {
            rule,
            ..Judging::default()
        };
        use Outcome::{Fail, Indeterminate, Pass};
        // value, simple, guarded acceptance, guarded rejection, interval
        let table = [
            (25.0, [Pass, Pass, Pass, Pass]),
            (25.08, [Pass, Fail, Pass, Indeterminate]),
            (25.12, [Fail, Fail, Pass, Indeterminate]),
            (25.2, [Fail, Fail, Fail, Fail]),
            (24.87, [Fail, Fail, Pass, Indeterminate]),
            (24.8, [Fail, Fail, Fail, Fail]),
        ];
        for (v, want) in table {
            for (rule, want) in [Rule::Simple, Rule::Guarded, Rule::Lenient, Rule::Interval]
                .into_iter()
                .zip(want)
            {
                assert_eq!(outcome(v, Some(0.05), &with(rule)), want, "{v} {rule:?}");
            }
        }
    }

    #[test]
    fn a_limit_belongs_to_the_side_that_was_said() {
        let mut how = Judging::default();
        // 25.1 computed in another unit is not exactly 25.1.
        let v = 25_100.0 * 1e-3 + 4e-15;
        assert_eq!(outcome(v, None, &how), Outcome::Pass);
        how.inclusive = false;
        assert_eq!(outcome(v, None, &how), Outcome::Fail);
        how.rule = Rule::Interval;
        assert_eq!(outcome(v, Some(0.0), &how), Outcome::Fail, "no guard band");
        how.inclusive = true;
        assert_eq!(outcome(25.05, Some(0.05), &how), Outcome::Pass);
        assert_eq!(outcome(25.15, Some(0.05), &how), Outcome::Indeterminate);
    }

    #[test]
    fn an_unknown_uncertainty_is_not_none() {
        let mut how = Judging {
            rule: Rule::Interval,
            ..Judging::default()
        };
        assert_eq!(outcome(25.0, None, &how), Outcome::Indeterminate);
        how.missing = Missing::Simple;
        let j = judge(25.0, None, None, Some(25.1), &how);
        assert!(j.outcome == Outcome::Pass && !j.used && j.reason.contains("not applied"));
    }

    fn result(v: Option<f64>, e: Option<f64>) -> LengthResult {
        let l = |v: f64| Length::mm(v);
        Length::record(Body {
            measurand: "width".into(),
            status: if v.is_some() {
                ResultStatus::Valid
            } else {
                ResultStatus::Unavailable
            },
            reason: String::new(),
            value: v.map(l),
            uncertainty: e.map(|e| l(e / 2.0)),
            coverage_factor: 2.0,
            expanded: e.map(l),
            low: None,
            high: None,
            budget: vec![],
            not_evaluated: vec!["temperature".into()],
            method: String::new(),
            calibration: String::new(),
            image_frame: String::new(),
            plane: String::new(),
            extrapolated: false,
            positions: Default::default(),
            closed: false,
        })
    }

    #[test]
    fn an_incomplete_uncertainty_can_be_refused() {
        let limits = (Length::mm(24.0), Length::mm(26.0));
        let of = |complete, v| {
            let how = Judging {
                rule: Rule::Interval,
                complete,
                ..Judging::default()
            };
            let m = Length::body(&result(Some(v), Some(0.02)));
            conform(&m, Some(&limits.0), Some(&limits.1), &how, "mm")
                .unwrap()
                .0
        };
        let d = of(false, 25.0);
        assert!(d.outcome == Outcome::Pass && d.reason.contains("temperature"));
        for v in [25.0, 30.0] {
            let d = of(true, v);
            assert_eq!(d.outcome, Outcome::Indeterminate);
            assert!(
                d.reason
                    .starts_with("uncertainty-incomplete: nothing is known about temperature")
            );
        }
    }

    #[test]
    fn a_decision_explains_itself_in_any_unit() {
        let how = Judging {
            rule: Rule::Interval,
            ..Judging::default()
        };
        let limits = (Length::new(24_900.0, "um"), Length::new(2.51, "cm"));
        let m = result(Some(25.08), Some(0.05)).body();
        let (d, margin) = conform(&m, Some(&limits.0), Some(&limits.1), &how, "mm").unwrap();
        assert_eq!(d.outcome, Outcome::Indeterminate);
        assert_eq!(d.limits, "24.9 to 25.1 mm");
        assert_eq!(d.acceptance, "24.95 to 25.05 mm");
        assert_eq!(d.value, "25.080 ± 0.050 mm");
        assert!(d.reason.contains("temperature"));
        assert!((margin.unwrap() - 2e-5).abs() < 1e-12);
        // Too uncertain for the limits at all.
        let m = result(Some(25.0), Some(0.2)).body();
        let (d, _) = conform(&m, Some(&limits.0), Some(&limits.1), &how, "mm").unwrap();
        assert!(d.reason.contains("no acceptance zone") && d.acceptance == "none");
        // Nothing measured is not a rejected part.
        let (d, margin) = conform(
            &result(None, None).body(),
            None,
            Some(&limits.1),
            &how,
            "mm",
        )
        .unwrap();
        assert!(d.outcome == Outcome::Invalid && margin.is_none());
        assert_eq!(
            conform(&m, None, None, &how, "mm").unwrap_err().0,
            "no-limits"
        );
        let e = conform(&m, Some(&limits.1), Some(&limits.0), &how, "mm").unwrap_err();
        assert_eq!(e.0, "invalid-limits");
    }

    #[test]
    fn repeats_give_spread_and_only_a_reference_gives_bias() {
        let r: Vec<_> = [Some(25.01), Some(25.03), None, Some(25.02)]
            .map(|v| result(v, None))
            .into();
        let s = LengthRepeatability::of(&r, Repeat::SamePart, None, "", "mm").unwrap();
        assert_eq!((s.count, s.invalid), (3, 1));
        assert!((s.mean.value - 25.02).abs() < 1e-9);
        assert!((s.deviation.unwrap().value - 0.01).abs() < 1e-9);
        assert!((s.range.value - 0.02).abs() < 1e-9);
        assert!(s.bias.is_none() && s.max_error.is_none());
        let reference = Length::new(25.0, "mm");
        let s = LengthRepeatability::of(&r, Repeat::SamePart, Some(&reference), "x", "um").unwrap();
        assert!((s.bias.unwrap().value - 20.0).abs() < 1e-6);
        assert!((s.max_error.unwrap().value - 30.0).abs() < 1e-6);
        let s = LengthRepeatability::of(&r[..1], Repeat::SameImage, None, "", "mm").unwrap();
        assert!(s.deviation.is_none(), "one measurement has no spread");
        assert!(LengthRepeatability::of(&r[2..3], Repeat::SameImage, None, "", "mm").is_err());
    }
}
