//! A pose the standard library does not have: `example.shift`, a pure
//! translation of one frame in another (a nest on an indexing table, a
//! tray pocket). It shows the SDK's placement capability
//! ([`OverlayDefinition::with_placement`]): because the type declares that
//! each value places frame `from` in frame `to`, an editor can draw values
//! of `from` — an annulus of the extension above, or any standard shape —
//! over an image of `to`, and edit them there, without knowing the type.

use ov_core::{
    FieldDefinition, FieldId, Literal, Overlay, OverlayDefinition, Placement, Registrar,
    RegistryError, Shape, TypeDefinition, TypeId, Value, core_types,
};

pub const SHIFT: TypeId = TypeId::from_static("example.shift");

/// The length of the drawn axes, in units of the `to` frame.
const AXIS_LENGTH: f64 = 20.0;

/// The shift as numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub from: String,
    pub to: String,
    pub dx: f64,
    pub dy: f64,
}

impl Shift {
    pub fn read(value: &Value) -> Result<Self, String> {
        let s = value.as_struct().ok_or("not a shift")?;
        let text = |name: &str| match s.field(name) {
            Some(Value::String(v)) => Ok(v.to_string()),
            _ => Err(format!("there is no frame `{name}`")),
        };
        let number = |name: &str| match s.field(name) {
            Some(Value::Float(v)) => Ok(*v),
            _ => Err(format!("there is no number `{name}`")),
        };
        Ok(Shift {
            from: text("from")?,
            to: text("to")?,
            dx: number("dx")?,
            dy: number("dy")?,
        })
    }

    /// Drawn as the axes of `from` at its origin in `to`.
    pub fn overlay(&self) -> Overlay {
        Overlay::new(self.to.clone()).with_shape(Shape::Axes {
            x: self.dx,
            y: self.dy,
            angle: 0.0,
            length: AXIS_LENGTH,
            name: self.from.clone(),
        })
    }

    /// A point of `from` is at `p + (dx, dy)` in `to`. A shift is a
    /// constant, so it fits every image of `to`: no source.
    pub fn placement(&self) -> Placement {
        Placement {
            from: self.from.clone(),
            to: self.to.clone(),
            x: self.dx,
            y: self.dy,
            angle: 0.0,
            scale: 1.0,
            source: None,
        }
    }
}

pub(crate) fn register(registrar: &mut Registrar) -> Result<(), RegistryError> {
    let definition = TypeDefinition::structure(
        SHIFT,
        "Shift",
        "A translation of frame `from` in frame `to`: where the origin of a nest or a \
         pocket lies in the image. Shapes of `from` are drawn and edited over images of `to`.",
        vec![
            FieldDefinition::new(FieldId::from_static("from"), "From", core_types::STRING)
                .with_description("The frame that is moved.")
                .with_default(Literal::String("nest".into())),
            FieldDefinition::new(FieldId::from_static("to"), "To", core_types::STRING)
                .with_description("The frame it is placed in.")
                .with_default(Literal::String("image".into())),
            FieldDefinition::new(FieldId::from_static("dx"), "Dx", core_types::FLOAT)
                .with_description("Where the origin of `from` lies along x of `to`."),
            FieldDefinition::new(FieldId::from_static("dy"), "Dy", core_types::FLOAT)
                .with_description("Where the origin of `from` lies along y of `to`."),
        ],
    );
    registrar.register_type(definition.clone());
    registrar.register_invariant(SHIFT, "The offsets are finite.", |value| {
        let shift = Shift::read(value)?;
        match shift.dx.is_finite() && shift.dy.is_finite() {
            true => Ok(()),
            false => Err("an offset is not finite".into()),
        }
    });
    registrar.register_struct_nodes(&definition, "Frames/Example")?;
    registrar.register_overlay(
        OverlayDefinition::new(SHIFT, |value| Ok(Shift::read(value)?.overlay()))
            .with_placement(|value| Ok(Shift::read(value)?.placement())),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use ov_core::Registry;

    use super::*;
    use crate::annulus::Ring;

    fn shift() -> Shift {
        Shift {
            from: "nest".into(),
            to: "image".into(),
            dx: 100.0,
            dy: 50.0,
        }
    }

    fn value(shift: &Shift) -> Value {
        Value::structure(
            SHIFT,
            vec![
                (
                    FieldId::from_static("from"),
                    Value::String(shift.from.as_str().into()),
                ),
                (
                    FieldId::from_static("to"),
                    Value::String(shift.to.as_str().into()),
                ),
                (FieldId::from_static("dx"), Value::Float(shift.dx)),
                (FieldId::from_static("dy"), Value::Float(shift.dy)),
            ],
        )
    }

    #[test]
    fn a_shift_places_its_frame_and_an_annulus_follows_it() {
        let read = Shift::read(&value(&shift())).unwrap();
        assert_eq!(read, shift());
        let placement = read.placement();
        // An annulus of the nest frame, drawn over the image.
        let ring = Ring {
            x: 10.0,
            y: 20.0,
            frame: "nest".into(),
            inner: 2.0,
            outer: 5.0,
        };
        let placed = placement.place(&ring.overlay()).unwrap();
        assert_eq!(placed.frame, "image");
        let center = placed.handles.iter().find(|h| h.id == "center").unwrap();
        assert_eq!((center.x, center.y), (110.0, 70.0));
        // Dragging the centre to (120, 80) on the image moves the ring to
        // (20, 30) in its own frame.
        let (x, y) = placement.unapply(120.0, 80.0);
        let moved = Ring::read(&ring.moved("center", x, y).unwrap()).unwrap();
        assert_eq!(
            (moved.x, moved.y, moved.frame.as_str()),
            (20.0, 30.0, "nest")
        );
        // The overlay of the shift itself is the nest's axes in the image.
        assert!(matches!(
            &read.overlay().shapes[0],
            Shape::Axes { x, y, name, .. } if *x == 100.0 && *y == 50.0 && name == "nest"
        ));
    }

    #[test]
    fn the_registry_knows_a_shift_as_a_placement() {
        let mut registry = Registry::with_core().unwrap();
        struct Only;
        impl ov_core::Extension for Only {
            fn manifest(&self) -> ov_core::ExtensionManifest {
                ov_core::ExtensionManifest {
                    id: ov_core::ExtensionId::from_static("test.shift"),
                    name: "Shift".into(),
                    version: ov_core::Version::new(0, 1, 0),
                    sdk_version: ov_core::SDK_VERSION,
                    license: "Apache-2.0".into(),
                    description: String::new(),
                }
            }
            fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
                register(registrar)
            }
        }
        registry.load(&Only).unwrap();
        assert!(registry.type_def(&SHIFT).unwrap().placement);
        let placement = registry.placement_of(&value(&shift())).unwrap().unwrap();
        assert_eq!(
            (placement.x, placement.y, placement.source),
            (100.0, 50.0, None)
        );
    }
}
