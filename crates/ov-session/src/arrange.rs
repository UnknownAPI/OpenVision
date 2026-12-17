//! Places for all nodes of a graph, so that everything is read from left to
//! right: what a node reads stands before it, and connections cross as little
//! as a few passes can bring about.
//!
//! It only proposes: the places are applied like a movement by hand, as one
//! step that is undone as one.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{NodeId, SubgraphId};
use serde::{Deserialize, Serialize};

use crate::edit::Position;
use crate::layout::sources;
use crate::session::Session;

/// How large a node is drawn.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// Between two columns, where the connections run.
const ACROSS: f64 = 96.0;
/// Between two nodes of a column.
const DOWN: f64 = 32.0;
const USUAL: Size = Size { w: 224.0, h: 120.0 };
const PASSES: usize = 6;

impl Session {
    /// Where the nodes of a graph would stand in order. `sizes` are those the
    /// nodes are drawn in, as far as they are known. The graph stays where its
    /// upper left corner is.
    pub fn arrangement(
        &self,
        subgraph: Option<&SubgraphId>,
        sizes: &BTreeMap<NodeId, Size>,
    ) -> BTreeMap<NodeId, Position> {
        let Some(graph) = self.workflow().graph_of(subgraph) else {
            return BTreeMap::new();
        };
        let placed = self.layout().nodes_of(subgraph);
        let reads = sources(graph);
        let size = |id: &NodeId| sizes.get(id).copied().unwrap_or(USUAL);
        let now = |id: &NodeId| placed.and_then(|nodes| nodes.get(id));
        let mut columns = columns(&reads);
        // Nodes keep the order they have from top to bottom where nothing
        // speaks against it, so that the graph is recognised afterwards.
        for column in &mut columns {
            column.sort_by_key(|id| (now(id).map_or(i32::MAX, |at| at.y), (*id).clone()));
        }
        untangle(&mut columns, &reads);

        let left = placed
            .into_iter()
            .flat_map(|n| n.values())
            .map(|at| at.x)
            .min();
        let top = placed
            .into_iter()
            .flat_map(|n| n.values())
            .map(|at| at.y)
            .min();
        let mut x = f64::from(left.unwrap_or(0));
        let mut found: BTreeMap<NodeId, (f64, f64)> = BTreeMap::new();
        for column in &columns {
            // Each node beside the middle of what it reads, as far as the others leave room.
            let mut next = f64::NEG_INFINITY;
            let mut tops = Vec::with_capacity(column.len());
            let mut away = 0.0;
            for id in column {
                let high = size(id).h;
                let middles: Vec<f64> = (reads.get(id).into_iter().flatten())
                    .filter_map(|source| Some(found.get(source)?.1 + size(source).h / 2.0))
                    .collect();
                let wish = match mean(&middles) {
                    Some(middle) => middle - high / 2.0,
                    None if next.is_finite() => next,
                    None => 0.0,
                };
                let y = wish.max(next);
                away += y - wish;
                tops.push(y);
                next = y + high + DOWN;
            }
            // A column that had to grow downwards grows to both sides instead.
            let up = if column.is_empty() {
                0.0
            } else {
                away / count(column.len())
            };
            for (id, y) in column.iter().zip(tops) {
                found.insert((*id).clone(), (x, y - up));
            }
            x += column.iter().map(|id| size(id).w).fold(0.0, f64::max) + ACROSS;
        }
        let highest = found
            .values()
            .map(|(_, y)| *y)
            .fold(f64::INFINITY, f64::min);
        let shift = f64::from(top.unwrap_or(0)) - if highest.is_finite() { highest } else { 0.0 };
        found
            .into_iter()
            .map(|(id, (x, y))| (id, Position { x, y: y + shift }))
            .collect()
    }
}

#[expect(clippy::cast_precision_loss, reason = "a number of nodes")]
const fn count(n: usize) -> f64 {
    n as f64
}

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / count(values.len()))
}

/// The nodes by the longest way that leads to them; what reads nothing stands
/// right before the first that reads it. A cycle, which no valid workflow has,
/// is cut where it is met again.
fn columns<'a>(reads: &BTreeMap<&'a NodeId, BTreeSet<NodeId>>) -> Vec<Vec<&'a NodeId>> {
    let mut depth: BTreeMap<&NodeId, usize> = reads.keys().map(|id| (*id, 0)).collect();
    for _ in 0..reads.len() {
        let mut changed = false;
        for (id, sources) in reads {
            let before = sources
                .iter()
                .filter(|s| s != id)
                .filter_map(|s| depth.get(s).copied());
            let Some(wanted) = before.max().map(|d| (d + 1).min(reads.len())) else {
                continue;
            };
            if depth.get(id).is_some_and(|d| *d < wanted) {
                depth.insert(*id, wanted);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (id, sources) in reads {
        if sources.iter().any(|s| reads.contains_key(s)) {
            continue;
        }
        let readers = reads.iter().filter(|(_, sources)| sources.contains(*id));
        if let Some(first) = readers
            .filter_map(|(reader, _)| depth.get(reader))
            .min()
            .copied()
        {
            depth.insert(*id, first.saturating_sub(1));
        }
    }
    let mut columns: BTreeMap<usize, Vec<&NodeId>> = BTreeMap::new();
    for (id, at) in depth {
        columns.entry(at).or_default().push(id);
    }
    columns.into_values().collect()
}

/// Orders each column by where its neighbours stand, forwards and backwards.
fn untangle(columns: &mut [Vec<&NodeId>], reads: &BTreeMap<&NodeId, BTreeSet<NodeId>>) {
    let mut readers: BTreeMap<&NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for (reader, sources) in reads {
        for source in sources {
            readers.entry(source).or_default().insert((*reader).clone());
        }
    }
    for pass in 0..PASSES {
        let forwards = pass % 2 == 0;
        let beside = if forwards { reads } else { &readers };
        let ranks = |columns: &[Vec<&NodeId>]| -> BTreeMap<NodeId, f64> {
            let all = columns.iter().flat_map(|column| {
                // Where in its column, 0 to 1: columns are not equally long.
                let long = count(column.len());
                (column.iter().enumerate())
                    .map(move |(i, id)| ((*id).clone(), (count(i) + 0.5) / long))
            });
            all.collect()
        };
        for step in 0..columns.len() {
            let at = if forwards {
                step
            } else {
                columns.len() - 1 - step
            };
            let rank = ranks(columns);
            let wish = |id: &NodeId| {
                let found: Vec<f64> = (beside.get(id).into_iter().flatten())
                    .filter_map(|other| rank.get(other).copied())
                    .collect();
                mean(&found)
                    .or_else(|| rank.get(id).copied())
                    .unwrap_or(0.5)
            };
            if let Some(column) = columns.get_mut(at) {
                let mut wished: Vec<(f64, &NodeId)> =
                    column.iter().map(|id| (wish(id), *id)).collect();
                wished.sort_by(|a, b| a.0.total_cmp(&b.0));
                *column = wished.into_iter().map(|(_, id)| id).collect();
            }
        }
    }
}
