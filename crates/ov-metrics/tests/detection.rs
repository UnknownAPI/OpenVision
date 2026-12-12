//! Matching and average precision against published examples, cases made by
//! hand and the second implementation in `reference/detection.mjs`.

#![allow(clippy::unwrap_used)]

use ov_metrics::detection::{
    ApMethod, DetectionOptions, ImageObjects, PredictedObject, PredictionFate, TruthObject,
    average_precision, detection_counts, evaluate_detection, match_objects,
};
use ov_metrics::overlap::{AxisBox, box_iou};
use ov_metrics::{Metric, reason};

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected}"
    );
}

fn found(class: &str, score: f64) -> PredictedObject {
    PredictedObject {
        class: class.to_owned(),
        score,
    }
}

fn truth(class: &str, ignore: bool) -> TruthObject {
    TruthObject {
        class: class.to_owned(),
        ignore,
    }
}

#[test]
fn average_precision_of_a_published_example() {
    // R. Padilla, github.com/rafaelpadilla/Object-Detection-Metrics: 24
    // detections of 15 objects; 26.84 % with 11 points, 24.56 % with all.
    let ranked: Vec<(f64, bool)> = [
        (0.95, true),
        (0.95, false),
        (0.91, true),
        (0.88, false),
        (0.84, false),
        (0.80, false),
        (0.78, false),
        (0.74, false),
        (0.71, false),
        (0.70, true),
        (0.67, false),
        (0.62, true),
        (0.54, true),
        (0.48, true),
        (0.45, false),
        (0.45, false),
        (0.44, false),
        (0.44, false),
        (0.43, false),
        (0.38, false),
        (0.35, false),
        (0.23, false),
        (0.18, true),
        (0.14, false),
    ]
    .into();
    let ap = |method| {
        let ap = average_precision(&ranked, 15, method).unwrap();
        ap.value().unwrap()
    };
    close(ap(ApMethod::Voc2007ElevenPoint), 0.2684, 5e-5);
    // The second is cut, not rounded: the fraction below is 0.24569.
    close(ap(ApMethod::VocAllPoints), 0.2456, 1.0e-4);
    // Exactly: precisions 1, 2/3, then 3/7 four times, 7/23, each a
    // fifteenth of recall.
    let exact = (1.0 + 2.0 / 3.0 + 4.0 * 3.0 / 7.0 + 7.0 / 23.0) / 15.0;
    close(ap(ApMethod::VocAllPoints), exact, 1e-15);
    // Recalls to 0.06 (7), to 0.13 (7), to 0.40 (27), to 0.46 (6).
    let coco = (7.0 + 7.0 * 2.0 / 3.0 + 27.0 * 3.0 / 7.0 + 6.0 * 7.0 / 23.0) / 101.0;
    close(ap(ApMethod::Coco101Point), coco, 1e-15);
}

#[test]
fn ends_of_average_precision() {
    for method in [
        ApMethod::Voc2007ElevenPoint,
        ApMethod::VocAllPoints,
        ApMethod::Coco101Point,
    ] {
        let ap = |list: &[(f64, bool)], n| average_precision(list, n, method);
        close(
            ap(&[(0.9, true), (0.8, true)], 2).unwrap().value().unwrap(),
            1.0,
            1e-15,
        );
        assert_eq!(ap(&[], 3).unwrap(), Metric::Value(0.0));
        let none = ap(&[(0.9, false)], 0).unwrap();
        assert_eq!(none.reason(), Some(reason::NO_POSITIVES));
        assert!(ap(&[(0.9, true)], 0).is_ok());
        assert!(ap(&[(0.9, true), (0.8, true)], 1).is_err());
        assert!(ap(&[(f64::NAN, true)], 1).is_err());
    }
}

#[test]
fn every_fate_of_a_prediction() {
    let image = ImageObjects {
        predictions: vec![
            found("a", 0.5), // overlaps truth 0 best, but comes second
            found("a", 0.9), // takes truth 0
            found("a", 0.4), // truth 0 is gone, truth 1 is still free
            found("b", 0.8), // right place, wrong class
            found("a", 0.3), // in the ignored region
            found("a", 0.2), // there too
            found("a", 0.1), // beyond the limit of five
        ],
        truths: vec![truth("a", false), truth("a", false), truth("a", true)],
    };
    let overlaps = [
        [0.9, 0.0, 0.0],
        [0.8, 0.6, 0.0],
        [0.7, 0.5, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.6],
        [0.0, 0.0, 0.5],
        [1.0, 1.0, 1.0],
    ];
    let matching = match_objects(&image, 0.5, Some(5), |p, t| overlaps[p][t]).unwrap();
    use PredictionFate::{Duplicate, Ignored, Matched, OverLimit, Unmatched};
    assert_eq!(
        matching.predictions,
        [
            Duplicate {
                truth: 0,
                overlap: 0.9
            },
            Matched {
                truth: 0,
                overlap: 0.8
            },
            Matched {
                truth: 1,
                overlap: 0.5
            },
            Unmatched,
            Ignored {
                truth: 2,
                overlap: 0.6
            },
            Ignored {
                truth: 2,
                overlap: 0.5
            },
            OverLimit,
        ]
    );
    assert_eq!(matching.truths, [Some(1), Some(2), None]);
    let pair = || [(&image, &matching)];
    let all = detection_counts(pair(), None, 0.0);
    assert_eq!((all.true_positives, all.false_positives), (2, 2));
    assert_eq!(
        (all.duplicates, all.false_negatives, all.ignored),
        (1, 0, 2)
    );
    assert_eq!(all.precision.value(), Some(0.5));
    // From 0.5 on, for one class: one right, one duplicate, one missed.
    let high = detection_counts(pair(), Some("a"), 0.5);
    assert_eq!((high.true_positives, high.false_positives), (1, 1));
    assert_eq!(high.recall.value(), Some(0.5));
    let other = detection_counts(pair(), Some("c"), 0.5);
    assert_eq!(
        other.precision.metric.reason(),
        Some(reason::NO_PREDICTIONS)
    );
    assert_eq!(other.recall.metric.reason(), Some(reason::NO_POSITIVES));
}

/// The generator of `reference/detection.mjs`, value for value.
struct Generator(u64);

impl Generator {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0 * 48_271 % 2_147_483_647;
        self.0 % n
    }

    fn at(&mut self, n: u64, offset: f64) -> f64 {
        self.below(n) as f64 + offset
    }
}

type Boxes = (Vec<AxisBox>, Vec<AxisBox>);

fn generated() -> (Vec<ImageObjects>, Vec<Boxes>) {
    const CLASSES: [&str; 3] = ["bolt", "nut", "washer"];
    let mut g = Generator(20_251_212);
    let mut images = Vec::new();
    let mut boxes = Vec::new();
    let anywhere = |g: &mut Generator| AxisBox {
        x: g.at(60, 0.0),
        y: g.at(60, 0.0),
        width: g.at(30, 10.0),
        height: g.at(30, 10.0),
    };
    for _ in 0..40 {
        let mut image = ImageObjects::default();
        let (mut predicted, mut there) = (Vec::new(), Vec::new());
        for _ in 0..g.below(7) {
            let class = CLASSES[g.below(3) as usize];
            there.push(anywhere(&mut g));
            image.truths.push(truth(class, g.below(8) == 0));
        }
        for (t, b) in image.truths.iter().zip(&there) {
            for _ in 0..g.below(3) {
                let other = g.below(10) == 0;
                let class = if other {
                    CLASSES[g.below(3) as usize]
                } else {
                    &t.class
                };
                let score = g.below(50) as f64 / 50.0;
                image.predictions.push(found(class, score));
                predicted.push(AxisBox {
                    x: g.at(7, b.x - 3.0),
                    y: g.at(7, b.y - 3.0),
                    width: g.at(7, b.width - 3.0),
                    height: g.at(7, b.height - 3.0),
                });
            }
        }
        for _ in 0..g.below(3) {
            let class = CLASSES[g.below(3) as usize];
            let score = g.below(50) as f64 / 50.0;
            image.predictions.push(found(class, score));
            predicted.push(anywhere(&mut g));
        }
        images.push(image);
        boxes.push((predicted, there));
    }
    (images, boxes)
}

#[test]
fn agrees_with_a_second_implementation() {
    let (images, boxes) = generated();
    let evaluate = |options: &DetectionOptions| {
        evaluate_detection(&images, options, |i, p, t| {
            let iou = box_iou(&boxes[i].0[p], &boxes[i].1[t]).unwrap();
            iou.value().unwrap()
        })
        .unwrap()
    };
    let at_half = |method| DetectionOptions {
        iou_thresholds: vec![0.5],
        method,
        most_per_class: None,
    };
    let coco = evaluate(&DetectionOptions::coco());
    let half = &coco.thresholds[0];
    let objects: u64 = half.per_class.values().map(|c| c.objects).sum();
    let predictions: u64 = half.per_class.values().map(|c| c.predictions).sum();
    assert_eq!((objects, predictions), (114, 183));
    let mut one = DetectionOptions::coco();
    one.most_per_class = Some(1);
    // Printed by tests/reference/detection.mjs.
    for (mean, expected) in [
        (
            evaluate(&at_half(ApMethod::Voc2007ElevenPoint)).mean,
            0.398_436_962_341_282,
        ),
        (
            evaluate(&at_half(ApMethod::VocAllPoints)).mean,
            0.391_761_572_273_049,
        ),
        (half.mean.clone(), 0.391_376_823_493_573),
        (coco.thresholds[5].mean.clone(), 0.109_066_835_013_131),
        (coco.mean.clone(), 0.160_816_934_206_419),
        (evaluate(&one).mean, 0.111_058_056_964_077),
    ] {
        close(mean.value().unwrap(), expected, 1e-12);
        assert_eq!(mean.undefined, 0);
    }
}

#[test]
fn classes_without_objects_are_left_out() {
    let images = [ImageObjects {
        predictions: vec![found("ghost", 0.9), found("a", 0.8)],
        truths: vec![truth("a", false), truth("c", true)],
    }];
    let options = DetectionOptions::coco();
    let report = evaluate_detection(&images, &options, |_, _, _| 1.0).unwrap();
    assert_eq!(report.mean.value(), Some(1.0));
    assert_eq!((report.mean.defined, report.mean.undefined), (10, 20));
    let json = serde_json::to_string(&report.options).unwrap();
    assert!(json.contains("coco_101_point"), "{json}");
    let none = evaluate_detection(&[], &options, |_, _, _| 0.0).unwrap();
    assert_eq!(none.mean.metric.reason(), Some(reason::NOTHING_DEFINED));
    assert!(evaluate_detection(&images, &options, |_, _, _| f64::NAN).is_err());
    let zero = DetectionOptions {
        iou_thresholds: vec![0.0],
        ..options
    };
    assert!(evaluate_detection(&images, &zero, |_, _, _| 1.0).is_err());
}
