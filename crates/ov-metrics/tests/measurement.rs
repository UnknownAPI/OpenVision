//! Measurement errors, linearity and stability against published studies
//! and hand calculations.

#![allow(clippy::unwrap_used)]

use ov_metrics::measurement::{
    ReferencedReading, StatedReading, TimedReading, linearity_study, measurement_errors,
    normalised_errors, stability_study,
};
use ov_metrics::{Metric, reason};

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected}"
    );
}

fn value(metric: &Metric) -> f64 {
    metric.value().unwrap()
}

fn referenced(measured: f64, reference: f64) -> ReferencedReading {
    ReferencedReading {
        measured,
        reference,
        group: None,
    }
}

#[test]
fn a_published_linearity_study() {
    // "The Calculations Behind a Gage Linearity Study", SPC for Excel,
    // spcforexcel.com: five parts, ten readings each.
    const TABLE: [(f64, [f64; 10]); 5] = [
        (7.0, [7.7, 7.5, 7.4, 7.5, 7.7, 7.3, 7.5, 7.5, 7.4, 7.4]),
        (9.0, [10.1, 8.9, 9.2, 10.0, 8.8, 8.9, 8.9, 8.9, 8.9, 9.0]),
        (
            11.0,
            [10.8, 10.7, 10.9, 10.9, 11.0, 11.1, 11.0, 11.1, 11.4, 11.3],
        ),
        (
            13.0,
            [12.6, 12.7, 12.8, 12.7, 12.8, 12.8, 12.8, 12.7, 12.8, 12.5],
        ),
        (
            15.0,
            [14.1, 14.3, 14.5, 14.3, 14.4, 14.5, 14.5, 14.5, 14.6, 14.2],
        ),
    ];
    let readings: Vec<ReferencedReading> = TABLE
        .iter()
        .flat_map(|(reference, row)| row.iter().map(|m| referenced(*m, *reference)))
        .collect();
    let study = linearity_study(&readings, 0.95).unwrap();
    let fit = &study.fit;
    close(fit.slope, -0.132, 5e-4);
    close(fit.intercept, 1.408, 5e-4);
    close(value(&fit.residual_standard_deviation), 0.253, 5e-4);
    close(value(&fit.slope_t), -10.43, 5e-3);
    close(value(&fit.slope_p_value), 6.2e-14, 5e-16);
    let band = fit.at(7.0, 0.95).unwrap();
    close(value(&band.lower), 0.3594, 5e-5);
    close(value(&band.upper), 0.60863, 5e-5);
    for (reference, expected) in study
        .references
        .iter()
        .zip([0.49, 0.16, 0.02, -0.28, -0.61])
    {
        close(value(&reference.bias.mean), expected, 1e-12);
    }
    // By hand for reference 13: the errors -0.4 -0.3 -0.2 -0.3 -0.2 -0.2
    // -0.2 -0.3 -0.2 -0.5 have Σ(e + 0.28)² = 0.0960, s = 0.10328,
    // t = -0.28/(0.10328/√10) = -8.573.
    close(value(&study.references[3].bias.t), -8.573, 5e-4);
    let one = linearity_study(&readings[..10], 0.95).unwrap_err();
    assert_eq!(one.code(), "too-few-references");
}

#[test]
fn flow_rates_of_the_nist_handbook() {
    // NIST/SEMATECH e-Handbook 6.3.2.2: ten batches, mean 50.81, mean
    // moving range 1.8778, limits 45.8159 and 55.8041. They use 3/1.128 =
    // 2.65957 for the rounded 2.66, which is 0.0008 wider here.
    let flow = [49.6, 47.6, 49.9, 51.3, 47.8, 51.2, 52.6, 52.4, 53.6, 52.1];
    let mut readings: Vec<TimedReading> = flow
        .iter()
        .enumerate()
        .map(|(i, value)| TimedReading {
            time: i as f64,
            value: *value,
        })
        .collect();
    let chart = stability_study(&readings).unwrap().chart;
    close(chart.center, 50.81, 1e-12);
    close(chart.mean_moving_range, 1.8778, 5e-5);
    close(chart.upper, 55.8041 + 0.0008, 1.5e-4);
    close(chart.lower, 45.8159 - 0.0008, 1.5e-4);
    assert!(chart.outside.is_empty());
    // A jump at the end: the ranges sum to 16.9 + 12.1, mean 2.9, limits
    // 52.027 ± 7.714. The order given does not matter, the time does.
    readings.push(TimedReading {
        time: 10.0,
        value: 64.2,
    });
    readings.reverse();
    let chart = stability_study(&readings).unwrap().chart;
    close(chart.mean_moving_range, 2.9, 1e-12);
    assert_eq!(chart.outside, [10]);
    let at_once = [TimedReading {
        time: 1.0,
        value: 2.0,
    }; 3];
    for refused in [&at_once[..], &[]] {
        let error = stability_study(refused).unwrap_err();
        assert_eq!(error.code(), "too-few-times");
    }
}

#[test]
fn errors_and_groups_by_hand() {
    let mut readings = vec![
        referenced(10.1, 10.0),
        referenced(9.7, 10.0),
        referenced(5.2, 5.0),
    ];
    readings[0].group = Some("width".to_owned());
    readings[1].group = Some("width".to_owned());
    let report = measurement_errors(&readings, 0.95).unwrap();
    // Errors 0.1, -0.3, 0.2: mean 0, MAE 0.2, RMS √(0.14/3), s √0.07.
    let all = &report.all;
    close(value(&all.signed.mean), 0.0, 1e-14);
    close(value(&all.mean_absolute), 0.2, 1e-14);
    close(value(&all.root_mean_square), (0.14_f64 / 3.0).sqrt(), 1e-14);
    close(
        value(&all.signed.standard_deviation),
        0.07_f64.sqrt(),
        1e-14,
    );
    close(value(&all.largest_absolute), 0.3, 1e-14);
    // t(0.975) with 2 degrees is 4.303: ± 4.303·√(0.07/3) = 0.6573.
    close(value(&all.bias.upper), 0.6573, 1e-4);
    let width = &report.groups["width"];
    close(value(&width.signed.mean), -0.1, 1e-14);
    assert_eq!(report.groups.len(), 1);
    let none = measurement_errors(&[], 0.95).unwrap();
    assert_eq!(none.all.mean_absolute.reason(), Some(reason::NO_ITEMS));
    assert!(measurement_errors(&[referenced(f64::NAN, 1.0)], 0.95).is_err());
}

#[test]
fn errors_in_units_of_their_uncertainty() {
    let stated = |error: f64, uncertainty, reference_uncertainty| StatedReading {
        measured: 100.0 + error,
        uncertainty,
        reference: 100.0,
        reference_uncertainty,
    };
    // √(0.3² + 0.4²) = 0.5: 0.25 gives 0.5, -0.75 gives -1.5.
    let result = normalised_errors(&[
        stated(0.25, 0.3, 0.4),
        stated(-0.75, 0.3, 0.4),
        stated(0.5, 0.0, 0.5),
        stated(0.1, 0.0, 0.0),
    ])
    .unwrap();
    close(value(&result.values[0]), 0.5, 1e-12);
    close(value(&result.values[1]), -1.5, 1e-12);
    assert_eq!(result.values[3].reason(), Some(reason::ZERO_UNCERTAINTY));
    let within = (result.within.numerator, result.within.denominator);
    assert_eq!(within, (2, 3));
    close(value(&result.largest_absolute), 1.5, 1e-12);
    assert!(normalised_errors(&[stated(0.1, -0.1, 0.0)]).is_err());
    let none = normalised_errors(&[]).unwrap();
    assert_eq!(none.within.metric.reason(), Some(reason::NO_ITEMS));
}
