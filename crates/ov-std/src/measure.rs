//! Measurements: geometry measured in the units of its frame (pixel
//! quantities) or, through a calibration of that frame, in physical units;
//! and tolerance checks that keep a rejected part apart from a failed
//! measurement.
//!
//! There is no conversion from pixels to lengths: a physical measurement
//! needs a `std.calibration` of the frame its geometry is in, and fails with
//! `calibration-mismatch` for another frame.

use ov_core::{
    FieldDefinition, FieldId, Image, ImageCalibration, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, QuantityValue, Registrar,
    RegistryError, Type, TypeDefinition, TypeId, UnitDefinition, Value, core_types, stateless,
};

use crate::geometry::{DEFAULT_FRAME, Frames, POINT, as_p, check_frame_name};
use crate::quantities::{
    AREA, LENGTH, PIXEL_AREA, PIXEL_LENGTH, q, quantity_param, quantity_types,
};
use crate::regions::{REGION, Region, coverage, roi_inputs};

pub const CALIBRATION: TypeId = TypeId::from_static("std.calibration");

const CATEGORY: &str = "Measurement";

fn types() -> Vec<TypeDefinition> {
    vec![TypeDefinition::structure(
        CALIBRATION,
        "Calibration",
        "The physical size of one unit of a coordinate frame: in an image frame, the size \
         a pixel covers on the part. Uniform and without lens distortion.",
        vec![
            FieldDefinition::new(FieldId::from_static("frame"), "Frame", core_types::STRING)
                .with_description("The frame whose units it calibrates.")
                .with_default(Literal::String(DEFAULT_FRAME.into())),
            FieldDefinition::new(FieldId::from_static("pixel_size"), "Pixel Size", LENGTH)
                .with_description("The length of one unit of the frame."),
            FieldDefinition::new(FieldId::from_static("id"), "Identity", core_types::STRING)
                .with_description(
                    "Names the calibration (a station, a file, a serial). Required to attach                      it to an image.",
                )
                .with_default(Literal::String("".into())),
            FieldDefinition::new(FieldId::from_static("version"), "Version", core_types::INT)
                .with_description("Incremented when the calibration with this identity is redone.")
                .with_default(Literal::Int(1)),
        ],
    )]
}

/// The frame a `std.calibration` value is for, and the calibration an
/// image of that frame carries (`std.image.calibrate`).
pub(crate) fn image_calibration(value: &Value) -> Result<(String, ImageCalibration), String> {
    let calibration = Calibration::read(value)?;
    let s = value.as_struct().ok_or("not a calibration")?;
    let id = match s.field("id") {
        Some(Value::String(id)) => id.to_string(),
        _ => String::new(),
    };
    let version = match s.field("version") {
        Some(Value::Int(v)) => u32::try_from(*v).map_err(|_| "the version is not a count")?,
        _ => 1,
    };
    Ok((
        calibration.frame,
        ImageCalibration {
            id,
            version,
            metres_per_unit: calibration.metres,
            unit: calibration.unit.id.as_str().to_owned(),
        },
    ))
}

/// A calibration as numbers: the frame and metres per unit, with the unit
/// it was given in (results are written in it).
pub(crate) struct Calibration {
    frame: String,
    metres: f64,
    unit: UnitDefinition,
}

impl Calibration {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let s = value.as_struct().ok_or("not a calibration")?;
        let frame = match s.field("frame") {
            Some(Value::String(frame)) => frame.to_string(),
            _ => return Err("there is no frame".into()),
        };
        let size = s
            .field("pixel_size")
            .and_then(Value::as_quantity)
            .ok_or("there is no pixel size")?;
        Ok(Calibration {
            frame,
            metres: size.base_value(),
            unit: size.unit().clone(),
        })
    }

    /// Fails with `calibration-mismatch` unless the calibration is for `frame`.
    pub(crate) fn check(&self, frame: &str) -> Result<(), NodeError> {
        if self.frame == frame {
            return Ok(());
        }
        Err(NodeError::invalid_input(format!(
            "the geometry is in frame `{frame}` but the calibration is for frame `{}`; \
             calibrate that frame, or map the geometry into it first",
            self.frame
        ))
        .with_code("calibration-mismatch"))
    }

    pub(crate) fn length(&self, units: f64) -> Value {
        // Written in the unit of the pixel size.
        let metres = units * self.metres;
        Value::quantity(LENGTH, metres / self.unit.factor, &self.unit)
    }

    fn area(&self, square_units: f64) -> Result<Value, NodeError> {
        let square_metres = square_units * self.metres * self.metres;
        let area_unit = format!("{}2", self.unit.id);
        let unit = area_unit_named(&area_unit)
            .or_else(|| area_unit_named("m2"))
            .ok_or_else(|| NodeError::internal("there is no area unit"))?;
        Ok(Value::quantity(AREA, square_metres / unit.factor, &unit))
    }
}

fn area_unit_named(id: &str) -> Option<UnitDefinition> {
    quantity_types()
        .into_iter()
        .find(|definition| definition.id == AREA)
        .and_then(|definition| definition.unit(id).cloned())
}

fn check_calibration(value: &Value) -> Result<(), String> {
    let calibration = Calibration::read(value)?;
    check_frame_name(&calibration.frame)?;
    if !(calibration.metres.is_finite() && calibration.metres > 0.0) {
        return Err("the pixel size is not a positive length".into());
    }
    Ok(())
}

pub(crate) fn pixel_unit(ty: &TypeId, id: &str) -> Result<UnitDefinition, NodeError> {
    quantity_types()
        .into_iter()
        .find(|definition| &definition.id == ty)
        .and_then(|definition| definition.unit(id).cloned())
        .ok_or_else(|| NodeError::internal(format!("there is no unit `{id}`")))
}

fn finite(v: f64) -> Result<f64, NodeError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(NodeError::processing(
            "the measurement is not a finite number",
        ))
    }
}

/// The distance between the points of ports `a` and `b`, and their frame.
fn distance(ctx: &ov_core::ExecContext<'_>) -> Result<(f64, String), NodeError> {
    let mut frames = Frames::default();
    let a = ctx.input_value("a")?;
    frames.add(a)?;
    let b = ctx.input_value("b")?;
    frames.add(b)?;
    let d = as_p(a)?.sub(as_p(b)?).norm();
    Ok((finite(d)?, frames.name().to_string()))
}

fn region(ctx: &ov_core::ExecContext<'_>) -> Result<Region, NodeError> {
    Region::read(ctx.input_value("roi")?).map_err(NodeError::internal)
}

fn calibration(ctx: &ov_core::ExecContext<'_>) -> Result<Calibration, NodeError> {
    Calibration::read(ctx.input_value("calibration")?).map_err(NodeError::internal)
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
            "std.measure.pixel_distance",
            "Distance in Pixels",
            "The distance between two points of one frame, in units of that frame (pixels \
             for an image frame). Fails with `frame-mismatch` for points in different frames.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_output(output("distance", "Distance", PIXEL_LENGTH)),
        stateless(|ctx| {
            let (d, _) = distance(ctx)?;
            let px = pixel_unit(&PIXEL_LENGTH, "px")?;
            ctx.set_output("distance", Value::quantity(PIXEL_LENGTH, d, &px))
        }),
    );
    r.register_node(
        node(
            "std.measure.distance",
            "Distance",
            "The physical distance between two points of one frame, through the calibration \
             of that frame, in the unit of its pixel size. Fails with `calibration-mismatch` \
             when the calibration is for another frame.",
        )
        .with_input(input("a", "A", POINT))
        .with_input(input("b", "B", POINT))
        .with_input(input("calibration", "Calibration", CALIBRATION))
        .with_output(output("distance", "Distance", LENGTH)),
        stateless(|ctx| {
            let (d, frame) = distance(ctx)?;
            let calibration = calibration(ctx)?;
            calibration.check(&frame)?;
            ctx.set_output("distance", calibration.length(d))
        }),
    );
    r.register_node(
        node(
            "std.measure.pixel_area",
            "Area in Pixels",
            "The area of a region (even-odd rule) in square units of its frame (square pixels \
             for an image frame). Geometric, not a pixel count: see `std.roi.statistics`.",
        )
        .with_input(input("roi", "Region", REGION))
        .with_output(output("area", "Area", PIXEL_AREA)),
        stateless(|ctx| {
            let area = finite(region(ctx)?.area())?;
            let px2 = pixel_unit(&PIXEL_AREA, "px2")?;
            ctx.set_output("area", Value::quantity(PIXEL_AREA, area, &px2))
        }),
    );
    r.register_node(
        node(
            "std.measure.area",
            "Area",
            "The physical area of a region through the calibration of its frame, in the \
             square of the pixel size's unit (square metres where there is none). Fails with \
             `calibration-mismatch` when the calibration is for another frame.",
        )
        .with_input(input("roi", "Region", REGION))
        .with_input(input("calibration", "Calibration", CALIBRATION))
        .with_output(output("area", "Area", AREA)),
        stateless(|ctx| {
            let region = region(ctx)?;
            let calibration = calibration(ctx)?;
            calibration.check(&region.frame)?;
            ctx.set_output("area", calibration.area(finite(region.area())?)?)
        }),
    );
    r.register_node(
        roi_inputs(node(
            "std.measure.foreground_area",
            "Foreground Area",
            "The area of the foreground (non-zero pixels) of a gray8 mask inside a region, \
             through the calibration of the image's frame: the pixel count times the square \
             of the pixel size. The region is placed through the fixture if one is given. \
             Fails with `calibration-mismatch` when the calibration is for another frame than \
             the image's.",
        ))
        .with_input(input("calibration", "Calibration", CALIBRATION))
        .with_output(output("area", "Area", AREA))
        .with_output(output("pixels", "Pixels", PIXEL_AREA)),
        stateless(|ctx| {
            let image: Image = ctx.input("image")?;
            if image.format() != PixelFormat::Gray8 {
                return Err(NodeError::invalid_input(format!(
                    "the foreground area needs a gray8 mask but received {}",
                    image.format()
                )));
            }
            let calibration = calibration(ctx)?;
            calibration.check(image.frame())?;
            let c = coverage(ctx, &image)?;
            let rows: Vec<&[u8]> = image.rows().collect();
            let mut count = 0u64;
            for (row, spans) in &c.visible.rows {
                let pixels = rows[*row as usize];
                for (a, b) in spans {
                    count += pixels[*a as usize..*b as usize]
                        .iter()
                        .filter(|p| **p != 0)
                        .count() as u64;
                }
            }
            let px2 = pixel_unit(&PIXEL_AREA, "px2")?;
            ctx.set_output("area", calibration.area(count as f64)?)?;
            ctx.set_output("pixels", Value::quantity(PIXEL_AREA, count as f64, &px2))
        }),
    );
    r.register_node(
        node(
            "std.measure.within_tolerance",
            "Within Tolerance",
            "Whether a measured quantity lies in [nominal − below, nominal + above], and its \
             deviation from the nominal value in the unit of the measurement. Outside is \
             `false`, a rejected part; a measurement that failed makes this node fail, an \
             invalid inspection. Negative tolerances fail with `invalid-tolerance`.",
        )
        .with_type_param(quantity_param())
        .with_input(input("value", "Measured", q()))
        .with_input(input("nominal", "Nominal", q()))
        .with_input(input("below", "Tolerance Below", q()))
        .with_input(input("above", "Tolerance Above", q()))
        .with_output(output("ok", "Within", core_types::BOOL))
        .with_output(output("deviation", "Deviation", q())),
        stateless(|ctx| {
            let get = |port: &str| -> Result<&QuantityValue, NodeError> {
                ctx.input_value(port)?
                    .as_quantity()
                    .ok_or_else(|| NodeError::internal(format!("input `{port}` is not a quantity")))
            };
            let value = get("value")?;
            let in_unit = |port: &str| -> Result<f64, NodeError> {
                value
                    .magnitude_of(get(port)?)
                    .ok_or_else(|| NodeError::internal("the quantities have different types"))
            };
            let (nominal, below, above) =
                (in_unit("nominal")?, in_unit("below")?, in_unit("above")?);
            for (name, v) in [("below", below), ("above", above)] {
                if !(v.is_finite() && v >= 0.0) {
                    return Err(NodeError::invalid_input(format!(
                        "the tolerance {name} the nominal value must be a finite, non-negative \
                         amount, not {v}"
                    ))
                    .with_code("invalid-tolerance"));
                }
            }
            let measured = finite(value.magnitude())?;
            let deviation = finite(measured - finite(nominal)?)?;
            let deviation = Value::Quantity(std::sync::Arc::new(value.with_magnitude(deviation)));
            let ok = -below <= measured - nominal && measured - nominal <= above;
            ctx.set_output("ok", ok)?;
            ctx.set_output("deviation", deviation)
        }),
    );
}

pub fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        registrar.register_type(definition.clone());
    }
    registrar.register_invariant(
        CALIBRATION,
        "The frame is a valid frame name and the pixel size is a positive, finite length.",
        check_calibration,
    );
    registrar.register_struct_nodes(&definitions[0], CATEGORY)?;
    register_nodes(registrar);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use ov_core::{Registry, Type};

    use super::*;
    use crate::StdExtension;
    use crate::test_support::{output as out, run_node, run_node_typed};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn value(registry: &Registry, ty: TypeId, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry
            .value_from_literal(&literal, &Type::from(ty))
            .unwrap()
    }

    fn quantity(value: &Value) -> (f64, String) {
        let q = value.as_quantity().unwrap();
        (q.magnitude(), q.unit_id().as_str().to_owned())
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn measurements_carry_their_quantity_and_unit() {
        let registry = registry();
        let a = value(&registry, POINT, r#"{"x": 0, "y": 0}"#);
        let b = value(&registry, POINT, r#"{"x": 30, "y": 40}"#);
        let pixels = run_node(
            "std.measure.pixel_distance",
            &[("a", a.clone()), ("b", b.clone())],
        )
        .unwrap();
        let distance = out(&pixels, "distance");
        assert_eq!(distance.value_type(), Type::from(PIXEL_LENGTH));
        assert_eq!(quantity(&distance), (50.0, "px".into()));

        let calibration = value(
            &registry,
            CALIBRATION,
            r#"{"pixel_size": {"value": 20, "unit": "um"}}"#,
        );
        let physical = run_node(
            "std.measure.distance",
            &[("a", a), ("b", b), ("calibration", calibration.clone())],
        )
        .unwrap();
        let distance = out(&physical, "distance");
        assert_eq!(distance.value_type(), Type::from(LENGTH));
        let (magnitude, unit) = quantity(&distance);
        assert!(
            close(magnitude, 1000.0) && unit == "um",
            "{magnitude} {unit}"
        );

        // A 10 × 20 px rectangle with a 0.1 mm pixel: 2 mm².
        let rect = value(
            &registry,
            crate::geometry::RECTANGLE,
            r#"{"center": {"x": 5, "y": 5}, "width": 10, "height": 20}"#,
        );
        let region = registry
            .conversion(&crate::geometry::RECTANGLE, &REGION)
            .unwrap()
            .apply(&rect)
            .unwrap();
        let area = out(
            &run_node("std.measure.pixel_area", &[("roi", region.clone())]).unwrap(),
            "area",
        );
        assert_eq!(quantity(&area), (200.0, "px2".into()));
        let mm = value(
            &registry,
            CALIBRATION,
            r#"{"pixel_size": {"value": 0.1, "unit": "mm"}}"#,
        );
        let area = out(
            &run_node("std.measure.area", &[("roi", region), ("calibration", mm)]).unwrap(),
            "area",
        );
        let (magnitude, unit) = quantity(&area);
        assert!(close(magnitude, 2.0) && unit == "mm2", "{magnitude} {unit}");
        // Pixels are not lengths: no conversion exists.
        assert!(registry.conversion(&PIXEL_LENGTH, &LENGTH).is_none());
        assert!(
            registry
                .dimension_conflict(&PIXEL_LENGTH.into(), &LENGTH.into())
                .is_some()
        );
    }

    #[test]
    fn physical_measurements_need_a_calibration_of_their_frame() {
        let registry = registry();
        let a = value(&registry, POINT, r#"{"x": 0, "y": 0, "frame": "part"}"#);
        let b = value(&registry, POINT, r#"{"x": 3, "y": 4, "frame": "part"}"#);
        let image = value(
            &registry,
            CALIBRATION,
            r#"{"pixel_size": {"value": 1, "unit": "mm"}}"#,
        );
        let error = run_node(
            "std.measure.distance",
            &[("a", a.clone()), ("b", b.clone()), ("calibration", image)],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("calibration-mismatch"));
        assert!(error.message.contains("frame `part`"), "{error}");
        let part = value(
            &registry,
            CALIBRATION,
            r#"{"frame": "part", "pixel_size": {"value": 1, "unit": "mm"}}"#,
        );
        let ok = run_node(
            "std.measure.distance",
            &[("a", a), ("b", b), ("calibration", part)],
        )
        .unwrap();
        assert_eq!(quantity(&out(&ok, "distance")), (5.0, "mm".into()));
        // The invariant: a positive length and a valid frame.
        for bad in [
            r#"{"pixel_size": {"value": 0, "unit": "mm"}}"#,
            r#"{"pixel_size": {"value": -1, "unit": "mm"}}"#,
            r#"{"frame": "", "pixel_size": {"value": 1, "unit": "mm"}}"#,
        ] {
            let literal: Literal = serde_json::from_str(bad).unwrap();
            assert!(
                registry
                    .value_from_literal(&literal, &Type::from(CALIBRATION))
                    .is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_tolerance_check_rejects_without_failing() {
        let registry = registry();
        let mm = |v: f64| {
            value(
                &registry,
                LENGTH,
                &format!(r#"{{"value": {v}, "unit": "mm"}}"#),
            )
        };
        let check = |measured: Value, below: f64| {
            run_node_typed(
                "std.measure.within_tolerance",
                &[
                    ("value", measured),
                    ("nominal", mm(10.0)),
                    ("below", mm(below)),
                    (
                        "above",
                        value(&registry, LENGTH, r#"{"value": 50, "unit": "um"}"#),
                    ),
                ],
                &[("deviation", Type::from(LENGTH))],
            )
        };
        let inside = check(mm(10.04), 0.1).unwrap();
        assert!(matches!(out(&inside, "ok"), Value::Bool(true)));
        let (deviation, unit) = quantity(&out(&inside, "deviation"));
        assert!(close(deviation, 0.04) && unit == "mm");
        // Out of tolerance: a valid `false`, not an error.
        let above = check(mm(10.06), 0.1).unwrap();
        assert!(matches!(out(&above, "ok"), Value::Bool(false)));
        let below = check(mm(9.85), 0.1).unwrap();
        assert!(matches!(out(&below, "ok"), Value::Bool(false)));
        // Across units: 9.95 mm written in µm.
        let um = value(&registry, LENGTH, r#"{"value": 9950, "unit": "um"}"#);
        let converted = check(um, 0.1).unwrap();
        assert!(matches!(out(&converted, "ok"), Value::Bool(true)));
        assert_eq!(quantity(&out(&converted, "deviation")).1, "um");
        // An impossible tolerance is an error with a code.
        let error = check(mm(10.0), -0.1).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-tolerance"));
    }

    #[test]
    fn the_foreground_area_of_a_fixtured_region_is_measured_in_square_millimetres() {
        let registry = registry();
        let image = crate::fixtures::tests::part_image(60.0, 50.0, 0.4);
        let fixture = out(
            &run_node(
                "std.fixture.locate",
                &[("mask", Value::Image(image.clone()))],
            )
            .unwrap(),
            "fixture",
        );
        // A region in the part frame around the whole (rotated) part: its
        // foreground area is every foreground pixel, at 0.01 mm² each.
        let roi = value(
            &registry,
            crate::geometry::RECTANGLE,
            r#"{"center": {"x": 0, "y": 0, "frame": "part"}, "width": 80, "height": 80}"#,
        );
        let roi = registry
            .conversion(&crate::geometry::RECTANGLE, &REGION)
            .unwrap()
            .apply(&roi)
            .unwrap();
        let mm = value(
            &registry,
            CALIBRATION,
            r#"{"pixel_size": {"value": 0.1, "unit": "mm"}}"#,
        );
        let measured = run_node(
            "std.measure.foreground_area",
            &[
                ("image", Value::Image(image.clone())),
                ("roi", roi.clone()),
                ("fixture", Value::some(fixture.clone())),
                ("calibration", mm),
            ],
        )
        .unwrap();
        let count = image.data().iter().filter(|p| **p != 0).count() as f64;
        assert_eq!(quantity(&out(&measured, "pixels")), (count, "px2".into()));
        let (area, unit) = quantity(&out(&measured, "area"));
        assert!(close(area, count * 0.01) && unit == "mm2", "{area} {unit}");
        // The calibration must be for the image's frame.
        let part = value(
            &registry,
            CALIBRATION,
            r#"{"frame": "part", "pixel_size": {"value": 0.1, "unit": "mm"}}"#,
        );
        let error = run_node(
            "std.measure.foreground_area",
            &[
                ("image", Value::Image(image)),
                ("roi", roi),
                ("fixture", Value::some(fixture)),
                ("calibration", part),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("calibration-mismatch"));
    }
}
