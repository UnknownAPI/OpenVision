//! From a model to an inspection (ADR 0092, spec 18.1 item 5): the starter
//! workflow of a model resource with a sample-level measure, and a
//! decision only where a threshold comes from somewhere named. Nothing here
//! invents a tolerance: without one the workflow measures and the answer
//! says that the decision is still open.

use ov_core::ResourceError;
use serde_json::{Value, json};

/// What a decision is built from, as `create_starter_workflow` takes it.
pub struct Decision {
    /// The largest measure that passes.
    pub threshold: Option<f64>,
    /// Where the threshold comes from (a study, an experiment, a person's
    /// specification); recorded in the workflow.
    pub source: Option<String>,
    /// An experimental band around the threshold in which a part goes to a
    /// person for review; none when left out.
    pub review_margin: Option<f64>,
}

/// What [`add_decision`] made, for the answer.
pub struct Made {
    pub measure: &'static str,
    pub decision: Value,
}

fn bad(m: impl Into<String>) -> ResourceError {
    ResourceError::new("no-decision", m.into())
}

/// Adds a measure and, with a threshold, a `pass` output to a starter.
pub fn add_decision(
    mut workflow: Value,
    decision: &Decision,
) -> Result<(Value, Made), ResourceError> {
    let decoder = workflow["nodes"]["decode"]["type"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if decision.threshold.is_some()
        != decision
            .source
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        return Err(bad(
            "a threshold needs `threshold_source` (the study, experiment or specification it comes from), and a source needs its threshold",
        ));
    }
    if decision
        .threshold
        .is_some_and(|t| !t.is_finite() || t < 0.0)
    {
        return Err(bad("the threshold is a finite number, 0 or more"));
    }
    if decision
        .review_margin
        .is_some_and(|m| !m.is_finite() || m < 0.0)
    {
        return Err(bad("the review margin is a finite number, 0 or more"));
    }
    if decision.review_margin.is_some() && decision.threshold.is_none() {
        return Err(bad(
            "a review margin is a band around a threshold: give the threshold and its source too",
        ));
    }
    take_an_image(&mut workflow);
    let (measure, ty, about, expression) = match decoder.as_str() {
        "ai.segment.semantic" => {
            workflow["nodes"]["area"] = json!({"type": "std.image.count_nonzero", "type_version": 1,
                "inputs": {"image": {"connection": {"node": "decode", "port": "mask"}}}});
            (
                "defect_area",
                "core.int",
                "Pixels the model assigns to a class other than the background, on the reference image's grid.",
                "$area.count",
            )
        }
        "ai.anomaly.decode" => (
            "anomaly_score",
            "core.float",
            "The model's anomaly score of the image.",
            "$decode.score",
        ),
        "ai.detect" | "ai.detect.rotated" | "ai.segment.instances" => (
            "detections",
            "core.int",
            "How many things the model found.",
            "$decode.count",
        ),
        other => {
            return Err(bad(format!(
                "a decision is built for semantic segmentation, anomaly and detection models; this model's decoder is `{other}`: add one with `edit_workflow`"
            )));
        }
    };
    workflow["nodes"]["measure"] = json!({"type": "std.value.identity", "type_version": 1,
        "inputs": {"value": {"expression": expression}}});
    workflow["outputs"][measure] =
        json!({"type": ty, "description": about, "source": {"node": "measure", "port": "result"}});
    let open = json!({"state": "open",
        "why": "no threshold was given: none is invented. Choose one on validation data (a study of this measure, then `choose_threshold`) or take it from the part's specification, then add it with a threshold and its source.",
        "measure": measure});
    let made = match (decoder.as_str(), decision.threshold, &decision.source) {
        (_, Some(threshold), Some(source)) => {
            let limit = format!("max_{measure}");
            workflow["inputs"][&limit] = json!({"type": "core.float", "default": threshold,
                "description": format!("The largest {measure} that passes. Source: {source}. Proposed, not approved: a person approves a production decision.")});
            workflow["nodes"]["decision"] = json!({"type": "std.value.identity", "type_version": 1,
                "inputs": {"value": {"expression": format!("$measure.result <= @{limit}")}}});
            workflow["outputs"]["pass"] = json!({"type": "core.bool",
                "description": format!("Whether {measure} is at most `{limit}` ({source})."),
                "source": {"node": "decision", "port": "result"}});
            let mut made = json!({"state": "proposed", "output": "pass", "rule": format!("{measure} <= {threshold}"), "input": limit,
                   "source": source, "approved": false,
                   "invalid": "a run whose model or measure fails is invalid, not a rejection: no `pass` is published then"});
            if let Some(margin) = decision.review_margin {
                workflow["inputs"]["review_margin"] = json!({"type": "core.float", "default": margin,
                    "description": format!("Experimental: a part whose {measure} lies within this distance of `{limit}` goes to a person for review. Proposed, not approved.")});
                workflow["nodes"]["review"] = json!({"type": "std.value.identity", "type_version": 1,
                    "inputs": {"value": {"expression": format!("@review_margin > 0 and abs($measure.result - @{limit}) <= @review_margin")}}});
                workflow["outputs"]["review_required"] = json!({"type": "core.bool",
                    "description": format!("Whether {measure} is too close to `{limit}` to decide without a person."),
                    "source": {"node": "review", "port": "result"}});
                made["review"] = json!({"output": "review_required", "input": "review_margin", "margin": margin, "approved": false});
            }
            made
        }
        ("ai.anomaly.decode", None, _) => {
            // The decoder's thresholds are the training's, recorded in the model.
            workflow["nodes"]["decision"] = json!({"type": "std.value.identity", "type_version": 1,
                "inputs": {"value": {"expression": "$decode.anomalous == false"}}});
            workflow["outputs"]["pass"] = json!({"type": "core.bool",
                "description": "Whether the model's decoder finds the image normal, by the image threshold its training recorded on normal samples.",
                "source": {"node": "decision", "port": "result"}});
            json!({"state": "proposed", "output": "pass", "rule": "the decoder's image threshold",
                   "source": "the model's training (recorded in the model resource)", "approved": false})
        }
        _ => open,
    };
    Ok((
        workflow,
        Made {
            measure,
            decision: made,
        },
    ))
}

/// An inspection takes the image itself, as datasets, studies and the
/// camera give it: the starter's loading of a file becomes an input.
fn take_an_image(workflow: &mut Value) {
    let loads = workflow["nodes"]["load"]["type"] == "std.image.load";
    if !loads {
        return;
    }
    if let Some(nodes) = workflow["nodes"].as_object_mut() {
        nodes.remove("load");
    }
    if let Some(inputs) = workflow["inputs"].as_object_mut() {
        inputs.remove("image_path");
        inputs.insert(
            "image".into(),
            json!({"type": "core.image", "description": "The image to inspect."}),
        );
    }
    fn rebind(v: &mut Value) {
        match v {
            Value::Object(o) => {
                let from_load = o
                    .get("connection")
                    .is_some_and(|c| c["node"] == "load" && c["port"] == "image");
                if from_load {
                    o.remove("connection");
                    o.insert("input".into(), json!("image"));
                } else {
                    o.values_mut().for_each(rebind);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(rebind),
            _ => {}
        }
    }
    rebind(&mut workflow["nodes"]);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn starter(decoder: &str) -> Value {
        json!({"nodes": {"decode": {"type": decoder},
                         "load": {"type": "std.image.load", "inputs": {"path": {"input": "image_path"}}},
                         "preprocess": {"type": "ai.preprocess", "inputs": {"image": {"connection": {"node": "load", "port": "image"}}}}},
               "outputs": {}, "inputs": {"image_path": {"type": "core.string"}}})
    }

    #[test]
    fn an_inspection_takes_the_image_itself() {
        let (w, _) = add_decision(
            starter("ai.anomaly.decode"),
            &Decision {
                threshold: None,
                source: None,
                review_margin: None,
            },
        )
        .unwrap();
        assert!(w["nodes"].get("load").is_none() && w["inputs"].get("image_path").is_none());
        assert_eq!(w["inputs"]["image"]["type"], "core.image");
        assert_eq!(
            w["nodes"]["preprocess"]["inputs"]["image"],
            json!({"input": "image"})
        );
    }

    #[test]
    fn no_threshold_is_invented() {
        let (w, made) = add_decision(
            starter("ai.segment.semantic"),
            &Decision {
                threshold: None,
                source: None,
                review_margin: None,
            },
        )
        .unwrap();
        assert_eq!(made.measure, "defect_area");
        assert_eq!(made.decision["state"], "open");
        assert!(w["outputs"].get("pass").is_none());
        assert_eq!(w["nodes"]["area"]["type"], "std.image.count_nonzero");
        let unsourced = add_decision(
            starter("ai.segment.semantic"),
            &Decision {
                threshold: Some(10.0),
                source: None,
                review_margin: None,
            },
        );
        assert_eq!(unsourced.err().unwrap().code, "no-decision");
    }

    #[test]
    fn a_sourced_threshold_becomes_a_proposed_decision() {
        let d = Decision {
            threshold: Some(120.0),
            source: Some("study e0003, choose_threshold".into()),
            review_margin: None,
        };
        let (w, made) = add_decision(starter("ai.segment.semantic"), &d).unwrap();
        assert_eq!(made.decision["approved"], false);
        assert_eq!(w["inputs"]["max_defect_area"]["default"], 120.0);
        assert!(
            w["inputs"]["max_defect_area"]["description"]
                .as_str()
                .unwrap()
                .contains("e0003")
        );
        assert_eq!(
            w["nodes"]["decision"]["inputs"]["value"]["expression"],
            "$measure.result <= @max_defect_area"
        );
        let other = add_decision(starter("ai.classify"), &d);
        assert_eq!(other.err().unwrap().code, "no-decision");
    }

    #[test]
    fn a_review_band_sends_close_parts_to_a_person() {
        let d = Decision {
            threshold: Some(500.0),
            source: Some("study e0004".into()),
            review_margin: Some(50.0),
        };
        let (w, made) = add_decision(starter("ai.segment.semantic"), &d).unwrap();
        assert_eq!(made.decision["review"]["approved"], false);
        assert_eq!(w["inputs"]["review_margin"]["default"], 50.0);
        assert_eq!(
            w["nodes"]["review"]["inputs"]["value"]["expression"],
            "@review_margin > 0 and abs($measure.result - @max_defect_area) <= @review_margin"
        );
        assert_eq!(w["outputs"]["review_required"]["type"], "core.bool");
        let without = Decision {
            threshold: None,
            source: None,
            review_margin: Some(5.0),
        };
        assert_eq!(
            add_decision(starter("ai.segment.semantic"), &without)
                .err()
                .unwrap()
                .code,
            "no-decision"
        );
    }
}
