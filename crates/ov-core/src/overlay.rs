//! Overlays: how a value is drawn over an image, and how it is edited there.
//!
//! An extension attaches an overlay to a type it registers
//! ([`Registrar::register_overlay`](crate::Registrar::register_overlay)): a
//! function from a value to [`Shape`]s in the value's coordinate frame, and
//! optionally [`Handle`]s with a function that moves one. Overlays are data
//! kept apart from images: nothing here touches pixels, and a frontend
//! draws them on top of an image whose frame matches.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::Serialize;

use crate::id::TypeId;
use crate::value::Value;

/// One drawing primitive, in the coordinates of the overlay's frame.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Point {
        x: f64,
        y: f64,
    },
    /// Straight segments through `points`; closed back to the first point
    /// when `closed`.
    Polyline {
        points: Vec<[f64; 2]>,
        closed: bool,
    },
    Circle {
        x: f64,
        y: f64,
        radius: f64,
    },
    /// An unbounded line through (x, y) with direction (dx, dy), drawn
    /// across the visible image.
    Line {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    /// The axes of a coordinate frame: origin, direction of the x axis in
    /// radians (y follows it a quarter turn later, image convention) and
    /// the length of the drawn axes.
    Axes {
        x: f64,
        y: f64,
        angle: f64,
        length: f64,
        name: String,
    },
    Label {
        x: f64,
        y: f64,
        text: String,
    },
}

/// A point of an overlay that can be dragged to change the value.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Handle {
    /// Stable within the type: what the move function is told.
    pub id: String,
    /// Shown as a tooltip: "Centre", "Corner", "Radius".
    pub name: String,
    pub x: f64,
    pub y: f64,
}

/// What a value looks like over an image of its frame.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Overlay {
    /// The coordinate frame of every coordinate in it.
    pub frame: String,
    pub shapes: Vec<Shape>,
    /// Empty unless the type registered a move function.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Handle>>", optional))]
    pub handles: Vec<Handle>,
}

impl Overlay {
    pub fn new(frame: impl Into<String>) -> Self {
        Self {
            frame: frame.into(),
            shapes: Vec::new(),
            handles: Vec::new(),
        }
    }

    pub fn with_shape(mut self, shape: Shape) -> Self {
        self.shapes.push(shape);
        self
    }

    pub fn with_handle(mut self, id: &str, name: &str, x: f64, y: f64) -> Self {
        self.handles.push(Handle {
            id: id.to_owned(),
            name: name.to_owned(),
            x,
            y,
        });
        self
    }
}

/// Whether and how values of a type are drawn, as listed in the catalog.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlaySupport {
    #[default]
    None,
    /// Drawn over images of the value's frame.
    Drawn,
    /// Drawn, and edited by dragging handles.
    Editable,
}

impl OverlaySupport {
    pub fn is_none(&self) -> bool {
        *self == OverlaySupport::None
    }
}

/// The signature of an overlay's draw function.
pub type DrawFn = dyn Fn(&Value) -> Result<Overlay, String> + Send + Sync;
/// The signature of a move function: the value with handle `id` moved to
/// (x, y) in the value's frame.
pub type MoveFn = dyn Fn(&Value, &str, f64, f64) -> Result<Value, String> + Send + Sync;

/// The overlay registered for a type.
#[derive(Clone)]
pub struct OverlayDefinition {
    pub ty: TypeId,
    draw: Arc<DrawFn>,
    move_handle: Option<Arc<MoveFn>>,
}

impl OverlayDefinition {
    pub fn new<F>(ty: TypeId, draw: F) -> Self
    where
        F: Fn(&Value) -> Result<Overlay, String> + Send + Sync + 'static,
    {
        Self {
            ty,
            draw: Arc::new(draw),
            move_handle: None,
        }
    }

    /// Makes the overlay editable: handles of drawn overlays are dragged
    /// through `move_handle`. The registry checks the type's invariants on
    /// what it returns.
    pub fn with_handles<F>(mut self, move_handle: F) -> Self
    where
        F: Fn(&Value, &str, f64, f64) -> Result<Value, String> + Send + Sync + 'static,
    {
        self.move_handle = Some(Arc::new(move_handle));
        self
    }

    pub fn support(&self) -> OverlaySupport {
        if self.move_handle.is_some() {
            OverlaySupport::Editable
        } else {
            OverlaySupport::Drawn
        }
    }

    /// Draws a value. A draw function that panics is an error, never
    /// propagated. Handles are dropped when the type has no move function.
    pub fn draw(&self, value: &Value) -> Result<Overlay, String> {
        match catch_unwind(AssertUnwindSafe(|| (self.draw)(value))) {
            Ok(Ok(mut overlay)) => {
                if self.move_handle.is_none() {
                    overlay.handles.clear();
                }
                Ok(overlay)
            }
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err(format!("the overlay of `{}` panicked", self.ty)),
        }
    }

    /// Moves a handle. Contained like [`OverlayDefinition::draw`].
    pub fn move_handle(
        &self,
        value: &Value,
        handle: &str,
        x: f64,
        y: f64,
    ) -> Result<Value, String> {
        let Some(function) = &self.move_handle else {
            return Err(format!("values of `{}` have no handles", self.ty));
        };
        if !x.is_finite() || !y.is_finite() {
            return Err("a handle can only move to a finite position".into());
        }
        match catch_unwind(AssertUnwindSafe(|| function(value, handle, x, y))) {
            Ok(result) => result,
            Err(_) => Err(format!("moving a handle of `{}` panicked", self.ty)),
        }
    }
}

impl fmt::Debug for OverlayDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OverlayDefinition({}, {:?})", self.ty, self.support())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::core_types;
    use crate::id::{ExtensionId, FieldId};
    use crate::registry::{
        Extension, ExtensionManifest, Registrar, Registry, RegistryError, SDK_VERSION, Version,
    };
    use crate::types::{FieldDefinition, TypeDefinition};

    const DOT: TypeId = TypeId::from_static("test.dot");

    fn dot(x: f64, y: f64) -> Value {
        Value::structure(
            DOT,
            vec![
                (FieldId::from_static("x"), Value::Float(x)),
                (FieldId::from_static("y"), Value::Float(y)),
            ],
        )
    }

    fn xy(value: &Value) -> Result<(f64, f64), String> {
        let s = value.as_struct().ok_or("not a structure")?;
        match (s.field("x"), s.field("y")) {
            (Some(Value::Float(x)), Some(Value::Float(y))) => Ok((*x, *y)),
            _ => Err("no coordinates".into()),
        }
    }

    /// A dot that must stay right of the y axis, drawn as a point with a
    /// handle; `panics` breaks the draw function.
    struct Dots {
        id: &'static str,
        editable: bool,
        panics: bool,
    }

    impl Extension for Dots {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::new(self.id).unwrap(),
                name: "Dots".into(),
                version: Version::new(0, 1, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            if self.id == "test.dots" {
                registrar.register_type(TypeDefinition::structure(
                    DOT,
                    "Dot",
                    "",
                    vec![
                        FieldDefinition::new(FieldId::from_static("x"), "X", core_types::FLOAT),
                        FieldDefinition::new(FieldId::from_static("y"), "Y", core_types::FLOAT),
                    ],
                ));
                registrar.register_invariant(DOT, "x is not negative.", |value| {
                    match xy(value)?.0 >= 0.0 {
                        true => Ok(()),
                        false => Err("x is negative".into()),
                    }
                });
            }
            let panics = self.panics;
            let overlay = OverlayDefinition::new(DOT, move |value| {
                assert!(!panics, "broken overlay");
                let (x, y) = xy(value)?;
                Ok(Overlay::new("image")
                    .with_shape(Shape::Point { x, y })
                    .with_handle("centre", "Centre", x, y))
            });
            registrar.register_overlay(match self.editable {
                true => overlay.with_handles(|_, handle, x, y| match handle {
                    "centre" => Ok(dot(x, y)),
                    _ => Err(format!("no handle `{handle}`")),
                }),
                false => overlay,
            });
            Ok(())
        }
    }

    fn dots(editable: bool, panics: bool) -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry
            .load(&Dots {
                id: "test.dots",
                editable,
                panics,
            })
            .unwrap();
        registry
    }

    #[test]
    fn an_overlay_draws_values_and_values_inside_collections() {
        let registry = dots(true, false);
        assert_eq!(
            registry.type_def(&DOT).unwrap().overlay,
            OverlaySupport::Editable
        );
        let overlays = registry.overlays_of(&dot(1.0, 2.0)).unwrap();
        assert_eq!(overlays[0].shapes, [Shape::Point { x: 1.0, y: 2.0 }]);
        assert_eq!(overlays[0].handles[0].id, "centre");
        let list = Value::list(DOT.into(), vec![dot(1.0, 2.0), dot(3.0, 4.0)]).unwrap();
        assert_eq!(registry.overlays_of(&list).unwrap().len(), 2);
        let some = Value::some(dot(5.0, 6.0));
        assert_eq!(registry.overlays_of(&some).unwrap().len(), 1);
        assert!(registry.overlays_of(&Value::Float(1.0)).unwrap().is_empty());
        // The overlay is data: serialized with its frame and a tagged kind.
        let json = serde_json::to_string(&overlays[0]).unwrap();
        assert!(
            json.contains(r#""frame":"image""#) && json.contains(r#""kind":"point""#),
            "{json}"
        );
        let catalog = serde_json::to_string(registry.type_def(&DOT).unwrap()).unwrap();
        assert!(catalog.contains(r#""overlay":"editable""#), "{catalog}");
    }

    #[test]
    fn moving_a_handle_checks_the_result() {
        let registry = dots(true, false);
        let moved = registry
            .move_handle(&dot(1.0, 2.0), "centre", 7.0, 8.0)
            .unwrap();
        assert_eq!(xy(&moved).unwrap(), (7.0, 8.0));
        let error = registry
            .move_handle(&dot(1.0, 2.0), "centre", -1.0, 8.0)
            .unwrap_err();
        assert!(error.contains("x is not negative"), "{error}");
        let error = registry
            .move_handle(&dot(1.0, 2.0), "edge", 1.0, 1.0)
            .unwrap_err();
        assert!(error.contains("no handle"), "{error}");
        let error = registry
            .move_handle(&dot(1.0, 2.0), "centre", f64::NAN, 1.0)
            .unwrap_err();
        assert!(error.contains("finite"), "{error}");
        // Without a move function there are no handles to drag.
        let fixed = dots(false, false);
        assert_eq!(fixed.type_def(&DOT).unwrap().overlay, OverlaySupport::Drawn);
        assert!(
            fixed.overlays_of(&dot(1.0, 2.0)).unwrap()[0]
                .handles
                .is_empty()
        );
        assert!(
            fixed
                .move_handle(&dot(1.0, 2.0), "centre", 1.0, 1.0)
                .is_err()
        );
    }

    #[test]
    fn a_panicking_overlay_is_an_error_and_overlays_belong_to_the_type_owner() {
        let broken = dots(true, true);
        let error = broken.overlays_of(&dot(1.0, 2.0)).unwrap_err();
        assert!(error.contains("panicked"), "{error}");
        let mut registry = registry_with_core();
        registry
            .load(&Dots {
                id: "test.dots",
                editable: false,
                panics: false,
            })
            .unwrap();
        let error = registry
            .load(&Dots {
                id: "test.intruder",
                editable: false,
                panics: false,
            })
            .unwrap_err();
        assert!(
            error.to_string().contains("only be registered by"),
            "{error}"
        );
    }

    fn registry_with_core() -> Registry {
        Registry::with_core().unwrap()
    }
}
