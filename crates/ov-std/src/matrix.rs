//! Matrices and linear algebra (ADR 0062, docs/matrices.md).
//!
//! `std.matrix` is a structure around a two-dimensional `core.tensor`: the
//! storage, the sharing and the views are the tensor's, the meaning is the
//! matrix's. Every operation computes in `f64` with `nalgebra` and fails
//! with a stable code instead of returning a matrix that means nothing.

use nalgebra::{DMatrix, DVector, SymmetricEigen};
use ov_core::tensor::{HostData, Tensor};
use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::projective::{HOMOGRAPHY, Homography};
use crate::tensor_kernels::{on_host, terr};

pub const MATRIX: TypeId = TypeId::from_static("std.matrix");
/// Which norm of a matrix.
pub const NORM: TypeId = TypeId::from_static("std.matrix.norm_kind");
/// The memory order of a tensor made from a matrix.
pub const ORDER: TypeId = TypeId::from_static("std.matrix.order");
/// `Sample` (n − 1) or `Population` (n).
pub const ESTIMATOR: TypeId = TypeId::from_static("std.statistics.estimator");

const CATEGORY: &str = "Matrix";

/// The most elements a matrix may have.
const MAX_ELEMENTS: usize = 1 << 24;

/// The condition number above which a solve is refused unless the node is
/// told otherwise: about four significant digits of `f64` remain.
const MAX_CONDITION: f64 = 1e12;

pub(crate) fn refused(code: &str, message: impl Into<String>) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}

// ------------------------------------------------------------------ values

fn elements(value: &Value) -> Result<&Tensor, String> {
    match value.as_struct().and_then(|s| s.field("elements")) {
        Some(Value::Tensor(t)) => Ok(t),
        _ => Err("a matrix has an `elements` tensor".into()),
    }
}

/// The invariant of `std.matrix`.
fn check(value: &Value) -> Result<(), String> {
    let t = elements(value)?;
    let [rows, columns] = t.shape() else {
        return Err(format!(
            "a matrix has two dimensions, not the shape {:?}",
            t.shape()
        ));
    };
    if *rows == 0 || *columns == 0 {
        return Err(format!(
            "a matrix is at least 1 × 1, not {rows} × {columns}"
        ));
    }
    if rows * columns > MAX_ELEMENTS {
        return Err(format!(
            "{rows} × {columns} is more than {MAX_ELEMENTS} elements"
        ));
    }
    if !matches!(
        t.element(),
        ov_core::ElementType::F32 | ov_core::ElementType::F64
    ) {
        return Err(format!("a matrix holds f32 or f64, not {}", t.element()));
    }
    for e in t.head(t.len()).map_err(|e| e.to_string())? {
        if !e.as_f64().is_finite() {
            return Err(format!("an element is {}", e.as_f64()));
        }
    }
    Ok(())
}

/// The matrix value around a tensor, checked.
fn wrap(tensor: Tensor) -> Result<Value, NodeError> {
    let value = Value::structure(
        MATRIX,
        vec![(FieldId::from_static("elements"), Value::Tensor(tensor))],
    );
    check(&value).map_err(|e| {
        let code = if e.contains("element is") {
            "non-finite"
        } else {
            "invalid-matrix"
        };
        refused(code, e)
    })?;
    Ok(value)
}

/// A matrix value (row-major `f64`) from a nalgebra matrix.
pub(crate) fn matrix_value(m: &DMatrix<f64>) -> Result<Value, NodeError> {
    // nalgebra stores columns: the transpose's columns are the rows.
    let data: Vec<f64> = m.transpose().iter().copied().collect();
    if data.iter().any(|v| !v.is_finite()) {
        return Err(NodeError::processing("the result is not finite").with_code("non-finite"));
    }
    wrap(Tensor::from_host(&[m.nrows(), m.ncols()], HostData::from(data)).map_err(terr)?)
}

/// A matrix value as a nalgebra matrix.
pub(crate) fn read_matrix(value: &Value) -> Result<DMatrix<f64>, NodeError> {
    check(value).map_err(|e| refused("invalid-matrix", e))?;
    let t = on_host(elements(value).map_err(NodeError::internal)?)?;
    let (rows, columns) = (t.shape()[0], t.shape()[1]);
    let data: Vec<f64> = t
        .head(t.len())
        .map_err(terr)?
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect();
    Ok(DMatrix::from_row_slice(rows, columns, &data))
}

fn matrix(ctx: &ExecContext<'_>, port: &str) -> Result<DMatrix<f64>, NodeError> {
    read_matrix(ctx.input_value(port)?)
}

/// The numbers of a list input, as they are (NaN and infinity included).
pub(crate) fn numbers(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<f64>, NodeError> {
    let Value::List(list) = ctx.input_value(port)? else {
        return Err(NodeError::internal(format!("`{port}` is not a list")));
    };
    list.items()
        .iter()
        .map(|v| match v {
            Value::Float(f) => Ok(*f),
            Value::Int(i) => Ok(*i as f64),
            other => Err(NodeError::internal(format!(
                "`{port}` holds `{}`",
                other.value_type()
            ))),
        })
        .collect()
}

pub(crate) fn finite_numbers(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<f64>, NodeError> {
    let values = numbers(ctx, port)?;
    match values.iter().position(|v| !v.is_finite()) {
        Some(i) => Err(refused(
            "non-finite",
            format!("item {i} of `{port}` is {}", values[i]),
        )),
        None => Ok(values),
    }
}

pub(crate) fn number_list(values: impl IntoIterator<Item = f64>) -> Result<Value, NodeError> {
    Value::list(
        core_types::FLOAT.into(),
        values.into_iter().map(Value::Float).collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))
}

pub(crate) fn optional_number(value: Option<f64>) -> Value {
    match value.filter(|v| v.is_finite()) {
        Some(v) => Value::some(Value::Float(v)),
        None => Value::none(core_types::FLOAT.into()),
    }
}

fn size(ctx: &ExecContext<'_>, port: &str) -> Result<usize, NodeError> {
    let n: i64 = ctx.input(port)?;
    usize::try_from(n)
        .ok()
        .filter(|n| *n <= MAX_ELEMENTS)
        .ok_or_else(|| refused("invalid-matrix", format!("`{port}` is {n}")))
}

fn shape_mismatch(a: &DMatrix<f64>, b: &DMatrix<f64>, rule: &str) -> NodeError {
    refused(
        "matrix-shape-mismatch",
        format!(
            "A is {} × {} and B is {} × {}; they must {rule}",
            a.nrows(),
            a.ncols(),
            b.nrows(),
            b.ncols()
        ),
    )
}

fn square(m: &DMatrix<f64>) -> Result<(), NodeError> {
    if m.is_square() {
        Ok(())
    } else {
        Err(refused(
            "matrix-not-square",
            format!("the matrix is {} × {}", m.nrows(), m.ncols()),
        ))
    }
}

fn symmetric(m: &DMatrix<f64>) -> Result<(), NodeError> {
    square(m)?;
    let scale = m.amax();
    for r in 0..m.nrows() {
        for c in 0..r {
            if (m[(r, c)] - m[(c, r)]).abs() > 1e-10 * scale {
                return Err(refused(
                    "not-symmetric",
                    format!(
                        "element ({r}, {c}) is {} but ({c}, {r}) is {}",
                        m[(r, c)],
                        m[(c, r)]
                    ),
                ));
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ algebra

/// U, the singular values (descending) and Vᵀ; the largest component of
/// each right singular vector is positive.
pub(crate) struct Svd {
    pub(crate) u: DMatrix<f64>,
    pub(crate) s: Vec<f64>,
    pub(crate) vt: DMatrix<f64>,
}

fn not_converged(what: &str) -> NodeError {
    NodeError::processing(format!("{what} did not converge")).with_code("not-converged")
}

pub(crate) fn svd(m: &DMatrix<f64>) -> Result<Svd, NodeError> {
    let d = m
        .clone()
        .try_svd(true, true, f64::EPSILON, 10_000)
        .ok_or_else(|| not_converged("the singular value decomposition"))?;
    let (Some(u), Some(vt)) = (d.u, d.v_t) else {
        return Err(NodeError::internal("the decomposition has no vectors"));
    };
    let mut order: Vec<usize> = (0..d.singular_values.len()).collect();
    order.sort_by(|a, b| d.singular_values[*b].total_cmp(&d.singular_values[*a]));
    let mut result = Svd {
        u: DMatrix::zeros(u.nrows(), order.len()),
        s: Vec::with_capacity(order.len()),
        vt: DMatrix::zeros(order.len(), vt.ncols()),
    };
    for (to, from) in order.into_iter().enumerate() {
        let row = vt.row(from);
        let sign = sign_of(row.iter().copied());
        result.s.push(d.singular_values[from]);
        result.vt.set_row(to, &(row * sign));
        result.u.set_column(to, &(u.column(from) * sign));
    }
    Ok(result)
}

/// The sign that makes the component of largest magnitude positive (the
/// first of them, on ties within rounding).
fn sign_of(values: impl Iterator<Item = f64>) -> f64 {
    let mut best = 0.0f64;
    for v in values {
        if v.abs() > best.abs() * (1.0 + 1e-9) {
            best = v;
        }
    }
    if best < 0.0 { -1.0 } else { 1.0 }
}

/// Below this, a singular value counts as zero: `relative` of the largest,
/// or the usual `max(rows, columns) · ε`.
fn zero_below(m: &DMatrix<f64>, s: &[f64], relative: f64) -> f64 {
    let largest = s.first().copied().unwrap_or(0.0);
    if relative > 0.0 {
        relative * largest
    } else {
        m.nrows().max(m.ncols()) as f64 * f64::EPSILON * largest
    }
}

fn rank_of(m: &DMatrix<f64>, s: &[f64], relative: f64) -> usize {
    let limit = zero_below(m, s, relative);
    s.iter().filter(|v| **v > limit).count()
}

/// σ₁ / σₙ; infinite for a singular matrix.
fn condition_of(s: &[f64]) -> f64 {
    match (s.first(), s.last()) {
        (Some(a), Some(b)) if *b > 0.0 => a / b,
        _ => f64::INFINITY,
    }
}

fn singular() -> NodeError {
    refused(
        "singular-matrix",
        "the matrix is singular: the system has no unique solution",
    )
}

/// The solution of a square system and the condition number of `a`.
pub(crate) fn solve_square(
    a: &DMatrix<f64>,
    b: &DMatrix<f64>,
    limit: f64,
) -> Result<(DMatrix<f64>, f64), NodeError> {
    square(a)?;
    if a.nrows() != b.nrows() {
        return Err(shape_mismatch(a, b, "have as many rows"));
    }
    let s = svd(a)?.s;
    if rank_of(a, &s, 0.0) < a.ncols() {
        return Err(singular());
    }
    let condition = condition_of(&s);
    if condition > limit {
        return Err(refused(
            "ill-conditioned",
            format!("the condition number is {condition:.3e}, more than {limit:.3e}"),
        ));
    }
    let x = a.clone().lu().solve(b).ok_or_else(singular)?;
    Ok((x, condition))
}

pub(crate) struct LeastSquares {
    pub(crate) x: DMatrix<f64>,
    pub(crate) rank: usize,
    /// Infinite when rank-deficient.
    pub(crate) condition: f64,
}

/// The least-squares solution through the SVD.
pub(crate) fn least_squares(
    a: &DMatrix<f64>,
    b: &DMatrix<f64>,
    relative: f64,
    minimum_norm: bool,
) -> Result<LeastSquares, NodeError> {
    if a.nrows() != b.nrows() {
        return Err(shape_mismatch(a, b, "have as many rows"));
    }
    let d = svd(a)?;
    let limit = zero_below(a, &d.s, relative);
    let rank = d.s.iter().filter(|v| **v > limit).count();
    if rank < a.ncols() && !minimum_norm {
        return Err(refused(
            "rank-deficient",
            format!(
                "the rank is {rank} but there are {} unknowns: the solution is not unique",
                a.ncols()
            ),
        ));
    }
    let mut scaled = d.u.transpose() * b;
    for (i, s) in d.s.iter().enumerate() {
        let factor = if *s > limit { 1.0 / s } else { 0.0 };
        scaled.row_mut(i).scale_mut(factor);
    }
    Ok(LeastSquares {
        x: d.vt.transpose() * scaled,
        rank,
        condition: if rank < a.ncols() {
            f64::INFINITY
        } else {
            condition_of(&d.s)
        },
    })
}

/// The sum of `n` valid weights: finite, not negative, not all zero.
pub(crate) fn check_weights(weights: &[f64], n: usize) -> Result<f64, NodeError> {
    if weights.len() != n {
        return Err(refused(
            "invalid-weights",
            format!("{} weights for {n} observations", weights.len()),
        ));
    }
    if let Some(i) = weights.iter().position(|w| !w.is_finite() || *w < 0.0) {
        return Err(refused(
            "invalid-weights",
            format!("weight {i} is {}; weights are not negative", weights[i]),
        ));
    }
    let sum: f64 = weights.iter().sum();
    if sum > 0.0 {
        Ok(sum)
    } else {
        Err(refused("invalid-weights", "every weight is zero"))
    }
}

/// The covariance of observations in rows and their mean. The sample
/// estimator divides by `V₁ − V₂ / V₁` (n − 1 for equal weights).
pub(crate) fn covariance(
    m: &DMatrix<f64>,
    weights: &[f64],
    sample: bool,
) -> Result<(DMatrix<f64>, Vec<f64>), NodeError> {
    let n = m.nrows();
    let weights: Vec<f64> = if weights.is_empty() {
        vec![1.0; n]
    } else {
        weights.to_vec()
    };
    let total = check_weights(&weights, n)?;
    let counted = weights.iter().filter(|w| **w > 0.0).count();
    if sample && counted < 2 {
        return Err(too_few(counted, 2));
    }
    let mean: Vec<f64> = (0..m.ncols())
        .map(|c| (0..n).map(|r| weights[r] * m[(r, c)]).sum::<f64>() / total)
        .collect();
    let squares: f64 = weights.iter().map(|w| w * w).sum();
    let divisor = if sample {
        total - squares / total
    } else {
        total
    };
    let mut out = DMatrix::zeros(m.ncols(), m.ncols());
    for i in 0..m.ncols() {
        for j in 0..=i {
            let s: f64 = (0..n)
                .map(|r| weights[r] * (m[(r, i)] - mean[i]) * (m[(r, j)] - mean[j]))
                .sum::<f64>()
                / divisor;
            out[(i, j)] = s;
            out[(j, i)] = s;
        }
    }
    Ok((out, mean))
}

pub(crate) fn too_few(found: usize, needed: usize) -> NodeError {
    refused(
        "too-few-observations",
        format!("{found} observations; at least {needed} are needed"),
    )
}

// ------------------------------------------------------------------- nodes

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
}
pub(crate) fn input(
    id: &'static str,
    name: &str,
    ty: impl Into<Type>,
    text: &str,
) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty).with_description(text)
}
pub(crate) fn output(
    id: &'static str,
    name: &str,
    ty: impl Into<Type>,
    text: &str,
) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty).with_description(text)
}
pub(crate) fn floats() -> Type {
    Type::list(core_types::FLOAT.into())
}
fn count(id: &'static str, name: &str, text: &str) -> InputDefinition {
    input(id, name, core_types::INT, text).with_range(Some(1.0), None)
}
fn a_matrix() -> InputDefinition {
    input("matrix", "Matrix", MATRIX, "The matrix.")
}
fn the_matrix(text: &str) -> OutputDefinition {
    output("matrix", "Matrix", MATRIX, text)
}
fn limit_input() -> InputDefinition {
    input(
        "maximum_condition",
        "Maximum Condition",
        core_types::FLOAT,
        "Refuse a matrix whose condition number is larger (ill-conditioned): about 16 minus \
         its decimal logarithm digits of the result are right.",
    )
    .with_default(Literal::Float(MAX_CONDITION))
    .with_range(Some(1.0), None)
    .advanced()
}
fn tolerance_input() -> InputDefinition {
    input(
        "tolerance",
        "Tolerance",
        core_types::FLOAT,
        "Singular values below this share of the largest count as zero. 0: the size of the \
         matrix times the rounding unit.",
    )
    .with_default(Literal::Float(0.0))
    .with_range(Some(0.0), Some(1.0))
    .advanced()
}
pub(crate) fn estimator_input() -> InputDefinition {
    input(
        "estimator",
        "Estimator",
        ESTIMATOR,
        "Sample: divides by n − 1, for observations drawn from something larger. Population: \
         divides by n, for all there is.",
    )
    .with_default(Literal::String("sample".into()))
}
pub(crate) fn weights_input(text: &str) -> InputDefinition {
    input("weights", "Weights", floats(), text).with_default(Literal::List(Vec::new()))
}

fn types() -> Vec<TypeDefinition> {
    let variant = |id: &'static str, name: &str, text: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(text)
    };
    vec![
        TypeDefinition::structure(
            MATRIX,
            "Matrix",
            "A matrix of finite numbers (f32 or f64), rows by columns. Not an image and not a \
             general tensor: convert explicitly. Views (a transpose, a part) share their \
             memory.",
            vec![
                FieldDefinition::new(
                    FieldId::from_static("elements"),
                    "Elements",
                    core_types::TENSOR,
                )
                .with_description("The elements, a tensor of shape [rows, columns]."),
            ],
        ),
        TypeDefinition::enumeration(
            NORM,
            "Matrix Norm",
            "Which size of a matrix is meant.",
            vec![
                variant(
                    "frobenius",
                    "Frobenius",
                    "√ of the sum of squared elements.",
                ),
                variant("spectral", "Spectral", "The largest singular value."),
                variant("one", "One", "The largest sum of magnitudes in a column."),
                variant(
                    "infinity",
                    "Infinity",
                    "The largest sum of magnitudes in a row.",
                ),
                variant("maximum", "Maximum", "The largest magnitude of an element."),
            ],
        ),
        TypeDefinition::enumeration(
            ORDER,
            "Memory Order",
            "How a matrix lies in memory.",
            vec![
                variant("row_major", "Row Major", "Row after row (C, NumPy)."),
                variant(
                    "column_major",
                    "Column Major",
                    "Column after column (Fortran, MATLAB): the tensor has the transposed \
                     shape [columns, rows].",
                ),
            ],
        ),
        TypeDefinition::enumeration(
            ESTIMATOR,
            "Estimator",
            "What a spread is divided by.",
            vec![
                variant("sample", "Sample", "n − 1: an unbiased variance estimate."),
                variant(
                    "population",
                    "Population",
                    "n: the variance of the values given.",
                ),
            ],
        ),
    ]
}

fn construction(r: &mut Registrar) {
    r.register_node(
        node(
            "std.matrix.from_values",
            "Matrix",
            "A matrix from its elements, row after row.",
        )
        .with_input(count("rows", "Rows", "How many rows."))
        .with_input(count("columns", "Columns", "How many columns."))
        .with_input(input(
            "values",
            "Values",
            floats(),
            "Rows × columns numbers, row after row.",
        ))
        .with_output(the_matrix("The matrix, f64.")),
        stateless(|ctx| {
            let (rows, columns) = (size(ctx, "rows")?, size(ctx, "columns")?);
            let values = finite_numbers(ctx, "values")?;
            if rows.checked_mul(columns) != Some(values.len()) {
                return Err(refused(
                    "matrix-shape-mismatch",
                    format!("{} values for {rows} × {columns}", values.len()),
                ));
            }
            let t = Tensor::from_host(&[rows, columns], HostData::from(values)).map_err(terr)?;
            ctx.set_output("matrix", wrap(t)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.identity",
            "Identity Matrix",
            "Ones on the diagonal, zeros elsewhere.",
        )
        .with_input(count("size", "Size", "Rows and columns.").with_range(Some(1.0), Some(4096.0)))
        .with_output(the_matrix("The identity, f64.")),
        stateless(|ctx| {
            let n = size(ctx, "size")?;
            if !(1..=4096).contains(&n) {
                return Err(refused("invalid-matrix", format!("the size is {n}")));
            }
            ctx.set_output("matrix", matrix_value(&DMatrix::identity(n, n))?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.diagonal",
            "Diagonal Matrix",
            "The given numbers on the diagonal, zeros elsewhere: a covariance of independent \
             quantities, for example.",
        )
        .with_input(input(
            "values",
            "Values",
            floats(),
            "The diagonal (up to 4096).",
        ))
        .with_output(the_matrix("The diagonal matrix, f64.")),
        stateless(|ctx| {
            let values = finite_numbers(ctx, "values")?;
            if values.is_empty() || values.len() > 4096 {
                return Err(refused(
                    "invalid-matrix",
                    format!("{} diagonal elements", values.len()),
                ));
            }
            let m = DMatrix::from_diagonal(&DVector::from_vec(values));
            ctx.set_output("matrix", matrix_value(&m)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.from_tensor",
            "Tensor to Matrix",
            "Reads a two-dimensional f32 or f64 tensor as a matrix [rows, columns], sharing \
             its memory.",
        )
        .with_input(input(
            "tensor",
            "Tensor",
            core_types::TENSOR,
            "Shape [rows, columns].",
        ))
        .with_output(the_matrix("The same elements as a matrix.")),
        stateless(|ctx| {
            let t: Tensor = ctx.input("tensor")?;
            ctx.set_output("matrix", wrap(on_host(&t)?)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.to_tensor",
            "Matrix to Tensor",
            "The elements as a contiguous tensor in the chosen memory order.",
        )
        .with_input(a_matrix())
        .with_input(
            input("order", "Order", ORDER, "The memory order of the result.")
                .with_default(Literal::String("row_major".into())),
        )
        .with_output(output(
            "tensor",
            "Tensor",
            core_types::TENSOR,
            "[rows, columns], or [columns, rows] in column-major order.",
        )),
        stateless(|ctx| {
            let t = elements(ctx.input_value("matrix")?)
                .map_err(NodeError::internal)?
                .clone();
            let t = if ctx.input_variant("order")? == "column_major" {
                t.permute(&[1, 0]).map_err(terr)?
            } else {
                t
            };
            ctx.set_output("tensor", t.contiguous().map_err(terr)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.to_list",
            "Matrix to List",
            "The elements row after row, with the size (up to 100 000 elements).",
        )
        .with_input(a_matrix())
        .with_output(output("values", "Values", floats(), "Row after row."))
        .with_output(output("rows", "Rows", core_types::INT, "How many rows."))
        .with_output(output(
            "columns",
            "Columns",
            core_types::INT,
            "How many columns.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            if m.len() > 100_000 {
                return Err(refused("list-too-long", format!("{} elements", m.len())));
            }
            ctx.set_output("values", number_list(m.transpose().iter().copied())?)?;
            ctx.set_output("rows", m.nrows() as i64)?;
            ctx.set_output("columns", m.ncols() as i64)
        }),
    );
    r.register_node(
        node(
            "std.matrix.element",
            "Matrix Element",
            "One element, by row and column counted from 0.",
        )
        .with_input(a_matrix())
        .with_input(input("row", "Row", core_types::INT, "The row, from 0."))
        .with_input(input(
            "column",
            "Column",
            core_types::INT,
            "The column, from 0.",
        ))
        .with_output(output("value", "Value", core_types::FLOAT, "The element.")),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let (r, c) = (size(ctx, "row")?, size(ctx, "column")?);
            let v = m.get((r, c)).copied().ok_or_else(|| {
                refused(
                    "index-out-of-range",
                    format!("({r}, {c}) in a {} × {} matrix", m.nrows(), m.ncols()),
                )
            })?;
            ctx.set_output("value", v)
        }),
    );
    r.register_node(
        node(
            "std.matrix.part",
            "Part of a Matrix",
            "Consecutive rows and columns, sharing the memory of the matrix.",
        )
        .with_input(a_matrix())
        .with_input(
            input("row", "First Row", core_types::INT, "From 0.").with_default(Literal::Int(0)),
        )
        .with_input(count("rows", "Rows", "How many rows."))
        .with_input(
            input("column", "First Column", core_types::INT, "From 0.")
                .with_default(Literal::Int(0)),
        )
        .with_input(count("columns", "Columns", "How many columns."))
        .with_output(the_matrix("The part, a view.")),
        stateless(|ctx| {
            let t = elements(ctx.input_value("matrix")?)
                .map_err(NodeError::internal)?
                .clone();
            let (r, nr) = (size(ctx, "row")?, size(ctx, "rows")?);
            let (c, nc) = (size(ctx, "column")?, size(ctx, "columns")?);
            if nr == 0 || nc == 0 || r + nr > t.shape()[0] || c + nc > t.shape()[1] {
                return Err(refused(
                    "index-out-of-range",
                    format!("rows {r}+{nr}, columns {c}+{nc} of {:?}", t.shape()),
                ));
            }
            let part = t
                .slice(0, r as i64, (r + nr) as i64, 1)
                .and_then(|t| t.slice(1, c as i64, (c + nc) as i64, 1))
                .map_err(terr)?;
            ctx.set_output("matrix", wrap(part)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.from_homography",
            "Transform to Matrix",
            "The 3 × 3 matrix of a homography (or of an affine transform or a similarity) on \
             column vectors (x, y, 1), with its frames.",
        )
        .with_input(input(
            "transform",
            "Transform",
            HOMOGRAPHY,
            "The transform.",
        ))
        .with_output(the_matrix("3 × 3, normalised as a homography is."))
        .with_output(output(
            "from",
            "From",
            core_types::STRING,
            "The frame it maps from.",
        ))
        .with_output(output(
            "to",
            "To",
            core_types::STRING,
            "The frame it maps to.",
        )),
        stateless(|ctx| {
            let h = Homography::read(ctx.input_value("transform")?).map_err(NodeError::internal)?;
            ctx.set_output(
                "matrix",
                matrix_value(&DMatrix::from_row_slice(3, 3, &h.h))?,
            )?;
            ctx.set_output("from", h.from.as_str())?;
            ctx.set_output("to", h.to.as_str())
        }),
    );
    r.register_node(
        node(
            "std.matrix.to_homography",
            "Matrix to Homography",
            "Reads a 3 × 3 matrix as the homography between two named frames. Refuses a \
             singular matrix.",
        )
        .with_input(a_matrix())
        .with_input(input(
            "from",
            "From",
            core_types::STRING,
            "The frame it maps from.",
        ))
        .with_input(input(
            "to",
            "To",
            core_types::STRING,
            "The frame it maps to.",
        ))
        .with_output(output(
            "transform",
            "Homography",
            HOMOGRAPHY,
            "The homography.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            if m.shape() != (3, 3) {
                return Err(refused(
                    "matrix-shape-mismatch",
                    format!("a homography is 3 × 3, not {} × {}", m.nrows(), m.ncols()),
                ));
            }
            let from = ctx.input::<std::sync::Arc<str>>("from")?.to_string();
            let to = ctx.input::<std::sync::Arc<str>>("to")?.to_string();
            for name in [&from, &to] {
                crate::geometry::check_frame_name(name)
                    .map_err(|e| refused("invalid-frame-name", e))?;
            }
            let mut h = [0.0; 9];
            for (i, slot) in h.iter_mut().enumerate() {
                *slot = m[(i / 3, i % 3)];
            }
            let h = Homography { from, to, h };
            h.inverse()?;
            ctx.set_output("transform", h.value()?)
        }),
    );
}

fn arithmetic(r: &mut Registrar) {
    r.register_node(
        node(
            "std.matrix.transpose",
            "Transpose",
            "Rows become columns. A view: no element is copied.",
        )
        .with_input(a_matrix())
        .with_output(the_matrix("The transpose.")),
        stateless(|ctx| {
            let t = elements(ctx.input_value("matrix")?).map_err(NodeError::internal)?;
            let t = t.permute(&[1, 0]).map_err(terr)?;
            ctx.set_output("matrix", wrap(t)?)
        }),
    );
    for (id, name, text, sign) in [
        (
            "std.matrix.add",
            "Add Matrices",
            "A + B, element by element.",
            1.0,
        ),
        (
            "std.matrix.subtract",
            "Subtract Matrices",
            "A − B, element by element.",
            -1.0,
        ),
    ] {
        r.register_node(
            node(id, name, text)
                .with_input(input("a", "A", MATRIX, "The first matrix."))
                .with_input(input("b", "B", MATRIX, "A matrix of the same size."))
                .with_output(the_matrix("The result, f64.")),
            stateless(move |ctx| {
                let (a, b) = (matrix(ctx, "a")?, matrix(ctx, "b")?);
                if a.shape() != b.shape() {
                    return Err(shape_mismatch(&a, &b, "have the same size"));
                }
                ctx.set_output("matrix", matrix_value(&(a + b * sign))?)
            }),
        );
    }
    r.register_node(
        node(
            "std.matrix.scale",
            "Scale Matrix",
            "Every element multiplied by a number.",
        )
        .with_input(a_matrix())
        .with_input(input("factor", "Factor", core_types::FLOAT, "The number."))
        .with_output(the_matrix("The result, f64.")),
        stateless(|ctx| {
            let factor: f64 = ctx.input("factor")?;
            ctx.set_output("matrix", matrix_value(&(matrix(ctx, "matrix")? * factor))?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.multiply",
            "Multiply Matrices",
            "The matrix product A · B: A has as many columns as B has rows.",
        )
        .with_input(input("a", "A", MATRIX, "The left factor."))
        .with_input(input("b", "B", MATRIX, "The right factor."))
        .with_output(the_matrix("A · B, f64.")),
        stateless(|ctx| {
            let (a, b) = (matrix(ctx, "a")?, matrix(ctx, "b")?);
            if a.ncols() != b.nrows() {
                return Err(shape_mismatch(&a, &b, "have columns(A) = rows(B)"));
            }
            if a.nrows() * b.ncols() > MAX_ELEMENTS {
                return Err(refused("invalid-matrix", "the product is too large"));
            }
            ctx.set_output("matrix", matrix_value(&(a * b))?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.multiply_vector",
            "Matrix × Vector",
            "The product of a matrix and a column vector.",
        )
        .with_input(a_matrix())
        .with_input(input(
            "vector",
            "Vector",
            floats(),
            "As many numbers as columns.",
        ))
        .with_output(output("result", "Result", floats(), "One number per row.")),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let v = finite_numbers(ctx, "vector")?;
            if v.len() != m.ncols() {
                return Err(refused(
                    "matrix-shape-mismatch",
                    format!("{} numbers for {} columns", v.len(), m.ncols()),
                ));
            }
            let y = m * DVector::from_vec(v);
            ctx.set_output("result", number_list(y.iter().copied())?)
        }),
    );
}

fn properties(r: &mut Registrar) {
    r.register_node(
        node(
            "std.matrix.determinant",
            "Determinant",
            "The determinant of a square matrix: the factor by which it scales areas (2 × 2) \
             or volumes (3 × 3). A small value does not say the matrix is nearly singular; the \
             condition number does.",
        )
        .with_input(a_matrix())
        .with_output(output(
            "value",
            "Determinant",
            core_types::FLOAT,
            "The determinant.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            square(&m)?;
            let d = m.determinant();
            if !d.is_finite() {
                return Err(
                    NodeError::processing("the determinant overflows").with_code("non-finite")
                );
            }
            ctx.set_output("value", d)
        }),
    );
    r.register_node(
        node(
            "std.matrix.trace",
            "Trace",
            "The sum of the diagonal of a square matrix.",
        )
        .with_input(a_matrix())
        .with_output(output("value", "Trace", core_types::FLOAT, "The trace.")),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            square(&m)?;
            ctx.set_output("value", m.trace())
        }),
    );
    r.register_node(
        node(
            "std.matrix.norm",
            "Matrix Norm",
            "The size of a matrix in the chosen norm.",
        )
        .with_input(a_matrix())
        .with_input(
            input("norm", "Norm", NORM, "Which norm.")
                .with_default(Literal::String("frobenius".into())),
        )
        .with_output(output("value", "Norm", core_types::FLOAT, "The norm.")),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let v: f64 = match ctx.input_variant("norm")? {
                "spectral" => svd(&m)?.s.first().copied().unwrap_or(0.0),
                "one" => (0..m.ncols())
                    .map(|c| m.column(c).iter().map(|v| v.abs()).sum())
                    .fold(0.0, f64::max),
                "infinity" => (0..m.nrows())
                    .map(|r| m.row(r).iter().map(|v| v.abs()).sum())
                    .fold(0.0, f64::max),
                "maximum" => m.amax(),
                _ => m.norm(),
            };
            ctx.set_output("value", v)
        }),
    );
    r.register_node(
        node(
            "std.matrix.rank",
            "Rank and Condition",
            "How many independent rows a matrix has, and how strongly it amplifies relative \
             errors, from its singular values.",
        )
        .with_input(a_matrix())
        .with_input(tolerance_input())
        .with_output(output(
            "rank",
            "Rank",
            core_types::INT,
            "Singular values that are not zero.",
        ))
        .with_output(output(
            "condition",
            "Condition Number",
            Type::optional(core_types::FLOAT.into()),
            "Largest over smallest singular value; none for a rank-deficient matrix.",
        ))
        .with_output(output(
            "full_rank",
            "Full Rank",
            core_types::BOOL,
            "The rank is the smaller of rows and columns.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let s = svd(&m)?.s;
            let rank = rank_of(&m, &s, ctx.input("tolerance")?);
            let full = rank == m.nrows().min(m.ncols());
            ctx.set_output("rank", rank as i64)?;
            ctx.set_output("condition", optional_number(full.then(|| condition_of(&s))))?;
            ctx.set_output("full_rank", full)
        }),
    );
    r.register_node(
        node(
            "std.matrix.covariance",
            "Covariance Matrix",
            "The covariance of observations: one observation per row, one variable per column.",
        )
        .with_input(input(
            "observations",
            "Observations",
            MATRIX,
            "Rows are observations, columns are variables.",
        ))
        .with_input(estimator_input())
        .with_input(
            weights_input(
                "One weight per row, not negative; empty: all equal. The sample estimator then \
                 divides by V1 − V2 / V1 (V1, V2: sums of the weights and of their squares).",
            )
            .advanced(),
        )
        .with_output(output(
            "covariance",
            "Covariance",
            MATRIX,
            "Variables × variables.",
        ))
        .with_output(output(
            "correlation",
            "Correlation",
            Type::optional(MATRIX.into()),
            "The covariance scaled to a unit diagonal; none when a variable does not vary.",
        ))
        .with_output(output(
            "mean",
            "Mean",
            floats(),
            "The mean of every variable.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "observations")?;
            let sample = ctx.input_variant("estimator")? == "sample";
            let (c, mean) = covariance(&m, &numbers(ctx, "weights")?, sample)?;
            let deviations: Vec<f64> = (0..c.nrows()).map(|i| c[(i, i)].sqrt()).collect();
            let correlation = if deviations.iter().all(|d| *d > 0.0) {
                let k = DMatrix::from_fn(c.nrows(), c.ncols(), |i, j| {
                    if i == j {
                        1.0
                    } else {
                        (c[(i, j)] / (deviations[i] * deviations[j])).clamp(-1.0, 1.0)
                    }
                });
                Value::some(matrix_value(&k)?)
            } else {
                Value::none(MATRIX.into())
            };
            ctx.set_output("covariance", matrix_value(&c)?)?;
            ctx.set_output("correlation", correlation)?;
            ctx.set_output("mean", number_list(mean)?)
        }),
    );
}

fn solvers(r: &mut Registrar) {
    r.register_node(
        node(
            "std.matrix.inverse",
            "Inverse",
            "The inverse of a square matrix. To solve A · X = B use Solve, which is faster and \
             more accurate. Fails for a singular or ill-conditioned matrix.",
        )
        .with_input(a_matrix())
        .with_input(limit_input())
        .with_output(the_matrix("The inverse, f64.")),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let n = m.nrows();
            let (x, _) = solve_square(
                &m,
                &DMatrix::identity(n, n),
                ctx.input("maximum_condition")?,
            )?;
            ctx.set_output("matrix", matrix_value(&x)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.solve",
            "Solve",
            "X with A · X = B for a square A (LU with pivoting). Fails when A is singular or \
             ill-conditioned rather than returning numbers that mean nothing.",
        )
        .with_input(input("a", "A", MATRIX, "Square."))
        .with_input(input(
            "b",
            "B",
            MATRIX,
            "As many rows as A; one column per right-hand side.",
        ))
        .with_input(limit_input())
        .with_output(output("x", "X", MATRIX, "The solution."))
        .with_output(output(
            "condition",
            "Condition Number",
            core_types::FLOAT,
            "Of A: relative errors of B are amplified by up to this much.",
        )),
        stateless(|ctx| {
            let (x, condition) = solve_square(
                &matrix(ctx, "a")?,
                &matrix(ctx, "b")?,
                ctx.input("maximum_condition")?,
            )?;
            ctx.set_output("x", matrix_value(&x)?)?;
            ctx.set_output("condition", condition)
        }),
    );
    r.register_node(
        node(
            "std.matrix.least_squares",
            "Least Squares",
            "X minimising |A · X − B| for an overdetermined system, through the singular value \
             decomposition, optionally weighted.",
        )
        .with_input(input(
            "a",
            "A",
            MATRIX,
            "One equation per row, one unknown per column.",
        ))
        .with_input(input("b", "B", MATRIX, "As many rows as A."))
        .with_input(weights_input(
            "One per equation, not negative; empty: equal.",
        ))
        .with_input(tolerance_input())
        .with_input(
            input(
                "minimum_norm",
                "Allow Rank Deficiency",
                core_types::BOOL,
                "Return the solution of least norm when the solution is not unique, instead of \
                 failing.",
            )
            .with_default(Literal::Bool(false))
            .advanced(),
        )
        .with_output(output("x", "X", MATRIX, "The solution."))
        .with_output(output(
            "residuals",
            "Residuals",
            MATRIX,
            "B − A · X, not weighted.",
        ))
        .with_output(output(
            "rms",
            "RMS Residual",
            core_types::FLOAT,
            "Root mean square of all residuals (weighted).",
        ))
        .with_output(output(
            "rank",
            "Rank",
            core_types::INT,
            "The rank of A (weighted).",
        ))
        .with_output(output(
            "condition",
            "Condition Number",
            Type::optional(core_types::FLOAT.into()),
            "Of A (weighted); none when rank-deficient.",
        )),
        stateless(|ctx| {
            let (a, b) = (matrix(ctx, "a")?, matrix(ctx, "b")?);
            let weights = numbers(ctx, "weights")?;
            if a.nrows() != b.nrows() {
                return Err(shape_mismatch(&a, &b, "have as many rows"));
            }
            let (mut aw, mut bw) = (a.clone(), b.clone());
            let total = if weights.is_empty() {
                a.nrows() as f64
            } else {
                let total = check_weights(&weights, a.nrows())?;
                for (i, w) in weights.iter().enumerate() {
                    aw.row_mut(i).scale_mut(w.sqrt());
                    bw.row_mut(i).scale_mut(w.sqrt());
                }
                total
            };
            let fit = least_squares(
                &aw,
                &bw,
                ctx.input("tolerance")?,
                ctx.input("minimum_norm")?,
            )?;
            let weighted = &bw - &aw * &fit.x;
            let rms = (weighted.norm_squared() / (total * b.ncols() as f64)).sqrt();
            ctx.set_output("residuals", matrix_value(&(&b - &a * &fit.x))?)?;
            ctx.set_output("x", matrix_value(&fit.x)?)?;
            ctx.set_output("rms", rms)?;
            ctx.set_output("rank", fit.rank as i64)?;
            ctx.set_output("condition", optional_number(Some(fit.condition)))
        }),
    );
    r.register_node(
        node(
            "std.matrix.pseudoinverse",
            "Pseudoinverse",
            "The Moore–Penrose pseudoinverse. Defined for every matrix; singular values below \
             the tolerance are left out and reported by the rank.",
        )
        .with_input(a_matrix())
        .with_input(tolerance_input())
        .with_output(the_matrix("Columns × rows, f64."))
        .with_output(output(
            "rank",
            "Rank",
            core_types::INT,
            "The singular values used.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            let identity = DMatrix::identity(m.nrows(), m.nrows());
            let fit = least_squares(&m, &identity, ctx.input("tolerance")?, true)?;
            ctx.set_output("matrix", matrix_value(&fit.x)?)?;
            ctx.set_output("rank", fit.rank as i64)
        }),
    );
}

fn decompositions(r: &mut Registrar) {
    r.register_node(
        node(
            "std.matrix.svd",
            "Singular Value Decomposition",
            "A = U · diag(S) · Vᵀ with S descending. The largest component of each row of Vᵀ is \
             positive.",
        )
        .with_input(a_matrix())
        .with_output(output(
            "u",
            "U",
            MATRIX,
            "Left singular vectors in columns.",
        ))
        .with_output(output(
            "singular_values",
            "S",
            floats(),
            "Descending, not negative.",
        ))
        .with_output(output(
            "vt",
            "Vᵀ",
            MATRIX,
            "Right singular vectors in rows.",
        )),
        stateless(|ctx| {
            let d = svd(&matrix(ctx, "matrix")?)?;
            ctx.set_output("u", matrix_value(&d.u)?)?;
            ctx.set_output("vt", matrix_value(&d.vt)?)?;
            ctx.set_output("singular_values", number_list(d.s)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.eigen_symmetric",
            "Eigenvalues (Symmetric)",
            "Eigenvalues and orthonormal eigenvectors of a symmetric matrix such as a \
             covariance, descending. The largest component of each vector is positive.",
        )
        .with_input(a_matrix())
        .with_output(output("values", "Eigenvalues", floats(), "Descending."))
        .with_output(output(
            "vectors",
            "Eigenvectors",
            MATRIX,
            "In columns, in the same order.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            symmetric(&m)?;
            let e = SymmetricEigen::try_new(m.clone(), f64::EPSILON, 10_000)
                .ok_or_else(|| not_converged("the eigenvalue iteration"))?;
            let mut order: Vec<usize> = (0..e.eigenvalues.len()).collect();
            order.sort_by(|a, b| e.eigenvalues[*b].total_cmp(&e.eigenvalues[*a]));
            let mut vectors = DMatrix::zeros(m.nrows(), m.nrows());
            for (to, from) in order.iter().enumerate() {
                let v = e.eigenvectors.column(*from);
                vectors.set_column(to, &(v * sign_of(v.iter().copied())));
            }
            ctx.set_output(
                "values",
                number_list(order.iter().map(|i| e.eigenvalues[*i]))?,
            )?;
            ctx.set_output("vectors", matrix_value(&vectors)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.eigenvalues",
            "Eigenvalues (General)",
            "The eigenvalues of a square matrix, real and imaginary parts, by descending real \
             part, then imaginary part.",
        )
        .with_input(a_matrix())
        .with_output(output(
            "real",
            "Real Parts",
            floats(),
            "One per eigenvalue.",
        ))
        .with_output(output(
            "imaginary",
            "Imaginary Parts",
            floats(),
            "0 for a real one.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            square(&m)?;
            let schur = nalgebra::Schur::try_new(m, f64::EPSILON, 10_000)
                .ok_or_else(|| not_converged("the eigenvalue iteration"))?;
            let mut values: Vec<(f64, f64)> = schur
                .complex_eigenvalues()
                .iter()
                .map(|z| (z.re, z.im))
                .collect();
            values.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));
            ctx.set_output("real", number_list(values.iter().map(|v| v.0))?)?;
            ctx.set_output("imaginary", number_list(values.iter().map(|v| v.1))?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.qr",
            "QR Decomposition",
            "A = Q · R with orthonormal columns in Q and an upper triangular R whose diagonal \
             is not negative.",
        )
        .with_input(a_matrix())
        .with_output(output("q", "Q", MATRIX, "Orthonormal columns."))
        .with_output(output("r", "R", MATRIX, "Upper triangular.")),
        stateless(|ctx| {
            let (mut q, mut upper) = matrix(ctx, "matrix")?.qr().unpack();
            for i in 0..upper.nrows() {
                if upper[(i, i)] < 0.0 {
                    upper.row_mut(i).neg_mut();
                    q.column_mut(i).neg_mut();
                }
            }
            ctx.set_output("q", matrix_value(&q)?)?;
            ctx.set_output("r", matrix_value(&upper)?)
        }),
    );
    r.register_node(
        node(
            "std.matrix.cholesky",
            "Cholesky Decomposition",
            "A = L · Lᵀ for a symmetric positive definite matrix (a covariance of full rank). \
             Fails for any other matrix.",
        )
        .with_input(a_matrix())
        .with_output(output(
            "l",
            "L",
            MATRIX,
            "Lower triangular, positive diagonal.",
        )),
        stateless(|ctx| {
            let m = matrix(ctx, "matrix")?;
            symmetric(&m)?;
            let l = m.cholesky().ok_or_else(|| {
                refused(
                    "not-positive-definite",
                    "the matrix is not positive definite",
                )
            })?;
            ctx.set_output("l", matrix_value(&l.l())?)
        }),
    );
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    for definition in types() {
        r.register_type(definition);
    }
    r.register_invariant(
        MATRIX,
        "Two dimensions, at least 1 × 1, at most 16 777 216 finite f32 or f64 elements.",
        check,
    );
    construction(r);
    arithmetic(r);
    properties(r);
    solvers(r);
    decompositions(r);
    crate::statistics::register(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{output as out, run_node};

    fn m(rows: usize, columns: usize, values: &[f64]) -> Value {
        matrix_value(&DMatrix::from_row_slice(rows, columns, values)).unwrap()
    }
    fn list(values: &[f64]) -> Value {
        number_list(values.iter().copied()).unwrap()
    }
    fn floats_of(v: &Value) -> Vec<f64> {
        match v {
            Value::List(l) => l
                .items()
                .iter()
                .map(|v| match v {
                    Value::Float(f) => *f,
                    other => panic!("{other:?}"),
                })
                .collect(),
            v => read_matrix(v)
                .unwrap()
                .transpose()
                .iter()
                .copied()
                .collect(),
        }
    }
    fn number(v: &Value) -> f64 {
        match v {
            Value::Float(f) => *f,
            Value::Optional(o) => number(o.value().unwrap()),
            other => panic!("{other:?}"),
        }
    }
    #[track_caller]
    fn close(a: &[f64], b: &[f64], eps: f64) {
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() <= eps, "{a:?} is not {b:?}");
        }
    }
    fn code(node: &'static str, inputs: &[(&'static str, Value)]) -> String {
        run_node(node, inputs).unwrap_err().code.unwrap_or_default()
    }

    // Reference values below were worked out by hand or come from exact
    // rational arithmetic (the Hilbert matrix), not from this code.

    #[test]
    fn products_transposes_and_parts_are_those_of_the_matrix() {
        let a = m(2, 3, &[1., 2., 3., 4., 5., 6.]);
        let t = run_node("std.matrix.transpose", &[("matrix", a.clone())]).unwrap();
        let t = out(&t, "matrix");
        assert_eq!(floats_of(&t), [1., 4., 2., 5., 3., 6.]);
        assert!(
            elements(&t)
                .unwrap()
                .shares_buffer_with(elements(&a).unwrap()),
            "a transpose is a view"
        );
        let p = run_node("std.matrix.multiply", &[("a", a.clone()), ("b", t)]).unwrap();
        assert_eq!(floats_of(&out(&p, "matrix")), [14., 32., 32., 77.]);
        let v = run_node(
            "std.matrix.multiply_vector",
            &[("matrix", a.clone()), ("vector", list(&[1., 0., -1.]))],
        )
        .unwrap();
        assert_eq!(floats_of(&out(&v, "result")), [-2., -2.]);
        let part = run_node(
            "std.matrix.part",
            &[
                ("matrix", a.clone()),
                ("row", Value::Int(1)),
                ("rows", Value::Int(1)),
                ("column", Value::Int(1)),
                ("columns", Value::Int(2)),
            ],
        )
        .unwrap();
        assert_eq!(floats_of(&out(&part, "matrix")), [5., 6.]);
        assert_eq!(
            code("std.matrix.multiply", &[("a", a.clone()), ("b", a.clone())]),
            "matrix-shape-mismatch"
        );
        let tensor = run_node(
            "std.matrix.to_tensor",
            &[
                ("matrix", a),
                (
                    "order",
                    Value::enumeration(ORDER, VariantId::from_static("column_major")),
                ),
            ],
        )
        .unwrap();
        let Value::Tensor(tensor) = out(&tensor, "tensor") else {
            panic!()
        };
        assert_eq!(tensor.shape(), [3, 2]);
        let data: Vec<f64> = tensor
            .head(6)
            .unwrap()
            .into_iter()
            .map(|e| e.as_f64())
            .collect();
        assert_eq!(data, [1., 4., 2., 5., 3., 6.]);
    }

    #[test]
    fn the_inverse_of_the_hilbert_matrix_is_the_known_integer_matrix() {
        let h: Vec<f64> = (0..16)
            .map(|i| 1.0 / f64::from(i / 4 + i % 4 + 1))
            .collect();
        let inverse = [
            16., -120., 240., -140., -120., 1200., -2700., 1680., 240., -2700., 6480., -4200.,
            -140., 1680., -4200., 2800.,
        ];
        let o = run_node("std.matrix.inverse", &[("matrix", m(4, 4, &h))]).unwrap();
        close(&floats_of(&out(&o, "matrix")), &inverse, 1e-8);
        let d = run_node("std.matrix.determinant", &[("matrix", m(4, 4, &h))]).unwrap();
        close(&[number(&out(&d, "value"))], &[1.0 / 6_048_000.0], 1e-18);
        // Its condition number in the spectral norm is 15513.7387…
        let c = run_node("std.matrix.rank", &[("matrix", m(4, 4, &h))]).unwrap();
        close(
            &[number(&out(&c, "condition"))],
            &[15_513.738_738_929],
            1e-5,
        );
    }

    #[test]
    fn systems_without_a_meaningful_solution_are_refused() {
        let singular = m(2, 2, &[1., 2., 2., 4.]);
        let b = m(2, 1, &[1., 1.]);
        let ab = |a: &Value| [("a", a.clone()), ("b", b.clone())];
        assert_eq!(code("std.matrix.solve", &ab(&singular)), "singular-matrix");
        assert_eq!(
            code("std.matrix.inverse", &[("matrix", singular.clone())]),
            "singular-matrix"
        );
        assert_eq!(
            code("std.matrix.least_squares", &ab(&singular)),
            "rank-deficient"
        );
        let ill = m(2, 2, &[1., 1., 1., 1.0 + 1e-13]);
        assert_eq!(code("std.matrix.solve", &ab(&ill)), "ill-conditioned");
        for (node, values, expected) in [
            (
                "std.matrix.cholesky",
                [1., 2., 2., 1.],
                "not-positive-definite",
            ),
            (
                "std.matrix.eigen_symmetric",
                [1., 2., 0., 1.],
                "not-symmetric",
            ),
        ] {
            assert_eq!(code(node, &[("matrix", m(2, 2, &values))]), expected);
        }
        assert_eq!(
            code("std.matrix.determinant", &[("matrix", m(1, 2, &[1., 2.]))]),
            "matrix-not-square"
        );
        assert_eq!(
            code(
                "std.matrix.from_values",
                &[
                    ("rows", Value::Int(1)),
                    ("columns", Value::Int(2)),
                    ("values", list(&[1.0, f64::NAN])),
                ],
            ),
            "non-finite"
        );
    }

    #[test]
    fn a_weighted_line_fit_has_the_textbook_solution() {
        // y = 1 + 2x through (0, 1), (1, 3), (2, 5) and an outlier of weight 0.
        let a = m(4, 2, &[1., 0., 1., 1., 1., 2., 1., 3.]);
        let b = m(4, 1, &[1., 3., 5., 100.]);
        let weighted = |w: &[f64]| [("a", a.clone()), ("b", b.clone()), ("weights", list(w))];
        let o = run_node("std.matrix.least_squares", &weighted(&[1., 1., 1., 0.])).unwrap();
        close(&floats_of(&out(&o, "x")), &[1., 2.], 1e-12);
        close(&floats_of(&out(&o, "residuals")), &[0., 0., 0., 93.], 1e-10);
        assert_eq!(
            code("std.matrix.least_squares", &weighted(&[1., 1., 1., -1.])),
            "invalid-weights"
        );
        // The regression line of (1, 1), (2, 2), (3, 2) is 2/3 + x/2.
        let o = run_node(
            "std.matrix.least_squares",
            &[
                ("a", m(3, 2, &[1., 1., 1., 2., 1., 3.])),
                ("b", m(3, 1, &[1., 2., 2.])),
            ],
        )
        .unwrap();
        close(&floats_of(&out(&o, "x")), &[2. / 3., 0.5], 1e-12);
    }

    #[test]
    fn decompositions_rebuild_the_matrix_and_have_fixed_signs() {
        let a = DMatrix::from_row_slice(3, 2, &[2., 0., 1., -3., 4., 1.]);
        let v = matrix_value(&a).unwrap();
        let get = |o: &[(PortId, Value)], port: &str| read_matrix(&out(o, port)).unwrap();
        let o = run_node("std.matrix.svd", &[("matrix", v.clone())]).unwrap();
        let s = floats_of(&out(&o, "singular_values"));
        assert!(s[0] >= s[1]);
        let back = get(&o, "u") * DMatrix::from_diagonal(&DVector::from_vec(s)) * get(&o, "vt");
        assert!((back - &a).amax() < 1e-12);
        let o = run_node("std.matrix.qr", &[("matrix", v)]).unwrap();
        let (q, r) = (get(&o, "q"), get(&o, "r"));
        assert!((&q * &r - &a).amax() < 1e-12 && r[(0, 0)] > 0.0 && r[(1, 1)] > 0.0);
        // [[2, 1], [1, 2]] has eigenvalues 3 and 1, first vector (1, 1) / √2.
        let two = [("matrix", m(2, 2, &[2., 1., 1., 2.]))];
        let o = run_node("std.matrix.eigen_symmetric", &two).unwrap();
        close(&floats_of(&out(&o, "values")), &[3., 1.], 1e-12);
        let vectors = floats_of(&out(&o, "vectors"));
        close(&[vectors[0], vectors[2]], &[0.5f64.sqrt(); 2], 1e-12);
        // A rotation by 90° has eigenvalues ±i.
        let turn = [("matrix", m(2, 2, &[0., -1., 1., 0.]))];
        let o = run_node("std.matrix.eigenvalues", &turn).unwrap();
        close(&floats_of(&out(&o, "real")), &[0., 0.], 1e-12);
        close(&floats_of(&out(&o, "imaginary")), &[1., -1.], 1e-12);
        let o = run_node(
            "std.matrix.cholesky",
            &[("matrix", m(2, 2, &[4., 2., 2., 5.]))],
        )
        .unwrap();
        close(&floats_of(&out(&o, "l")), &[2., 0., 1., 2.], 1e-12);
    }

    #[test]
    fn covariance_distinguishes_sample_from_population() {
        let x = m(3, 2, &[1., 2., 2., 4., 3., 9.]);
        let o = run_node("std.matrix.covariance", &[("observations", x.clone())]).unwrap();
        close(
            &floats_of(&out(&o, "covariance")),
            &[1., 3.5, 3.5, 13.],
            1e-12,
        );
        close(&floats_of(&out(&o, "mean")), &[2., 5.], 1e-12);
        let population = Value::enumeration(ESTIMATOR, VariantId::from_static("population"));
        let o = run_node(
            "std.matrix.covariance",
            &[("observations", x), ("estimator", population)],
        )
        .unwrap();
        close(
            &floats_of(&out(&o, "covariance")),
            &[2. / 3., 7. / 3., 7. / 3., 26. / 3.],
            1e-12,
        );
        assert_eq!(
            code(
                "std.matrix.covariance",
                &[("observations", m(1, 2, &[1., 2.]))]
            ),
            "too-few-observations"
        );
    }

    #[test]
    fn the_pseudoinverse_of_a_rank_one_matrix_is_the_known_one() {
        // A = [1 2]ᵀ · [1 2], so A⁺ = A / 25.
        let o = run_node(
            "std.matrix.pseudoinverse",
            &[("matrix", m(2, 2, &[1., 2., 2., 4.]))],
        )
        .unwrap();
        close(
            &floats_of(&out(&o, "matrix")),
            &[0.04, 0.08, 0.08, 0.16],
            1e-12,
        );
        assert!(matches!(out(&o, "rank"), Value::Int(1)));
    }

    #[test]
    fn a_homography_goes_to_a_matrix_and_back() {
        let h = Homography {
            from: "image".into(),
            to: "plane".into(),
            h: [2., 0., 1., 0., 3., 2., 0.1, 0., 1.],
        };
        let o = run_node(
            "std.matrix.from_homography",
            &[("transform", h.value().unwrap())],
        )
        .unwrap();
        let back = run_node(
            "std.matrix.to_homography",
            &[
                ("matrix", out(&o, "matrix")),
                ("from", out(&o, "from")),
                ("to", out(&o, "to")),
            ],
        )
        .unwrap();
        assert_eq!(Homography::read(&out(&back, "transform")).unwrap(), h);
        assert_eq!(
            code(
                "std.matrix.to_homography",
                &[
                    ("matrix", m(3, 3, &[1., 2., 3., 2., 4., 6., 0., 0., 1.])),
                    ("from", Value::from("a")),
                    ("to", Value::from("b")),
                ],
            ),
            "degenerate-transform"
        );
    }
}
