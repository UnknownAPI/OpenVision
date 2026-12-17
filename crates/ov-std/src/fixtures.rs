//! Fixtures: the pose of a part (a coordinate frame) in an image.
//!
//! A `std.fixture` holds the transform from the fixture frame to the image
//! frame and the source of the image it was found in. A *static* fixture is
//! a constant without source and fits every image of its frame; a *dynamic*
//! one is found in an image and fits only images of the same acquisition;
//! a *nested* one is placed relative to another fixture. The only way from a
//! fixture to coordinates on an image is `std.fixture.pose_for`, which checks
//! both, so a pose found in one image cannot silently be applied to another.

use std::f64::consts::PI;

use ov_core::{
    FieldDefinition, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, RegistryError, Type,
    TypeDefinition, TypeId, Value, core_types, stateless,
};

use crate::frames::{TRANSFORM, Tf};
use crate::geometry::check_frame_name;

pub const FIXTURE: TypeId = TypeId::from_static("std.fixture");

const CATEGORY: &str = "Fixtures";

/// Below this relative difference of the principal moments a region has no
/// orientation (a disc, a square).
const ISOTROPIC: f64 = 1e-3;

fn types() -> Vec<TypeDefinition> {
    vec![TypeDefinition::structure(
        FIXTURE,
        "Fixture",
        "The pose of a part in an image: the transform from the fixture frame (`pose.from`) \
         to the image frame (`pose.to`), and the source of the image it was found in (none \
         for a static fixture, which fits every image of that frame).",
        vec![
            FieldDefinition::new(FieldId::from_static("pose"), "Pose", TRANSFORM)
                .with_description("From the fixture frame to the image frame."),
            FieldDefinition::new(
                FieldId::from_static("source"),
                "Source",
                Type::optional(core_types::INT.into()),
            )
            .with_description("The acquisition the pose was found in; none for a static fixture.")
            .with_default(Literal::Null),
        ],
    )]
}

#[derive(Debug)]
pub(crate) struct Fixture {
    pub(crate) pose: Tf,
    pub(crate) source: Option<i64>,
}

impl Fixture {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let s = value.as_struct().ok_or("not a fixture")?;
        let pose = Tf::read(s.field("pose").ok_or("there is no pose")?)?;
        let source = match s.field("source") {
            Some(Value::Optional(optional)) => match optional.value() {
                Some(Value::Int(source)) => Some(*source),
                None => None,
                Some(_) => return Err("the source is not an integer".into()),
            },
            _ => return Err("there is no source".into()),
        };
        Ok(Fixture { pose, source })
    }

    pub(crate) fn value(&self) -> Result<Value, NodeError> {
        let source = match self.source {
            Some(source) => Value::some(Value::Int(source)),
            None => Value::none(core_types::INT.into()),
        };
        Ok(Value::structure(
            FIXTURE,
            vec![
                (FieldId::from_static("pose"), self.pose.value()?),
                (FieldId::from_static("source"), source),
            ],
        ))
    }

    /// The transform from the fixture frame to the frame of `image`, after
    /// checking that the fixture belongs to the image.
    pub(crate) fn pose_for(&self, image: &Image) -> Result<Tf, NodeError> {
        if self.pose.to != image.frame() {
            return Err(NodeError::invalid_input(format!(
                "the fixture places frame `{}` in frame `{}` but the image is in `{}`",
                self.pose.from,
                self.pose.to,
                image.frame()
            ))
            .with_code("frame-mismatch"));
        }
        if let Some(source) = self.source {
            let actual = image_source(image)?;
            if source != actual {
                return Err(NodeError::invalid_input(format!(
                    "the fixture was found in another image (source {source}) than this one \
                     (source {actual}); locate it in this image"
                ))
                .with_code("stale-fixture"));
            }
        }
        Ok(self.pose.clone())
    }
}

fn image_source(image: &Image) -> Result<i64, NodeError> {
    i64::try_from(image.source())
        .map_err(|_| NodeError::internal("the image source exceeds the integer range"))
}

fn check_fixture(value: &Value) -> Result<(), String> {
    let fixture = Fixture::read(value)?;
    if fixture.pose.from == fixture.pose.to {
        return Err(format!(
            "the fixture frame and the image frame are both `{}`",
            fixture.pose.from
        ));
    }
    if fixture.source.is_some_and(|s| s < 0) {
        return Err("the source is negative".into());
    }
    Ok(())
}

/// Centroid and orientation of the non-zero pixels of a gray8 image, in the
/// image's frame. The orientation is the principal axis, pointing towards
/// the heavier tail of the distribution (third moment), so it is unique for
/// asymmetric parts.
pub(crate) struct Moments {
    pub(crate) count: u64,
    pub(crate) cx: f64,
    pub(crate) cy: f64,
    /// `None` when the region has no distinct principal axis.
    pub(crate) angle: Option<f64>,
}

pub(crate) fn moments(image: &Image) -> Result<Moments, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "locating needs a gray8 mask but received {}; threshold the image first",
            image.format()
        )));
    }
    let spatial = image.spatial();
    if !spatial.to_frame.is_similarity() {
        return Err(NodeError::invalid_input(format!(
            "the mask's pixels are mapped into frame `{}` with different scales or a shear;              a pose needs a mapping that keeps angles (translation, rotation, uniform scale)",
            spatial.frame
        ))
        .with_code("pixel-mapping-unsupported"));
    }
    let (mut n, mut sx, mut sy) = (0u64, 0.0, 0.0);
    for (j, row) in image.rows().enumerate() {
        for (i, &p) in row.iter().enumerate() {
            if p != 0 {
                n += 1;
                sx += i as f64;
                sy += j as f64;
            }
        }
    }
    if n == 0 {
        return Ok(Moments {
            count: 0,
            cx: 0.0,
            cy: 0.0,
            angle: None,
        });
    }
    let (mx, my) = (sx / n as f64, sy / n as f64);
    let (mut m20, mut m02, mut m11) = (0.0, 0.0, 0.0);
    for (j, row) in image.rows().enumerate() {
        for (i, &p) in row.iter().enumerate() {
            if p != 0 {
                let (dx, dy) = (i as f64 - mx, j as f64 - my);
                m20 += dx * dx;
                m02 += dy * dy;
                m11 += dx * dy;
            }
        }
    }
    let spread = m20 + m02;
    let anisotropy = ((m20 - m02).powi(2) + 4.0 * m11 * m11).sqrt();
    let angle = if spread == 0.0 || anisotropy <= ISOTROPIC * spread {
        None
    } else {
        let mut theta = 0.5 * (2.0 * m11).atan2(m20 - m02);
        let (sin, cos) = theta.sin_cos();
        let mut skew = 0.0;
        for (j, row) in image.rows().enumerate() {
            for (i, &p) in row.iter().enumerate() {
                if p != 0 {
                    let along = (i as f64 - mx) * cos + (j as f64 - my) * sin;
                    skew += along * along * along;
                }
            }
        }
        if skew < 0.0 {
            theta += PI;
        }
        Some(theta)
    };
    // Pixel centres, in the image's frame; directions turn with the frame.
    let (cx, cy) = spatial.pixel_to_frame(mx + 0.5, my + 0.5);
    let turn = spatial.to_frame.rotation();
    Ok(Moments {
        count: n,
        cx,
        cy,
        angle: angle.map(|a| a + turn),
    })
}

fn input_fixture(ctx: &ov_core::ExecContext<'_>, port: &str) -> Result<Fixture, NodeError> {
    Fixture::read(ctx.input_value(port)?).map_err(NodeError::internal)
}

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn register_nodes(r: &mut Registrar) {
    r.register_node(
        node(
            "std.fixture.locate",
            "Locate Part",
            "Determines the position and orientation of a part from the \
            foreground (non-zero) pixels of a mask, as a fixture. The origin \
            of the fixture's frame is their centroid and its x axis their \
            principal axis, pointing towards the longer tail of the part (for a \
            part symmetric end to end, that direction is arbitrary). \
            Fails with `localization-failed` when there are fewer foreground \
            pixels than Minimum Area, and with `localization-ambiguous` when \
            Orient is set and the region has no distinct axis, such as a disc. \
            An earlier pose is never used instead.",
        )
        .with_input(input("mask", "Mask", core_types::IMAGE))
        .with_input(
            input("frame", "Fixture Frame", core_types::STRING)
                .with_default(Literal::String("part".into()))
                .with_description("The name of the frame the fixture defines."),
        )
        .with_input(
            input("min_area", "Minimum Area", core_types::INT)
                .with_default(Literal::Int(1))
                .with_description("The fewest foreground pixels that count as a part."),
        )
        .with_input(
            input("orient", "Orient", core_types::BOOL)
                .with_default(Literal::Bool(true))
                .with_description(
                    "Take the orientation from the region; otherwise the fixture is only \
                     translated.",
                ),
        )
        .with_output(output("fixture", "Fixture", FIXTURE))
        .with_output(
            output("area", "Area", core_types::INT)
                .with_description("The number of foreground pixels."),
        ),
        stateless(|ctx| {
            let mask: Image = ctx.input("mask")?;
            let frame: std::sync::Arc<str> = ctx.input("frame")?;
            check_frame_name(&frame)
                .map_err(|e| NodeError::invalid_input(e).with_code("invalid-frame-name"))?;
            if &*frame == mask.frame() {
                return Err(NodeError::invalid_input(format!(
                    "the fixture frame must differ from the image frame `{frame}`"
                ))
                .with_code("frame-mismatch"));
            }
            let min_area: i64 = ctx.input("min_area")?;
            let orient: bool = ctx.input("orient")?;
            let m = moments(&mask)?;
            if m.count == 0 || (m.count as i64) < min_area.max(1) {
                return Err(NodeError::processing(format!(
                    "no part found: {} foreground pixels, at least {} needed",
                    m.count,
                    min_area.max(1)
                ))
                .with_code("localization-failed"));
            }
            let theta = if orient {
                m.angle.ok_or_else(|| {
                    NodeError::processing(
                        "the part has no distinct axis, so its orientation is undefined; \
                         locate it without orientation or by features",
                    )
                    .with_code("localization-ambiguous")
                })?
            } else {
                0.0
            };
            let fixture = Fixture {
                pose: Tf {
                    from: frame.to_string(),
                    to: mask.frame().to_owned(),
                    x: m.cx,
                    y: m.cy,
                    theta,
                    scale: 1.0,
                },
                source: Some(image_source(&mask)?),
            };
            ctx.set_output("fixture", fixture.value()?)?;
            ctx.set_output("area", i64::try_from(m.count).unwrap_or(i64::MAX))
        }),
    );
    r.register_node(
        node(
            "std.fixture.found_in",
            "Fixture from Pose",
            "A dynamic fixture from a pose found in an image (for example built from features \
             with `std.transform.from_points`): the pose must map into the image's frame, and \
             the fixture fits only images of the same acquisition.",
        )
        .with_input(input("pose", "Pose", TRANSFORM))
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_output(output("fixture", "Fixture", FIXTURE)),
        stateless(|ctx| {
            let pose = Tf::input(ctx, "pose")?;
            let image: Image = ctx.input("image")?;
            let fixture = Fixture {
                pose,
                source: Some(image_source(&image)?),
            };
            fixture.pose_for(&image)?;
            if fixture.pose.from == fixture.pose.to {
                return Err(NodeError::invalid_input(
                    "the pose maps the image frame to itself; a fixture needs its own frame",
                )
                .with_code("frame-mismatch"));
            }
            ctx.set_output("fixture", fixture.value()?)
        }),
    );
    r.register_node(
        node(
            "std.fixture.nest",
            "Nest Fixture",
            "A fixture placed relative to another: Pose maps the child frame into the parent \
             fixture's frame. The result maps the child frame into the image and keeps the \
             parent's source, so it is as static or dynamic as the parent. Fails with \
             `frame-mismatch` unless Pose maps into the parent's fixture frame.",
        )
        .with_input(input("parent", "Parent", FIXTURE))
        .with_input(input("pose", "Pose", TRANSFORM))
        .with_output(output("fixture", "Fixture", FIXTURE)),
        stateless(|ctx| {
            let parent = input_fixture(ctx, "parent")?;
            let pose = Tf::input(ctx, "pose")?;
            let fixture = Fixture {
                pose: pose.then(&parent.pose)?,
                source: parent.source,
            };
            ctx.set_output("fixture", fixture.value()?)
        }),
    );
    r.register_node(
        node(
            "std.fixture.pose_for",
            "Fixture Pose in Image",
            "The transform from the fixture frame into the frame of the image, after checking \
             that the fixture belongs to the image: the image must be in the fixture's image \
             frame (`frame-mismatch`) and, for a dynamic fixture, of the same acquisition \
             (`stale-fixture`).",
        )
        .with_input(input("fixture", "Fixture", FIXTURE))
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_output(output("transform", "Transform", TRANSFORM)),
        stateless(|ctx| {
            let fixture = input_fixture(ctx, "fixture")?;
            let image: Image = ctx.input("image")?;
            ctx.set_output("transform", fixture.pose_for(&image)?.value()?)
        }),
    );
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        registrar.register_type(definition.clone());
    }
    registrar.register_invariant(
        FIXTURE,
        "The fixture frame differs from the image frame and the source is not negative.",
        check_fixture,
    );
    for definition in &definitions {
        registrar.register_struct_nodes(definition, CATEGORY)?;
    }
    register_nodes(registrar);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::f64::consts::FRAC_PI_6;

    use ov_core::{ImageSpatial, NodeErrorKind, Registry};

    use super::*;
    use crate::StdExtension;
    use crate::geometry::{P, as_p, frame_of, point};
    use crate::test_support::{output as out, run_node};

    /// An asymmetric part: a 40×12 bar with a 12×12 block on top of its +x
    /// end, so its principal axis and its heavy end are unique. Drawn with
    /// its origin at (x, y) and its axis at `angle`, on a 160×120 gray8
    /// image (255 part, 0 background).
    pub(crate) fn part_image(x: f64, y: f64, angle: f64) -> Image {
        let (w, h) = (160u32, 120u32);
        let (sin, cos) = angle.sin_cos();
        let mut data = vec![0u8; (w * h) as usize];
        for j in 0..h {
            for i in 0..w {
                let (dx, dy) = (f64::from(i) + 0.5 - x, f64::from(j) + 0.5 - y);
                // Into part coordinates.
                let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos);
                let bar = u.abs() <= 20.0 && v.abs() <= 6.0;
                let block = (8.0..=20.0).contains(&u) && (6.0..=18.0).contains(&v);
                if bar || block {
                    data[(j * w + i) as usize] = 255;
                }
            }
        }
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    fn locate(mask: &Image) -> Result<Fixture, NodeError> {
        run_node(
            "std.fixture.locate",
            &[("mask", Value::Image(mask.clone()))],
        )
        .map(|o| Fixture::read(&out(&o, "fixture")).unwrap())
    }

    fn pose_for(fixture: &Fixture, image: &Image) -> Result<Tf, NodeError> {
        run_node(
            "std.fixture.pose_for",
            &[
                ("fixture", fixture.value().unwrap()),
                ("image", Value::Image(image.clone())),
            ],
        )
        .map(|o| Tf::read(&out(&o, "transform")).unwrap())
    }

    fn angle_diff(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(std::f64::consts::TAU);
        d.min(std::f64::consts::TAU - d)
    }

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    #[test]
    fn a_static_fixture_fits_every_image_of_its_frame() {
        let registry = registry();
        let literal: Literal = serde_json::from_str(
            r#"{"pose": {"from": "part", "to": "image", "x": 50, "y": 40,
                         "angle": {"value": 90, "unit": "deg"}}}"#,
        )
        .unwrap();
        let value = registry
            .value_from_literal(&literal, &FIXTURE.into())
            .unwrap();
        let fixture = Fixture::read(&value).unwrap();
        assert_eq!(fixture.source, None);
        for image in [part_image(60.0, 50.0, 0.0), part_image(10.0, 10.0, 1.0)] {
            let t = pose_for(&fixture, &image).unwrap();
            let p = t.point(P { x: 10.0, y: 0.0 });
            assert!((p.x - 50.0).abs() < 1e-9 && (p.y - 50.0).abs() < 1e-9);
        }
        let camera = part_image(60.0, 50.0, 0.0).with_frame("camera");
        let error = pose_for(&fixture, &camera).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        // Invariant: a fixture needs a frame of its own.
        let same: Literal =
            serde_json::from_str(r#"{"pose": {"from": "image", "to": "image"}}"#).unwrap();
        assert!(registry.value_from_literal(&same, &FIXTURE.into()).is_err());
    }

    #[test]
    fn a_dynamic_fixture_follows_the_part() {
        let nominal = locate(&part_image(60.0, 50.0, 0.0)).unwrap();
        let moved = locate(&part_image(95.0, 70.0, FRAC_PI_6)).unwrap();
        assert_eq!(
            (nominal.pose.from.as_str(), nominal.pose.to.as_str()),
            ("part", "image")
        );
        // The centroid of the part lies at the same place in the part frame
        // in both images, so a point fixed to the part follows it.
        let offset = |f: &Fixture| (f.pose.x, f.pose.y, f.pose.theta);
        let (_, _, a0) = offset(&nominal);
        let (_, _, a1) = offset(&moved);
        assert!(angle_diff(a1 - a0, FRAC_PI_6) < 0.01, "{a0} {a1}");
        // A point drawn at part coordinates (15, 12) (inside the block).
        let image_point = |f: &Fixture| {
            f.pose.point(nominal.pose.inverse().point(P {
                x: 60.0 + 15.0,
                y: 50.0 + 12.0,
            }))
        };
        let expected = |x: f64, y: f64, a: f64| {
            let (sin, cos) = a.sin_cos();
            P {
                x: x + 15.0 * cos - 12.0 * sin,
                y: y + 15.0 * sin + 12.0 * cos,
            }
        };
        let p = image_point(&moved);
        let e = expected(95.0, 70.0, FRAC_PI_6);
        assert!(
            (p.x - e.x).abs() < 0.5 && (p.y - e.y).abs() < 0.5,
            "{p:?} vs {e:?}"
        );
        // Rotating by half a turn is told apart from no rotation.
        let flipped = locate(&part_image(60.0, 50.0, std::f64::consts::PI)).unwrap();
        assert!(angle_diff(flipped.pose.theta - a0, std::f64::consts::PI) < 0.01);
    }

    #[test]
    fn a_nested_fixture_is_placed_relative_to_its_parent() {
        let image = part_image(60.0, 50.0, FRAC_PI_6);
        let parent = locate(&image).unwrap();
        let hole_in_part = Tf {
            from: "hole".into(),
            to: "part".into(),
            x: 5.0,
            y: -3.0,
            theta: 0.25,
            scale: 1.0,
        };
        let nested = Fixture::read(&out(
            &run_node(
                "std.fixture.nest",
                &[
                    ("parent", parent.value().unwrap()),
                    ("pose", hole_in_part.value().unwrap()),
                ],
            )
            .unwrap(),
            "fixture",
        ))
        .unwrap();
        assert_eq!(nested.source, parent.source, "as dynamic as the parent");
        assert_eq!(
            (nested.pose.from.as_str(), nested.pose.to.as_str()),
            ("hole", "image")
        );
        let via_parent = parent.pose.point(hole_in_part.point(P { x: 1.0, y: 2.0 }));
        let direct = pose_for(&nested, &image)
            .unwrap()
            .point(P { x: 1.0, y: 2.0 });
        assert!((via_parent.x - direct.x).abs() < 1e-9 && (via_parent.y - direct.y).abs() < 1e-9);
        // A pose that does not map into the parent's frame is refused.
        let wrong = Tf {
            to: "elsewhere".into(),
            ..hole_in_part
        };
        let error = run_node(
            "std.fixture.nest",
            &[
                ("parent", parent.value().unwrap()),
                ("pose", wrong.value().unwrap()),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }

    #[test]
    fn a_fixture_cannot_be_reused_on_another_acquisition_or_without_a_part() {
        let first = part_image(60.0, 50.0, 0.0);
        let second = part_image(61.0, 50.0, 0.0);
        let fixture = locate(&first).unwrap();
        assert!(pose_for(&fixture, &first).is_ok());
        let error = pose_for(&fixture, &second).unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
        assert_eq!(error.code.as_deref(), Some("stale-fixture"));
        // An image derived from the first one is the same acquisition.
        let thresholded = out(
            &run_node(
                "std.image.threshold",
                &[
                    ("image", Value::Image(first.clone())),
                    ("threshold", Value::Int(10)),
                ],
            )
            .unwrap(),
            "image",
        );
        let Value::Image(thresholded) = thresholded else {
            panic!()
        };
        assert!(pose_for(&fixture, &thresholded).is_ok());
        // No part: the run fails, recoverably, instead of keeping a pose.
        let blank = Image::from_vec(16, 16, PixelFormat::Gray8, vec![0; 256]).unwrap();
        let error = locate(&blank).unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Processing);
        assert_eq!(error.code.as_deref(), Some("localization-failed"));
        let too_small = run_node(
            "std.fixture.locate",
            &[
                ("mask", Value::Image(first.clone())),
                ("min_area", Value::Int(100_000)),
            ],
        )
        .unwrap_err();
        assert_eq!(too_small.code.as_deref(), Some("localization-failed"));
        // A disc has no orientation.
        let mut disc = vec![0u8; 40 * 40];
        for j in 0..40u32 {
            for i in 0..40u32 {
                if (f64::from(i) - 19.5).hypot(f64::from(j) - 19.5) < 12.0 {
                    disc[j as usize * 40 + i as usize] = 255;
                }
            }
        }
        let disc = Image::from_vec(40, 40, PixelFormat::Gray8, disc).unwrap();
        assert_eq!(
            locate(&disc).unwrap_err().code.as_deref(),
            Some("localization-ambiguous")
        );
        let unoriented = run_node(
            "std.fixture.locate",
            &[("mask", Value::Image(disc)), ("orient", Value::Bool(false))],
        )
        .unwrap();
        let fixture = Fixture::read(&out(&unoriented, "fixture")).unwrap();
        assert!((fixture.pose.x - 20.0).abs() < 1e-9 && fixture.pose.theta == 0.0);
    }

    #[test]
    fn spatial_metadata_propagates_through_image_operations() {
        let dir = std::env::temp_dir().join(format!("ov-std-spatial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("part.png");
        let part = part_image(60.0, 50.0, 0.4);
        ::image::GrayImage::from_raw(part.width(), part.height(), part.data().to_vec())
            .unwrap()
            .save(&path)
            .unwrap();
        let loaded = run_node(
            "std.image.load",
            &[
                ("path", Value::from(path.to_str().unwrap())),
                ("frame", Value::from("camera")),
            ],
        );
        std::fs::remove_dir_all(&dir).unwrap();
        let Value::Image(loaded) = out(&loaded.unwrap(), "image") else {
            panic!()
        };
        assert_eq!(loaded.frame(), "camera");
        assert_eq!(loaded.source(), part.source(), "the source is the pixels'");

        let step = |node: &'static str, inputs: Vec<(&'static str, Value)>| {
            let Value::Image(image) = out(&run_node(node, &inputs).unwrap(), "image") else {
                panic!()
            };
            image
        };
        let gray = step(
            "std.image.to_grayscale",
            vec![("image", Value::Image(loaded.clone()))],
        );
        let mask = step(
            "std.image.threshold",
            vec![
                ("image", Value::Image(gray.clone())),
                ("threshold", Value::Int(10)),
            ],
        );
        for image in [&gray, &mask] {
            assert_eq!(image.frame(), "camera");
            assert_eq!(image.source(), loaded.source());
            assert_eq!(image.spatial().origin().0, 0.0);
        }
        // A crop records its offset, so what is found in it is in the
        // frame's coordinates and fits the full image.
        let rectangle = Value::structure(
            crate::geometry::RECTANGLE,
            vec![
                (
                    FieldId::from_static("center"),
                    point(P { x: 60.0, y: 50.0 }, "camera").unwrap(),
                ),
                (FieldId::from_static("width"), Value::Float(70.0)),
                (FieldId::from_static("height"), Value::Float(60.0)),
            ],
        );
        let crop = step(
            "std.image.crop",
            vec![
                ("image", Value::Image(mask.clone())),
                ("rectangle", rectangle.clone()),
            ],
        );
        assert_eq!((crop.width(), crop.height()), (70, 60));
        assert_eq!(
            crop.spatial(),
            &ImageSpatial {
                frame: "camera".into(),
                to_frame: ov_core::Affine2::translation(25.0, 20.0),
                to_source: ov_core::Affine2::translation(25.0, 20.0),
                calibration: None,
            }
        );
        let in_full = locate(&mask).unwrap();
        let in_crop = locate(&crop).unwrap();
        assert!((in_full.pose.x - in_crop.pose.x).abs() < 1e-9);
        assert!((in_full.pose.y - in_crop.pose.y).abs() < 1e-9);
        assert!(pose_for(&in_crop, &loaded).is_ok(), "same acquisition");
        // Crops are checked like everything else.
        let image_frame_rectangle = Value::structure(
            crate::geometry::RECTANGLE,
            vec![
                (
                    FieldId::from_static("center"),
                    point(P { x: 60.0, y: 50.0 }, "image").unwrap(),
                ),
                (FieldId::from_static("width"), Value::Float(10.0)),
                (FieldId::from_static("height"), Value::Float(10.0)),
            ],
        );
        let error = run_node(
            "std.image.crop",
            &[
                ("image", Value::Image(mask.clone())),
                ("rectangle", image_frame_rectangle),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        let outside = Value::structure(
            crate::geometry::RECTANGLE,
            vec![
                (
                    FieldId::from_static("center"),
                    point(P { x: 500.0, y: 50.0 }, "camera").unwrap(),
                ),
                (FieldId::from_static("width"), Value::Float(10.0)),
                (FieldId::from_static("height"), Value::Float(10.0)),
            ],
        );
        let error = run_node(
            "std.image.crop",
            &[
                ("image", Value::Image(mask.clone())),
                ("rectangle", outside),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("roi-outside-image"));
        // Renaming the frame shares the pixels; placement reports all three.
        let renamed = step(
            "std.image.set_frame",
            vec![
                ("image", Value::Image(crop.clone())),
                ("frame", Value::from("station")),
            ],
        );
        assert!(renamed.shares_buffer_with(&crop));
        let placement =
            run_node("std.image.placement", &[("image", Value::Image(renamed))]).unwrap();
        assert!(matches!(out(&placement, "frame"), Value::String(f) if &*f == "station"));
        let origin = out(&placement, "origin");
        assert_eq!(frame_of(&origin), Some("station"));
        let o = as_p(&origin).unwrap();
        assert_eq!((o.x, o.y), (25.0, 20.0));
        assert!(matches!(out(&placement, "source"), Value::Int(s) if s as u64 == loaded.source()));
    }
}
