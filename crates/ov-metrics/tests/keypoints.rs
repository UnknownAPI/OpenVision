//! Keypoints, similarity and angles by hand.

#![allow(clippy::unwrap_used)]

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use ov_metrics::keypoints::{
    KeypointPair, OksKeypoint, Visibility, angle_error, keypoint_report,
    object_keypoint_similarity, position_error, wrap_angle,
};
use ov_metrics::{Metric, Ratio, reason};

use Visibility::{Missing, Occluded, Visible};

fn pair(name: &str, visibility: Visibility, prediction: Option<[f64; 2]>) -> KeypointPair {
    KeypointPair {
        name: name.to_owned(),
        truth: if visibility == Missing {
            [f64::NAN; 2]
        } else {
            [10.0, 10.0]
        },
        visibility,
        prediction,
        scale: 50.0,
    }
}

#[test]
fn every_kind_of_keypoint_is_counted() {
    let pairs = [
        pair("tip", Visible, Some([13.0, 14.0])), // 5 away, 0.1 of 50
        pair("tip", Visible, Some([10.0, 20.0])), // 10 away, 0.2
        pair("tip", Visible, None),
        pair("tip", Occluded, Some([10.0, 10.0])),
        pair("tip", Missing, Some([0.0, 0.0])),
        pair("hole", Missing, None),
    ];
    let report = keypoint_report(&pairs, 0.1, false).unwrap();
    let tip = &report.per_name["tip"];
    assert_eq!((tip.visible, tip.occluded, tip.missing), (3, 1, 1));
    assert_eq!((tip.undetected, tip.unexpected), (1, 1));
    assert_eq!(tip.distance.mean, Metric::Value(7.5));
    assert_eq!(tip.normalised_distance.maximum, Metric::Value(0.2));
    // The limit itself is correct; the undetected point is not.
    assert_eq!(tip.correct, Ratio::new(1, 3, ""));
    let hole = &report.per_name["hole"];
    assert_eq!(hole.correct.metric.reason(), Some(reason::NO_ITEMS));
    assert_eq!(hole.distance.mean.reason(), Some(reason::NO_ITEMS));
    let with_hidden = keypoint_report(&pairs, 0.1, true).unwrap();
    assert_eq!(with_hidden.all.correct, Ratio::new(2, 4, ""));
    let mut wrong = pairs[0].clone();
    wrong.scale = 0.0;
    assert!(keypoint_report(&[wrong], 0.1, true).is_err());
    let nowhere = pair("tip", Visible, Some([f64::NAN, 0.0]));
    assert!(keypoint_report(&[nowhere], 0.1, true).is_err());
}

#[test]
fn similarity_by_hand() {
    // Area 2500 and σ 0.05: k = 0.1, 2·s²·k² = 50. A distance of 5 gives
    // exp(-25/50).
    let point = |visibility, prediction| OksKeypoint {
        truth: [10.0, 10.0],
        visibility,
        prediction,
        sigma: 0.05,
    };
    let points = [
        point(Visible, Some([13.0, 14.0])),
        point(Occluded, Some([10.0, 10.0])),
        point(Visible, None),
        point(Missing, Some([0.0, 0.0])),
    ];
    let oks = object_keypoint_similarity(&points, 2500.0).unwrap();
    let expected = ((-0.5_f64).exp() + 1.0) / 3.0;
    assert!((oks.value().unwrap() - expected).abs() < 1e-15);
    let none = object_keypoint_similarity(&points[3..], 2500.0).unwrap();
    assert_eq!(none.reason(), Some(reason::NO_ITEMS));
    assert!(object_keypoint_similarity(&points, 0.0).is_err());
}

#[test]
fn angles_and_positions() {
    assert_eq!(position_error(&[1.0, 2.0, 2.0], &[0.0; 3]), 3.0);
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-14, "{a} is not {b}");
    close(wrap_angle(3.0 * PI), PI);
    close(wrap_angle(-PI), PI);
    close(wrap_angle(-0.1 - TAU), -0.1);
    // 350° against 10° is -20°, not 340°.
    let degrees = f64::to_radians;
    let error = |a, b, n| angle_error(degrees(a), degrees(b), n).unwrap();
    close(error(350.0, 10.0, 1), degrees(-20.0));
    // A square part turned by 88° looks turned by -2°.
    close(error(88.0, 0.0, 4), degrees(-2.0));
    close(error(45.0, 0.0, 4), FRAC_PI_2 / 2.0);
    close(error(180.0, 0.0, 2), 0.0);
    assert!(angle_error(1.0, 0.0, 0).is_err());
    assert!(angle_error(f64::INFINITY, 0.0, 1).is_err());
}
