//! What may be recorded: metadata fields and annotation classes.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::record::{Acceptance, FieldValue};
use crate::id::TypeId;

/// Whether `id` may name a class, a field, a partition or a saved view:
/// 1 to 64 lower-case letters, digits, `_`, `-` and `.`.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'.')
        })
}

/// Whether `text` is an RFC 3339 date and time (`2026-12-12T08:30:00Z`) or
/// a date alone.
pub fn valid_timestamp(text: &str) -> bool {
    let b = text.as_bytes();
    let number = |from: usize, to: usize| -> Option<u32> {
        b.get(from..to)?.iter().try_fold(0u32, |n, c| {
            c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0'))
        })
    };
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    let (Some(year), Some(month), Some(day)) = (number(0, 4), number(5, 7), number(8, 10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    if !(at(4, b'-') && at(7, b'-') && (1..=days).contains(&day)) {
        return false;
    }
    if b.len() == 10 {
        return true;
    }
    let time = matches!(
        (number(11, 13), number(14, 16), number(17, 19)),
        (Some(h), Some(m), Some(s)) if h < 24 && m < 60 && s < 61
    ) && at(13, b':')
        && at(16, b':')
        && matches!(b.get(10), Some(b'T' | b't' | b' '));
    let mut rest = b.get(19..).unwrap_or_default();
    if rest.first() == Some(&b'.') {
        let digits = rest[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return false;
        }
        rest = &rest[1 + digits..];
    }
    let zone = match rest {
        b"Z" | b"z" => true,
        [b'+' | b'-', zone @ ..] => {
            zone.len() == 5
                && zone[2] == b':'
                && zone
                    .iter()
                    .enumerate()
                    .all(|(i, c)| i == 2 || c.is_ascii_digit())
        }
        _ => false,
    };
    time && zone
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    #[default]
    Text,
    Integer,
    Number,
    Boolean,
    /// RFC 3339; a date alone is accepted.
    Timestamp,
    /// One of the allowed values.
    Choice,
}

/// A metadata field of a dataset's samples, an attribute of a class, or a
/// parameter of something an extension contributes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataField {
    /// Stable; values refer to it.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub kind: FieldKind,
    /// The unit of a number (`mm`, `ms`, `°C`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum: Option<f64>,
    /// The values of a [`FieldKind::Choice`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// A missing value is a finding of a check, never an error of an edit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

impl MetadataField {
    pub fn new(id: &str, name: &str, kind: FieldKind) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            ..Self::default()
        }
    }

    pub fn described(mut self, description: &str) -> Self {
        self.description = description.into();
        self
    }

    pub fn in_unit(mut self, unit: &str) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn between(mut self, minimum: f64, maximum: f64) -> Self {
        (self.minimum, self.maximum) = (Some(minimum), Some(maximum));
        self
    }

    pub fn one_of(mut self, allowed: &[&str]) -> Self {
        self.kind = FieldKind::Choice;
        self.allowed = allowed.iter().map(|a| (*a).to_owned()).collect();
        self
    }

    /// Why the definition itself is not usable.
    pub fn problem(&self) -> Option<String> {
        if !valid_id(&self.id) {
            return Some(format!(
                "`{}` is not a field id (lower-case letters, digits, `_`, `-`, `.`)",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Some(format!("field `{}` needs a name", self.id));
        }
        if (self.kind == FieldKind::Choice) == self.allowed.is_empty() {
            return Some(format!(
                "field `{}`: a choice, and only a choice, lists its allowed values",
                self.id
            ));
        }
        if let (Some(a), Some(b)) = (self.minimum, self.maximum) {
            if a.is_nan() || b.is_nan() || a > b {
                return Some(format!("field `{}`: the limits are reversed", self.id));
            }
        }
        None
    }

    /// Whether `value` fits the field; an unknown value always does.
    pub fn check(&self, value: &FieldValue) -> Result<(), String> {
        let wrong = |expected: &str| Err(format!("`{}` takes {expected}", self.id));
        match (self.kind, value) {
            (_, FieldValue::Unknown { .. }) | (FieldKind::Boolean, FieldValue::Boolean(_)) => {}
            (FieldKind::Text, FieldValue::Text(_)) => {}
            (FieldKind::Integer, FieldValue::Integer(_)) => {}
            (FieldKind::Number, FieldValue::Integer(_) | FieldValue::Number(_)) => {}
            (FieldKind::Timestamp, FieldValue::Text(t)) => {
                if !valid_timestamp(t) {
                    return wrong("a date, or a date and time with its zone (RFC 3339)");
                }
            }
            (FieldKind::Choice, FieldValue::Text(t)) => {
                if !self.allowed.contains(t) {
                    return Err(format!(
                        "`{}` is one of {}, not `{t}`",
                        self.id,
                        self.allowed.join(", ")
                    ));
                }
            }
            (FieldKind::Text, _) => return wrong("text"),
            (FieldKind::Integer, _) => return wrong("a whole number"),
            (FieldKind::Number, _) => return wrong("a number"),
            (FieldKind::Boolean, _) => return wrong("true or false"),
            (FieldKind::Timestamp, _) => return wrong("a date as text"),
            (FieldKind::Choice, _) => return wrong("one of its allowed values"),
        }
        if let Some(v) = value.as_f64() {
            if !v.is_finite()
                || self.minimum.is_some_and(|m| v < m)
                || self.maximum.is_some_and(|m| v > m)
            {
                let limit = |v: Option<f64>| v.map_or("…".into(), |v| v.to_string());
                return Err(format!(
                    "`{}` is between {} and {}, not {v}",
                    self.id,
                    limit(self.minimum),
                    limit(self.maximum)
                ));
            }
        }
        Ok(())
    }

    /// Reads text (a cell of a table, an argument) as a value of the field.
    /// Empty text is no value.
    pub fn parse(&self, text: &str) -> Result<Option<FieldValue>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let value = match self.kind {
            FieldKind::Text | FieldKind::Timestamp | FieldKind::Choice => FieldValue::from(text),
            FieldKind::Integer => FieldValue::Integer(
                text.parse()
                    .map_err(|_| format!("`{text}` is not a whole number (`{}`)", self.id))?,
            ),
            FieldKind::Number => FieldValue::Number(
                text.parse()
                    .map_err(|_| format!("`{text}` is not a number (`{}`)", self.id))?,
            ),
            FieldKind::Boolean => match text.to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" => true.into(),
                "false" | "no" | "0" => false.into(),
                _ => return Err(format!("`{text}` is not true or false (`{}`)", self.id)),
            },
        };
        self.check(&value).map(|()| Some(value))
    }
}

/// What a class is for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassRole {
    /// Said of a whole sample: a category, an outcome, normal or anomalous.
    Label,
    /// One thing with a place: instances stay apart.
    #[default]
    Object,
    /// An area without instances (semantic segmentation).
    Region,
    /// Left out of training and evaluation.
    Ignore,
    /// Not annotated, but named: what is left of a label map.
    Background,
}

/// A named landmark of a class of things.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkeletonPoint {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// The landmarks of a class and which of them are joined.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skeleton {
    pub points: Vec<SkeletonPoint>,
    /// Pairs of point ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<[String; 2]>,
}

/// A class annotations can have.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassDefinition {
    /// Stable; annotations and models refer to it. The name can change.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// `#rrggbb`; how it is shown, never what identifies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub parent: Option<String>,
    #[serde(default)]
    pub role: ClassRole,
    /// The geometry its annotations may have; empty: any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<TypeId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<MetadataField>,
    /// Of a label: what is done with parts it is said of. `accept` is
    /// normal, `reject` is defective.
    #[serde(default, skip_serializing_if = "undecided")]
    pub acceptance: Acceptance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub skeleton: Option<Skeleton>,
    /// Its annotations carry a transcription.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text: bool,
    /// Its annotations carry an expected measurement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measurement: bool,
    /// How many a sample has; outside, a check says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum_count: Option<u32>,
    /// Pixels an annotation covers; outside, a check says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_area: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum_area: Option<f64>,
    /// The largest intersection over union two annotations of the class may
    /// have; `None`: any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum_overlap: Option<f64>,
    /// No longer offered for new annotations; existing ones stay valid.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retired: bool,
}

fn undecided(a: &Acceptance) -> bool {
    *a == Acceptance::Undecided
}

impl ClassDefinition {
    pub fn new(id: &str, name: &str, role: ClassRole) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            role,
            ..Self::default()
        }
    }
}

/// The classes of a dataset.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationSchema {
    /// Raised by every change of the schema.
    pub version: u32,
    /// In the order they are listed.
    #[serde(default)]
    pub classes: Vec<ClassDefinition>,
    /// A sample has at most one label (multiclass); otherwise any number
    /// (multi-label).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single_label: bool,
}

/// Most classes a schema holds.
pub const MAX_CLASSES: usize = 10_000;

impl AnnotationSchema {
    pub fn class(&self, id: &str) -> Option<&ClassDefinition> {
        self.classes.iter().find(|c| c.id == id)
    }

    pub fn labels(&self) -> impl Iterator<Item = &ClassDefinition> {
        self.classes.iter().filter(|c| c.role == ClassRole::Label)
    }

    /// Why the schema is not usable.
    pub fn problem(&self) -> Option<String> {
        if self.classes.len() > MAX_CLASSES {
            return Some(format!("a schema has at most {MAX_CLASSES} classes"));
        }
        let mut ids = BTreeSet::new();
        for class in &self.classes {
            let of = |what: String| Some(format!("class `{}`: {what}", class.id));
            if !valid_id(&class.id) {
                return Some(format!(
                    "`{}` is not a class id (lower-case letters, digits, `_`, `-`, `.`)",
                    class.id
                ));
            }
            if !ids.insert(class.id.as_str()) {
                return Some(format!("class `{}` is defined twice", class.id));
            }
            if class.name.trim().is_empty() {
                return of("it needs a name".into());
            }
            if let Some(color) = &class.color {
                let hex = color.strip_prefix('#').unwrap_or("");
                if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return of(format!("`{color}` is not a colour (`#rrggbb`)"));
                }
            }
            if class.role == ClassRole::Label && !class.types.is_empty() {
                return of("a label is about the whole sample and has no geometry".into());
            }
            let mut attributes = BTreeSet::new();
            for attribute in &class.attributes {
                if let Some(problem) = attribute.problem() {
                    return of(problem);
                }
                if !attributes.insert(&attribute.id) {
                    return of(format!("attribute `{}` is defined twice", attribute.id));
                }
            }
            if let Some(skeleton) = &class.skeleton {
                let points: BTreeSet<&String> = skeleton.points.iter().map(|p| &p.id).collect();
                if points.len() != skeleton.points.len() || points.is_empty() {
                    return of("a skeleton has points with different ids".into());
                }
                if let Some([a, b]) = skeleton
                    .edges
                    .iter()
                    .find(|[a, b]| a == b || !points.contains(a) || !points.contains(b))
                {
                    return of(format!("the skeleton joins `{a}` and `{b}`"));
                }
            }
            // A chain of parents ends.
            let mut parent = class.parent.as_deref();
            let mut steps = 0;
            while let Some(id) = parent {
                let Some(next) = self.class(id) else {
                    return of(format!("its parent `{id}` is not defined"));
                };
                steps += 1;
                if steps > self.classes.len() {
                    return of("it is its own ancestor".into());
                }
                parent = next.parent.as_deref();
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn timestamps_are_rfc_3339() {
        for good in [
            "2026-12-12",
            "2024-02-29T23:59:60Z",
            "2026-12-12T08:30:00.25+01:00",
        ] {
            assert!(valid_timestamp(good), "{good}");
        }
        for bad in [
            "",
            "12.12.2026",
            "2026-02-29",
            "2026-12-12T08:30",
            "2026-12-12T08:30:00",
            "2026-12-12T08:30:00.Z",
            "2026-13-01",
            "2026-12-12T25:00:00Z",
            "é026-12-12",
        ] {
            assert!(!valid_timestamp(bad), "{bad}");
        }
    }

    #[test]
    fn fields_check_and_read_their_values() {
        let gain = MetadataField::new("gain", "Gain", FieldKind::Number).between(0.0, 24.0);
        assert_eq!(gain.parse(" 3.5 "), Ok(Some(3.5.into())));
        assert_eq!(gain.parse(""), Ok(None));
        assert!(gain.parse("30").unwrap_err().contains("between 0 and 24"));
        assert!(gain.parse("NaN").is_err());
        assert!(gain.check(&"3".into()).is_err());
        assert!(
            gain.check(&FieldValue::Unknown {
                unknown: "not logged".into()
            })
            .is_ok()
        );
        let side = MetadataField::new("side", "Side", FieldKind::Choice).one_of(&["top", "bottom"]);
        assert!(side.check(&"top".into()).is_ok() && side.check(&"left".into()).is_err());
        assert!(
            MetadataField::new("Side", "Side", FieldKind::Text)
                .problem()
                .is_some()
        );
        assert!(
            MetadataField::new("s", "S", FieldKind::Choice)
                .problem()
                .is_some()
        );
    }

    #[test]
    fn a_schema_is_checked_as_a_whole() {
        let mut schema = AnnotationSchema {
            classes: vec![
                ClassDefinition::new("defect", "Defect", ClassRole::Object),
                ClassDefinition {
                    parent: Some("defect".into()),
                    ..ClassDefinition::new("scratch", "Scratch", ClassRole::Object)
                },
            ],
            ..AnnotationSchema::default()
        };
        assert_eq!(schema.problem(), None);
        schema.classes[0].parent = Some("scratch".into());
        assert!(schema.problem().unwrap().contains("ancestor"));
        schema.classes[0].parent = Some("gone".into());
        assert!(schema.problem().unwrap().contains("not defined"));
        schema.classes[0].parent = None;
        schema.classes[0].color = Some("red".into());
        assert!(schema.problem().unwrap().contains("colour"));
        schema.classes[0].color = None;
        schema.classes[1].id = "defect".into();
        assert!(schema.problem().unwrap().contains("twice"));
    }
}
