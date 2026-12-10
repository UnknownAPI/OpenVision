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
                let inside = (6..18).contains(&x) && (4..12).contains(&y);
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
}
