//! Labels proposed from the pictures that are labelled already: a sample
//! gets the label most of the labelled samples nearest to it have.
//!
//! Like every proposal it changes nothing by itself and is never ground truth
//! until a person accepts it. What teaches is what a person confirmed, and
//! never a sample of a locked partition: test data must not label the data
//! something is made from.

use std::collections::BTreeMap;

use ov_core::data::{
    Annotation, AnnotationId, ClassRole, Provenance, ReviewState, SampleId, Source,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::edit::{DataEdit, NewAnnotation};
use crate::explore::{Space, VectorDistance, VectorSource};
use crate::features::parallel;
use crate::files::{Result, error};
use crate::propose::{Existing, Proposal, untouched};
use crate::query::{Condition, Query};
use crate::run::PreparedWorkflow;
use crate::snapshot::{Snapshot, Watch};

/// What the provenance of such a proposal calls it.
const METHOD: &str = "alike";
/// How many labelled samples are asked unless told otherwise.
const NEIGHBOURS: u32 = 5;

fn picture() -> VectorSource {
    VectorSource::Picture
}

fn unlabelled() -> Existing {
    Existing::OnlyUnannotated
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlikeRequest {
    /// The samples a label is proposed for.
    #[serde(default)]
    pub query: Query,
    /// What likeness is: the picture unless told otherwise.
    #[serde(default = "picture")]
    pub vectors: VectorSource,
    #[serde(default)]
    pub distance: VectorDistance,
    /// How many of the nearest labelled samples are asked; 5 when 0.
    #[serde(default)]
    pub neighbours: u32,
    /// `only_unannotated`, the default here, leaves samples with a label out;
    /// otherwise a label is also proposed where another one is confirmed.
    #[serde(default = "unlabelled")]
    pub existing: Existing,
}

impl Default for AlikeRequest {
    fn default() -> Self {
        Self {
            query: Query::default(),
            vectors: picture(),
            distance: VectorDistance::default(),
            neighbours: 0,
            existing: unlabelled(),
        }
    }
}

/// Whether it was proposed by likeness.
fn made(a: &Annotation) -> bool {
    a.provenance
        .as_ref()
        .and_then(|p| p.configuration.get("method"))
        .is_some_and(|m| m == METHOD)
}

/// What the nearest say: the label most of them have and its share. Of labels
/// as frequent as each other, the one of the nearest sample.
fn vote<'a>(near: &[(f64, usize)], labels: &'a [Option<String>]) -> Option<(&'a String, f64)> {
    let mut votes: BTreeMap<&String, (usize, usize)> = BTreeMap::new();
    let mut total = 0;
    for (at, label) in near
        .iter()
        .filter_map(|(_, i)| labels.get(*i).and_then(Option::as_ref))
        .enumerate()
    {
        votes.entry(label).or_insert((0, at)).0 += 1;
        total += 1;
    }
    votes
        .into_iter()
        .min_by_key(|(_, (count, first))| (std::cmp::Reverse(*count), *first))
        .map(|(label, (count, _))| (label, count as f64 / total as f64))
}

impl Snapshot {
    /// Proposes for each sample the label most of the labelled samples that
    /// look most like it have. The score is the share of them that have it.
    /// Samples with several labels teach nothing: which of them a picture
    /// looks like cannot be said.
    pub fn alike(
        &self,
        request: &AlikeRequest,
        workflow: Option<&PreparedWorkflow>,
        watch: &Watch<'_>,
    ) -> Result<Proposal> {
        let mut report = Proposal::default();
        let mut known: BTreeMap<SampleId, String> = BTreeMap::new();
        for id in self.select(&Query::default(), watch)? {
            if !self.locked(&*self.get(&id)?)
                && let Some(label) = self.label(&id)?
            {
                known.insert(id, label);
            }
        }
        if known.is_empty() {
            return error(
                "nothing-labelled",
                "no sample outside a locked partition has exactly one confirmed label: label some first",
            );
        }
        let mut asked = Vec::new();
        for id in self.select(&request.query, watch)? {
            let sample = self.get(&id)?;
            let labelled = sample.truth().any(|a| {
                (self.header().schema.class(&a.class)).is_some_and(|c| c.role == ClassRole::Label)
            });
            if self.locked(&sample) {
                report.locked += 1;
            } else if labelled && request.existing == Existing::OnlyUnannotated {
                report.annotated += 1;
            } else {
                asked.push(id);
            }
        }
        report.samples = asked.len() as u64;
        if asked.is_empty() {
            return Ok(report);
        }

        let samples = known.keys().chain(&asked).cloned().collect();
        let query = Query {
            condition: Some(Condition::Listed { samples }),
        };
        let vectors = self.vectors(&query, &request.vectors, workflow, watch)?;
        for problem in &vectors.failed {
            if asked.contains(&problem.sample) {
                report.problem(&problem.sample, &problem.code, &problem.message);
            }
        }
        let labels: Vec<Option<String>> = (vectors.samples.iter())
            .map(|id| known.get(id).cloned())
            .collect();
        let teachers: Vec<usize> = (0..labels.len()).filter(|i| labels[*i].is_some()).collect();
        let place: BTreeMap<&SampleId, usize> = vectors
            .samples
            .iter()
            .enumerate()
            .map(|(i, s)| (s, i))
            .collect();
        let targets: Vec<(&SampleId, usize)> = asked
            .iter()
            .filter_map(|id| place.get(id).map(|i| (id, *i)))
            .collect();
        let space = Space::new(&vectors.rows, request.distance);
        let k = match request.neighbours {
            0 => NEIGHBOURS,
            n => n,
        } as usize;
        let near = parallel(&targets, watch, |(_, i)| space.nearest_of(*i, &teachers, k))?;

        let mut edits = Vec::new();
        for ((id, _), near) in targets.iter().zip(near) {
            let sample = self.get(id)?;
            let old: Vec<AnnotationId> = if request.existing == Existing::Keep {
                Vec::new()
            } else {
                (sample.annotations.iter())
                    .filter(|a| untouched(a) && made(a))
                    .map(|a| a.id.clone())
                    .collect()
            };
            report.replaced += old.len() as u64;
            if !old.is_empty() {
                edits.push(DataEdit::RemoveAnnotations {
                    sample: (*id).clone(),
                    annotations: old,
                });
            }
            let Some(((label, share), like)) = vote(&near, &labels).zip(near.first()) else {
                continue;
            };
            // What a person said or refused already is not said again.
            let settled = |a: &Annotation| {
                &a.class == label && (a.is_truth() || a.state == ReviewState::Rejected)
            };
            if sample.annotations.iter().any(settled) {
                report.left_out += 1;
                continue;
            }
            report.annotations += 1;
            report.with_proposals += 1;
            edits.push(DataEdit::Annotate {
                sample: (*id).clone(),
                annotations: vec![NewAnnotation {
                    class: label.clone(),
                    source: Some(Source::Propagation),
                    score: Some(share),
                    provenance: Some(Provenance {
                        from_sample: Some(vectors.samples[like.1].clone()),
                        configuration: BTreeMap::from([
                            ("method".to_owned(), json!(METHOD)),
                            ("vectors".to_owned(), json!(request.vectors)),
                            ("neighbours".to_owned(), json!(near.len())),
                            ("distance".to_owned(), json!(like.0)),
                        ]),
                        ..Provenance::default()
                    }),
                    ..NewAnnotation::default()
                }],
            });
        }
        let what = format!("propose {} labels by likeness", report.annotations);
        Ok(report.finish(&what, edits))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::snapshot::unwatched;
    use crate::testing::{bot, folder, me, shades};
    use crate::{Dataset, Selection};

    fn label(d: &mut Dataset, n: u64, class: &str) {
        d.apply(
            &DataEdit::Label {
                samples: Selection::from(&SampleId::numbered(n)),
                class: class.into(),
                present: true,
            },
            &me(),
            None,
        )
        .unwrap();
    }

    fn ask(d: &Dataset, request: &AlikeRequest) -> Result<Proposal> {
        unwatched(|w| d.draft().alike(request, None, w))
    }

    #[test]
    fn a_picture_gets_the_label_of_those_it_looks_like() {
        let root = folder("alike");
        // Three dark and three light pictures.
        let mut d = shades(&root, &[10, 14, 18, 200, 204, 208]);
        let refused = ask(&d, &AlikeRequest::default()).unwrap_err();
        assert_eq!(refused.code, "nothing-labelled");
        label(&mut d, 1, "good");
        label(&mut d, 4, "bad");
        let one = AlikeRequest {
            neighbours: 1,
            ..AlikeRequest::default()
        };
        let found = ask(&d, &one).unwrap();
        assert_eq!(
            (found.samples, found.annotated, found.annotations),
            (4, 2, 4)
        );
        d.apply(found.edit.as_ref().unwrap(), &bot(), None).unwrap();
        let draft = d.draft();
        let said = |n: u64| {
            let sample = draft.get(&SampleId::numbered(n)).unwrap();
            let a = sample.annotations.last().unwrap().clone();
            assert_eq!(a.state, ReviewState::Proposed);
            assert!(!a.is_truth());
            let from = a.provenance.unwrap().from_sample.unwrap();
            (a.class, from)
        };
        for n in [2, 3] {
            assert_eq!(said(n), ("good".into(), SampleId::numbered(1)));
        }
        for n in [5, 6] {
            assert_eq!(said(n), ("bad".into(), SampleId::numbered(4)));
        }

        // Asked again, what nobody touched is replaced, and a proposal
        // teaches nothing until a person accepts it.
        let again = ask(&d, &one).unwrap();
        assert_eq!((again.replaced, again.annotations), (4, 4));
        d.undo(&me()).unwrap();
        assert!(
            d.draft()
                .get(&SampleId::numbered(2))
                .unwrap()
                .annotations
                .is_empty()
        );
    }

    #[test]
    fn what_a_person_refused_is_not_proposed_again() {
        let root = folder("alike-refused");
        let mut d = shades(&root, &[10, 12, 200]);
        label(&mut d, 1, "good");
        let found = ask(&d, &AlikeRequest::default()).unwrap();
        d.apply(found.edit.as_ref().unwrap(), &me(), None).unwrap();
        let second = SampleId::numbered(2);
        let id = d.draft().get(&second).unwrap().annotations[0].id.clone();
        d.apply(
            &DataEdit::Review {
                sample: second,
                annotations: vec![id],
                state: ReviewState::Rejected,
                note: String::new(),
            },
            &me(),
            None,
        )
        .unwrap();
        let again = ask(&d, &AlikeRequest::default()).unwrap();
        assert_eq!((again.left_out, again.annotations), (1, 1));
    }

    #[test]
    fn a_locked_partition_neither_teaches_nor_is_labelled() {
        let root = folder("alike-locked");
        let mut d = shades(&root, &[10, 12, 200]);
        label(&mut d, 1, "good");
        label(&mut d, 3, "bad");
        for edit in [
            DataEdit::SetPartition {
                samples: Selection::from(&SampleId::numbered(1)),
                partition: Some("test".into()),
            },
            DataEdit::LockPartition {
                partition: "test".into(),
                locked: true,
                reason: "final".into(),
            },
        ] {
            d.apply(&edit, &me(), None).unwrap();
        }
        let found = ask(&d, &AlikeRequest::default()).unwrap();
        // The dark one looks like the first, which must not be asked.
        assert_eq!((found.locked, found.annotations), (1, 1));
        let Some(DataEdit::Batch { edits, .. }) = found.edit else {
            panic!("a batch");
        };
        let DataEdit::Annotate { annotations, .. } = &edits[0] else {
            panic!("an annotation");
        };
        assert_eq!(annotations[0].class, "bad");
    }

    #[test]
    fn of_equal_votes_the_nearest_decides() {
        let labels = [Some("b".to_owned()), Some("a".to_owned()), None];
        let near = [(1.0, 0), (2.0, 1), (3.0, 2)];
        assert_eq!(vote(&near, &labels), Some((&"b".to_owned(), 0.5)));
        assert_eq!(vote(&[], &labels), None);
    }
}
