//! Gauge repeatability and reproducibility: how much of the variation seen
//! comes from measuring, by random-effects analysis of variance.
//!
//! Only balanced studies are evaluated: every cell holds the same number of
//! repeats. Anything else is refused with what is missing, since the usual
//! estimates are wrong for it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::numeric::{finite, mean, squares, without_noise};
use crate::statistics::distributions::f_upper;
use crate::{Metric, MetricsError, reason};

/// One reading of a part by an operator. An operator can be whatever
/// changes between conditions: a person, a camera, a day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GaugeReading {
    pub part: String,
    pub operator: String,
    pub value: f64,
}

/// Choices of the evaluation; the result returns them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GaugeOptions {
    /// The interaction of part and operator is pooled into the
    /// repeatability when its p-value is above this. 0.25 is common; 1
    /// never pools, 0 (almost) always.
    pub interaction_alpha: f64,
    /// Study variation is this many standard deviations: 6, or in older
    /// studies 5.15.
    pub study_factor: f64,
    /// Width of the tolerance, upper limit less lower limit.
    pub tolerance: Option<f64>,
}

impl Default for GaugeOptions {
    fn default() -> Self {
        Self {
            interaction_alpha: 0.25,
            study_factor: 6.0,
            tolerance: None,
        }
    }
}

/// How parts and operators were combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum GaugeDesign {
    /// Every operator measures every part.
    Crossed,
    /// Every operator measures parts of their own, as when measuring
    /// destroys the part. Differences between operators and between their
    /// parts cannot be fully told apart.
    Nested,
    /// One operator, or an automatic gauge: repeatability only.
    SingleOperator,
}

/// A row of the table of variance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AnovaSource {
    Part,
    Operator,
    /// How operators differ more on some parts than on others.
    PartByOperator,
    /// Parts within the operator who measured them.
    PartWithinOperator,
    Repeatability,
    Total,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnovaRow {
    pub source: AnovaSource,
    pub degrees_of_freedom: u64,
    pub sum_of_squares: f64,
    /// Sum of squares over degrees of freedom; none for the total.
    pub mean_square: Option<f64>,
    /// Mean square over the mean square it is tested against, for sources
    /// that are tested; undefined when that is zero.
    pub f: Option<Metric>,
    /// Probability of such an F or a larger one if the source had no
    /// effect.
    pub p_value: Option<Metric>,
}

/// Where variation comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum VarianceSource {
    /// Repeatability and reproducibility together.
    GaugeRepeatabilityReproducibility,
    /// The same operator measuring the same part again.
    Repeatability,
    /// Everything that changes with the operator.
    Reproducibility,
    /// Differences between operators that are the same for all parts.
    Operator,
    OperatorByPart,
    PartToPart,
    Total,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GaugeComponent {
    pub source: VarianceSource,
    pub variance: f64,
    /// The estimate was negative and was set to zero: the source is too
    /// small to be seen in this study. That is not proof that it is absent.
    pub truncated: bool,
    /// 100 · variance / total variance. These add up.
    pub percent_contribution: Metric,
    pub standard_deviation: f64,
    /// `study_factor · standard_deviation`.
    pub study_variation: f64,
    /// 100 · standard deviation / total standard deviation. These do not
    /// add up to 100.
    pub percent_study_variation: Metric,
    /// 100 · study variation / tolerance; undefined without a tolerance.
    pub percent_tolerance: Metric,
}

/// The evaluation of a gauge study.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GaugeStudy {
    pub design: GaugeDesign,
    /// Parts (per operator in a nested study), operators, repeats per cell.
    pub parts: u64,
    pub operators: u64,
    pub repeats: u64,
    pub options: GaugeOptions,
    /// The full table of variance.
    pub anova: Vec<AnovaRow>,
    /// The table without the interaction, when that was pooled into the
    /// repeatability. The components then come from this table.
    pub pooled_anova: Option<Vec<AnovaRow>>,
    /// Sources the design cannot estimate are missing.
    pub components: Vec<GaugeComponent>,
    /// `1.41 · part-to-part standard deviation / gauge standard deviation`:
    /// how many groups of parts the gauge can tell apart.
    pub category_ratio: Metric,
    /// The ratio cut to a whole number, and 1 for a ratio below 1.
    pub distinct_categories: Option<u64>,
}

impl GaugeStudy {
    /// The component of a source, if the design can estimate it.
    pub fn component(&self, source: VarianceSource) -> Option<&GaugeComponent> {
        self.components.iter().find(|c| c.source == source)
    }
}

/// Repeats by operator, then part.
type Cells<'a> = BTreeMap<&'a str, BTreeMap<&'a str, Vec<f64>>>;

struct Layout<'a> {
    cells: Cells<'a>,
    parts: usize,
    repeats: usize,
    all: Vec<f64>,
}

fn layout<'a>(
    readings: &'a [GaugeReading],
    options: &GaugeOptions,
) -> Result<Layout<'a>, MetricsError> {
    finite("the readings", readings.iter().map(|r| r.value))?;
    finite(
        "the options",
        [options.interaction_alpha, options.study_factor]
            .into_iter()
            .chain(options.tolerance),
    )?;
    if !(0.0..=1.0).contains(&options.interaction_alpha) || options.study_factor <= 0.0 {
        return Err(MetricsError::argument(
            "the level for pooling must lie between 0 and 1 and the study factor above 0",
        ));
    }
    if options.tolerance.is_some_and(|t| t <= 0.0) {
        return Err(MetricsError::argument("the tolerance must be above zero"));
    }
    let mut cells: Cells = BTreeMap::new();
    for r in readings {
        let parts = cells.entry(&r.operator).or_default();
        parts.entry(&r.part).or_default().push(r.value);
    }
    let parts = cells.values().map(BTreeMap::len).max().unwrap_or(0);
    let Some(repeats) = cells.values().flatten().map(|c| c.1.len()).max() else {
        return Err(MetricsError::study(
            "no-readings",
            "there are no readings to evaluate",
        ));
    };
    Ok(Layout {
        cells,
        parts,
        repeats,
        all: readings.iter().map(|r| r.value).collect(),
    })
}

impl Layout<'_> {
    /// Refuses what every design needs: two parts, two repeats, and the
    /// same number of repeats in every cell.
    fn check(&self) -> Result<(), MetricsError> {
        if self.parts < 2 {
            return Err(MetricsError::study(
                "single-part",
                "only one part was measured; variation between parts needs two or more (per operator in a nested study)",
            ));
        }
        for (operator, parts) in &self.cells {
            for (part, values) in parts {
                if values.len() != self.repeats {
                    return Err(MetricsError::study(
                        "unbalanced-study",
                        format!(
                            "operator \"{operator}\" measured part \"{part}\" {} times, but other parts were measured {} times; every part needs the same number of repeats",
                            values.len(),
                            self.repeats
                        ),
                    ));
                }
            }
        }
        if self.repeats < 2 {
            return Err(MetricsError::study(
                "single-repeat",
                "every part was measured only once by each operator; repeatability needs two or more repeats",
            ));
        }
        Ok(())
    }

    fn several_operators(&self) -> Result<(), MetricsError> {
        if self.cells.len() < 2 {
            return Err(MetricsError::study(
                "single-operator",
                "only one operator took part; reproducibility needs two or more, repeatability alone can be evaluated as a study of one operator",
            ));
        }
        Ok(())
    }

    /// Repeatability: spread within the cells.
    fn within(&self) -> f64 {
        self.cells.values().flatten().map(|c| squares(c.1)).sum()
    }

    fn means(&self) -> Vec<Vec<f64>> {
        let row = |parts: &BTreeMap<&str, Vec<f64>>| parts.values().map(|v| mean(v)).collect();
        self.cells.values().map(row).collect()
    }

    /// `weight · Σ (mean - centre)²`, without rounding noise.
    fn between(&self, means: &[f64], weight: usize) -> f64 {
        let centre = mean(means);
        let sum: f64 = means.iter().map(|m| (m - centre).powi(2)).sum();
        without_noise(weight as f64 * sum, &self.all)
    }
}

/// Degrees of freedom and sum of squares of a source.
#[derive(Clone, Copy)]
struct Term {
    degrees: usize,
    sum: f64,
}

impl Term {
    fn mean_square(self) -> f64 {
        self.sum / self.degrees as f64
    }

    fn plus(self, other: Self) -> Self {
        Self {
            degrees: self.degrees + other.degrees,
            sum: self.sum + other.sum,
        }
    }

    fn row(self, source: AnovaSource, against: Option<Self>) -> AnovaRow {
        let f = against.map(|error| {
            Metric::divide(
                self.mean_square(),
                error.mean_square(),
                reason::ZERO_VARIANCE,
            )
        });
        let p_value = f
            .as_ref()
            .zip(against)
            .map(|(f, error)| f.map(|f| f_upper(f, self.degrees as f64, error.degrees as f64)));
        AnovaRow {
            source,
            degrees_of_freedom: self.degrees as u64,
            sum_of_squares: self.sum,
            mean_square: (source != AnovaSource::Total).then(|| self.mean_square()),
            f,
            p_value,
        }
    }
}

/// A variance estimated as a difference of mean squares.
#[derive(Clone, Copy, Default)]
struct Estimate {
    variance: f64,
    truncated: bool,
}

impl Estimate {
    fn exact(variance: f64) -> Self {
        Self {
            variance,
            truncated: false,
        }
    }

    fn difference(larger: Term, smaller: Term, count: usize) -> Self {
        let variance = (larger.mean_square() - smaller.mean_square()) / count as f64;
        Self {
            variance: variance.max(0.0),
            truncated: variance < 0.0,
        }
    }

    fn sum(parts: &[Self]) -> Self {
        Self::exact(parts.iter().map(|p| p.variance).sum())
    }
}

/// Every operator measures every part, each the same number of times.
/// Parts and operators are taken as random samples of those that will
/// occur. The interaction is tested against the repeatability, parts and
/// operators against the interaction; when the interaction is pooled, all
/// against the pooled repeatability.
pub fn crossed_gauge_study(
    readings: &[GaugeReading],
    options: &GaugeOptions,
) -> Result<GaugeStudy, MetricsError> {
    let layout = layout(readings, options)?;
    layout.several_operators()?;
    let names: BTreeSet<&str> = layout
        .cells
        .values()
        .flat_map(BTreeMap::keys)
        .copied()
        .collect();
    for (operator, parts) in &layout.cells {
        if let Some(part) = names.iter().find(|p| !parts.contains_key(*p)) {
            return Err(MetricsError::study(
                "incomplete-study",
                format!(
                    "operator \"{operator}\" did not measure part \"{part}\"; in a crossed study every operator measures every part"
                ),
            ));
        }
    }
    layout.check()?;
    let (p, o, r) = (layout.parts, layout.cells.len(), layout.repeats);
    let means = layout.means();
    let operator_means: Vec<f64> = means.iter().map(|row| mean(row)).collect();
    let part_means: Vec<f64> = (0..p)
        .map(|i| mean(&means.iter().map(|row| row[i]).collect::<Vec<f64>>()))
        .collect();
    let centre = mean(&operator_means);
    let mut interaction = 0.0;
    for (row, operator) in means.iter().zip(&operator_means) {
        for (cell, part) in row.iter().zip(&part_means) {
            interaction += r as f64 * (cell - operator - part + centre).powi(2);
        }
    }
    let part = Term {
        degrees: p - 1,
        sum: layout.between(&part_means, o * r),
    };
    let operator = Term {
        degrees: o - 1,
        sum: layout.between(&operator_means, p * r),
    };
    let both = Term {
        degrees: (p - 1) * (o - 1),
        sum: without_noise(interaction, &layout.all),
    };
    let error = Term {
        degrees: p * o * (r - 1),
        sum: layout.within(),
    };
    let total = part.plus(operator).plus(both).plus(error);
    let interaction_row = both.row(AnovaSource::PartByOperator, Some(error));
    // Without repeat variation the p-value is undefined: an interaction
    // that is there is then certain, one that is zero has nothing to keep.
    let pooled = match interaction_row.p_value.as_ref().and_then(Metric::value) {
        Some(p_value) => p_value > options.interaction_alpha,
        None => both.sum == 0.0,
    };
    let anova = vec![
        part.row(AnovaSource::Part, Some(both)),
        operator.row(AnovaSource::Operator, Some(both)),
        interaction_row,
        error.row(AnovaSource::Repeatability, None),
        total.row(AnovaSource::Total, None),
    ];
    let (pooled_anova, error, against) = if pooled {
        let error = both.plus(error);
        let table = vec![
            part.row(AnovaSource::Part, Some(error)),
            operator.row(AnovaSource::Operator, Some(error)),
            error.row(AnovaSource::Repeatability, None),
            total.row(AnovaSource::Total, None),
        ];
        (Some(table), error, error)
    } else {
        (None, error, both)
    };
    let repeatability = Estimate::exact(error.mean_square());
    let by_operator = Estimate::difference(operator, against, p * r);
    let by_both = (!pooled).then(|| Estimate::difference(both, error, r));
    let by_part = Estimate::difference(part, against, o * r);
    let reproducibility = Estimate::sum(&[by_operator, by_both.unwrap_or_default()]);
    let mut sources = vec![
        (VarianceSource::Repeatability, repeatability),
        (VarianceSource::Reproducibility, reproducibility),
        (VarianceSource::Operator, by_operator),
    ];
    sources.extend(by_both.map(|e| (VarianceSource::OperatorByPart, e)));
    let gauge = Estimate::sum(&[repeatability, reproducibility]);
    Ok(GaugeStudy {
        anova,
        pooled_anova,
        ..study(
            GaugeDesign::Crossed,
            &layout,
            options,
            gauge,
            sources,
            by_part,
        )
    })
}

/// Every operator measures parts of their own; equal part names of two
/// operators mean different parts. Operators are tested against the parts
/// within operators, those against the repeatability.
pub fn nested_gauge_study(
    readings: &[GaugeReading],
    options: &GaugeOptions,
) -> Result<GaugeStudy, MetricsError> {
    let layout = layout(readings, options)?;
    layout.several_operators()?;
    for (operator, parts) in &layout.cells {
        if parts.len() != layout.parts {
            return Err(MetricsError::study(
                "unbalanced-study",
                format!(
                    "operator \"{operator}\" measured {} parts, but another measured {}; in a nested study all need the same number",
                    parts.len(),
                    layout.parts
                ),
            ));
        }
    }
    layout.check()?;
    let (p, o, r) = (layout.parts, layout.cells.len(), layout.repeats);
    let means = layout.means();
    let operator_means: Vec<f64> = means.iter().map(|row| mean(row)).collect();
    let operator = Term {
        degrees: o - 1,
        sum: layout.between(&operator_means, p * r),
    };
    let part = Term {
        degrees: o * (p - 1),
        sum: means.iter().map(|row| layout.between(row, r)).sum(),
    };
    let error = Term {
        degrees: p * o * (r - 1),
        sum: layout.within(),
    };
    let total = operator.plus(part).plus(error);
    let repeatability = Estimate::exact(error.mean_square());
    let by_operator = Estimate::difference(operator, part, p * r);
    let by_part = Estimate::difference(part, error, r);
    let gauge = Estimate::sum(&[repeatability, by_operator]);
    let sources = vec![
        (VarianceSource::Repeatability, repeatability),
        (VarianceSource::Reproducibility, by_operator),
    ];
    Ok(GaugeStudy {
        anova: vec![
            operator.row(AnovaSource::Operator, Some(part)),
            part.row(AnovaSource::PartWithinOperator, Some(error)),
            error.row(AnovaSource::Repeatability, None),
            total.row(AnovaSource::Total, None),
        ],
        ..study(
            GaugeDesign::Nested,
            &layout,
            options,
            gauge,
            sources,
            by_part,
        )
    })
}

/// One operator, or a gauge that needs none. The gauge variation is then
/// the repeatability alone: what would change with another operator, set-up
/// or day is not in the result.
pub fn single_operator_gauge_study(
    readings: &[GaugeReading],
    options: &GaugeOptions,
) -> Result<GaugeStudy, MetricsError> {
    let layout = layout(readings, options)?;
    if layout.cells.len() > 1 {
        return Err(MetricsError::study(
            "several-operators",
            "the readings come from more than one operator; evaluate them as a crossed or a nested study",
        ));
    }
    layout.check()?;
    let (p, r) = (layout.parts, layout.repeats);
    let means: Vec<f64> = layout.means().into_iter().flatten().collect();
    let part = Term {
        degrees: p - 1,
        sum: layout.between(&means, r),
    };
    let error = Term {
        degrees: p * (r - 1),
        sum: layout.within(),
    };
    let repeatability = Estimate::exact(error.mean_square());
    let by_part = Estimate::difference(part, error, r);
    let sources = vec![(VarianceSource::Repeatability, repeatability)];
    Ok(GaugeStudy {
        anova: vec![
            part.row(AnovaSource::Part, Some(error)),
            error.row(AnovaSource::Repeatability, None),
            part.plus(error).row(AnovaSource::Total, None),
        ],
        ..study(
            GaugeDesign::SingleOperator,
            &layout,
            options,
            repeatability,
            sources,
            by_part,
        )
    })
}

/// Everything that follows from the variances; the tables are still empty.
fn study(
    design: GaugeDesign,
    layout: &Layout,
    options: &GaugeOptions,
    gauge: Estimate,
    mut sources: Vec<(VarianceSource, Estimate)>,
    part: Estimate,
) -> GaugeStudy {
    let total = Estimate::sum(&[gauge, part]);
    sources.insert(
        0,
        (VarianceSource::GaugeRepeatabilityReproducibility, gauge),
    );
    sources.push((VarianceSource::PartToPart, part));
    sources.push((VarianceSource::Total, total));
    let components = sources
        .into_iter()
        .map(|(source, estimate)| {
            let standard_deviation = estimate.variance.sqrt();
            let study_variation = options.study_factor * standard_deviation;
            let percent =
                |value: f64, of: f64| Metric::divide(100.0 * value, of, reason::ZERO_VARIANCE);
            GaugeComponent {
                source,
                variance: estimate.variance,
                truncated: estimate.truncated,
                percent_contribution: percent(estimate.variance, total.variance),
                standard_deviation,
                study_variation,
                percent_study_variation: percent(standard_deviation, total.variance.sqrt()),
                percent_tolerance: Metric::of(
                    options.tolerance.map(|t| 100.0 * study_variation / t),
                    reason::NO_TOLERANCE,
                ),
            }
        })
        .collect();
    let category_ratio = Metric::divide(
        1.41 * part.variance.sqrt(),
        gauge.variance.sqrt(),
        reason::ZERO_VARIANCE,
    );
    GaugeStudy {
        design,
        parts: layout.parts as u64,
        operators: layout.cells.len() as u64,
        repeats: layout.repeats as u64,
        options: *options,
        anova: Vec::new(),
        pooled_anova: None,
        components,
        distinct_categories: category_ratio.value().map(|r| r.floor().max(1.0) as u64),
        category_ratio,
    }
}
