//! Label maps small enough to count by eye.

#![allow(clippy::unwrap_used)]

use ov_metrics::detection::{
    ImageObjects, PredictedObject, TruthObject, detection_counts, match_objects,
};
use ov_metrics::segmentation::{PixelConfusion, RegionOverlaps};
use ov_metrics::{Ratio, reason};

fn classes(names: &[&str]) -> PixelConfusion {
    PixelConfusion::new(names.iter().map(|n| (*n).to_owned()).collect()).unwrap()
}

#[test]
fn pixels_by_hand() {
    let mut pixels = classes(&["background", "scratch", "dent", "stain"]);
    let truth = [0, 0, 0, 1, 1, 1, 2, 2];
    let prediction = [0, 0, 1, 1, 1, 0, 1, 9];
    let ignore = [false, false, false, false, false, false, false, true];
    pixels.add_maps(&truth, &prediction, Some(&ignore)).unwrap();
    let report = pixels.report();
    assert_eq!((report.pixels, report.ignored), (7, 1));
    assert_eq!(report.pixel_accuracy, Ratio::new(4, 7, ""));
    // Scratch: 2 right, 2 too many (one on background, one on the dent),
    // 1 missed.
    let scratch = &report.per_class["scratch"];
    assert_eq!(scratch.counts.false_positives, 2);
    assert_eq!(scratch.counts.false_negatives, 1);
    assert_eq!(scratch.counts.true_negatives, 2);
    assert_eq!(scratch.iou, Ratio::new(2, 5, ""));
    assert_eq!(scratch.dice, Ratio::new(4, 7, ""));
    assert_eq!(scratch.precision, Ratio::new(2, 4, ""));
    assert_eq!(scratch.recall, Ratio::new(2, 3, ""));
    // The dent was missed altogether: 0. The stain is not there: no value.
    let dent = &report.per_class["dent"];
    assert_eq!(dent.iou.value(), Some(0.0));
    assert_eq!(dent.precision.metric.reason(), Some(reason::NO_PREDICTIONS));
    let stain = &report.per_class["stain"];
    assert_eq!(stain.iou.metric.reason(), Some(reason::CLASS_ABSENT));
    // Background 2/4, scratch 2/5, dent 0.
    let mean = report.mean_iou.value().unwrap();
    assert!((mean - 0.3).abs() < 1e-15);
    assert_eq!((report.mean_iou.defined, report.mean_iou.undefined), (3, 1));
}

#[test]
fn wrong_maps_are_refused() {
    let mut pixels = classes(&["a", "b"]);
    assert!(pixels.add_maps(&[0, 1], &[0], None).is_err());
    assert!(pixels.add_maps(&[0], &[0], Some(&[])).is_err());
    assert!(pixels.add([(0, 2, false)]).is_err());
    assert!(pixels.add([(2, 0, false)]).is_err());
    assert!(PixelConfusion::new(vec!["a".to_owned(), "a".to_owned()]).is_err());
    let report = pixels.report();
    let why = report.pixel_accuracy.metric.reason();
    assert_eq!(why, Some(reason::NO_ITEMS));
    let why = report.mean_dice.metric.reason();
    assert_eq!(why, Some(reason::NOTHING_DEFINED));
}

#[test]
fn regions_are_matched_as_objects() {
    #[rustfmt::skip]
    let truth = [
        1, 1, 0, 0, 2, 2,
        1, 1, 0, 0, 2, 2,
    ];
    #[rustfmt::skip]
    let prediction = [
        5, 5, 5, 0, 0, 0,
        5, 5, 5, 7, 7, 7,
    ];
    let overlaps = RegionOverlaps::new(&truth, &prediction).unwrap();
    // 1 and 5 share 4 of 6 pixels, 2 and 7 share 2 of 5.
    assert_eq!(overlaps.iou(1, 5).value(), Some(4.0 / 6.0));
    assert_eq!(overlaps.iou(2, 7).value(), Some(2.0 / 5.0));
    assert_eq!(overlaps.iou(1, 7).value(), Some(0.0));
    assert_eq!(overlaps.iou(8, 9).reason(), Some(reason::EMPTY_UNION));
    let there: Vec<u32> = overlaps.truths().collect();
    let found: Vec<u32> = overlaps.predictions().collect();
    let region = || "region".to_owned();
    let object = TruthObject {
        class: region(),
        ignore: false,
    };
    let prediction = PredictedObject {
        class: region(),
        score: 1.0,
    };
    let image = ImageObjects {
        truths: vec![object; there.len()],
        predictions: vec![prediction; found.len()],
    };
    let iou = |p: usize, t: usize| overlaps.iou(there[t], found[p]).value().unwrap_or(0.0);
    let matching = match_objects(&image, 0.5, None, iou).unwrap();
    assert_eq!(matching.truths, [Some(0), None]);
    let c = detection_counts([(&image, &matching)], None, 0.0);
    let counts = (c.true_positives, c.false_positives, c.false_negatives);
    assert_eq!(counts, (1, 1, 1));
    assert!(RegionOverlaps::new(&truth, &[0]).is_err());
}
