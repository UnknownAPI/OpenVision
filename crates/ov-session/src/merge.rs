//! Three versions of one workflow: what both sides began from, ours and
//! theirs. What only one side changed goes together; what both changed, or
//! what one needs and the other took away, is a person's decision. Nothing is
//! written here, and a result that cannot run is refused.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{Registry, Severity};
use ov_engine::{Workflow, compile};
use serde::{Deserialize, Serialize};

use crate::compare::{Change, ChangeKind, ChangedPart, DocumentChange, document_changes};
use crate::layout::Layout;
use crate::{Session, SessionError};

/// Says which difference is meant: where it is, not what it is.
type Place = (Option<String>, u8, String, Option<String>);

fn place(c: &Change) -> Place {
    let part = match c.part {
        // Whatever an input has, it is one thing.
        ChangedPart::Connection
        | ChangedPart::Parameter
        | ChangedPart::Expression
        | ChangedPart::Resource => 0,
        ChangedPart::Node => 1,
        ChangedPart::Operation | ChangedPart::NodeType => 2,
        ChangedPart::Order => 3,
        ChangedPart::Variable => 4,
        ChangedPart::Input => 5,
        ChangedPart::Output => 6,
        ChangedPart::Function => 7,
        ChangedPart::Description => 8,
        ChangedPart::Arrangement => 9,
    };
    let function = c.function.as_ref().map(ToString::to_string);
    let port = c.port.as_ref().map(ToString::to_string);
    (function, part, c.id.clone(), port)
}

/// Who has changed something.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
    Ours,
    Theirs,
}

/// Something both sides have a say in.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MergeConflict {
    /// For the decision ([`resolve`]).
    pub id: String,
    /// Why it cannot be decided by itself, in words.
    pub why: String,
    /// What the other side changed.
    pub theirs: Change,
    /// What this side changed where the other wants its change.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ours: Option<Change>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MergeView {
    /// What only this side changed: it stays.
    pub ours: Vec<Change>,
    /// What only the other side changed: it comes.
    pub theirs: Vec<Change>,
    /// What both changed in the same way.
    pub both: Vec<Change>,
    pub conflicts: Vec<MergeConflict>,
}

/// The three versions, each with its layout.
pub struct Sides<'a> {
    pub base: (&'a Workflow, &'a Layout),
    pub ours: (&'a Workflow, &'a Layout),
    pub theirs: (&'a Workflow, &'a Layout),
}

/// Nodes a change needs: those its value comes from or that it waits for.
fn needs(c: &Change) -> BTreeSet<String> {
    fn nodes(value: &serde_json::Value, into: &mut BTreeSet<String>) {
        use serde_json::Value::{Array, Object};
        match value {
            Object(fields) => {
                if let Some(node) = fields.get("node").and_then(|n| n.as_str()) {
                    into.insert(node.to_owned());
                }
                fields.values().for_each(|v| nodes(v, into));
            }
            Array(all) => all.iter().for_each(|v| nodes(v, into)),
            _ => {}
        }
    }
    let mut all = BTreeSet::new();
    if let Some(after) = &c.after {
        nodes(after, &mut all);
        if c.part == ChangedPart::Order {
            let names = after.as_array().into_iter().flatten();
            all.extend(names.filter_map(|n| n.as_str()).map(str::to_owned));
        }
    }
    if matches!(place(c).1, 0 | 2 | 3) {
        all.insert(c.id.clone());
    }
    all
}

fn removes(c: &Change) -> Option<(Option<String>, String)> {
    (c.part == ChangedPart::Node && c.kind == ChangeKind::Removed)
        .then(|| (place(c).0, c.id.clone()))
}

fn id_of(c: &Change) -> String {
    let (function, part, id, port) = place(c);
    let (function, port) = (function.unwrap_or_default(), port.unwrap_or_default());
    format!("{function}/{part}/{id}/{port}")
}

/// What each side changed, and what has to be decided.
pub fn merge_view(sides: &Sides<'_>, registry: &Registry) -> MergeView {
    let plain = |with: (&Workflow, &Layout)| -> Vec<Change> {
        let all = document_changes(sides.base, with, registry).changes;
        all.into_iter().map(|c| c.change).collect()
    };
    let (ours, theirs) = (plain(sides.ours), plain(sides.theirs));
    let at: BTreeMap<Place, &Change> = ours.iter().map(|c| (place(c), c)).collect();
    let mut view = MergeView {
        ours: Vec::new(),
        theirs: Vec::new(),
        both: Vec::new(),
        conflicts: Vec::new(),
    };
    let mut taken = BTreeSet::new();
    for change in theirs {
        let here = place(&change);
        if let Some(mine) = at.get(&here) {
            taken.insert(here);
            if mine.after == change.after && mine.kind == change.kind {
                view.both.push(change);
            } else {
                view.conflicts.push(MergeConflict {
                    id: id_of(&change),
                    why: "both changed it".into(),
                    ours: Some((*mine).clone()),
                    theirs: change,
                });
            }
            continue;
        }
        // What this side took away, or what it needs and the other took away.
        let wanted = needs(&change);
        let gone = removes(&change);
        let against = ours.iter().find(|mine| {
            let same_graph = place(mine).0 == place(&change).0;
            removes(mine).is_some_and(|(f, id)| f == place(&change).0 && wanted.contains(&id))
                || (same_graph
                    && gone
                        .as_ref()
                        .is_some_and(|(_, id)| needs(mine).contains(id)))
        });
        let function = ours.iter().find(|mine| {
            let whole = |a: &Change, b: &Change| {
                a.part == ChangedPart::Function && place(b).0.as_deref() == Some(a.id.as_str())
            };
            whole(mine, &change) || whole(&change, mine)
        });
        match against.or(function) {
            Some(mine) => view.conflicts.push(MergeConflict {
                id: id_of(&change),
                why: match removes(mine).is_some() || mine.part == ChangedPart::Function {
                    true => format!("this side took {} away", mine.id),
                    false => format!("this side still uses {}", change.id),
                },
                ours: Some(mine.clone()),
                theirs: change,
            }),
            None => view.theirs.push(change),
        }
    }
    view.ours = ours
        .into_iter()
        .filter(|c| !taken.contains(&place(c)))
        .collect();
    view
}

/// A session with the result: ours, with what only the other side changed,
/// and each conflict as decided. Every conflict has to be; the result may have
/// no error that ours had not.
pub fn resolve(
    mut ours: Session,
    sides: &Sides<'_>,
    registry: &Registry,
    decided: &BTreeMap<String, Whose>,
) -> Result<Session, MergeError> {
    let view = merge_view(sides, registry);
    let open: Vec<String> = (view.conflicts.iter())
        .filter(|c| !decided.contains_key(&c.id))
        .map(|c| c.id.clone())
        .collect();
    if !open.is_empty() {
        return Err(MergeError::Undecided(open));
    }
    let wanted: BTreeSet<Place> = (view.theirs.iter())
        .chain(
            (view.conflicts.iter())
                .filter(|c| decided.get(&c.id) == Some(&Whose::Theirs))
                .map(|c| &c.theirs),
        )
        .map(place)
        .collect();
    // Seen from the other side, taking one of our differences back is taking
    // one of theirs over.
    let all = document_changes(sides.theirs, sides.ours, registry).changes;
    let mine = |c: &DocumentChange| wanted.contains(&place(&c.change));
    let mut commands = Vec::new();
    for change in all.into_iter().filter(mine) {
        let sentence = change.change.sentence(registry);
        commands.push(change.restore.ok_or(MergeError::NotOneEdit(sentence))?);
    }
    let errors = |w: &Workflow| -> BTreeSet<String> {
        (compile(w, registry).diagnostics.iter())
            .filter(|d| d.severity == Severity::Error)
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect()
    };
    let before = errors(ours.workflow());
    ours.transact(None, commands)?;
    let new: Vec<String> = (errors(ours.workflow()).difference(&before).cloned()).collect();
    if !new.is_empty() {
        return Err(MergeError::Invalid(new));
    }
    Ok(ours)
}

#[derive(Debug, thiserror::Error)]
pub enum MergeError {
    #[error("not decided yet: {}", .0.join(", "))]
    Undecided(Vec<String>),
    #[error("this cannot be taken over by itself: {0}. Take the whole file of one side")]
    NotOneEdit(String),
    #[error("together they cannot run: {}", .0.join("; "))]
    Invalid(Vec<String>),
    #[error(transparent)]
    Session(#[from] SessionError),
}

impl MergeError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Undecided(_) => "conflict-undecided",
            Self::NotOneEdit(_) => "conflict-not-one-edit",
            Self::Invalid(_) => "merge-invalid",
            Self::Session(_) => "merge-refused",
        }
    }
}
