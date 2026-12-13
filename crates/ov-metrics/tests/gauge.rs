//! Gauge studies against published evaluations, hand calculations and
//! simulated gauges.

#![allow(clippy::unwrap_used)]

use ov_metrics::measurement::{
    AnovaRow, AnovaSource, GaugeOptions, GaugeReading, GaugeStudy, VarianceSource,
    crossed_gauge_study, nested_gauge_study, single_operator_gauge_study,
};
use ov_metrics::statistics::Rng;
use ov_metrics::{Metric, MetricsError, reason};

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected}"
    );
}

fn value(metric: &Metric) -> f64 {
    metric.value().unwrap()
}

/// Readings from a table: one row per part, the repeats of the first
/// operator, then of the second and so on.
fn readings<const N: usize>(table: &[[f64; N]], operators: usize) -> Vec<GaugeReading> {
    let mut readings = Vec::new();
    for (part, row) in table.iter().enumerate() {
        for (i, value) in row.iter().enumerate() {
            readings.push(GaugeReading {
                part: format!("{part:02}"),
                operator: (i * operators / N).to_string(),
                value: *value,
            });
        }
    }
    readings
}

/// Ten parts, three operators, three repeats: the study widely used to
/// compare software, `Gauge_aiag` among the sample data of Minitab.
const AIAG: [[f64; 9]; 10] = [
    [0.29, 0.41, 0.64, 0.08, 0.25, 0.07, 0.04, -0.11, -0.15],
    [
        -0.56, -0.68, -0.58, -0.47, -1.22, -0.68, -1.38, -1.13, -0.96,
    ],
    [1.34, 1.17, 1.27, 1.19, 0.94, 1.34, 0.88, 1.09, 0.67],
    [0.47, 0.50, 0.64, 0.01, 1.03, 0.20, 0.14, 0.20, 0.11],
    [
        -0.80, -0.92, -0.84, -0.56, -1.20, -1.28, -1.46, -1.07, -1.45,
    ],
    [0.02, -0.11, -0.21, -0.20, 0.22, 0.06, -0.29, -0.67, -0.49],
    [0.59, 0.75, 0.66, 0.47, 0.55, 0.83, 0.02, 0.01, 0.21],
    [-0.31, -0.20, -0.17, -0.63, 0.08, -0.34, -0.46, -0.56, -0.49],
    [2.26, 1.99, 2.01, 1.80, 2.12, 2.19, 1.77, 1.45, 1.87],
    [
        -1.36, -1.25, -1.31, -1.68, -1.62, -1.50, -1.49, -1.77, -2.16,
    ],
];

fn check_rows(rows: &[AnovaRow], expected: &[(AnovaSource, u64, f64, f64)]) {
    assert_eq!(rows.len(), expected.len());
    for (row, (source, degrees, sum, f)) in rows.iter().zip(expected) {
        assert_eq!((row.source, row.degrees_of_freedom), (*source, *degrees));
        close(row.sum_of_squares, *sum, 5.1e-5);
        match &row.f {
            Some(metric) => close(value(metric), *f, 1e-3),
            None => assert_eq!(*f, 0.0),
        }
    }
}

#[test]
fn the_crossed_example_of_minitab() {
    // "Example of Crossed Gage R&R Study", support.minitab.com: both
    // tables, the components and the evaluation with a tolerance of 8.
    let options = GaugeOptions {
        interaction_alpha: 0.05,
        tolerance: Some(8.0),
        ..GaugeOptions::default()
    };
    let study = crossed_gauge_study(&readings(&AIAG, 3), &options).unwrap();
    use AnovaSource::{Operator, Part, PartByOperator, Repeatability, Total};
    let full = [
        (Part, 9, 88.3619, 492.291),
        (Operator, 2, 3.1673, 79.406),
        (PartByOperator, 18, 0.3590, 0.434),
        (Repeatability, 60, 2.7589, 0.0),
        (Total, 89, 94.6471, 0.0),
    ];
    check_rows(&study.anova, &full);
    close(value(study.anova[2].p_value.as_ref().unwrap()), 0.974, 5e-4);
    let pooled = [
        (Part, 9, 88.3619, 245.614),
        (Operator, 2, 3.1673, 39.617),
        (Repeatability, 78, 3.1179, 0.0),
        (Total, 89, 94.6471, 0.0),
    ];
    check_rows(study.pooled_anova.as_ref().unwrap(), &pooled);
    use VarianceSource as V;
    for (source, expected) in [
        (
            V::GaugeRepeatabilityReproducibility,
            [0.09143, 7.76, 1.81423, 27.86, 22.68],
        ),
        (V::Repeatability, [0.03997, 3.39, 1.19960, 18.42, 14.99]),
        (V::Reproducibility, [0.05146, 4.37, 1.36103, 20.90, 17.01]),
        (V::Operator, [0.05146, 4.37, 1.36103, 20.90, 17.01]),
        (V::PartToPart, [1.08645, 92.24, 6.25396, 96.04, 78.17]),
        (V::Total, [1.17788, 100.0, 6.51180, 100.0, 81.40]),
    ] {
        let c = study.component(source).unwrap();
        close(c.variance, expected[0], 5e-6);
        close(value(&c.percent_contribution), expected[1], 5e-3);
        close(c.study_variation, expected[2], 5e-6);
        close(value(&c.percent_study_variation), expected[3], 5e-3);
        close(value(&c.percent_tolerance), expected[4], 5e-3);
    }
    assert_eq!(study.component(V::OperatorByPart), None);
    assert_eq!(study.distinct_categories, Some(4));
}

#[test]
fn an_interaction_that_stays() {
    // Cell means 2 and 8 of one operator, 6 and 8 of the other, every
    // repeat 1 above or below. Parts 4 and 8, operators 5 and 7, all 6:
    // parts 4·(4+4) = 32, operators 4·(1+1) = 8, interaction 2·4·1 = 8,
    // repeats 8 with 4 degrees of freedom.
    let table = [[1.0, 3.0, 5.0, 7.0], [7.0, 9.0, 7.0, 9.0]];
    let readings = readings(&table, 2);
    let study = crossed_gauge_study(&readings, &GaugeOptions::default()).unwrap();
    let sums: Vec<f64> = study.anova.iter().map(|r| r.sum_of_squares).collect();
    assert_eq!(sums, [32.0, 8.0, 8.0, 8.0, 56.0]);
    // F(1, 4) = 4 is t(4) = 2, with 4 degrees of freedom a closed form:
    // p = 1 - ¾·(2/√2)·(1 - 2/12) = 0.116117.
    let p = 1.0 - 0.75 * 2.0_f64.sqrt() * (1.0 - 2.0 / 12.0);
    close(value(study.anova[2].p_value.as_ref().unwrap()), p, 1e-14);
    assert_eq!(study.pooled_anova, None);
    let variance = |s: &GaugeStudy, source| s.component(source).map(|c| c.variance);
    // (8-2)/2 = 3, (8-8)/4 = 0, (32-8)/4 = 6.
    use VarianceSource as V;
    assert_eq!(variance(&study, V::Repeatability), Some(2.0));
    assert_eq!(variance(&study, V::OperatorByPart), Some(3.0));
    assert_eq!(variance(&study, V::Operator), Some(0.0));
    assert_eq!(variance(&study, V::Reproducibility), Some(3.0));
    assert_eq!(variance(&study, V::PartToPart), Some(6.0));
    assert_eq!(variance(&study, V::Total), Some(11.0));
    // 1.41·√(6/5) = 1.5446.
    close(value(&study.category_ratio), 1.5446, 5e-5);
    assert_eq!(study.distinct_categories, Some(1));
    let tolerance = &study.component(V::Total).unwrap().percent_tolerance;
    assert_eq!(tolerance.reason(), Some(reason::NO_TOLERANCE));
    // At 0.1 it is pooled: (8+8)/5 = 3.2, (8-3.2)/4 = 1.2, (32-3.2)/4.
    let options = GaugeOptions {
        interaction_alpha: 0.1,
        ..GaugeOptions::default()
    };
    let pooled = crossed_gauge_study(&readings, &options).unwrap();
    assert_eq!(variance(&pooled, V::Repeatability), Some(3.2));
    close(variance(&pooled, V::Operator).unwrap(), 1.2, 1e-14);
    close(variance(&pooled, V::PartToPart).unwrap(), 7.2, 1e-14);
    assert_eq!(pooled.options, options);
}

#[test]
fn the_nested_example_of_minitab() {
    // "Example of Nested Gage R&R Study", support.minitab.com: three
    // operators, ten parts each, two repeats. Only the tables are
    // published, so readings are made here that have the published mean
    // squares: operators at -a, 0, a give 20·2a²; half of the parts at +b,
    // half at -b give 60·b²; repeats at ±c give 60·c².
    let a = (1.30922_f64 * 2.0 / 40.0).sqrt();
    let b = (5.04758_f64 * 27.0 / 60.0).sqrt();
    let c = (0.14601_f64 * 30.0 / 60.0).sqrt();
    let sign = |i: i32| if i % 2 == 0 { 1.0 } else { -1.0 };
    let mut readings = Vec::new();
    for (o, p, r) in (0..60).map(|i| (i / 20, i / 2 % 10, i % 2)) {
        readings.push(GaugeReading {
            part: p.to_string(),
            operator: o.to_string(),
            value: 12.0 + f64::from(o - 1) * a + sign(p) * b + sign(r) * c,
        });
    }
    let study = nested_gauge_study(&readings, &GaugeOptions::default()).unwrap();
    let f = |i: usize| value(study.anova[i].f.as_ref().unwrap());
    close(f(0), 0.2594, 5e-5);
    close(f(1), 34.5709, 2e-3);
    close(value(study.anova[0].p_value.as_ref().unwrap()), 0.773, 5e-4);
    close(study.anova[3].sum_of_squares, 143.283, 1e-3);
    use VarianceSource as V;
    for (source, expected) in [
        (
            V::GaugeRepeatabilityReproducibility,
            [0.14601, 5.62, 2.29265, 23.71],
        ),
        (V::PartToPart, [2.45079, 94.38, 9.39300, 97.15]),
        (V::Total, [2.59679, 100.0, 9.66874, 100.0]),
    ] {
        // The published mean squares carry five digits.
        let c = study.component(source).unwrap();
        close(c.variance, expected[0], 1.5e-5);
        close(value(&c.percent_contribution), expected[1], 5e-3);
        close(c.study_variation, expected[2], 5e-5);
        close(value(&c.percent_study_variation), expected[3], 5e-3);
    }
    let reproducibility = study.component(V::Reproducibility).unwrap();
    assert_eq!(reproducibility.variance, 0.0);
    assert!(reproducibility.truncated);
    assert_eq!(study.distinct_categories, Some(5));
}

#[test]
fn the_nested_machines_of_the_nist_handbook() {
    // NIST/SEMATECH e-Handbook 3.2.3.3: five machines, two operators
    // within each, five samples; machines take the place of operators.
    const DAY: [[f64; 5]; 5] = [
        [0.125, 0.118, 0.123, 0.126, 0.118],
        [0.127, 0.122, 0.125, 0.128, 0.129],
        [0.125, 0.120, 0.125, 0.126, 0.127],
        [0.126, 0.124, 0.124, 0.127, 0.120],
        [0.128, 0.119, 0.126, 0.129, 0.121],
    ];
    const NIGHT: [[f64; 5]; 5] = [
        [0.124, 0.116, 0.122, 0.126, 0.125],
        [0.128, 0.125, 0.121, 0.129, 0.123],
        [0.127, 0.119, 0.124, 0.125, 0.114],
        [0.126, 0.125, 0.126, 0.130, 0.124],
        [0.129, 0.120, 0.125, 0.124, 0.117],
    ];
    let mut readings = Vec::new();
    for (shift, table) in [("day", DAY), ("night", NIGHT)] {
        for (machine, value) in table.iter().flat_map(|row| row.iter().enumerate()) {
            readings.push(GaugeReading {
                part: shift.to_owned(),
                operator: machine.to_string(),
                value: *value,
            });
        }
    }
    let study = nested_gauge_study(&readings, &GaugeOptions::default()).unwrap();
    let row = |i: usize| &study.anova[i];
    close(row(0).sum_of_squares, 3.03e-4, 5e-7);
    close(row(1).sum_of_squares, 1.86e-5, 5e-8);
    close(row(2).sum_of_squares, 3.46e-4, 5e-7);
    close(value(row(0).f.as_ref().unwrap()), 20.38, 5e-3);
    // Printed there as 0.428, from a residual mean square rounded to
    // 8.70e-6. Its own sums give (1.86e-5/5)/(3.46e-4/40) = 0.4301.
    let f = (1.86e-5 / 5.0) / (3.46e-4 / 40.0);
    close(value(row(1).f.as_ref().unwrap()), f, 5e-4);
}

#[test]
fn one_operator_only() {
    // The SiRstv data of NIST, its instruments taken as parts: certified
    // mean squares 1.27865654e-2 and 1.0831828e-2 with five repeats.
    let table = [
        [196.3052, 196.1240, 196.1890, 196.2569, 196.3403],
        [196.3042, 196.3825, 196.1669, 196.3257, 196.0422],
        [196.1303, 196.2005, 196.2889, 196.0343, 196.1811],
        [196.2795, 196.1748, 196.1494, 196.1485, 195.9885],
        [196.2119, 196.1051, 196.1850, 196.0052, 196.2090],
    ];
    let readings = readings(&table, 1);
    let study = single_operator_gauge_study(&readings, &GaugeOptions::default()).unwrap();
    let f = study.anova[0].f.as_ref().unwrap();
    close(value(f), 1.180_462_374_402_55, 1e-9);
    let part = study.component(VarianceSource::PartToPart).unwrap();
    let expected = (1.278_656_54e-2 - 1.083_182_8e-2) / 5.0;
    close(part.variance, expected, 1e-12);
    assert_eq!(study.component(VarianceSource::Reproducibility), None);
    assert_eq!(study.distinct_categories, Some(1));
}

#[test]
fn simulated_gauges_give_back_their_variances() {
    // 2000 studies with the variances 4 for parts, 2 for operators, 1 for
    // the interaction and 0.5 for repeats. The estimates from the mean
    // squares are unbiased as long as they are not cut at zero, so their
    // mean lies within four of its own standard errors.
    let mut rng = Rng::new(2026);
    let options = GaugeOptions {
        interaction_alpha: 1.0,
        ..GaugeOptions::default()
    };
    let (p, o, r) = (6.0, 4.0, 2.0);
    let mut estimates: [Vec<f64>; 4] = Default::default();
    for _ in 0..2000 {
        let parts: Vec<f64> = (0..6).map(|_| 2.0 * rng.normal()).collect();
        let mut readings = Vec::new();
        for operator in 0..4 {
            let shift = 2.0_f64.sqrt() * rng.normal();
            for (i, part) in parts.iter().enumerate() {
                let cell = 50.0 + shift + part + rng.normal();
                readings.extend((0..2).map(|_| GaugeReading {
                    part: i.to_string(),
                    operator: operator.to_string(),
                    value: cell + 0.5_f64.sqrt() * rng.normal(),
                }));
            }
        }
        let study = crossed_gauge_study(&readings, &options).unwrap();
        let ms = |i: usize| study.anova[i].mean_square.unwrap();
        use VarianceSource as V;
        for (list, (source, estimate)) in estimates.iter_mut().zip([
            (V::PartToPart, (ms(0) - ms(2)) / (o * r)),
            (V::Operator, (ms(1) - ms(2)) / (p * r)),
            (V::OperatorByPart, (ms(2) - ms(3)) / r),
            (V::Repeatability, ms(3)),
        ]) {
            let c = study.component(source).unwrap();
            assert_eq!(c.variance, estimate.max(0.0));
            assert_eq!(c.truncated, estimate < 0.0);
            list.push(estimate);
        }
    }
    for (list, truth) in estimates.iter().zip([4.0, 2.0, 1.0, 0.5]) {
        let n = list.len() as f64;
        let mean = list.iter().sum::<f64>() / n;
        let variance = list.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
        close(mean, truth, 4.0 * (variance / n).sqrt());
    }
}

#[test]
fn studies_that_are_not_complete_are_refused() {
    type Study = fn(&[GaugeReading], &GaugeOptions) -> Result<GaugeStudy, MetricsError>;
    let options = GaugeOptions::default();
    let code = |study: Study, readings: &[GaugeReading]| {
        let error = study(readings, &options).unwrap_err();
        assert!(!error.to_string().is_empty());
        error.code().to_owned()
    };
    let full = readings(&AIAG, 3);
    let keep = |f: &dyn Fn(&GaugeReading) -> bool| -> Vec<GaugeReading> {
        full.iter().filter(|r| f(r)).cloned().collect()
    };
    let one_operator = keep(&|r| r.operator == "0");
    let one_part = keep(&|r| r.part == "00");
    let gap = keep(&|r| r.operator != "1" || r.part != "03");
    let once = readings(&[[1.0, 2.0], [3.0, 4.0]], 2);
    for study in [crossed_gauge_study as Study, nested_gauge_study] {
        assert_eq!(code(study, &[]), "no-readings");
        assert_eq!(code(study, &one_operator), "single-operator");
        assert_eq!(code(study, &one_part), "single-part");
        assert_eq!(code(study, &full[1..]), "unbalanced-study");
        assert_eq!(code(study, &once), "single-repeat");
    }
    assert_eq!(code(crossed_gauge_study, &gap), "incomplete-study");
    assert_eq!(code(nested_gauge_study, &gap), "unbalanced-study");
    let single = single_operator_gauge_study as Study;
    assert_eq!(code(single, &full), "several-operators");
    assert_eq!(code(single, &one_operator[..3]), "single-part");
    let mut broken = full.clone();
    broken[0].value = f64::NAN;
    assert_eq!(code(crossed_gauge_study, &broken), "not-finite");
    let wrong = GaugeOptions {
        tolerance: Some(0.0),
        ..options
    };
    assert!(crossed_gauge_study(&full, &wrong).is_err());
}

#[test]
fn a_gauge_without_variation() {
    // The same inexact decimal everywhere: no variance, no percentages.
    let flat = readings(&[[0.1; 4]; 3], 2);
    let study = crossed_gauge_study(&flat, &GaugeOptions::default()).unwrap();
    let total = study.component(VarianceSource::Total).unwrap();
    assert_eq!(total.variance, 0.0);
    let percent = &total.percent_contribution;
    assert_eq!(percent.reason(), Some(reason::ZERO_VARIANCE));
    assert_eq!(study.distinct_categories, None);
    // Parts differ, the gauge repeats exactly: nothing to divide by.
    let exact = readings(&[[0.1; 4], [0.3; 4]], 2);
    let study = crossed_gauge_study(&exact, &GaugeOptions::default()).unwrap();
    assert_eq!(study.category_ratio.reason(), Some(reason::ZERO_VARIANCE));
    let part = study.component(VarianceSource::PartToPart).unwrap();
    close(part.variance, 0.02, 1e-15);
    let json = serde_json::to_string(&study).unwrap();
    assert!(json.contains(r#""f":{"undefined":"zero-variance"}"#));
    assert_eq!(serde_json::from_str::<GaugeStudy>(&json).unwrap(), study);
}
