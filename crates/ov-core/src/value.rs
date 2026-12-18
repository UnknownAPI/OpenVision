//! Runtime values.
//!
//! [`Value`] is what flows along graph connections at run time. The set of
//! value *shapes* is closed — scalars, enum variants, lists, optionals,
//! structures, images and opaque extension values ([`CustomValue`]) — while
//! the set of types is open. Every value knows its own [`Type`].
//!
//! [`Literal`] is the JSON-shaped form a constant takes in a workflow file.
//! It carries no type: the registry decodes it against the type expected at
//! the place it is used (`Registry::value_from_literal`).

use std::any::Any;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::core_types;
use crate::id::{FieldId, TypeId, UnitId, VariantId};
use crate::image::{Image, PixelFormat};
use crate::tensor::{Tensor, TensorSummary};
use crate::types::{Type, UnitDefinition};

/// Lists longer than this are truncated in a [`ValueSummary`].
pub const SUMMARY_LIST_LIMIT: usize = 64;

/// A value defined by an extension. Shared immutably between nodes.
pub trait CustomValue: Any + Send + Sync + fmt::Debug {
    /// The registered type of this value.
    fn value_type(&self) -> Type;
    /// Access for downcasting to the concrete type.
    fn as_any(&self) -> &dyn Any;
    /// Short human-readable rendering for inspectors and logs.
    fn display(&self) -> String {
        format!("{self:?}")
    }
    /// Named parts for generic inspectors. Purely informational.
    fn inspect(&self) -> Vec<(String, Value)> {
        Vec::new()
    }
    /// Equality with another value of the same type. Must be implemented by
    /// types that declare the `equatable` capability.
    fn equals(&self, _other: &dyn CustomValue) -> Option<bool> {
        None
    }
    /// Ordering relative to another value of the same type. Must be
    /// implemented by types that declare the `comparable` capability.
    fn compare(&self, _other: &dyn CustomValue) -> Option<Ordering> {
        None
    }
    /// The identity of the value by its content: equal only for values no
    /// node can tell apart. `None` (the default): the engine cannot know such
    /// a value again when it enters a run from outside.
    fn content_key(&self) -> Option<crate::identity::ContentKey> {
        None
    }
    /// Counts what the value holds ([`crate::memory::MemoryReport::block`]).
    /// `false` (the default): it does not say, and is reported as unmeasured.
    fn memory(&self, _report: &mut crate::memory::MemoryReport) -> bool {
        false
    }
}

/// A variant of a registered enum type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumValue {
    ty: Type,
    variant: VariantId,
}

impl EnumValue {
    pub fn enum_type(&self) -> &Type {
        &self.ty
    }
    pub fn variant(&self) -> &VariantId {
        &self.variant
    }
}

/// A homogeneous list. Elements are shared, never copied, when the list is
/// cloned.
///
/// A list of structures can be stored packed ([`PackedStructs`]: their
/// numbers in one array, fields that are the same for every item once).
/// It is the same value: [`ListValue::items`] builds the items the first
/// time it is called and keeps them; [`ListValue::len`] and
/// [`ListValue::packed`] never build them (ADR 0039).
#[derive(Clone, Debug)]
pub struct ListValue {
    /// `core.list<element>`.
    ty: Type,
    storage: Storage,
}

#[derive(Clone, Debug)]
enum Storage {
    Items(Arc<[Value]>),
    /// The numbers the items are made of, and the items once someone asked.
    Compact {
        rows: Rows,
        items: OnceLock<Arc<[Value]>>,
    },
}

#[derive(Clone, Debug)]
enum Rows {
    Structs(Arc<PackedStructs>),
    Floats(Arc<[f64]>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Structs(packed) => packed.len(),
            Rows::Floats(numbers) => numbers.len(),
        }
    }
    fn item(&self, i: usize) -> Value {
        match self {
            Rows::Structs(packed) => packed.item(i),
            Rows::Floats(numbers) => Value::Float(numbers[i]),
        }
    }
    fn bytes(&self) -> usize {
        std::mem::size_of_val(match self {
            Rows::Structs(packed) => &*packed.numbers,
            Rows::Floats(numbers) => &**numbers,
        })
    }
}

impl ListValue {
    pub fn element_type(&self) -> &Type {
        // Constructed with exactly one argument.
        self.ty.args().first().unwrap_or(&self.ty)
    }
    /// The items. For a packed list they are built on the first call.
    pub fn items(&self) -> &[Value] {
        match &self.storage {
            Storage::Items(items) => items,
            Storage::Compact { rows, items } => items.get_or_init(|| {
                crate::memory::copied(crate::memory::CopyKind::Expanded, rows.bytes());
                (0..rows.len()).map(|i| rows.item(i)).collect()
            }),
        }
    }
    pub fn len(&self) -> usize {
        match &self.storage {
            Storage::Items(items) => items.len(),
            Storage::Compact { rows, .. } => rows.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The packed storage, when the list has one: readers that only need
    /// the numbers use it and never build the items.
    pub fn packed(&self) -> Option<&PackedStructs> {
        match &self.storage {
            Storage::Compact {
                rows: Rows::Structs(packed),
                ..
            } => Some(packed),
            _ => None,
        }
    }
    /// The numbers of a list of `core.float`, which are there already when
    /// the list was made by [`Value::floats`]. `None` for a list of anything
    /// else.
    pub fn floats(&self) -> Option<Cow<'_, [f64]>> {
        match &self.storage {
            Storage::Compact {
                rows: Rows::Floats(numbers),
                ..
            } => Some(Cow::Borrowed(numbers)),
            Storage::Items(items)
                if self.element_type().id().map(TypeId::as_str) == Some("core.float") =>
            {
                let number = |item: &Value| match item {
                    Value::Float(number) => Some(*number),
                    _ => None,
                };
                items.iter().map(number).collect::<Option<_>>()
            }
            _ => None,
        }
    }
    /// The items that exist as values: all of an ordinary list, those of a
    /// compact one only after something asked for them.
    pub(crate) fn built_items(&self) -> Option<&[Value]> {
        match &self.storage {
            Storage::Items(items) => Some(items),
            Storage::Compact { items, .. } => items.get().map(|items| &**items),
        }
    }
    /// The bytes of the numbers of a compact list.
    pub(crate) fn packed_bytes(&self) -> Option<u64> {
        match &self.storage {
            Storage::Items(_) => None,
            Storage::Compact { rows, .. } => Some(rows.bytes() as u64),
        }
    }
    /// Item `i`, without building the others of a compact list.
    pub fn get(&self, i: usize) -> Option<Value> {
        match self.built_items() {
            Some(items) => items.get(i).cloned(),
            None => match &self.storage {
                Storage::Compact { rows, .. } if i < rows.len() => Some(rows.item(i)),
                _ => None,
            },
        }
    }
    /// The last item, without building the others of a compact list.
    pub fn last(&self) -> Option<Value> {
        self.len().checked_sub(1).and_then(|last| self.get(last))
    }
    /// The first `n` items (fewer if the list is shorter), without building
    /// the others of a compact list.
    pub fn head(&self, n: usize) -> Vec<Value> {
        (0..self.len().min(n)).filter_map(|i| self.get(i)).collect()
    }
}

/// A field of a packed structure ([`PackedStructs`]).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PackedField {
    /// A `core.float` field, one number per item.
    Number(FieldId),
    /// A `core.int` field, one number per item: a whole one that a float
    /// holds exactly (up to 2^53).
    Integer(FieldId),
    /// A `core.bool` field, one number per item: 0 for false.
    Flag(FieldId),
    /// A quantity, one number per item: the magnitude, in the unit of the
    /// quantity given here.
    Quantity(FieldId, Arc<QuantityValue>),
    /// A structure with fields of its own (a keypoint's position).
    Struct(FieldId, TypeId, Arc<[PackedField]>),
    /// A field with the same value in every item (a point's frame).
    Constant(FieldId, Value),
}

impl PackedField {
    /// How many numbers of a row it takes.
    fn width(&self) -> usize {
        match self {
            PackedField::Constant(..) => 0,
            PackedField::Struct(_, _, fields) => fields.iter().map(PackedField::width).sum(),
            _ => 1,
        }
    }

    fn id(&self) -> &FieldId {
        match self {
            PackedField::Number(id)
            | PackedField::Integer(id)
            | PackedField::Flag(id)
            | PackedField::Quantity(id, _)
            | PackedField::Struct(id, ..)
            | PackedField::Constant(id, _) => id,
        }
    }

    /// The field made of the numbers it takes from `row`.
    fn value(&self, row: &[f64]) -> Value {
        let number = || row.first().copied().unwrap_or(f64::NAN);
        match self {
            PackedField::Number(_) => Value::Float(number()),
            PackedField::Integer(_) => Value::Int(number() as i64),
            PackedField::Flag(_) => Value::Bool(number() != 0.0),
            PackedField::Quantity(_, like) => {
                Value::Quantity(Arc::new(like.with_magnitude(number())))
            }
            PackedField::Struct(_, ty, fields) => structure_of(ty, fields, row),
            PackedField::Constant(_, value) => value.clone(),
        }
    }
}

fn structure_of(ty: &TypeId, layout: &[PackedField], mut row: &[f64]) -> Value {
    let fields = layout.iter().map(|field| {
        let (own, rest) = row.split_at(field.width().min(row.len()));
        row = rest;
        (field.id().clone(), field.value(own))
    });
    Value::structure(ty.clone(), fields.collect())
}

/// Items of one structure type stored as rows of numbers: the compact form
/// of long lists of points (outlines, contours, edge points), keypoints and
/// the like. The layout lists every field of the structure in its definition
/// order.
#[derive(Clone, Debug)]
pub struct PackedStructs {
    element: TypeId,
    layout: Arc<[PackedField]>,
    numbers: Arc<[f64]>,
    width: usize,
    proven: Proven,
}

/// Whose rules all items were found to follow (0: nobody's).
/// Items never change, so once is enough however many steps they pass.
#[derive(Debug, Default)]
struct Proven(AtomicU64);

impl Clone for Proven {
    fn clone(&self) -> Self {
        Self(AtomicU64::new(self.0.load(Relaxed)))
    }
}

impl PackedStructs {
    /// `numbers` holds one row per item: the numbers of every field, in layout
    /// order. `None` when no field takes a number or the numbers do not fill
    /// whole rows.
    pub fn new(element: TypeId, layout: Vec<PackedField>, numbers: Vec<f64>) -> Option<Self> {
        let width = layout.iter().map(PackedField::width).sum();
        if width == 0 || numbers.len() % width != 0 {
            return None;
        }
        Some(Self {
            element,
            layout: Arc::from(layout),
            numbers: Arc::from(numbers),
            width,
            proven: Proven::default(),
        })
    }
    /// Whether the items were found to follow the rules numbered `rules`.
    pub(crate) fn is_proven(&self, rules: u64) -> bool {
        rules != 0 && self.proven.0.load(Relaxed) == rules
    }
    pub(crate) fn set_proven(&self, rules: u64) {
        self.proven.0.store(rules, Relaxed);
    }
    /// Whether every field is a plain number or the same for all items.
    pub(crate) fn is_flat(&self) -> bool {
        let flat =
            |f: &PackedField| matches!(f, PackedField::Number(_) | PackedField::Constant(..));
        self.layout.iter().all(flat)
    }
    /// Shows `check` the first `n` items as values, one at a time. The next item takes
    /// the place of the last, so that nothing is allocated per item.
    pub(crate) fn visit<E>(
        &self,
        n: usize,
        mut check: impl FnMut(usize, &Value) -> Result<(), E>,
    ) -> Result<(), E> {
        if self.is_empty() {
            return Ok(());
        }
        let mut item = self.item(0);
        let flat = self.is_flat();
        for i in 0..self.len().min(n) {
            let fields = match &mut item {
                Value::Struct(value) if flat => {
                    Arc::get_mut(value).and_then(|value| Arc::get_mut(&mut value.fields))
                }
                _ => None,
            };
            match fields {
                Some(fields) => {
                    let mut row = self.row(i).iter();
                    for (field, (_, value)) in self.layout.iter().zip(fields) {
                        if matches!(field, PackedField::Number(_))
                            && let Some(number) = row.next()
                        {
                            *value = Value::Float(*number);
                        }
                    }
                }
                // The check kept the last one, or there is more to replace.
                None => item = self.item(i),
            }
            check(i, &item)?;
        }
        Ok(())
    }
    pub fn element(&self) -> &TypeId {
        &self.element
    }
    pub fn layout(&self) -> &[PackedField] {
        &self.layout
    }
    pub fn len(&self) -> usize {
        self.numbers.len() / self.width
    }
    pub fn is_empty(&self) -> bool {
        self.numbers.is_empty()
    }
    /// The numbers of item `i`, in layout order.
    pub fn row(&self, i: usize) -> &[f64] {
        &self.numbers[i * self.width..(i + 1) * self.width]
    }
    /// The position in a row of the number of field `id`; a field of a
    /// structure field is named `position.x`.
    pub fn number_index(&self, id: &str) -> Option<usize> {
        fn find(layout: &[PackedField], id: &str) -> Option<usize> {
            let (own, inner) = id.split_once('.').map_or((id, None), |(a, b)| (a, Some(b)));
            let position = layout.iter().position(|f| f.id().as_str() == own)?;
            let before: usize = layout[..position].iter().map(PackedField::width).sum();
            match (&layout[position], inner) {
                (PackedField::Struct(_, _, fields), Some(inner)) => {
                    Some(before + find(fields, inner)?)
                }
                (PackedField::Struct(..) | PackedField::Constant(..), None) | (_, Some(_)) => None,
                (_, None) => Some(before),
            }
        }
        find(&self.layout, id)
    }
    /// The value of constant field `id`; a field of a structure field is
    /// named `position.frame`.
    pub fn constant(&self, id: &str) -> Option<&Value> {
        fn find<'a>(layout: &'a [PackedField], id: &str) -> Option<&'a Value> {
            let (own, inner) = id.split_once('.').map_or((id, None), |(a, b)| (a, Some(b)));
            match (layout.iter().find(|f| f.id().as_str() == own)?, inner) {
                (PackedField::Constant(_, value), None) => Some(value),
                (PackedField::Struct(_, _, fields), Some(inner)) => find(fields, inner),
                _ => None,
            }
        }
        find(&self.layout, id)
    }
    /// Item `i` as a structure value.
    pub(crate) fn item(&self, i: usize) -> Value {
        structure_of(&self.element, &self.layout, self.row(i))
    }
}

/// A value or nothing.
#[derive(Clone, Debug)]
pub struct OptionalValue {
    /// `core.optional<inner>`.
    ty: Type,
    value: Option<Value>,
}

impl OptionalValue {
    pub fn inner_type(&self) -> &Type {
        self.ty.args().first().unwrap_or(&self.ty)
    }
    pub fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }
}

/// An instance of a registered structure type: its fields in definition
/// order.
#[derive(Clone, Debug)]
pub struct StructValue {
    ty: Type,
    fields: Arc<[(FieldId, Value)]>,
}

impl StructValue {
    pub fn struct_type(&self) -> &Type {
        &self.ty
    }
    pub fn fields(&self) -> &[(FieldId, Value)] {
        &self.fields
    }
    pub fn field(&self, id: &str) -> Option<&Value> {
        self.fields
            .iter()
            .find(|(field, _)| field.as_str() == id)
            .map(|(_, value)| value)
    }
    /// A copy with one field replaced; `None` if there is no such field.
    /// The other fields are shared with `self`.
    pub fn with_field(&self, id: &str, value: Value) -> Option<StructValue> {
        let mut fields: Vec<(FieldId, Value)> = self.fields.to_vec();
        let slot = fields.iter_mut().find(|(field, _)| field.as_str() == id)?;
        slot.1 = value;
        Some(StructValue {
            ty: self.ty.clone(),
            fields: Arc::from(fields),
        })
    }
}

/// A value of a quantity type: a magnitude in one of the type's units.
///
/// The unit is kept as written, so a constant entered in millimetres is
/// still in millimetres when it is written back. Equality and ordering
/// compare the values in the base unit. Converting between units is a
/// floating-point multiplication and rounds (`1 in` is not exactly `25.4 mm`
/// in binary), so measurements should be compared with a tolerance.
#[derive(Clone, Debug)]
pub struct QuantityValue {
    ty: Type,
    magnitude: f64,
    unit: Arc<UnitDefinition>,
}

impl QuantityValue {
    pub fn quantity_type(&self) -> &Type {
        &self.ty
    }
    /// The number written before the unit.
    pub fn magnitude(&self) -> f64 {
        self.magnitude
    }
    pub fn unit(&self) -> &UnitDefinition {
        &self.unit
    }
    pub fn unit_id(&self) -> &UnitId {
        &self.unit.id
    }
    /// The magnitude in the base unit of the type.
    pub fn base_value(&self) -> f64 {
        self.magnitude * self.unit.factor
    }
    /// The magnitude in another unit of the same type. Exact when the unit
    /// is the value's own.
    pub fn in_unit(&self, unit: &UnitDefinition) -> f64 {
        if unit.id == self.unit.id {
            self.magnitude
        } else {
            self.magnitude * (self.unit.factor / unit.factor)
        }
    }
    /// The same quantity expressed in another unit of its type.
    pub fn converted(&self, unit: &UnitDefinition) -> QuantityValue {
        QuantityValue {
            ty: self.ty.clone(),
            magnitude: self.in_unit(unit),
            unit: Arc::new(unit.clone()),
        }
    }
    /// A value of the same type and unit with another magnitude.
    pub fn with_magnitude(&self, magnitude: f64) -> QuantityValue {
        QuantityValue {
            ty: self.ty.clone(),
            magnitude,
            unit: Arc::clone(&self.unit),
        }
    }
    /// `other` in this value's unit; `None` for a value of another type.
    pub fn magnitude_of(&self, other: &QuantityValue) -> Option<f64> {
        (self.ty == other.ty).then(|| other.in_unit(&self.unit))
    }
}

impl fmt::Display for QuantityValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.magnitude, self.unit.symbol)
    }
}

/// Why a composite value could not be constructed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValueError {
    #[error("element {index} is `{found}` but the list holds `{expected}`")]
    ElementType {
        index: usize,
        expected: Type,
        found: Type,
    },
}

/// A strongly typed runtime value. Cloning is cheap (payloads are shared).
#[derive(Clone, Debug)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Arc<str>),
    Image(Image),
    Tensor(Tensor),
    Enum(Arc<EnumValue>),
    List(Arc<ListValue>),
    Optional(Arc<OptionalValue>),
    Struct(Arc<StructValue>),
    Quantity(Arc<QuantityValue>),
    Custom(Arc<dyn CustomValue>),
}

impl Value {
    /// The type of this value.
    pub fn value_type(&self) -> Type {
        match self {
            Value::Bool(_) => core_types::BOOL.into(),
            Value::Int(_) => core_types::INT.into(),
            Value::Float(_) => core_types::FLOAT.into(),
            Value::String(_) => core_types::STRING.into(),
            Value::Image(_) => core_types::IMAGE.into(),
            Value::Tensor(_) => core_types::TENSOR.into(),
            Value::Enum(value) => value.ty.clone(),
            Value::List(value) => value.ty.clone(),
            Value::Optional(value) => value.ty.clone(),
            Value::Struct(value) => value.ty.clone(),
            Value::Quantity(value) => value.ty.clone(),
            Value::Custom(custom) => custom.value_type(),
        }
    }

    /// Whether the value's type is `ty`, without building a type.
    pub fn has_type(&self, ty: &Type) -> bool {
        match self {
            Value::Bool(_) => ty.is(&core_types::BOOL),
            Value::Int(_) => ty.is(&core_types::INT),
            Value::Float(_) => ty.is(&core_types::FLOAT),
            Value::String(_) => ty.is(&core_types::STRING),
            Value::Image(_) => ty.is(&core_types::IMAGE),
            Value::Tensor(_) => ty.is(&core_types::TENSOR),
            Value::Enum(value) => &value.ty == ty,
            Value::List(value) => &value.ty == ty,
            Value::Optional(value) => &value.ty == ty,
            Value::Struct(value) => &value.ty == ty,
            Value::Quantity(value) => &value.ty == ty,
            Value::Custom(custom) => &custom.value_type() == ty,
        }
    }

    /// A variant of the enum type `ty`. Whether the variant exists is
    /// checked by the registry or the engine, which know the definition.
    pub fn enumeration(ty: TypeId, variant: VariantId) -> Self {
        Value::Enum(Arc::new(EnumValue {
            ty: ty.into(),
            variant,
        }))
    }

    /// A list of `element` values. Every item must have exactly that type.
    pub fn list(element: Type, items: Vec<Value>) -> Result<Self, ValueError> {
        for (index, item) in items.iter().enumerate() {
            if !item.has_type(&element) {
                return Err(ValueError::ElementType {
                    index,
                    expected: element,
                    found: item.value_type(),
                });
            }
        }
        Ok(Value::List(Arc::new(ListValue {
            ty: Type::list(element),
            storage: Storage::Items(Arc::from(items)),
        })))
    }

    /// A list of structures stored packed: the same value as the list of
    /// its items, built lazily (see [`ListValue`]).
    pub fn packed_list(packed: PackedStructs) -> Self {
        Value::List(Arc::new(ListValue {
            ty: Type::list(Type::Named(packed.element.clone())),
            storage: Storage::Compact {
                rows: Rows::Structs(Arc::new(packed)),
                items: OnceLock::new(),
            },
        }))
    }

    /// A list of `core.float`, eight bytes a number: the same value as
    /// [`Value::list`] of them.
    pub fn floats(numbers: Vec<f64>) -> Self {
        Value::List(Arc::new(ListValue {
            ty: Type::list(core_types::FLOAT.into()),
            storage: Storage::Compact {
                rows: Rows::Floats(Arc::from(numbers)),
                items: OnceLock::new(),
            },
        }))
    }

    /// A present optional value.
    pub fn some(value: Value) -> Self {
        Value::Optional(Arc::new(OptionalValue {
            ty: Type::optional(value.value_type()),
            value: Some(value),
        }))
    }

    /// An absent optional value of type `core.optional<inner>`.
    pub fn none(inner: Type) -> Self {
        Value::Optional(Arc::new(OptionalValue {
            ty: Type::optional(inner),
            value: None,
        }))
    }

    /// An instance of the structure type `ty`. Field names and types are
    /// checked by the registry or the engine, which know the definition.
    pub fn structure(ty: TypeId, fields: Vec<(FieldId, Value)>) -> Self {
        Value::Struct(Arc::new(StructValue {
            ty: ty.into(),
            fields: Arc::from(fields),
        }))
    }

    /// A value of the quantity type `ty` in `unit`. Whether `unit` belongs
    /// to the type is checked by the registry or the engine.
    pub fn quantity(ty: TypeId, magnitude: f64, unit: &UnitDefinition) -> Self {
        Value::Quantity(Arc::new(QuantityValue {
            ty: ty.into(),
            magnitude,
            unit: Arc::new(unit.clone()),
        }))
    }

    /// Wraps an extension-defined value.
    pub fn custom(value: impl CustomValue) -> Self {
        Value::Custom(Arc::new(value))
    }

    /// Downcasts an extension-defined value to its concrete type.
    pub fn downcast_ref<T: CustomValue>(&self) -> Option<&T> {
        match self {
            Value::Custom(custom) => custom.as_any().downcast_ref::<T>(),
            _ => None,
        }
    }

    pub fn as_enum(&self) -> Option<&EnumValue> {
        match self {
            Value::Enum(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&ListValue> {
        match self {
            Value::List(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_optional(&self) -> Option<&OptionalValue> {
        match self {
            Value::Optional(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_struct(&self) -> Option<&StructValue> {
        match self {
            Value::Struct(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_quantity(&self) -> Option<&QuantityValue> {
        match self {
            Value::Quantity(value) => Some(value),
            _ => None,
        }
    }

    /// Equality, where the value's type defines it. `None` for images and
    /// for values of different types. Floats compare by IEEE-754 (`NaN` is
    /// not equal to itself).
    pub fn try_eq(&self, other: &Value) -> Option<bool> {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => Some(a == b),
            (Value::Int(a), Value::Int(b)) => Some(a == b),
            (Value::Float(a), Value::Float(b)) => Some(a == b),
            (Value::String(a), Value::String(b)) => Some(a == b),
            (Value::Enum(a), Value::Enum(b)) if a.ty == b.ty => Some(a.variant == b.variant),
            (Value::List(a), Value::List(b)) if a.ty == b.ty => {
                if a.len() != b.len() {
                    return Some(false);
                }
                if let (Some(a), Some(b)) = (a.floats(), b.floats()) {
                    return Some(a == b);
                }
                let mut equal = true;
                for (x, y) in a.items().iter().zip(b.items().iter()) {
                    equal &= x.try_eq(y)?;
                }
                Some(equal)
            }
            (Value::Optional(a), Value::Optional(b)) if a.ty == b.ty => {
                match (&a.value, &b.value) {
                    (None, None) => Some(true),
                    (Some(x), Some(y)) => x.try_eq(y),
                    _ => Some(false),
                }
            }
            (Value::Struct(a), Value::Struct(b)) if a.ty == b.ty => {
                let mut equal = a.fields.len() == b.fields.len();
                for ((_, x), (_, y)) in a.fields.iter().zip(b.fields.iter()) {
                    equal &= x.try_eq(y)?;
                }
                Some(equal)
            }
            // Always in the base unit, so that equality is symmetric and
            // transitive; across units this includes conversion rounding.
            (Value::Quantity(a), Value::Quantity(b)) if a.ty == b.ty => {
                Some(a.base_value() == b.base_value())
            }
            (Value::Custom(a), Value::Custom(b)) if a.value_type() == b.value_type() => {
                a.equals(b.as_ref())
            }
            _ => None,
        }
    }

    /// Ordering, where the value's type defines one. Floats use the IEEE-754
    /// total order, so sorting is deterministic even with `NaN`.
    pub fn try_cmp(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
            (Value::Float(a), Value::Float(b)) => Some(a.total_cmp(b)),
            (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
            (Value::Quantity(a), Value::Quantity(b)) if a.ty == b.ty => {
                Some(a.base_value().total_cmp(&b.base_value()))
            }
            (Value::Custom(a), Value::Custom(b)) if a.value_type() == b.value_type() => {
                a.compare(b.as_ref())
            }
            _ => None,
        }
    }

    /// A serializable description of the value. Scalars are reported exactly;
    /// images and custom values are reported as metadata only — pixel data is
    /// never serialized through this path. Long lists are truncated.
    pub fn summary(&self) -> ValueSummary {
        match self {
            Value::Bool(v) => ValueSummary::Scalar(Scalar::Bool(*v)),
            Value::Int(v) => ValueSummary::Scalar(Scalar::Int(*v)),
            Value::Float(v) => ValueSummary::Scalar(Scalar::Float(*v)),
            Value::String(v) => ValueSummary::Scalar(Scalar::String(v.to_string())),
            Value::Image(image) => ValueSummary::Image {
                ty: core_types::IMAGE,
                width: image.width(),
                height: image.height(),
                format: image.format(),
                frame: image.frame().to_owned(),
                origin_x: image.spatial().origin().0,
                origin_y: image.spatial().origin().1,
            },
            Value::Tensor(tensor) => ValueSummary::Tensor(tensor.summary()),
            Value::Enum(value) => ValueSummary::Composite(CompositeSummary::Enum {
                ty: value.ty.clone(),
                variant: value.variant.clone(),
            }),
            Value::List(value) => ValueSummary::Composite(CompositeSummary::List {
                ty: value.ty.clone(),
                len: value.len(),
                items: value
                    .head(SUMMARY_LIST_LIMIT)
                    .iter()
                    .map(Value::summary)
                    .collect(),
            }),
            Value::Optional(value) => ValueSummary::Composite(CompositeSummary::Optional {
                ty: value.ty.clone(),
                value: value.value.as_ref().map(|inner| Box::new(inner.summary())),
            }),
            Value::Struct(value) => ValueSummary::Composite(CompositeSummary::Struct {
                ty: value.ty.clone(),
                fields: value
                    .fields
                    .iter()
                    .map(|(id, field)| SummaryField {
                        name: id.to_string(),
                        value: field.summary(),
                    })
                    .collect(),
            }),
            Value::Quantity(value) => ValueSummary::Composite(CompositeSummary::Quantity {
                ty: value.ty.clone(),
                value: value.magnitude,
                unit: value.unit.id.clone(),
                symbol: value.unit.symbol.clone(),
            }),
            Value::Custom(custom) => ValueSummary::Opaque {
                ty: custom.value_type(),
                display: custom.display(),
                fields: custom
                    .inspect()
                    .into_iter()
                    .map(|(name, value)| SummaryField {
                        name,
                        value: value.summary(),
                    })
                    .collect(),
            },
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(v) => write!(f, "{v}"),
            Value::Int(v) => write!(f, "{v}"),
            Value::Float(v) => write!(f, "{v}"),
            Value::String(v) => write!(f, "{v:?}"),
            Value::Image(image) => write!(f, "{image:?}"),
            Value::Tensor(tensor) => write!(f, "{tensor}"),
            Value::Enum(value) => write!(f, "{}", value.variant),
            Value::List(value) => {
                f.write_str("[")?;
                for (index, item) in value.head(9).iter().enumerate() {
                    if index == 8 {
                        write!(f, ", … ({} items)", value.len())?;
                        break;
                    }
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Value::Optional(value) => match &value.value {
                Some(inner) => write!(f, "{inner}"),
                None => f.write_str("none"),
            },
            Value::Struct(value) => {
                f.write_str("{")?;
                for (index, (id, field)) in value.fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{id}: {field}")?;
                }
                f.write_str("}")
            }
            Value::Quantity(value) => write!(f, "{value}"),
            Value::Custom(custom) => f.write_str(&custom.display()),
        }
    }
}

/// Serializes as [`Value::summary`] (lossy for images and custom values by design).
impl Serialize for Value {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.summary().serialize(serializer)
    }
}

/// A scalar in a [`ValueSummary`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

/// A named part of a structured [`ValueSummary`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SummaryField {
    pub name: String,
    pub value: ValueSummary,
}

/// Summary of a value with declarative structure, tagged by `kind`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompositeSummary {
    Enum {
        #[serde(rename = "type")]
        ty: Type,
        variant: VariantId,
    },
    List {
        #[serde(rename = "type")]
        ty: Type,
        /// Number of elements in the value; `items` may hold fewer.
        len: usize,
        items: Vec<ValueSummary>,
    },
    Optional {
        #[serde(rename = "type")]
        ty: Type,
        value: Option<Box<ValueSummary>>,
    },
    Struct {
        #[serde(rename = "type")]
        ty: Type,
        fields: Vec<SummaryField>,
    },
    Quantity {
        #[serde(rename = "type")]
        ty: Type,
        /// The magnitude, in `unit`.
        value: f64,
        unit: UnitId,
        /// The unit's symbol, for display.
        symbol: String,
    },
}

/// Serializable description of a [`Value`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ValueSummary {
    Scalar(Scalar),
    Composite(CompositeSummary),
    Image {
        #[serde(rename = "type")]
        ty: TypeId,
        width: u32,
        height: u32,
        format: PixelFormat,
        /// The coordinate frame of the pixel coordinates.
        frame: String,
        /// The position of pixel (0, 0) in `frame`.
        origin_x: f64,
        origin_y: f64,
    },
    /// A tensor: metadata and a bounded preview, never its elements.
    Tensor(TensorSummary),
    Opaque {
        #[serde(rename = "type")]
        ty: Type,
        display: String,
        /// Named parts exposed by the value for generic inspection.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        fields: Vec<SummaryField>,
    },
}

/// A constant as it is stored in a workflow file: a JSON value.
///
/// A literal has no type of its own. `"binary"` is an enum variant where an
/// enum is expected and text where a string is expected; `1` is accepted
/// where a float is expected. `Registry::value_from_literal` performs that
/// decoding and rejects everything that does not fit.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Literal {
    /// An absent optional value.
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    List(Vec<Literal>),
    /// A structure, keyed by field identifier.
    Map(BTreeMap<String, Literal>),
}

impl Literal {
    /// What kind of JSON value this is, for messages.
    pub fn describe(&self) -> &'static str {
        match self {
            Literal::Null => "null",
            Literal::Bool(_) => "a boolean",
            Literal::Int(_) => "an integer",
            Literal::Float(_) => "a number",
            Literal::String(_) => "a string",
            Literal::List(_) => "a list",
            Literal::Map(_) => "an object",
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(Arc::from(v))
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(Arc::from(v))
    }
}
impl From<Tensor> for Value {
    fn from(v: Tensor) -> Self {
        Value::Tensor(v)
    }
}
impl FromValue for Tensor {
    const EXPECTED: &'static str = "core.tensor";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Tensor(v) => Some(v.clone()),
            _ => None,
        }
    }
}
impl From<Image> for Value {
    fn from(v: Image) -> Self {
        Value::Image(v)
    }
}

/// Typed extraction of a built-in kind from a [`Value`].
pub trait FromValue: Sized {
    /// Type name used in error messages.
    const EXPECTED: &'static str;
    fn from_value(value: &Value) -> Option<Self>;
}

impl FromValue for bool {
    const EXPECTED: &'static str = "core.bool";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for i64 {
    const EXPECTED: &'static str = "core.int";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for f64 {
    const EXPECTED: &'static str = "core.float";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for Arc<str> {
    const EXPECTED: &'static str = "core.string";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::String(v) => Some(Arc::clone(v)),
            _ => None,
        }
    }
}
impl FromValue for Image {
    const EXPECTED: &'static str = "core.image";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Image(v) => Some(v.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_distinguish_int_and_float_in_json() {
        assert_eq!(
            serde_json::from_str::<Literal>("1").unwrap(),
            Literal::Int(1)
        );
        assert_eq!(
            serde_json::from_str::<Literal>("1.0").unwrap(),
            Literal::Float(1.0)
        );
        assert_eq!(
            serde_json::from_str::<Literal>("true").unwrap(),
            Literal::Bool(true)
        );
        assert_eq!(serde_json::to_string(&Literal::Float(1.0)).unwrap(), "1.0");
    }

    #[test]
    fn composite_literals_are_plain_json() {
        let literal: Literal =
            serde_json::from_str(r#"{"limits":[1,2.5,null],"name":"a"}"#).unwrap();
        let Literal::Map(map) = &literal else {
            panic!("expected an object");
        };
        assert_eq!(
            map["limits"],
            Literal::List(vec![Literal::Int(1), Literal::Float(2.5), Literal::Null])
        );
        assert_eq!(
            serde_json::to_string(&literal).unwrap(),
            r#"{"limits":[1,2.5,null],"name":"a"}"#
        );
    }

    #[test]
    fn image_values_serialize_as_metadata_only() {
        let image = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2]).unwrap();
        let json = serde_json::to_string(&Value::Image(image)).unwrap();
        assert_eq!(
            json,
            r#"{"type":"core.image","width":2,"height":1,"format":"gray8","frame":"image","origin_x":0.0,"origin_y":0.0}"#
        );
    }

    #[test]
    fn lists_reject_elements_of_another_type() {
        let error = Value::list(
            core_types::INT.into(),
            vec![Value::Int(1), Value::Float(2.0)],
        )
        .unwrap_err();
        assert!(matches!(error, ValueError::ElementType { index: 1, .. }));
        let list = Value::list(core_types::INT.into(), vec![Value::Int(1)]).unwrap();
        assert_eq!(list.value_type(), Type::list(core_types::INT.into()));
        assert!(list.has_type(&Type::list(core_types::INT.into())));
        assert!(!list.has_type(&Type::list(core_types::FLOAT.into())));
    }

    #[test]
    fn an_empty_list_and_an_absent_optional_keep_their_type() {
        let empty = Value::list(core_types::IMAGE.into(), Vec::new()).unwrap();
        assert_eq!(empty.value_type(), Type::list(core_types::IMAGE.into()));
        let none = Value::none(core_types::FLOAT.into());
        assert_eq!(none.value_type(), Type::optional(core_types::FLOAT.into()));
        assert_eq!(
            Value::some(Value::Float(1.0)).value_type(),
            none.value_type()
        );
    }

    #[test]
    fn images_inside_composites_share_their_pixels() {
        let image = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2]).unwrap();
        let list = Value::list(
            core_types::IMAGE.into(),
            vec![Value::Image(image.clone()), Value::Image(image.clone())],
        )
        .unwrap();
        let wrapped = Value::some(list.clone());
        let copy = wrapped.clone();
        let inner = copy.as_optional().unwrap().value().unwrap();
        for item in inner.as_list().unwrap().items() {
            let Value::Image(item) = item else {
                panic!("expected an image");
            };
            assert!(item.shares_buffer_with(&image));
        }
    }

    #[test]
    fn equality_is_structural_and_undefined_for_images() {
        let a = Value::list(core_types::INT.into(), vec![Value::Int(1), Value::Int(2)]).unwrap();
        let b = Value::list(core_types::INT.into(), vec![Value::Int(1), Value::Int(2)]).unwrap();
        let c = Value::list(core_types::INT.into(), vec![Value::Int(1)]).unwrap();
        assert_eq!(a.try_eq(&b), Some(true));
        assert_eq!(a.try_eq(&c), Some(false));
        assert_eq!(Value::Int(1).try_eq(&Value::Float(1.0)), None);
        let image = Image::from_vec(1, 1, PixelFormat::Gray8, vec![1]).unwrap();
        assert_eq!(
            Value::Image(image.clone()).try_eq(&Value::Image(image)),
            None
        );
        assert_eq!(
            Value::none(core_types::INT.into()).try_eq(&Value::some(Value::Int(1))),
            Some(false)
        );
        assert_eq!(
            Value::Float(1.0).try_cmp(&Value::Float(2.0)),
            Some(Ordering::Less)
        );
        assert_eq!(Value::Bool(true).try_cmp(&Value::Bool(false)), None);
    }

    #[test]
    fn composite_summaries_are_tagged_and_truncated() {
        let list = Value::list(
            core_types::INT.into(),
            (0..100).map(Value::Int).collect::<Vec<_>>(),
        )
        .unwrap();
        let ValueSummary::Composite(CompositeSummary::List { len, items, .. }) = list.summary()
        else {
            panic!("expected a list summary");
        };
        assert_eq!(len, 100);
        assert_eq!(items.len(), SUMMARY_LIST_LIMIT);
        let json = serde_json::to_string(&Value::some(Value::Int(3))).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"optional","type":{"type":"core.optional","args":["core.int"]},"value":3}"#
        );
    }

    #[test]
    fn updating_a_struct_field_shares_the_other_fields() {
        let image = Image::from_vec(1, 1, PixelFormat::Gray8, vec![9]).unwrap();
        let value = Value::structure(
            TypeId::from_static("test.sample"),
            vec![
                (FieldId::from_static("image"), Value::Image(image.clone())),
                (FieldId::from_static("score"), Value::Float(0.5)),
            ],
        );
        let original = value.as_struct().unwrap();
        let updated = original.with_field("score", Value::Float(0.9)).unwrap();
        assert!(matches!(original.field("score"), Some(Value::Float(v)) if *v == 0.5));
        assert!(matches!(updated.field("score"), Some(Value::Float(v)) if *v == 0.9));
        let Some(Value::Image(kept)) = updated.field("image") else {
            panic!("expected an image");
        };
        assert!(kept.shares_buffer_with(&image));
        assert!(original.with_field("missing", Value::Int(1)).is_none());
    }

    fn point(x: f64, y: f64) -> Value {
        Value::structure(
            TypeId::from_static("test.point"),
            vec![
                (FieldId::from_static("x"), Value::Float(x)),
                (FieldId::from_static("y"), Value::Float(y)),
                (FieldId::from_static("frame"), Value::String("image".into())),
            ],
        )
    }

    fn packed(n: usize) -> Value {
        let numbers = (0..n).flat_map(|i| [i as f64, -(i as f64) / 2.0]).collect();
        Value::packed_list(
            PackedStructs::new(
                TypeId::from_static("test.point"),
                vec![
                    PackedField::Number(FieldId::from_static("x")),
                    PackedField::Number(FieldId::from_static("y")),
                    PackedField::Constant(
                        FieldId::from_static("frame"),
                        Value::String("image".into()),
                    ),
                ],
                numbers,
            )
            .unwrap(),
        )
    }

    /// A packed list is the same value as the list of its items: type,
    /// length, items, equality and summary (ADR 0039).
    #[test]
    fn a_packed_list_is_the_list_of_its_items() {
        let n = 200;
        let plain = Value::list(
            TypeId::from_static("test.point").into(),
            (0..n).map(|i| point(i as f64, -(i as f64) / 2.0)).collect(),
        )
        .unwrap();
        let compact = packed(n);
        assert_eq!(compact.value_type(), plain.value_type());
        let list = compact.as_list().unwrap();
        assert_eq!(list.len(), n);
        // Readers of the numbers need no items.
        let numbers = list.packed().unwrap();
        assert_eq!(numbers.row(7), &[7.0, -3.5]);
        assert_eq!(numbers.number_index("y"), Some(1));
        assert!(matches!(numbers.constant("frame"), Some(Value::String(f)) if &**f == "image"));
        assert_eq!(list.head(2).len(), 2);
        assert_eq!(compact.try_eq(&plain), Some(true));
        assert_eq!(
            serde_json::to_string(&compact.summary()).unwrap(),
            serde_json::to_string(&plain.summary()).unwrap()
        );
        assert_eq!(format!("{compact}"), format!("{plain}"));
        let item = &list.items()[3];
        assert!(item.has_type(&TypeId::from_static("test.point").into()));
        assert_eq!(
            item.as_struct()
                .unwrap()
                .field("x")
                .unwrap()
                .try_eq(&Value::Float(3.0)),
            Some(true)
        );
        // Built once, then shared.
        assert!(std::ptr::eq(list.items().as_ptr(), list.items().as_ptr()));
        assert_eq!(packed(0).as_list().unwrap().len(), 0);
    }

    /// Every kind of field, also within another.
    #[test]
    fn packed_fields_of_every_kind_come_back_as_they_were() {
        let id = FieldId::from_static;
        let pixel = UnitDefinition::new(UnitId::from_static("px"), "px", "Pixel", 1.0);
        let length = |v| Value::quantity(TypeId::from_static("test.length"), v, &pixel);
        let Value::Quantity(like) = length(0.0) else {
            panic!("not a quantity");
        };
        let spot = TypeId::from_static("test.spot");
        let item = |n: i64| {
            Value::structure(
                spot.clone(),
                vec![
                    (id("rank"), Value::Int(n)),
                    (id("position"), point(n as f64, 0.5)),
                    (id("size"), length(n as f64 * 2.0)),
                    (id("good"), Value::Bool(n % 2 == 1)),
                ],
            )
        };
        let position: Vec<PackedField> = vec![
            PackedField::Number(id("x")),
            PackedField::Number(id("y")),
            PackedField::Constant(id("frame"), Value::String("image".into())),
        ];
        let layout = vec![
            PackedField::Integer(id("rank")),
            PackedField::Struct(
                id("position"),
                TypeId::from_static("test.point"),
                position.into(),
            ),
            PackedField::Quantity(id("size"), like),
            PackedField::Flag(id("good")),
        ];
        let numbers = (0..5).flat_map(|n| {
            let n = f64::from(n);
            [n, n, 0.5, n * 2.0, n % 2.0]
        });
        let packed = PackedStructs::new(spot.clone(), layout, numbers.collect()).unwrap();
        let at = |name| packed.number_index(name);
        assert_eq!(
            [at("rank"), at("position.y"), at("size"), at("good")],
            [Some(0), Some(2), Some(3), Some(4)]
        );
        assert_eq!(
            [at("position"), at("position.frame"), at("rank.x")],
            [None; 3]
        );
        assert!(packed.constant("position.frame").is_some());
        let items = (0..5).map(item).collect();
        let plain = Value::list(spot.clone().into(), items).unwrap();
        let compact = Value::packed_list(packed);
        assert_eq!(compact.try_eq(&plain), Some(true));
        assert_eq!(format!("{compact}"), format!("{plain}"));
    }

    #[test]
    fn a_list_of_numbers_is_the_list_of_its_items() {
        let numbers: Vec<f64> = (0..100).map(|n| f64::from(n) / 4.0).collect();
        let plain = Value::list(
            core_types::FLOAT.into(),
            numbers.iter().copied().map(Value::Float).collect(),
        )
        .unwrap();
        let compact = Value::floats(numbers.clone());
        assert_eq!(compact.value_type(), plain.value_type());
        assert_eq!(compact.try_eq(&plain), Some(true));
        assert_eq!(plain.try_eq(&Value::floats(vec![0.0; 100])), Some(false));
        assert_eq!(format!("{compact}"), format!("{plain}"));
        for value in [&compact, &plain] {
            let list = value.as_list().unwrap();
            assert_eq!(list.floats().as_deref(), Some(&numbers[..]));
            assert_eq!(
                list.last().unwrap().try_eq(&Value::Float(24.75)),
                Some(true)
            );
            assert!(list.get(100).is_none());
            assert_eq!(list.items().len(), 100);
        }
        // NaN equals nothing, also here.
        let nan = Value::floats(vec![f64::NAN]);
        assert_eq!(nan.try_eq(&nan), Some(false));
        let words = Value::list(core_types::STRING.into(), vec!["a".into()]).unwrap();
        assert!(words.as_list().unwrap().floats().is_none());
    }

    #[test]
    fn packed_rows_must_be_whole() {
        let layout = || {
            vec![
                PackedField::Number(FieldId::from_static("x")),
                PackedField::Number(FieldId::from_static("y")),
            ]
        };
        assert!(
            PackedStructs::new(
                TypeId::from_static("test.point"),
                layout(),
                vec![1.0, 2.0, 3.0]
            )
            .is_none()
        );
        assert!(PackedStructs::new(TypeId::from_static("test.point"), vec![], vec![]).is_none());
        assert!(PackedStructs::new(TypeId::from_static("test.point"), layout(), vec![]).is_some());
    }
}
