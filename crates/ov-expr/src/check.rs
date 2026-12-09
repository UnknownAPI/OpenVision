//! Name resolution and type checking.
//!
//! Checking is bidirectional: most expressions have a type of their own, a
//! few literals (`none`, `#variant`, `[]`, `{field: …}`) take theirs from the
//! place they are written in. The type expected by that place is passed down
//! as a hint; whether the final type fits is always verified.

use std::collections::BTreeMap;

use ov_core::{
    Capability, Compatibility, FieldId, RegisteredFunction, Registry, TextSpan, Type, TypeId,
    TypeKind, TypeVarId, Value, VariantId, core_types,
};

use crate::eval::{ArithmeticOp, CompareOp, Compiled, QuantityOp, Typed};
use crate::parser::{BinaryOp, Expr, Kind, Node, UnaryOp};
use crate::{ErrorKind, ExprError};

/// Why a name could not be resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// There is no such thing; reported as an error of the expression.
    Unknown { kind: ErrorKind, message: String },
    /// It exists but has no usable type because of a problem that is
    /// reported elsewhere. The expression is left unchecked without an
    /// error of its own.
    Unavailable,
}

/// What the names in an expression refer to. `R` is the caller's handle for
/// a value; it is stored in the compiled expression and handed back when the
/// value is needed.
pub trait Scope<R> {
    fn variable(&self, name: &str) -> Result<(R, Type), Missing>;
    fn input(&self, name: &str) -> Result<(R, Type), Missing>;
    fn output(&self, node: &str, port: &str) -> Result<(R, Type), Missing>;
}

/// Outcome of [`check`].
pub enum Checked<R> {
    Ok(Compiled<R>),
    Errors(Vec<ExprError>),
    /// Nothing is wrong with the expression itself, but something it reads
    /// has no type yet (see [`Missing::Unavailable`]).
    Unavailable,
}

/// Resolves and type-checks a parsed expression.
///
/// `expected` is the type of the place the expression is written in, if it
/// is known. It gives context-dependent literals their type; the caller
/// still decides whether the resulting type is acceptable.
pub fn check<R>(
    expr: &Expr,
    scope: &dyn Scope<R>,
    registry: &Registry,
    expected: Option<&Type>,
) -> Checked<R> {
    let mut checker = Checker {
        scope,
        registry,
        references: Vec::new(),
        errors: Vec::new(),
        unavailable: false,
    };
    let result = checker.check(&expr.root, expected);
    // A result that only needs converting or wrapping to be what is
    // expected is converted here. Anything else keeps its own type and is
    // for the caller to refuse.
    let result = match (result, expected) {
        (Some((typed, ty)), Some(expected)) if checker.fits(&ty, expected) => checker
            .coerce(typed, &ty, expected, expr.root.span)
            .map(|typed| (typed, expected.clone())),
        (other, _) => other,
    };
    if !checker.errors.is_empty() {
        return Checked::Errors(checker.errors);
    }
    match result {
        Some((root, ty)) if !checker.unavailable => Checked::Ok(Compiled {
            root,
            references: checker.references,
            ty,
        }),
        _ => Checked::Unavailable,
    }
}

struct Checker<'a, R> {
    scope: &'a dyn Scope<R>,
    registry: &'a Registry,
    references: Vec<R>,
    errors: Vec<ExprError>,
    unavailable: bool,
}

/// A checked subexpression and its type; `None` once an error is recorded.
type Out = Option<(Typed, Type)>;

fn bool_type() -> Type {
    core_types::BOOL.into()
}
fn int_type() -> Type {
    core_types::INT.into()
}
fn float_type() -> Type {
    core_types::FLOAT.into()
}
fn string_type() -> Type {
    core_types::STRING.into()
}

fn is_number(ty: &Type) -> bool {
    ty.is(&core_types::INT) || ty.is(&core_types::FLOAT)
}

/// Literals that have no type without context.
fn needs_context(node: &Node) -> bool {
    match &node.kind {
        Kind::None | Kind::Variant(_) | Kind::Struct(_) => true,
        Kind::List(items) => items.is_empty(),
        _ => false,
    }
}

impl<R> Checker<'_, R> {
    fn error(&mut self, kind: ErrorKind, span: TextSpan, message: impl Into<String>) -> Out {
        self.errors.push(ExprError::new(kind, span, message));
        None
    }

    fn mismatch(&mut self, span: TextSpan, message: impl Into<String>) -> Out {
        self.error(ErrorKind::Type, span, message)
    }

    fn is_quantity(&self, ty: &Type) -> bool {
        self.registry.capabilities(ty).has(Capability::Quantity)
    }

    /// Two types that must be the same quantity type and are not: a
    /// dimension error if the dimensions differ, a type error otherwise.
    fn different_quantities(&mut self, span: TextSpan, what: &str, a: &Type, b: &Type) -> Out {
        match self.registry.dimension_conflict(b, a) {
            Some(conflict) => self.error(
                ErrorKind::Dimension,
                span,
                format!("{what} needs quantities of one dimension: {conflict}"),
            ),
            None => self.mismatch(
                span,
                format!(
                    "{what} needs values of one quantity type, but these are `{a}` and `{b}`; \
                     convert one of them explicitly"
                ),
            ),
        }
    }

    /// `+ - * /` where at least one side is a quantity.
    fn quantity_arithmetic(
        &mut self,
        op: BinaryOp,
        (left, left_ty): (Typed, Type),
        (right, right_ty): (Typed, Type),
        span: TextSpan,
    ) -> Out {
        let what = format!("`{}`", op.symbol());
        let (left_quantity, right_quantity) =
            (self.is_quantity(&left_ty), self.is_quantity(&right_ty));
        let typed = |op, left, right| Typed::Quantity {
            op,
            left: Box::new(left),
            right: Box::new(right),
            span,
        };
        match op {
            BinaryOp::Add | BinaryOp::Subtract => {
                if left_quantity && right_quantity {
                    if left_ty != right_ty {
                        return self.different_quantities(span, &what, &left_ty, &right_ty);
                    }
                    let op = if op == BinaryOp::Add {
                        QuantityOp::Add
                    } else {
                        QuantityOp::Subtract
                    };
                    return Some((typed(op, left, right), left_ty));
                }
                let (quantity, other) = if left_quantity {
                    (&left_ty, &right_ty)
                } else {
                    (&right_ty, &left_ty)
                };
                self.mismatch(
                    span,
                    format!(
                        "{what} cannot combine the quantity `{quantity}` with `{other}`, which has \
                         no unit"
                    ),
                )
            }
            BinaryOp::Multiply if left_quantity && is_number(&right_ty) => {
                Some((typed(QuantityOp::Scale, left, right), left_ty))
            }
            BinaryOp::Multiply if right_quantity && is_number(&left_ty) => {
                Some((typed(QuantityOp::Scale, right, left), right_ty))
            }
            BinaryOp::Divide if left_quantity && is_number(&right_ty) => {
                Some((typed(QuantityOp::Divide, left, right), left_ty))
            }
            BinaryOp::Divide if left_quantity && right_quantity => {
                if left_ty != right_ty {
                    return self.different_quantities(span, &what, &left_ty, &right_ty);
                }
                Some((typed(QuantityOp::Ratio, left, right), float_type()))
            }
            _ => self.mismatch(
                span,
                format!(
                    "{what} is not defined for `{left_ty}` and `{right_ty}`: quantities can be \
                     added and subtracted within one type, multiplied or divided by a number, \
                     and divided by a quantity of the same type"
                ),
            ),
        }
    }

    fn implicit(&self, from: &Type, to: &Type) -> bool {
        matches!(
            self.registry.compatibility(from, to),
            Compatibility::Implicit(_)
        )
    }

    /// Whether [`Checker::coerce`] accepts the pair.
    fn fits(&self, from: &Type, to: &Type) -> bool {
        from == to
            || self.implicit(from, to)
            || to
                .argument_of(&core_types::OPTIONAL)
                .is_some_and(|inner| from == inner || self.implicit(from, inner))
    }

    /// Makes a value of type `from` usable where `to` is expected: as it
    /// is, through an implicit conversion, or by wrapping it into an
    /// optional. Constants are converted here rather than at every
    /// evaluation.
    fn coerce(&mut self, typed: Typed, from: &Type, to: &Type, span: TextSpan) -> Option<Typed> {
        if from == to {
            return Some(typed);
        }
        if let Compatibility::Implicit(conversion) = self.registry.compatibility(from, to) {
            if let Typed::Const(value) = &typed {
                if let Ok(converted) = conversion.apply(value) {
                    return Some(Typed::Const(converted));
                }
            }
            return Some(Typed::Convert {
                conversion,
                operand: Box::new(typed),
                span,
            });
        }
        if let Some(inner) = to.argument_of(&core_types::OPTIONAL) {
            if from == inner || self.implicit(from, inner) {
                let inner = inner.clone();
                let value = self.coerce(typed, from, &inner, span)?;
                return Some(match value {
                    Typed::Const(value) => Typed::Const(Value::some(value)),
                    other => Typed::Some(Box::new(other)),
                });
            }
        }
        self.mismatch(span, format!("expected `{to}` but this is `{from}`"));
        None
    }

    /// The type two alternatives can both be used as, if there is one.
    fn common(&self, a: &Type, b: &Type) -> Option<Type> {
        if a == b || self.implicit(b, a) {
            return Some(a.clone());
        }
        if self.implicit(a, b) {
            return Some(b.clone());
        }
        if b.argument_of(&core_types::OPTIONAL) == Some(a) {
            return Some(b.clone());
        }
        if a.argument_of(&core_types::OPTIONAL) == Some(b) {
            return Some(a.clone());
        }
        None
    }

    fn reference(&mut self, found: Result<(R, Type), Missing>, span: TextSpan) -> Out {
        match found {
            Ok((reference, ty)) => {
                self.references.push(reference);
                Some((Typed::Ref(self.references.len() - 1), ty))
            }
            Err(Missing::Unknown { kind, message }) => self.error(kind, span, message),
            Err(Missing::Unavailable) => {
                self.unavailable = true;
                None
            }
        }
    }

    fn check(&mut self, node: &Node, expected: Option<&Type>) -> Out {
        let span = node.span;
        match &node.kind {
            Kind::Bool(value) => Some((Typed::Const(Value::Bool(*value)), bool_type())),
            Kind::Int(value) => Some((Typed::Const(Value::Int(*value)), int_type())),
            Kind::Float(value) => Some((Typed::Const(Value::Float(*value)), float_type())),
            Kind::Str(text) => Some((Typed::Const(Value::from(text.as_str())), string_type())),
            Kind::None => match expected.and_then(|ty| ty.argument_of(&core_types::OPTIONAL)) {
                Some(inner) => Some((
                    Typed::Const(Value::none(inner.clone())),
                    Type::optional(inner.clone()),
                )),
                None => self.error(
                    ErrorKind::Untyped,
                    span,
                    match expected {
                        Some(ty) => format!("`none` is not a value of `{ty}`"),
                        None => "the type of `none` cannot be told here; use it where an \
                                 optional value is expected"
                            .to_owned(),
                    },
                ),
            },
            Kind::Variant(name) => self.variant(name, expected, span),
            Kind::Variable(name) => {
                let found = self.scope.variable(name);
                self.reference(found, span)
            }
            Kind::Input(name) => {
                let found = self.scope.input(name);
                self.reference(found, span)
            }
            Kind::Output { node, port } => {
                let found = self.scope.output(node, port);
                self.reference(found, span)
            }
            Kind::List(items) => self.list(items, expected, span),
            Kind::Struct(fields) => self.structure(fields, expected, span),
            Kind::Unary { op, operand } => {
                let (typed, ty) = self.check(operand, None)?;
                match op {
                    UnaryOp::Negate if is_number(&ty) => {
                        // Fold the sign into a literal.
                        let typed = match typed {
                            Typed::Const(Value::Float(value)) => Typed::Const(Value::Float(-value)),
                            other => Typed::Negate {
                                operand: Box::new(other),
                                span,
                            },
                        };
                        Some((typed, ty))
                    }
                    UnaryOp::Negate if self.is_quantity(&ty) => Some((
                        Typed::Negate {
                            operand: Box::new(typed),
                            span,
                        },
                        ty,
                    )),
                    UnaryOp::Negate => self.mismatch(
                        operand.span,
                        format!("`-` needs a number or a quantity but this is `{ty}`"),
                    ),
                    UnaryOp::Not if ty.is(&core_types::BOOL) => {
                        Some((Typed::Not(Box::new(typed)), ty))
                    }
                    UnaryOp::Not => self.mismatch(
                        operand.span,
                        format!("`not` needs a boolean but this is `{ty}`"),
                    ),
                }
            }
            Kind::Binary { op, left, right } => self.binary(*op, left, right, expected, span),
            Kind::If {
                condition,
                then,
                otherwise,
            } => {
                let condition_out = self.boolean(condition, "the condition of `if`");
                // Give a branch that needs context the type of the other.
                let (first, second) = if needs_context(then) && !needs_context(otherwise) {
                    (otherwise, then)
                } else {
                    (then, otherwise)
                };
                let first_out = self.check(first, expected);
                let hint = first_out.as_ref().map(|(_, ty)| ty.clone());
                if hint.is_none() && expected.is_none() && needs_context(second) {
                    return None;
                }
                // What is expected of the whole decides for a branch that
                // needs context; without it, the other branch does, and
                // `none` beside a plain value makes the result optional.
                let hint = match (expected, hint) {
                    (Some(expected), _) if needs_context(second) => Some(expected.clone()),
                    (_, Some(first)) if matches!(second.kind, Kind::None) => {
                        Some(if first.argument_of(&core_types::OPTIONAL).is_some() {
                            first
                        } else {
                            Type::optional(first)
                        })
                    }
                    (_, hint) => hint,
                };
                let second_out = self.check(second, hint.as_ref().or(expected));
                let (condition, (first_typed, first_ty), (second_typed, second_ty)) =
                    (condition_out?, first_out?, second_out?);
                let Some(ty) = self.common(&first_ty, &second_ty) else {
                    return self.mismatch(
                        span,
                        format!(
                            "both branches of `if` must have the same type, but they are \
                             `{}` and `{}`",
                            if std::ptr::eq(first, then) {
                                &first_ty
                            } else {
                                &second_ty
                            },
                            if std::ptr::eq(first, then) {
                                &second_ty
                            } else {
                                &first_ty
                            },
                        ),
                    );
                };
                let first_typed = self.coerce(first_typed, &first_ty, &ty, first.span)?;
                let second_typed = self.coerce(second_typed, &second_ty, &ty, second.span)?;
                let (then_typed, otherwise_typed) = if std::ptr::eq(first, then) {
                    (first_typed, second_typed)
                } else {
                    (second_typed, first_typed)
                };
                Some((
                    Typed::If {
                        condition: Box::new(condition),
                        then: Box::new(then_typed),
                        otherwise: Box::new(otherwise_typed),
                    },
                    ty,
                ))
            }
            Kind::Field {
                target,
                field,
                field_span,
            } => {
                let (typed, ty) = self.check(target, None)?;
                let fields = match ty.id().and_then(|id| self.registry.type_def(id)) {
                    Some(definition) => match &definition.kind {
                        TypeKind::Struct { fields } => fields,
                        TypeKind::Optional => {
                            return self.mismatch(
                                target.span,
                                format!(
                                    "`{ty}` may be absent; give a fallback with `??` before \
                                     reading `.{field}`"
                                ),
                            );
                        }
                        _ => {
                            return self.mismatch(
                                target.span,
                                format!("`{ty}` is not a structure and has no field `{field}`"),
                            );
                        }
                    },
                    None => {
                        return self.mismatch(target.span, format!("`{ty}` is not a structure"));
                    }
                };
                match fields.iter().position(|f| f.id.as_str() == field) {
                    Some(index) => Some((
                        Typed::Field {
                            target: Box::new(typed),
                            index,
                        },
                        fields[index].ty.clone(),
                    )),
                    None => {
                        let known: Vec<&str> = fields.iter().map(|f| f.id.as_str()).collect();
                        self.error(
                            ErrorKind::UnknownField,
                            *field_span,
                            format!(
                                "`{ty}` has no field `{field}`; its fields are {}",
                                quoted(&known)
                            ),
                        )
                    }
                }
            }
            Kind::Index { target, index } => {
                let target_out = self.check(target, None);
                let index_out = self.check(index, None);
                let ((typed, ty), (index_typed, index_ty)) = (target_out?, index_out?);
                let Some(element) = ty.argument_of(&core_types::LIST) else {
                    return self.mismatch(
                        target.span,
                        format!("only a list can be indexed, but this is `{ty}`"),
                    );
                };
                if !index_ty.is(&core_types::INT) {
                    return self.mismatch(
                        index.span,
                        format!("an index must be an integer, but this is `{index_ty}`"),
                    );
                }
                Some((
                    Typed::Index {
                        target: Box::new(typed),
                        index: Box::new(index_typed),
                        span,
                    },
                    element.clone(),
                ))
            }
            Kind::Call {
                function,
                name_span,
                args,
            } => self.call(function, *name_span, args, span),
        }
    }

    fn boolean(&mut self, node: &Node, what: &str) -> Option<Typed> {
        let (typed, ty) = self.check(node, Some(&bool_type()))?;
        if ty.is(&core_types::BOOL) {
            Some(typed)
        } else {
            self.mismatch(
                node.span,
                format!("{what} must be a boolean, but this is `{ty}`"),
            );
            None
        }
    }

    fn variant(&mut self, name: &str, expected: Option<&Type>, span: TextSpan) -> Out {
        // An enum is also accepted where an optional enum is expected.
        let target = expected.map(|ty| ty.argument_of(&core_types::OPTIONAL).unwrap_or(ty));
        let definition = target.and_then(Type::id).and_then(|id| {
            self.registry
                .type_def(id)
                .map(|definition| (id, definition))
        });
        match (target, definition) {
            (Some(ty), Some((id, definition)))
                if matches!(definition.kind, TypeKind::Enum { .. }) =>
            {
                let variants = definition.variants();
                if variants.iter().any(|variant| variant.id.as_str() == name) {
                    let Ok(variant) = VariantId::new(name) else {
                        return self.mismatch(span, format!("`#{name}` is not a variant name"));
                    };
                    Some((
                        Typed::Const(Value::enumeration(id.clone(), variant)),
                        ty.clone(),
                    ))
                } else {
                    let known: Vec<String> =
                        variants.iter().map(|v| format!("#{}", v.id)).collect();
                    let known: Vec<&str> = known.iter().map(String::as_str).collect();
                    self.mismatch(
                        span,
                        format!(
                            "`{ty}` has no variant `#{name}`; its variants are {}",
                            quoted(&known)
                        ),
                    )
                }
            }
            (Some(ty), _) => self.mismatch(
                span,
                format!("`#{name}` is an enum variant, but `{ty}` is expected here"),
            ),
            (None, _) => self.error(
                ErrorKind::Untyped,
                span,
                format!(
                    "the enum that `#{name}` belongs to cannot be told here; compare it with \
                     an enum value or use it where one is expected"
                ),
            ),
        }
    }

    fn list(&mut self, items: &[Node], expected: Option<&Type>, span: TextSpan) -> Out {
        let hint = expected.and_then(|ty| ty.argument_of(&core_types::LIST));
        let outs: Vec<Out> = items.iter().map(|item| self.check(item, hint)).collect();
        let mut typed_items = Vec::with_capacity(outs.len());
        for out in outs {
            typed_items.push(out?);
        }
        let element = match hint {
            Some(element) => element.clone(),
            None => {
                let mut types = typed_items.iter().map(|(_, ty)| ty);
                let Some(first) = types.next() else {
                    return self.error(
                        ErrorKind::Untyped,
                        span,
                        "the element type of an empty list cannot be told here",
                    );
                };
                let mut element = first.clone();
                for ty in types {
                    match self.common(&element, ty) {
                        Some(common) => element = common,
                        None => {
                            return self.mismatch(
                                span,
                                format!(
                                    "the elements of a list must have one type, but `{element}` \
                                     and `{ty}` occur"
                                ),
                            );
                        }
                    }
                }
                element
            }
        };
        let mut converted = Vec::with_capacity(typed_items.len());
        for ((typed, ty), item) in typed_items.into_iter().zip(items) {
            converted.push(self.coerce(typed, &ty, &element, item.span)?);
        }
        // A list of constants is itself a constant.
        let constants: Option<Vec<Value>> = converted
            .iter()
            .map(|item| match item {
                Typed::Const(value) => Some(value.clone()),
                _ => None,
            })
            .collect();
        let typed = match constants.and_then(|values| Value::list(element.clone(), values).ok()) {
            Some(value) => Typed::Const(value),
            None => Typed::List {
                element: element.clone(),
                items: converted,
            },
        };
        Some((typed, Type::list(element)))
    }

    fn structure(
        &mut self,
        given: &[(String, TextSpan, Node)],
        expected: Option<&Type>,
        span: TextSpan,
    ) -> Out {
        let target = expected.map(|ty| ty.argument_of(&core_types::OPTIONAL).unwrap_or(ty));
        let Some(target) = target else {
            return self.error(
                ErrorKind::Untyped,
                span,
                "the type of this structure cannot be told here; write it where a structure \
                 is expected",
            );
        };
        let found: Option<(TypeId, Vec<ov_core::FieldDefinition>)> =
            target.id().and_then(|id| match self.registry.type_def(id) {
                Some(definition) => match &definition.kind {
                    TypeKind::Struct { fields } => Some((id.clone(), fields.clone())),
                    _ => None,
                },
                None => None,
            });
        let Some((id, fields)) = found else {
            return self.mismatch(
                span,
                format!("a structure is written here, but `{target}` is expected"),
            );
        };
        let mut failed = false;
        for (name, name_span, _) in given {
            if !fields.iter().any(|field| field.id.as_str() == name) {
                let known: Vec<&str> = fields.iter().map(|f| f.id.as_str()).collect();
                self.error(
                    ErrorKind::UnknownField,
                    *name_span,
                    format!(
                        "`{target}` has no field `{name}`; its fields are {}",
                        quoted(&known)
                    ),
                );
                failed = true;
            }
        }
        let mut typed_fields: Vec<(FieldId, Typed)> = Vec::with_capacity(fields.len());
        for field in &fields {
            let value = match given.iter().find(|(name, _, _)| name == field.id.as_str()) {
                Some((_, _, node)) => self
                    .check(node, Some(&field.ty))
                    .and_then(|(typed, ty)| self.coerce(typed, &ty, &field.ty, node.span)),
                None => match (&field.default, self.registry.default_value(&field.ty)) {
                    (Some(default), _) => {
                        match self.registry.value_from_literal(default, &field.ty) {
                            Ok(value) => Some(Typed::Const(value)),
                            Err(e) => {
                                self.mismatch(
                                    span,
                                    format!("default of field `{}`: {e}", field.id),
                                );
                                None
                            }
                        }
                    }
                    (None, Some(absent)) => Some(Typed::Const(absent)),
                    (None, None) => {
                        self.mismatch(
                            span,
                            format!("field `{}` of `{target}` is missing", field.id),
                        );
                        None
                    }
                },
            };
            match value {
                Some(value) => typed_fields.push((field.id.clone(), value)),
                None => failed = true,
            }
        }
        if failed {
            return None;
        }
        Some((
            Typed::Struct {
                ty: id,
                fields: typed_fields,
            },
            target.clone(),
        ))
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        left: &Node,
        right: &Node,
        expected: Option<&Type>,
        span: TextSpan,
    ) -> Out {
        match op {
            BinaryOp::And | BinaryOp::Or => {
                let what = format!("`{}` needs booleans; this", op.symbol());
                let left = self.boolean(left, &what);
                let right = self.boolean(right, &what);
                let (left, right) = (Box::new(left?), Box::new(right?));
                Some((
                    if op == BinaryOp::And {
                        Typed::And(left, right)
                    } else {
                        Typed::Or(left, right)
                    },
                    bool_type(),
                ))
            }
            BinaryOp::Coalesce => {
                let optional_hint = expected.map(|ty| Type::optional(ty.clone()));
                let (optional, optional_ty) = self.check(left, optional_hint.as_ref())?;
                let Some(inner) = optional_ty.argument_of(&core_types::OPTIONAL).cloned() else {
                    return self.mismatch(
                        left.span,
                        format!(
                            "`??` gives a fallback for an optional value, but this is \
                             `{optional_ty}`, which is always present"
                        ),
                    );
                };
                let (fallback, fallback_ty) = self.check(right, Some(&inner))?;
                let fallback = self.coerce(fallback, &fallback_ty, &inner, right.span)?;
                Some((
                    Typed::Coalesce {
                        optional: Box::new(optional),
                        fallback: Box::new(fallback),
                    },
                    inner,
                ))
            }
            BinaryOp::Add
            | BinaryOp::Subtract
            | BinaryOp::Multiply
            | BinaryOp::Divide
            | BinaryOp::Remainder => {
                let left_out = self.check(left, None);
                let right_out = self.check(right, None);
                let ((left_typed, left_ty), (right_typed, right_ty)) = (left_out?, right_out?);
                if self.is_quantity(&left_ty) || self.is_quantity(&right_ty) {
                    return self.quantity_arithmetic(
                        op,
                        (left_typed, left_ty),
                        (right_typed, right_ty),
                        span,
                    );
                }
                if op == BinaryOp::Add
                    && left_ty.is(&core_types::STRING)
                    && right_ty.is(&core_types::STRING)
                {
                    return Some((
                        Typed::Concat(Box::new(left_typed), Box::new(right_typed)),
                        string_type(),
                    ));
                }
                for (node, ty) in [(left, &left_ty), (right, &right_ty)] {
                    if !is_number(ty) {
                        return self.mismatch(
                            node.span,
                            format!("`{}` needs numbers, but this is `{ty}`", op.symbol()),
                        );
                    }
                }
                let float = op == BinaryOp::Divide
                    || left_ty.is(&core_types::FLOAT)
                    || right_ty.is(&core_types::FLOAT);
                let op = match op {
                    BinaryOp::Add => ArithmeticOp::Add,
                    BinaryOp::Subtract => ArithmeticOp::Subtract,
                    BinaryOp::Multiply => ArithmeticOp::Multiply,
                    BinaryOp::Divide => ArithmeticOp::Divide,
                    _ => ArithmeticOp::Remainder,
                };
                Some((
                    Typed::Arithmetic {
                        op,
                        float,
                        left: Box::new(left_typed),
                        right: Box::new(right_typed),
                        span,
                    },
                    if float { float_type() } else { int_type() },
                ))
            }
            BinaryOp::Equal | BinaryOp::NotEqual => {
                // A literal that needs context takes the type of the other side.
                let (first, second) = if needs_context(left) && !needs_context(right) {
                    (right, left)
                } else {
                    (left, right)
                };
                let first_out = self.check(first, None);
                let hint = first_out.as_ref().map(|(_, ty)| ty.clone());
                if hint.is_none() && needs_context(second) {
                    // Its type would have come from the side that failed.
                    return None;
                }
                let second_out = self.check(second, hint.as_ref());
                let ((first_typed, first_ty), (second_typed, second_ty)) =
                    (first_out?, second_out?);
                let numeric = is_number(&first_ty) && is_number(&second_ty);
                let (first_typed, second_typed) = if numeric {
                    (first_typed, second_typed)
                } else {
                    let Some(ty) = self.common(&first_ty, &second_ty) else {
                        if self
                            .registry
                            .dimension_conflict(&second_ty, &first_ty)
                            .is_some()
                        {
                            return self.different_quantities(
                                span,
                                &format!("`{}`", op.symbol()),
                                &first_ty,
                                &second_ty,
                            );
                        }
                        return self.mismatch(
                            span,
                            format!(
                                "`{first_ty}` and `{second_ty}` are different types and cannot \
                                 be compared"
                            ),
                        );
                    };
                    if !self.registry.capabilities(&ty).has(Capability::Equatable) {
                        return self.mismatch(
                            span,
                            format!("values of `{ty}` cannot be compared for equality"),
                        );
                    }
                    (
                        self.coerce(first_typed, &first_ty, &ty, first.span)?,
                        self.coerce(second_typed, &second_ty, &ty, second.span)?,
                    )
                };
                Some((
                    Typed::Equal {
                        negate: op == BinaryOp::NotEqual,
                        left: Box::new(first_typed),
                        right: Box::new(second_typed),
                        span,
                    },
                    bool_type(),
                ))
            }
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
                let left_out = self.check(left, None);
                let right_out = self.check(right, None);
                let ((left_typed, left_ty), (right_typed, right_ty)) = (left_out?, right_out?);
                let numeric = is_number(&left_ty) && is_number(&right_ty);
                if !numeric {
                    if left_ty != right_ty
                        && self
                            .registry
                            .dimension_conflict(&right_ty, &left_ty)
                            .is_some()
                    {
                        return self.different_quantities(
                            span,
                            &format!("`{}`", op.symbol()),
                            &left_ty,
                            &right_ty,
                        );
                    }
                    if left_ty != right_ty {
                        return self.mismatch(
                            span,
                            format!(
                                "`{left_ty}` and `{right_ty}` are different types and cannot be \
                                 ordered"
                            ),
                        );
                    }
                    if !self
                        .registry
                        .capabilities(&left_ty)
                        .has(Capability::Comparable)
                    {
                        return self.mismatch(span, format!("values of `{left_ty}` have no order"));
                    }
                }
                let op = match op {
                    BinaryOp::Less => CompareOp::Less,
                    BinaryOp::LessEqual => CompareOp::LessEqual,
                    BinaryOp::Greater => CompareOp::Greater,
                    _ => CompareOp::GreaterEqual,
                };
                Some((
                    Typed::Compare {
                        op,
                        numeric,
                        left: Box::new(left_typed),
                        right: Box::new(right_typed),
                        span,
                    },
                    bool_type(),
                ))
            }
        }
    }

    fn call(&mut self, function: &str, name_span: TextSpan, args: &[Node], span: TextSpan) -> Out {
        let registry = self.registry;
        let overloads = registry.function(function);
        if overloads.is_empty() {
            // Still check the arguments, to report everything at once.
            for arg in args.iter().filter(|arg| !needs_context(arg)) {
                self.check(arg, None);
            }
            return self.error(
                ErrorKind::UnknownFunction,
                name_span,
                format!("there is no function `{function}`"),
            );
        }
        // Arguments with a type of their own choose the signature; the
        // others are then checked against the parameter they fill.
        let mut typed: Vec<Option<(Typed, Type)>> = Vec::with_capacity(args.len());
        let mut failed = false;
        for arg in args {
            if needs_context(arg) {
                typed.push(None);
            } else {
                let out = self.check(arg, None);
                failed |= out.is_none();
                typed.push(out);
            }
        }
        if failed {
            return None;
        }
        let selected = [true, false].into_iter().find_map(|exact| {
            overloads.iter().find_map(|overload| {
                self.matches(overload, &typed, exact)
                    .map(|bindings| (overload, bindings))
            })
        });
        let Some((overload, bindings)) = selected else {
            let given: Vec<String> = typed
                .iter()
                .map(|arg| match arg {
                    Some((_, ty)) => ty.to_string(),
                    None => "_".to_owned(),
                })
                .collect();
            let signatures: Vec<String> = overloads
                .iter()
                .map(|overload| overload.definition.signature())
                .collect();
            return self.mismatch(
                span,
                format!(
                    "`{function}` cannot be called with ({}); it is declared as {}",
                    given.join(", "),
                    signatures.join("; ")
                ),
            );
        };
        let definition = &overload.definition;
        let mut call_args = Vec::with_capacity(args.len());
        for ((param, arg), node) in definition.params.iter().zip(typed).zip(args) {
            let target = param.ty.substitute(&bindings);
            let checked = match arg {
                Some(checked) => Some(checked),
                None if target.is_concrete() => self.check(node, Some(&target)),
                None => self.error(
                    ErrorKind::Untyped,
                    node.span,
                    format!(
                        "the type of this argument cannot be told: parameter `{}` of \
                         `{function}` is generic",
                        param.name
                    ),
                ),
            };
            match checked.and_then(|(value, ty)| self.coerce(value, &ty, &target, node.span)) {
                Some(value) => call_args.push(value),
                None => failed = true,
            }
        }
        if failed {
            return None;
        }
        let result = definition.result.substitute(&bindings);
        Some((
            Typed::Call {
                name: function.to_owned(),
                implementation: overload.implementation.clone(),
                args: call_args,
                result: result.clone(),
                span,
            },
            result,
        ))
    }

    /// Whether the typed arguments fit a signature; returns what its type
    /// parameters stand for. With `exact`, no conversion is considered.
    fn matches(
        &self,
        overload: &RegisteredFunction,
        args: &[Option<(Typed, Type)>],
        exact: bool,
    ) -> Option<BTreeMap<TypeVarId, Type>> {
        let definition = &overload.definition;
        if definition.params.len() != args.len() {
            return None;
        }
        let mut bindings = BTreeMap::new();
        for (param, arg) in definition.params.iter().zip(args) {
            let Some((_, ty)) = arg else { continue };
            if !self.unify(&param.ty, ty, &mut bindings, exact, true) {
                return None;
            }
        }
        for param in &definition.type_params {
            if let Some(bound) = bindings.get(&param.id) {
                let capabilities = self.registry.capabilities(bound);
                if !param.constraints.iter().all(|c| capabilities.has(*c)) {
                    return None;
                }
            }
        }
        Some(bindings)
    }

    fn unify(
        &self,
        pattern: &Type,
        actual: &Type,
        bindings: &mut BTreeMap<TypeVarId, Type>,
        exact: bool,
        top_level: bool,
    ) -> bool {
        let convertible = !exact && top_level;
        match pattern {
            Type::Var { var } => match bindings.get(var) {
                None => {
                    bindings.insert(var.clone(), actual.clone());
                    true
                }
                Some(bound) if bound == actual => true,
                Some(bound) if convertible => {
                    if self.implicit(actual, bound) {
                        true
                    } else if self.implicit(bound, actual) {
                        bindings.insert(var.clone(), actual.clone());
                        true
                    } else {
                        false
                    }
                }
                Some(_) => false,
            },
            Type::Applied { ctor, args } => match actual {
                Type::Applied {
                    ctor: actual_ctor,
                    args: actual_args,
                } if ctor == actual_ctor && args.len() == actual_args.len() => args
                    .iter()
                    .zip(actual_args)
                    .all(|(pattern, actual)| self.unify(pattern, actual, bindings, exact, false)),
                // A plain value where an optional is expected.
                _ if convertible && ctor == &core_types::OPTIONAL && args.len() == 1 => {
                    self.unify(&args[0], actual, bindings, exact, true)
                }
                _ => false,
            },
            Type::Named(_) => pattern == actual || (convertible && self.implicit(actual, pattern)),
        }
    }
}

fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ")
}
