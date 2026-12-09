//! The checked form of an expression and its evaluation.

use std::cmp::Ordering;
use std::panic::{AssertUnwindSafe, catch_unwind};

use ov_core::{Conversion, FieldId, FunctionImpl, TextSpan, Type, TypeId, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ArithmeticOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

/// Arithmetic that involves quantities. The checker has made sure the
/// operands have the shape the operation names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuantityOp {
    /// Two values of one quantity type; the result is in the left unit.
    Add,
    Subtract,
    /// A quantity (left) times a number (right).
    Scale,
    /// A quantity (left) divided by a number (right).
    Divide,
    /// Two values of one quantity type: a plain number.
    Ratio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompareOp {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// A type-checked expression tree. Names are resolved to indices into the
/// reference table, functions to their implementations, and every implicit
/// conversion is explicit.
#[derive(Clone)]
pub(crate) enum Typed {
    Const(Value),
    Ref(usize),
    List {
        element: Type,
        items: Vec<Typed>,
    },
    Struct {
        ty: TypeId,
        fields: Vec<(FieldId, Typed)>,
    },
    /// Wraps a value into a present optional.
    Some(Box<Typed>),
    Convert {
        conversion: Conversion,
        operand: Box<Typed>,
        span: TextSpan,
    },
    Negate {
        operand: Box<Typed>,
        span: TextSpan,
    },
    Not(Box<Typed>),
    Arithmetic {
        op: ArithmeticOp,
        /// Computed in floating point; otherwise both sides are integers.
        float: bool,
        left: Box<Typed>,
        right: Box<Typed>,
        span: TextSpan,
    },
    Quantity {
        op: QuantityOp,
        left: Box<Typed>,
        right: Box<Typed>,
        span: TextSpan,
    },
    Concat(Box<Typed>, Box<Typed>),
    Compare {
        op: CompareOp,
        /// Both sides are numbers, compared as floats if either is one.
        numeric: bool,
        left: Box<Typed>,
        right: Box<Typed>,
        span: TextSpan,
    },
    Equal {
        negate: bool,
        left: Box<Typed>,
        right: Box<Typed>,
        span: TextSpan,
    },
    And(Box<Typed>, Box<Typed>),
    Or(Box<Typed>, Box<Typed>),
    If {
        condition: Box<Typed>,
        then: Box<Typed>,
        otherwise: Box<Typed>,
    },
    Coalesce {
        optional: Box<Typed>,
        fallback: Box<Typed>,
    },
    Field {
        target: Box<Typed>,
        index: usize,
    },
    Index {
        target: Box<Typed>,
        index: Box<Typed>,
        span: TextSpan,
    },
    Call {
        name: String,
        implementation: FunctionImpl,
        args: Vec<Typed>,
        result: Type,
        span: TextSpan,
    },
}

/// Why evaluating an expression produced no value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct EvalError {
    /// The part of the expression that failed, when it is a particular one.
    pub span: Option<TextSpan>,
    pub message: String,
}

impl EvalError {
    fn at(span: TextSpan, message: impl Into<String>) -> Self {
        Self {
            span: Some(span),
            message: message.into(),
        }
    }

    fn internal(what: &str) -> Self {
        Self {
            span: None,
            message: format!("internal error: {what}"),
        }
    }

    /// The message followed by where in `source` it happened.
    pub fn describe(&self, source: &str) -> String {
        match self.span {
            Some(span) => {
                let (line, column) = crate::position(source, span.start);
                format!("{} (at {line}:{column})", self.message)
            }
            None => self.message.clone(),
        }
    }
}

/// A checked expression, ready to be evaluated any number of times.
///
/// `R` is whatever the caller uses to name a value the expression reads (a
/// variable, a workflow input, a node output); evaluation asks the caller
/// for those values and knows nothing about where they come from.
#[derive(Clone)]
pub struct Compiled<R> {
    pub(crate) root: Typed,
    pub(crate) references: Vec<R>,
    pub(crate) ty: Type,
}

impl<R> Compiled<R> {
    /// The type of the value the expression produces.
    pub fn ty(&self) -> &Type {
        &self.ty
    }

    /// The values the expression reads, one entry per occurrence.
    pub fn references(&self) -> &[R] {
        &self.references
    }

    /// Replaces the reference handles, keeping everything else. `None` if
    /// `map` cannot translate one of them.
    pub fn map_references<S>(self, mut map: impl FnMut(R) -> Option<S>) -> Option<Compiled<S>> {
        let references = self
            .references
            .into_iter()
            .map(&mut map)
            .collect::<Option<Vec<S>>>()?;
        Some(Compiled {
            root: self.root,
            references,
            ty: self.ty,
        })
    }

    /// Computes the value. `read` supplies the value of a reference.
    ///
    /// Evaluation is strict except where the language says otherwise:
    /// `and`, `or`, `if` and `??` evaluate only the side they need.
    /// Integer overflow, division by zero, a non-finite float result, an
    /// index out of range and a failing function are errors, never a wrong
    /// value.
    pub fn evaluate(
        &self,
        read: &mut dyn FnMut(&R) -> Result<Value, String>,
    ) -> Result<Value, EvalError> {
        let mut context = Context {
            references: &self.references,
            read,
        };
        context.eval(&self.root)
    }
}

struct Context<'a, R> {
    references: &'a [R],
    read: &'a mut dyn FnMut(&R) -> Result<Value, String>,
}

fn as_float(value: &Value) -> Option<f64> {
    match value {
        Value::Int(v) => Some(*v as f64),
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn finite(value: f64, span: TextSpan) -> Result<Value, EvalError> {
    if value.is_finite() {
        Ok(Value::Float(value))
    } else {
        Err(EvalError::at(span, "the result is not a finite number"))
    }
}

impl<R> Context<'_, R> {
    fn eval(&mut self, node: &Typed) -> Result<Value, EvalError> {
        match node {
            Typed::Const(value) => Ok(value.clone()),
            Typed::Ref(index) => {
                let reference = self
                    .references
                    .get(*index)
                    .ok_or_else(|| EvalError::internal("unknown reference"))?;
                (self.read)(reference).map_err(|message| EvalError {
                    span: None,
                    message,
                })
            }
            Typed::List { element, items } => {
                let items = items
                    .iter()
                    .map(|item| self.eval(item))
                    .collect::<Result<Vec<_>, _>>()?;
                Value::list(element.clone(), items)
                    .map_err(|_| EvalError::internal("list element of the wrong type"))
            }
            Typed::Struct { ty, fields } => {
                let fields = fields
                    .iter()
                    .map(|(id, value)| Ok((id.clone(), self.eval(value)?)))
                    .collect::<Result<Vec<_>, EvalError>>()?;
                Ok(Value::structure(ty.clone(), fields))
            }
            Typed::Some(inner) => Ok(Value::some(self.eval(inner)?)),
            Typed::Convert {
                conversion,
                operand,
                span,
            } => {
                let value = self.eval(operand)?;
                conversion
                    .apply(&value)
                    .map_err(|error| EvalError::at(*span, error.message))
            }
            Typed::Negate { operand, span } => match self.eval(operand)? {
                Value::Int(value) => value
                    .checked_neg()
                    .map(Value::Int)
                    .ok_or_else(|| EvalError::at(*span, "integer overflow")),
                Value::Float(value) => Ok(Value::Float(-value)),
                Value::Quantity(value) => Ok(Value::Quantity(std::sync::Arc::new(
                    value.with_magnitude(-value.magnitude()),
                ))),
                _ => Err(EvalError::internal("negation of a non-number")),
            },
            Typed::Not(operand) => match self.eval(operand)? {
                Value::Bool(value) => Ok(Value::Bool(!value)),
                _ => Err(EvalError::internal("`not` of a non-boolean")),
            },
            Typed::Arithmetic {
                op,
                float,
                left,
                right,
                span,
            } => {
                let (left, right) = (self.eval(left)?, self.eval(right)?);
                arithmetic(*op, *float, &left, &right, *span)
            }
            Typed::Quantity {
                op,
                left,
                right,
                span,
            } => {
                let (left, right) = (self.eval(left)?, self.eval(right)?);
                quantity_arithmetic(*op, &left, &right, *span)
            }
            Typed::Concat(left, right) => match (self.eval(left)?, self.eval(right)?) {
                (Value::String(left), Value::String(right)) => {
                    Ok(Value::from(format!("{left}{right}")))
                }
                _ => Err(EvalError::internal("concatenation of non-strings")),
            },
            Typed::Compare {
                op,
                numeric,
                left,
                right,
                span,
            } => {
                let (left, right) = (self.eval(left)?, self.eval(right)?);
                let ordering = if *numeric {
                    match (&left, &right) {
                        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
                        _ => as_float(&left)
                            .zip(as_float(&right))
                            .and_then(|(a, b)| a.partial_cmp(&b)),
                    }
                } else {
                    left.try_cmp(&right)
                };
                let Some(ordering) = ordering else {
                    return Err(EvalError::at(
                        *span,
                        "the values cannot be ordered (one of them is not a number)",
                    ));
                };
                Ok(Value::Bool(match op {
                    CompareOp::Less => ordering == Ordering::Less,
                    CompareOp::LessEqual => ordering != Ordering::Greater,
                    CompareOp::Greater => ordering == Ordering::Greater,
                    CompareOp::GreaterEqual => ordering != Ordering::Less,
                }))
            }
            Typed::Equal {
                negate,
                left,
                right,
                span,
            } => {
                let (left, right) = (self.eval(left)?, self.eval(right)?);
                let equal = match (&left, &right) {
                    (Value::Int(a), Value::Float(b)) => Some(*a as f64 == *b),
                    (Value::Float(a), Value::Int(b)) => Some(*a == *b as f64),
                    _ => left.try_eq(&right),
                };
                equal
                    .map(|equal| Value::Bool(equal != *negate))
                    .ok_or_else(|| EvalError::at(*span, "the values cannot be compared"))
            }
            Typed::And(left, right) => match self.eval(left)? {
                Value::Bool(false) => Ok(Value::Bool(false)),
                Value::Bool(true) => self.eval(right),
                _ => Err(EvalError::internal("`and` of a non-boolean")),
            },
            Typed::Or(left, right) => match self.eval(left)? {
                Value::Bool(true) => Ok(Value::Bool(true)),
                Value::Bool(false) => self.eval(right),
                _ => Err(EvalError::internal("`or` of a non-boolean")),
            },
            Typed::If {
                condition,
                then,
                otherwise,
            } => match self.eval(condition)? {
                Value::Bool(true) => self.eval(then),
                Value::Bool(false) => self.eval(otherwise),
                _ => Err(EvalError::internal("condition is not a boolean")),
            },
            Typed::Coalesce { optional, fallback } => {
                let value = self.eval(optional)?;
                let Some(optional) = value.as_optional() else {
                    return Err(EvalError::internal("`??` of a non-optional"));
                };
                match optional.value() {
                    Some(present) => Ok(present.clone()),
                    None => self.eval(fallback),
                }
            }
            Typed::Field { target, index } => {
                let value = self.eval(target)?;
                value
                    .as_struct()
                    .and_then(|structure| structure.fields().get(*index))
                    .map(|(_, field)| field.clone())
                    .ok_or_else(|| EvalError::internal("missing structure field"))
            }
            Typed::Index {
                target,
                index,
                span,
            } => {
                let (list, index) = (self.eval(target)?, self.eval(index)?);
                let (Some(list), Value::Int(index)) = (list.as_list(), &index) else {
                    return Err(EvalError::internal("indexing a non-list"));
                };
                usize::try_from(*index)
                    .ok()
                    .and_then(|position| list.items().get(position))
                    .cloned()
                    .ok_or_else(|| {
                        EvalError::at(
                            *span,
                            format!(
                                "index {index} is out of range for a list of {} element(s)",
                                list.len()
                            ),
                        )
                    })
            }
            Typed::Call {
                name,
                implementation,
                args,
                result,
                span,
            } => {
                let args = args
                    .iter()
                    .map(|arg| self.eval(arg))
                    .collect::<Result<Vec<_>, _>>()?;
                // A panic in an extension's function fails the evaluation
                // instead of unwinding through the engine and its host.
                let outcome = catch_unwind(AssertUnwindSafe(|| implementation(&args)))
                    .map_err(|_| EvalError::at(*span, format!("`{name}` panicked")))?;
                let value = outcome.map_err(|error| {
                    EvalError::at(*span, format!("`{name}`: {}", error.message))
                })?;
                if !value.has_type(result) {
                    return Err(EvalError::at(
                        *span,
                        format!(
                            "function `{name}` returned `{}` but declares `{result}`",
                            value.value_type()
                        ),
                    ));
                }
                if matches!(value, Value::Float(v) if !v.is_finite()) {
                    return Err(EvalError::at(
                        *span,
                        format!("`{name}`: the result is not a finite number"),
                    ));
                }
                Ok(value)
            }
        }
    }
}

fn quantity_arithmetic(
    op: QuantityOp,
    left: &Value,
    right: &Value,
    span: TextSpan,
) -> Result<Value, EvalError> {
    let Some(quantity) = left.as_quantity() else {
        return Err(EvalError::internal(
            "quantity arithmetic without a quantity",
        ));
    };
    let magnitude = match op {
        QuantityOp::Add | QuantityOp::Subtract | QuantityOp::Ratio => {
            let other = right
                .as_quantity()
                .and_then(|other| quantity.magnitude_of(other))
                .ok_or_else(|| EvalError::internal("quantities of different types"))?;
            match op {
                QuantityOp::Add => quantity.magnitude() + other,
                QuantityOp::Subtract => quantity.magnitude() - other,
                _ if other == 0.0 => return Err(EvalError::at(span, "division by zero")),
                _ => return finite(quantity.magnitude() / other, span),
            }
        }
        QuantityOp::Scale | QuantityOp::Divide => {
            let factor =
                as_float(right).ok_or_else(|| EvalError::internal("scaling by a non-number"))?;
            match op {
                QuantityOp::Scale => quantity.magnitude() * factor,
                _ if factor == 0.0 => return Err(EvalError::at(span, "division by zero")),
                _ => quantity.magnitude() / factor,
            }
        }
    };
    if !magnitude.is_finite() {
        return Err(EvalError::at(span, "the result is not a finite number"));
    }
    Ok(Value::Quantity(std::sync::Arc::new(
        quantity.with_magnitude(magnitude),
    )))
}

fn arithmetic(
    op: ArithmeticOp,
    float: bool,
    left: &Value,
    right: &Value,
    span: TextSpan,
) -> Result<Value, EvalError> {
    if !float {
        let (Value::Int(a), Value::Int(b)) = (left, right) else {
            return Err(EvalError::internal("integer arithmetic on non-integers"));
        };
        let result = match op {
            ArithmeticOp::Add => a.checked_add(*b),
            ArithmeticOp::Subtract => a.checked_sub(*b),
            ArithmeticOp::Multiply => a.checked_mul(*b),
            ArithmeticOp::Remainder if *b == 0 => {
                return Err(EvalError::at(span, "division by zero"));
            }
            ArithmeticOp::Remainder => a.checked_rem(*b),
            // `/` is always computed in floating point.
            ArithmeticOp::Divide => {
                return Err(EvalError::internal("integer division"));
            }
        };
        return result
            .map(Value::Int)
            .ok_or_else(|| EvalError::at(span, "integer overflow"));
    }
    let (Some(a), Some(b)) = (as_float(left), as_float(right)) else {
        return Err(EvalError::internal("arithmetic on non-numbers"));
    };
    let result = match op {
        ArithmeticOp::Add => a + b,
        ArithmeticOp::Subtract => a - b,
        ArithmeticOp::Multiply => a * b,
        ArithmeticOp::Divide | ArithmeticOp::Remainder if b == 0.0 => {
            return Err(EvalError::at(span, "division by zero"));
        }
        ArithmeticOp::Divide => a / b,
        ArithmeticOp::Remainder => a % b,
    };
    finite(result, span)
}
