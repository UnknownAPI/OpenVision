//! Behaviour tests of the generated nodes. The cases are generated with the
//! nodes (`generated_nodes/cases.rs`, see tools/codegen.rs); the helpers in
//! `support` are written by hand.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]
// Generated cases loop over the accepted formats, sometimes only one.
#![allow(clippy::single_element_loop)]

#[path = "generated_nodes/support/mod.rs"]
mod support;

#[rustfmt::skip]
#[path = "generated_nodes/cases.rs"]
mod cases;

/// Hand-written checks beyond the generated ones.
mod behaviour {
    use ov_core::{PixelFormat, Value};

    use super::support::{image_of, run_outputs};

    /// The bright square (200) on a dark background (30): Otsu's level lies
    /// between the two, the mask is exactly the square, and the level is
    /// reported.
    #[test]
    fn otsu_separates_the_two_classes_and_reports_its_level() {
        let input = image_of(PixelFormat::Gray8);
        let outputs = run_outputs("opencv.imgproc.otsu_threshold", &input, &[]).unwrap();
        let level = outputs
            .iter()
            .find(|(p, _)| p.as_str() == "threshold")
            .unwrap();
        let Value::Float(level) = level.1 else {
            panic!("{:?}", level.1)
        };
        assert!((30.0..200.0).contains(&level), "{level}");
        let Value::Image(mask) = &outputs
            .iter()
            .find(|(p, _)| p.as_str() == "image")
            .unwrap()
            .1
        else {
            panic!()
        };
        for y in 0..mask.height() {
            for x in 0..mask.width() {
                let inside = (4..12).contains(&x) && (3..9).contains(&y);
                assert_eq!(mask.scalar_at(x, y), Some(if inside { 255.0 } else { 0.0 }));
            }
        }
    }

    /// RGB to gray uses the image's channel order: pure red is darker than
    /// pure green (0.299 vs 0.587), never swapped with blue (0.114).
    #[test]
    fn rgb_to_gray_reads_red_first() {
        let red = ov_core::Image::from_vec(1, 1, PixelFormat::Rgb8, vec![255, 0, 0]).unwrap();
        let blue = ov_core::Image::from_vec(1, 1, PixelFormat::Rgb8, vec![0, 0, 255]).unwrap();
        let gray = |image| {
            super::support::run("opencv.imgproc.rgb_to_gray", &image, &[])
                .unwrap()
                .scalar_at(0, 0)
                .unwrap()
        };
        assert_eq!(gray(red), 76.0);
        assert_eq!(gray(blue), 29.0);
    }

    /// A crop of a camera image (origin 100, 50 in `cam`): the result of a
    /// neighbourhood operation is in the same place of the same frame, and
    /// only the crop's own pixels are read (a constant crop stays constant).
    #[test]
    fn a_cropped_image_keeps_its_place_in_the_frame() {
        let crop = super::support::uniform_of(PixelFormat::Gray8, 80.0)
            .with_spatial(ov_core::ImageSpatial::at("cam", 100.0, 50.0));
        let output = super::support::run("opencv.imgproc.gaussian_blur", &crop, &[]).unwrap();
        assert_eq!(output.frame(), "cam");
        assert_eq!(output.spatial().origin(), (100.0, 50.0));
        assert_eq!(
            output.spatial().pixel_to_frame(1.0, 2.0),
            crop.spatial().pixel_to_frame(1.0, 2.0)
        );
        super::support::assert_uniform(&output, 80.0, PixelFormat::Gray8);
    }

    fn variant(ty: &str, variant: &str) -> Value {
        Value::enumeration(
            ov_core::TypeId::new(ty).unwrap(),
            ov_core::VariantId::new(variant).unwrap(),
        )
    }

    fn gray(width: u32, height: u32, value: impl Fn(u32, u32) -> u8) -> ov_core::Image {
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| value(x, y))
            .collect();
        ov_core::Image::from_vec(width, height, PixelFormat::Gray8, data)
            .unwrap()
            .with_frame("cam")
    }

    /// Rotating about the centre by 30°: the result is placed so that a
    /// bright block off the centre is still where it was in the frame.
    #[test]
    fn rotation_about_the_centre_is_placed_where_the_pixels_came_from() {
        let input = gray(64, 48, |x, y| {
            if (10..20).contains(&x) && (8..16).contains(&y) {
                200
            } else {
                30
            }
        });
        for angle in [30.0, -75.0, 180.0] {
            let output = super::support::run(
                "opencv.imgproc.rotate_about_centre",
                &input,
                &[("angle", Value::Float(angle))],
            )
            .unwrap();
            let centre = |image: &ov_core::Image| {
                let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
                for y in 0..image.height() {
                    for x in 0..image.width() {
                        if image.scalar_at(x, y).unwrap() > 115.0 {
                            let (fx, fy) = image
                                .spatial()
                                .pixel_to_frame(f64::from(x) + 0.5, f64::from(y) + 0.5);
                            sx += fx;
                            sy += fy;
                            n += 1.0;
                        }
                    }
                }
                (sx / n, sy / n)
            };
            let (a, b) = (centre(&input), centre(&output));
            assert!(
                (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5,
                "{angle}: {a:?} vs {b:?}"
            );
        }
    }

    /// The precise Euclidean distance inside a 7 × 7 block: 4 at its centre
    /// (the nearest zero pixel is 4 pixels away), 1 on its edge, 0 outside.
    #[test]
    fn distance_transform_measures_pixels_to_the_nearest_zero() {
        let mask = gray(15, 15, |x, y| {
            if (4..11).contains(&x) && (4..11).contains(&y) {
                255
            } else {
                0
            }
        });
        let field = super::support::run("opencv.imgproc.distance_transform", &mask, &[]).unwrap();
        assert_eq!(field.format(), PixelFormat::Gray32F);
        assert_eq!(field.float_at(7, 7), Some(4.0));
        assert_eq!(field.float_at(4, 7), Some(1.0));
        assert_eq!(field.float_at(2, 2), Some(0.0));
        let error = super::support::run(
            "opencv.imgproc.distance_transform",
            &mask,
            &[("metric", variant("opencv.distance_metric", "city_block"))],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-distance-mask"));
    }

    /// CLAHE with a high clip limit spreads a low-contrast ramp (100..=115)
    /// over a wider range.
    #[test]
    fn clahe_raises_local_contrast() {
        let ramp = gray(64, 64, |x, _| 100 + (x / 4) as u8);
        let out = super::support::run(
            "opencv.imgproc.clahe",
            &ramp,
            &[("clip_limit", Value::Float(40.0))],
        )
        .unwrap();
        let span = |image: &ov_core::Image| {
            let values: Vec<f64> = (0..64).map(|x| image.scalar_at(x, 32).unwrap()).collect();
            values.iter().cloned().fold(f64::MIN, f64::max)
                - values.iter().cloned().fold(f64::MAX, f64::min)
        };
        assert!(
            span(&out) > 2.0 * span(&ramp),
            "{} vs {}",
            span(&out),
            span(&ramp)
        );
    }

    /// A 3 × 3 kernel is applied as a correlation, row by row: weight
    /// (0, 2) — top right — reads the pixel above and to the right.
    #[test]
    fn convolution_weights_are_read_row_by_row() {
        let dot = gray(5, 5, |x, y| if (x, y) == (3, 1) { 90 } else { 0 });
        let out = super::support::run(
            "opencv.imgproc.convolve_3x3",
            &dot,
            &[("k11", Value::Float(0.0)), ("k02", Value::Float(1.0))],
        )
        .unwrap();
        assert_eq!(out.scalar_at(2, 2), Some(90.0));
        assert_eq!(out.scalar_at(3, 1), Some(0.0));
    }

    /// Gamma 2 maps 128 to round(255 × (128/255)²) = 64; 0 and 255 stay.
    #[test]
    fn gamma_follows_its_formula() {
        let image = gray(3, 1, |x, _| [0, 128, 255][x as usize]);
        let out = super::support::run("opencv.core.gamma", &image, &[("gamma", Value::Float(2.0))])
            .unwrap();
        assert_eq!(out.row(0), [0, 64, 255]);
    }

    /// Extract Channel uses OpenVision's channel order: red is the first byte.
    #[test]
    fn extract_channel_reads_red_first() {
        let image =
            ov_core::Image::from_vec(1, 1, PixelFormat::Rgba8, vec![10, 20, 30, 40]).unwrap();
        for (channel, value) in [
            ("red", 10.0),
            ("green", 20.0),
            ("blue", 30.0),
            ("alpha", 40.0),
        ] {
            let out = super::support::run(
                "opencv.core.extract_channel",
                &image,
                &[("channel", variant("opencv.colour_channel", channel))],
            )
            .unwrap();
            assert_eq!(out.scalar_at(0, 0), Some(value), "{channel}");
        }
        let rgb = ov_core::Image::from_vec(1, 1, PixelFormat::Rgb8, vec![10, 20, 30]).unwrap();
        let error = super::support::run(
            "opencv.core.extract_channel",
            &rgb,
            &[("channel", variant("opencv.colour_channel", "alpha"))],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-channel"));
    }
}
