//! Rust structures that are also structure values of the workflow: one
//! declaration gives the type's definition (names, descriptions, defaults),
//! the conversion to and from [`Value`] and the JSON of a resource file.
//!
//! The types are ordinary structures of the catalog, so that expressions,
//! inspectors and independent extensions read and build them.

use ov_core::{
    FieldId, HostData, Literal, PackedField, PackedStructs, Tensor, Type, TypeId, UnitDefinition,
    UnitId, Value, core_types,
};
use serde::{Deserialize, Serialize};

pub(crate) const POINT: TypeId = TypeId::from_static("std.point2d");
pub(crate) const LENGTH: TypeId = TypeId::from_static("std.length");
pub(crate) const AREA: TypeId = TypeId::from_static("std.area");
pub(crate) const ANGLE: TypeId = TypeId::from_static("std.angle");
pub(crate) const MATRIX: TypeId = TypeId::from_static("std.matrix");

/// A field's type: how it looks as a workflow value.
pub trait Part: Sized {
    fn ty() -> Type;
    fn to_value(&self) -> Value;
    fn from_value(value: &Value) -> Result<Self, String>;
}

pub(crate) fn wrong<T: Part>(value: &Value) -> String {
    format!("expected `{}`, found `{}`", T::ty(), value.value_type())
}

macro_rules! plain {
    ($rust:ty, $ty:expr, $variant:ident, $to:expr, $from:expr) => {
        impl Part for $rust {
            fn ty() -> Type {
                $ty.into()
            }
            fn to_value(&self) -> Value {
                Value::$variant($to(self))
            }
            fn from_value(value: &Value) -> Result<Self, String> {
                match value {
                    Value::$variant(v) => $from(v),
                    other => Err(wrong::<Self>(other)),
                }
            }
        }
    };
}
plain!(f64, core_types::FLOAT, Float, |v: &f64| *v, |v: &f64| Ok(
    *v
));
plain!(i64, core_types::INT, Int, |v: &i64| *v, |v: &i64| Ok(*v));
plain!(bool, core_types::BOOL, Bool, |v: &bool| *v, |v: &bool| Ok(
    *v
));
plain!(
    String,
    core_types::STRING,
    String,
    |v: &String| v.as_str().into(),
    |v: &std::sync::Arc<str>| Ok(v.to_string())
);
plain!(
    u32,
    core_types::INT,
    Int,
    |v: &u32| i64::from(*v),
    |v: &i64| u32::try_from(*v).map_err(|_| format!("{v} is not a count"))
);

impl<T: Part> Part for Option<T> {
    fn ty() -> Type {
        Type::optional(T::ty())
    }
    fn to_value(&self) -> Value {
        match self {
            Some(v) => Value::some(v.to_value()),
            None => Value::none(T::ty()),
        }
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        match value {
            Value::Optional(o) => o.value().map(T::from_value).transpose(),
            other => Err(wrong::<Self>(other)),
        }
    }
}

impl<T: Part> Part for Vec<T> {
    fn ty() -> Type {
        Type::list(T::ty())
    }
    fn to_value(&self) -> Value {
        let items = self.iter().map(T::to_value).collect();
        // Every item has T's type: the list cannot be refused.
        Value::list(T::ty(), items).unwrap_or_else(|_| Value::none(T::ty()))
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        let list = value.as_list().ok_or_else(|| wrong::<Self>(value))?;
        list.items().iter().map(T::from_value).collect()
    }
}

/// The length units of `std.length`, as the standard library defines them.
const LENGTH_UNITS: [(&str, &str, &str, f64); 6] = [
    ("m", "m", "Metre", 1.0),
    ("cm", "cm", "Centimetre", 1e-2),
    ("mm", "mm", "Millimetre", 1e-3),
    ("um", "µm", "Micrometre", 1e-6),
    ("nm", "nm", "Nanometre", 1e-9),
    ("in", "in", "Inch", 0.0254),
];

fn definition(unit: (&'static str, &str, &str, f64)) -> UnitDefinition {
    UnitDefinition::new(UnitId::from_static(unit.0), unit.1, unit.2, unit.3)
}

pub(crate) fn length_unit(id: &str) -> Option<UnitDefinition> {
    LENGTH_UNITS.into_iter().find(|u| u.0 == id).map(definition)
}

/// The area unit that goes with a length unit.
pub(crate) fn area_unit(length: &str) -> UnitDefinition {
    definition(match length {
        "m" => ("m2", "m²", "Square Metre", 1.0),
        "cm" => ("cm2", "cm²", "Square Centimetre", 1e-4),
        "um" | "nm" => ("um2", "µm²", "Square Micrometre", 1e-12),
        _ => ("mm2", "mm²", "Square Millimetre", 1e-6),
    })
}

/// A physical length: a number and its unit, a `std.length` in a workflow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Length {
    pub value: f64,
    pub unit: String,
}

impl Length {
    /// A length in a unit of `std.length` (`mm`, `um`, `in` …).
    pub fn new(value: f64, unit: &str) -> Self {
        Self {
            value,
            unit: unit.to_owned(),
        }
    }
    /// From text as a person writes it: `5 mm`, `0.2in`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("`{text}` is no length like `5 mm`");
        let t = text.trim();
        let at = t.find(|c: char| c.is_alphabetic()).ok_or_else(bad)?;
        let (value, unit) = t.split_at(at);
        let l = Self::new(value.trim().parse().map_err(|_| bad())?, unit);
        l.metres().map_err(|_| bad())?;
        Ok(l)
    }
    pub fn mm(value: f64) -> Self {
        Self::new(value, "mm")
    }
    /// Metres per unit, or why the unit is not one.
    pub fn factor(&self) -> Result<f64, String> {
        length_unit(&self.unit)
            .map(|u| u.factor)
            .ok_or_else(|| format!("`{}` is not a unit of length", self.unit))
    }
    pub fn metres(&self) -> Result<f64, String> {
        let m = self.value * self.factor()?;
        if m.is_finite() {
            Ok(m)
        } else {
            Err(format!("the length is {}", self.value))
        }
    }
    /// The number of `unit`s (a length: one coordinate unit) in it.
    pub fn in_units_of(&self, unit: &Length) -> Result<f64, String> {
        if self.unit == unit.unit {
            return Ok(self.value / unit.value);
        }
        Ok(self.metres()? / unit.metres()?)
    }
}

impl Part for Length {
    fn ty() -> Type {
        LENGTH.into()
    }
    fn to_value(&self) -> Value {
        let unit = length_unit(&self.unit).unwrap_or_else(|| definition(LENGTH_UNITS[0]));
        Value::quantity(LENGTH, self.value, &unit)
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        let q = value
            .as_quantity()
            .filter(|_| value.value_type() == LENGTH)
            .ok_or_else(|| wrong::<Self>(value))?;
        Ok(Length::new(q.magnitude(), q.unit_id().as_str()))
    }
}

/// Positions in one named frame: a packed list of points in a workflow,
/// `{"frame": …, "xy": [[x, y], …]}` in a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Points {
    pub frame: String,
    pub xy: Vec<[f64; 2]>,
}

impl Points {
    pub fn new(frame: impl Into<String>, xy: Vec<[f64; 2]>) -> Self {
        Self {
            frame: frame.into(),
            xy,
        }
    }
    pub fn check(&self) -> Result<(), String> {
        match self
            .xy
            .iter()
            .position(|p| !p.iter().all(|v| v.is_finite()))
        {
            Some(i) => Err(format!("point {i} is not finite")),
            None => Ok(()),
        }
    }
}

pub(crate) fn point_value(p: [f64; 2], frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            (FieldId::from_static("x"), Value::Float(p[0])),
            (FieldId::from_static("y"), Value::Float(p[1])),
            (FieldId::from_static("frame"), Value::String(frame.into())),
        ],
    )
}

pub(crate) fn read_point(value: &Value) -> Result<([f64; 2], String), String> {
    let s = value.as_struct().ok_or("not a point")?;
    match (s.field("x"), s.field("y"), s.field("frame")) {
        (Some(Value::Float(x)), Some(Value::Float(y)), Some(Value::String(f))) => {
            Ok(([*x, *y], f.to_string()))
        }
        _ => Err("not a point".into()),
    }
}

impl Part for Points {
    fn ty() -> Type {
        Type::list(POINT.into())
    }
    fn to_value(&self) -> Value {
        let numbers = self.xy.iter().flatten().copied().collect();
        let layout = vec![
            PackedField::Number(FieldId::from_static("x")),
            PackedField::Number(FieldId::from_static("y")),
            PackedField::Constant(
                FieldId::from_static("frame"),
                Value::String(self.frame.as_str().into()),
            ),
        ];
        // Two numbers per row by construction.
        PackedStructs::new(POINT, layout, numbers)
            .map_or_else(|| Value::none(POINT.into()), Value::packed_list)
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        let list = value.as_list().ok_or_else(|| wrong::<Self>(value))?;
        if let Some(p) = list.packed()
            && let (Some(x), Some(y), Some(Value::String(frame))) = (
                p.number_index("x"),
                p.number_index("y"),
                p.constant("frame"),
            )
        {
            let xy = (0..p.len()).map(|i| [p.row(i)[x], p.row(i)[y]]).collect();
            return Ok(Points::new(&**frame, xy));
        }
        let mut out = Points::default();
        for (i, item) in list.items().iter().enumerate() {
            let (p, frame) = read_point(item)?;
            if i == 0 {
                out.frame = frame;
            } else if frame != out.frame {
                return Err(format!(
                    "the points are in the frames `{}` and `{frame}`",
                    out.frame
                ));
            }
            out.xy.push(p);
        }
        Ok(out)
    }
}

/// A matrix, row after row; a `std.matrix` in a workflow.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub rows: usize,
    pub columns: usize,
    pub values: Vec<f64>,
}

impl Grid {
    pub fn from_matrix(m: &nalgebra::DMatrix<f64>) -> Self {
        Self {
            rows: m.nrows(),
            columns: m.ncols(),
            values: m.transpose().iter().copied().collect(),
        }
    }
    pub fn matrix(&self) -> Result<nalgebra::DMatrix<f64>, String> {
        if self.rows.checked_mul(self.columns) != Some(self.values.len()) {
            return Err(format!(
                "{} values for {} × {}",
                self.values.len(),
                self.rows,
                self.columns
            ));
        }
        Ok(nalgebra::DMatrix::from_row_slice(
            self.rows,
            self.columns,
            &self.values,
        ))
    }
}

impl Part for Grid {
    fn ty() -> Type {
        MATRIX.into()
    }
    fn to_value(&self) -> Value {
        let data = HostData::from(self.values.clone());
        match Tensor::from_host(&[self.rows, self.columns], data) {
            Ok(t) => Value::structure(
                MATRIX,
                vec![(FieldId::from_static("elements"), Value::Tensor(t))],
            ),
            Err(_) => Value::none(MATRIX.into()),
        }
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        let Some(Value::Tensor(t)) = value.as_struct().and_then(|s| s.field("elements")) else {
            return Err(wrong::<Self>(value));
        };
        let [rows, columns] = t.shape() else {
            return Err("a matrix has two dimensions".into());
        };
        Ok(Grid {
            rows: *rows,
            columns: *columns,
            values: t
                .head(t.len())
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(ov_core::Element::as_f64)
                .collect(),
        })
    }
}

/// A default a constant may leave out.
pub(crate) fn literal_list() -> Literal {
    Literal::List(Vec::new())
}

/// Declares a structure type: see the module documentation.
macro_rules! record {
    ($(#[$meta:meta])* $name:ident = $id:literal, $title:literal, $text:literal {
        $( $field:ident : $ty:ty, $ftitle:literal, $ftext:literal $(, $default:expr)? ; )+
    }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $( #[doc = $ftext] pub $field: $ty, )+
        }
        impl $name {
            pub const TYPE: ov_core::TypeId = ov_core::TypeId::from_static($id);
            /// The type as registered.
            pub fn definition() -> ov_core::TypeDefinition {
                ov_core::TypeDefinition::structure(Self::TYPE, $title, $text, vec![
                    $( {
                        let field = ov_core::FieldDefinition::new(
                            ov_core::FieldId::from_static(stringify!($field)),
                            $ftitle,
                            <$ty as $crate::record::Part>::ty(),
                        ).with_description($ftext);
                        $( let field = field.with_default($default); )?
                        field
                    }, )+
                ])
            }
        }
        impl $crate::record::Part for $name {
            fn ty() -> ov_core::Type {
                Self::TYPE.into()
            }
            fn to_value(&self) -> ov_core::Value {
                ov_core::Value::structure(Self::TYPE, vec![
                    $( (
                        ov_core::FieldId::from_static(stringify!($field)),
                        $crate::record::Part::to_value(&self.$field),
                    ), )+
                ])
            }
            fn from_value(value: &ov_core::Value) -> Result<Self, String> {
                let s = value
                    .as_struct()
                    .filter(|_| value.value_type() == Self::TYPE)
                    .ok_or_else(|| $crate::record::wrong::<Self>(value))?;
                Ok(Self {
                    $( $field: s
                        .field(stringify!($field))
                        .ok_or_else(|| format!("there is no `{}`", stringify!($field)))
                        .and_then(<$ty as $crate::record::Part>::from_value)
                        .map_err(|e| format!("{}: {e}", stringify!($field)))?, )+
                })
            }
        }
    };
}
pub(crate) use record;

/// Declares an enumeration type; the first variant is the default.
macro_rules! choice {
    ($(#[$meta:meta])* $name:ident = $id:literal, $title:literal, $text:literal {
        $( $variant:ident = $vid:literal, $vtitle:literal, $vtext:literal ; )+
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $( #[doc = $vtext] #[serde(rename = $vid)] $variant, )+
        }
        impl $name {
            pub const TYPE: ov_core::TypeId = ov_core::TypeId::from_static($id);
            pub fn definition() -> ov_core::TypeDefinition {
                ov_core::TypeDefinition::enumeration(Self::TYPE, $title, $text, vec![
                    $( ov_core::EnumVariant::new(ov_core::VariantId::from_static($vid), $vtitle)
                        .with_description($vtext), )+
                ])
            }
            /// The variant's stable identifier.
            pub fn id(self) -> &'static str {
                match self { $( Self::$variant => $vid, )+ }
            }
            pub fn from_id(id: &str) -> Option<Self> {
                match id { $( $vid => Some(Self::$variant), )+ _ => None }
            }
        }
        impl $crate::record::Part for $name {
            fn ty() -> ov_core::Type {
                Self::TYPE.into()
            }
            fn to_value(&self) -> ov_core::Value {
                ov_core::Value::enumeration(Self::TYPE, ov_core::VariantId::from_static(self.id()))
            }
            fn from_value(value: &ov_core::Value) -> Result<Self, String> {
                value
                    .as_enum()
                    .filter(|_| value.value_type() == Self::TYPE)
                    .and_then(|e| Self::from_id(e.variant().as_str()))
                    .ok_or_else(|| $crate::record::wrong::<Self>(value))
            }
        }
    };
}
pub(crate) use choice;

/// An angle in radians, shown in degrees; a `std.angle` in a workflow.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Angle(pub f64);

impl Part for Angle {
    fn ty() -> Type {
        ANGLE.into()
    }
    fn to_value(&self) -> Value {
        let degree = definition(("deg", "°", "Degree", std::f64::consts::PI / 180.0));
        Value::quantity(ANGLE, self.0.to_degrees(), &degree)
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        value
            .as_quantity()
            .filter(|_| value.value_type() == ANGLE)
            .map(|q| Angle(q.base_value()))
            .ok_or_else(|| wrong::<Self>(value))
    }
}

/// An area: square units of a length unit; a `std.area` in a workflow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub square_metres: f64,
    /// The length unit whose square it is shown in.
    pub unit: String,
}

impl Part for Area {
    fn ty() -> Type {
        AREA.into()
    }
    fn to_value(&self) -> Value {
        let unit = area_unit(&self.unit);
        Value::quantity(AREA, self.square_metres / unit.factor, &unit)
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        let q = value
            .as_quantity()
            .filter(|_| value.value_type() == AREA)
            .ok_or_else(|| wrong::<Self>(value))?;
        Ok(Area {
            square_metres: q.base_value(),
            unit: q.unit_id().as_str().trim_end_matches('2').to_owned(),
        })
    }
}

/// One position with its frame; a `std.point2d` in a workflow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct At {
    pub x: f64,
    pub y: f64,
    pub frame: String,
}

impl At {
    pub fn new(p: [f64; 2], frame: &str) -> Self {
        Self {
            x: p[0],
            y: p[1],
            frame: frame.to_owned(),
        }
    }
    pub fn xy(&self) -> [f64; 2] {
        [self.x, self.y]
    }
}

impl Part for At {
    fn ty() -> Type {
        POINT.into()
    }
    fn to_value(&self) -> Value {
        point_value(self.xy(), &self.frame)
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        read_point(value).map(|(p, frame)| At::new(p, &frame))
    }
}
