//! Approximate nearest-neighbour matching of descriptors with OpenCV's
//! FLANN (M6-F, ADR 0040): randomised KD-trees for float descriptors (L2)
//! and locality-sensitive hashing for binary ones (Hamming).
//!
//! Inputs and results are the standard `std.descriptors` and
//! `std.feature_match`, read and built by field name: this extension
//! depends on `ov-core` only. The index is built per run from the train
//! descriptors with OpenCV's random generator seeded from Seed, so a run
//! repeats exactly; the matches are approximate, unlike
//! `std.features.match`.

use opencv::core::{self, DMatch, Mat, Ptr, Vector};
use opencv::features2d::{self, FlannBasedMatcher};
use opencv::flann::{KDTreeIndexParams, LshIndexParams, SearchParams};
use opencv::prelude::*;
use ov_core::{
    ExecContext, FieldId, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeId, Value, core_types, stateless,
};

use crate::adapter::int_param;
use crate::interop::{lend, opencv_error};

const CATEGORY: &str = "OpenCV/Features";
const DESCRIPTORS: TypeId = TypeId::from_static("std.descriptors");
const FEATURE_MATCH: TypeId = TypeId::from_static("std.feature_match");

fn invalid(code: &'static str, message: String) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("descriptors without `{name}`")))
}

/// What a descriptor set is: two sets can be matched only when these agree.
#[derive(Debug, PartialEq)]
struct Meaning {
    algorithm: String,
    binary: bool,
    metric: String,
    dimension: i64,
}

/// Reads a `std.descriptors` value: its meaning and its matrix as a `Mat`
/// (CV_8U rows of packed bits, or CV_32F rows), None when empty.
fn read(value: &Value, what: &str) -> Result<(Meaning, Option<Mat>), NodeError> {
    let text = |v: &Value| match v {
        Value::String(s) => Ok(s.to_string()),
        Value::Enum(e) => Ok(e.variant().as_str().to_owned()),
        _ => Err(NodeError::internal(
            "descriptors with a field of the wrong type",
        )),
    };
    let int = |v: &Value| match v {
        Value::Int(i) => Ok(*i),
        _ => Err(NodeError::internal(
            "descriptors with a field of the wrong type",
        )),
    };
    let meaning = Meaning {
        algorithm: text(field(value, "algorithm")?)?,
        binary: text(field(value, "element")?)? == "binary",
        metric: text(field(value, "metric")?)?,
        dimension: int(field(value, "dimension")?)?,
    };
    let count = int(field(value, "count")?)?;
    let matrix = match field(value, "matrix")? {
        Value::Optional(o) => o.value().cloned(),
        other => Some(other.clone()),
    };
    let mat = match (matrix, count) {
        (None, 0) => None,
        (Some(Value::Image(image)), n) if n > 0 => {
            let expected = if meaning.binary {
                PixelFormat::Gray8
            } else {
                PixelFormat::Gray32F
            };
            if image.format() != expected || i64::from(image.height()) != n {
                return Err(invalid(
                    "invalid-descriptors",
                    format!(
                        "{what}: {n} descriptors need a {expected} matrix of {n} rows, not a {} \
                         matrix of {} rows",
                        image.format(),
                        image.height()
                    ),
                ));
            }
            Some(lend(&image, |m, _| m.try_clone().map_err(opencv_error))?)
        }
        _ => {
            return Err(invalid(
                "invalid-descriptors",
                format!("{what}: the count ({count}) does not agree with the matrix"),
            ));
        }
    };
    Ok((meaning, mat))
}

fn match_value(query: i32, train: i32, rank: usize, distance: f64, ratio: f64) -> Value {
    let f = |id: &'static str, v: Value| (FieldId::from_static(id), v);
    Value::structure(
        FEATURE_MATCH,
        vec![
            f("query_index", Value::Int(i64::from(query))),
            f("train_index", Value::Int(i64::from(train))),
            f("rank", Value::Int(rank as i64)),
            f("distance", Value::Float(distance)),
            f("ratio", Value::Float(ratio)),
        ],
    )
}

fn flann_match(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "FLANN Match";
    let (query_meaning, query) = read(ctx.input_value("query")?, "Query")?;
    let (train_meaning, train) = read(ctx.input_value("train")?, "Train")?;
    if query_meaning != train_meaning {
        return Err(invalid(
            "incompatible-descriptors",
            format!(
                "{node}: the query descriptors ({query_meaning:?}) and the train descriptors \
                 ({train_meaning:?}) are not comparable"
            ),
        ));
    }
    let binary = query_meaning.binary;
    if !binary && query_meaning.metric != "l2" {
        return Err(invalid(
            "unsupported-metric",
            format!(
                "{node}: FLANN's KD-trees compare float descriptors in L2, not {}; use \
                 Match Features (std.features.match) for this metric",
                query_meaning.metric
            ),
        ));
    }
    let k = int_param(ctx, "k", "K", Some(1.0), Some(16.0))?;
    let ratio: f64 = ctx.input("ratio")?;
    let checks = int_param(ctx, "checks", "Checks", Some(1.0), Some(100_000.0))?;
    let trees = int_param(ctx, "trees", "Trees", Some(1.0), Some(64.0))?;
    let tables = int_param(ctx, "tables", "Hash Tables", Some(1.0), Some(64.0))?;
    let key_size = int_param(ctx, "key_size", "Key Size", Some(1.0), Some(32.0))?;
    let seed = int_param(ctx, "seed", "Seed", Some(0.0), Some(f64::from(i32::MAX)))?;
    let (Some(query), Some(train)) = (query, train) else {
        ctx.set_output(
            "matches",
            Value::list(FEATURE_MATCH.into(), Vec::new())
                .map_err(|e| NodeError::internal(e.to_string()))?,
        )?;
        return ctx.set_output("count", Value::Int(0));
    };
    if ctx.is_cancelled() {
        return Err(NodeError::cancelled());
    }
    let index: Ptr<opencv::flann::IndexParams> = if binary {
        Ptr::new(LshIndexParams::new(tables, key_size, 1).map_err(opencv_error)?).into()
    } else {
        Ptr::new(KDTreeIndexParams::new(trees).map_err(opencv_error)?).into()
    };
    let search = Ptr::new(SearchParams::new(checks, 0.0, true, false).map_err(opencv_error)?);
    let matcher = FlannBasedMatcher::new(&index, &search).map_err(opencv_error)?;
    core::set_rng_seed(seed).map_err(opencv_error)?;
    let mut found: Vector<Vector<DMatch>> = Vector::new();
    features2d::DescriptorMatcherTraitConst::knn_train_match(
        &matcher,
        &query,
        &train,
        &mut found,
        k,
        &Mat::default(),
        false,
    )
    .map_err(opencv_error)?;
    let mut values = Vec::new();
    let mut count = 0;
    for (q, nearest) in found.iter().enumerate() {
        let mut nearest: Vec<DMatch> = nearest.iter().collect();
        // Nearest first, ties to the lower train index.
        nearest.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.train_idx.cmp(&b.train_idx))
        });
        let Some(first) = nearest.first() else {
            continue;
        };
        let d1 = f64::from(first.distance);
        let ratio_of = match nearest.get(1) {
            Some(second) if second.distance > 0.0 => d1 / f64::from(second.distance),
            Some(_) => 1.0,
            None => 0.0,
        };
        if ratio < 1.0 && nearest.len() > 1 && ratio_of >= ratio {
            continue;
        }
        count += 1;
        for (rank, m) in nearest.iter().enumerate() {
            values.push(match_value(
                q as i32,
                m.train_idx,
                rank,
                f64::from(m.distance),
                if rank == 0 { ratio_of } else { 1.0 },
            ));
        }
    }
    ctx.set_output(
        "matches",
        Value::list(FEATURE_MATCH.into(), values)
            .map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("count", Value::Int(count))
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn int_in(id: &'static str, name: &str, default: i64, lo: f64, hi: f64) -> InputDefinition {
    input(id, name, core_types::INT)
        .with_default(Literal::Int(default))
        .with_range(Some(lo), Some(hi))
}

pub fn register(r: &mut Registrar) {
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("opencv.flann.match"), "FLANN Match")
            .with_description(
                "Approximate nearest-neighbour matching of Query descriptors against Train \
                 descriptors (OpenCV `cv::FlannBasedMatcher`): randomised KD-trees (Trees) for \
                 float descriptors in L2, locality-sensitive hashing (Hash Tables, Key Size) \
                 for binary descriptors in Hamming. Keeps up to K nearest candidates per query; \
                 Ratio below 1 applies Lowe's test (needs K of 2 or more). Faster than Match \
                 Features (std.features.match) for large sets, but a match can be missed or \
                 not the true nearest; Checks trades speed for accuracy. The index is built \
                 each run with OpenCV's random generator seeded from Seed, so a run repeats \
                 exactly. Descriptors of a different algorithm, element, dimension or metric \
                 are refused (`incompatible-descriptors`), float metrics other than L2 too \
                 (`unsupported-metric`). Distances are in the descriptors' metric.",
            )
            .with_category(CATEGORY)
            .with_input(input("query", "Query", DESCRIPTORS))
            .with_input(input("train", "Train", DESCRIPTORS))
            .with_input(int_in("k", "K", 2, 1.0, 16.0))
            .with_input(
                input("ratio", "Ratio", core_types::FLOAT)
                    .with_default(Literal::Float(0.8))
                    .with_description("Lowe's ratio; 1 or more turns the test off."),
            )
            .with_input(
                int_in("checks", "Checks", 64, 1.0, 100_000.0)
                    .with_description("Leaves visited per search; more is slower and more exact.")
                    .advanced(),
            )
            .with_input(int_in("trees", "Trees", 4, 1.0, 64.0).advanced())
            .with_input(int_in("tables", "Hash Tables", 6, 1.0, 64.0).advanced())
            .with_input(int_in("key_size", "Key Size", 12, 1.0, 32.0).advanced())
            .with_input(int_in("seed", "Seed", 0, 0.0, f64::from(i32::MAX)).advanced())
            .with_output(OutputDefinition::new(
                PortId::from_static("matches"),
                "Matches",
                Type::list(FEATURE_MATCH.into()),
            ))
            .with_output(
                OutputDefinition::new(PortId::from_static("count"), "Count", core_types::INT)
                    .with_description("Query descriptors with a match."),
            ),
        stateless(flann_match),
    );
}
