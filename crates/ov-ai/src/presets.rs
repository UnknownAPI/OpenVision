//! Model presets and the starter workflow of a model resource (ADR 0058).
//!
//! A preset is a named set of options for creating a model resource: the
//! preprocessing and postprocessing a model family was verified with
//! (fixtures/pretrained). It fills the Model Manager's form, where every
//! value stays visible and editable; the resource records the values, not
//! the preset. The starter workflow is an ordinary workflow that tests one
//! model resource on an image: `ai.model.open` pinned to its version and
//! checksum, `ai.preprocess`, `ai.infer`, and the decoder its
//! `postprocessing` names, generic over the decoder (any registered node).

use std::collections::BTreeMap;

use ov_core::serde_json::{Map, Value as Json, json};
use ov_core::{ResourceError, SourcePreset};

use crate::resource::ModelRecord;

/// What a model resource records under `postprocessing`, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Postprocessing {
    /// The node type that decodes the outputs (`ai.classify`).
    pub decoder: String,
    /// Decoder input port → model output name.
    pub outputs: BTreeMap<String, String>,
    /// Decoder input port → new shape of that output (`-1` allowed).
    pub reshape: BTreeMap<String, Vec<i64>>,
    /// Decoder input port → constant value, or `{"model": "<field>"}`
    /// (an output of `ai.model.info`) or `{"preprocessed": "<port>"}`
    /// (an output of `ai.preprocess`).
    pub parameters: Map<String, Json>,
    /// Decoder outputs the starter publishes.
    pub publish: Vec<String>,
}

fn bad(message: String) -> ResourceError {
    ResourceError::new("invalid-postprocessing", message)
}

fn port_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

impl Postprocessing {
    /// Reads and checks a `postprocessing` object; `Ok(None)` when empty.
    pub fn parse(spec: &Json) -> Result<Option<Postprocessing>, ResourceError> {
        let Some(object) = spec.as_object() else {
            return if spec.is_null() {
                Ok(None)
            } else {
                Err(bad("`postprocessing` is not an object".into()))
            };
        };
        if object.is_empty() {
            return Ok(None);
        }
        const KEYS: [&str; 5] = ["decoder", "outputs", "reshape", "parameters", "publish"];
        if let Some(unknown) = object.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(bad(format!(
                "`{unknown}` is not a postprocessing field ({})",
                KEYS.join(", ")
            )));
        }
        let decoder = object
            .get("decoder")
            .and_then(Json::as_str)
            .filter(|d| d.contains('.'))
            .ok_or_else(|| bad("`decoder`, a node type id (`ai.classify`), is required".into()))?
            .to_string();
        let mut outputs = BTreeMap::new();
        for (port, name) in object
            .get("outputs")
            .and_then(Json::as_object)
            .ok_or_else(|| bad("`outputs` maps decoder inputs to model outputs".into()))?
        {
            let name = name
                .as_str()
                .filter(|n| !n.is_empty())
                .ok_or_else(|| bad(format!("`outputs.{port}` is not a model output name")))?;
            if !port_name(port) {
                return Err(bad(format!("`{port}` is not a port id")));
            }
            outputs.insert(port.clone(), name.to_string());
        }
        if outputs.is_empty() {
            return Err(bad("`outputs` names no model output".into()));
        }
        let mut reshape = BTreeMap::new();
        if let Some(r) = object.get("reshape") {
            for (port, shape) in r
                .as_object()
                .ok_or_else(|| bad("`reshape` is not an object".into()))?
            {
                if !outputs.contains_key(port) {
                    return Err(bad(format!("`reshape.{port}` reshapes no listed output")));
                }
                let dims = shape
                    .as_array()
                    .and_then(|a| a.iter().map(Json::as_i64).collect::<Option<Vec<_>>>())
                    .filter(|d| !d.is_empty() && d.iter().all(|x| *x >= -1))
                    .ok_or_else(|| bad(format!("`reshape.{port}` is not a list of dimensions")))?;
                reshape.insert(port.clone(), dims);
            }
        }
        let parameters = match object.get("parameters") {
            None | Some(Json::Null) => Map::new(),
            Some(Json::Object(p)) => p.clone(),
            Some(_) => return Err(bad("`parameters` is not an object".into())),
        };
        for (port, value) in &parameters {
            if !port_name(port) || outputs.contains_key(port) {
                return Err(bad(format!(
                    "`parameters.{port}`: not a port id, or already an output"
                )));
            }
            if let Some(o) = value.as_object() {
                let ok = o.len() == 1
                    && (o.get("model").and_then(Json::as_str).is_some()
                        || o.get("preprocessed").and_then(Json::as_str).is_some());
                if !ok {
                    return Err(bad(format!(
                        "`parameters.{port}`: an object must be {{\"model\": field}} or \
                         {{\"preprocessed\": port}}"
                    )));
                }
            }
        }
        let publish = match object.get("publish") {
            None | Some(Json::Null) => Vec::new(),
            Some(p) => p
                .as_array()
                .and_then(|a| {
                    a.iter()
                        .map(|v| v.as_str().filter(|s| port_name(s)).map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| bad("`publish` is not a list of decoder output ports".into()))?,
        };
        Ok(Some(Postprocessing {
            decoder,
            outputs,
            reshape,
            parameters,
            publish,
        }))
    }

    /// The JSON Schema of a `postprocessing` object, for editors.
    pub fn schema() -> Json {
        json!({
            "type": "object",
            "description": "How the model's outputs are decoded (ADR 0058): a decoder node and what it is given. Used by the starter workflow; a workflow may decode differently.",
            "properties": {
                "decoder": {"type": "string", "description": "Node type id of the decoder (ai.classify, ai.detect, ai.segment.semantic, ai.ocr.ctc_decode, or one an extension registers)."},
                "outputs": {"type": "object", "description": "Decoder input → model output name.", "additionalProperties": {"type": "string"}},
                "reshape": {"type": "object", "description": "Decoder input → new shape of that output (-1 allowed).", "additionalProperties": {"type": "array", "items": {"type": "integer"}}},
                "parameters": {"type": "object", "description": "Decoder input → a constant, {\"model\": \"labels\"} (from the model resource) or {\"preprocessed\": \"image\"} (the image the model saw)."},
                "publish": {"type": "array", "items": {"type": "string"}, "description": "Decoder outputs the starter workflow publishes."}
            },
            "required": ["decoder", "outputs"]
        })
    }
}

const IMAGENET_MEAN: [f64; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f64; 3] = [0.229, 0.224, 0.225];

/// The presets of `openvision.model`: the configurations verified on
/// pretrained models (fixtures/pretrained/README.md) and two general ones.
pub fn presets() -> Vec<SourcePreset> {
    let classify = |output: &str, reshape: Json, activation: &str| {
        json!({
            "decoder": "ai.classify",
            "outputs": {"scores": output},
            "reshape": {"scores": reshape},
            "parameters": {"labels": {"model": "labels"}, "activation": activation, "top_k": 5},
            "publish": ["classes", "label", "score"]
        })
    };
    vec![
        SourcePreset::new(
            "imagenet_caffe",
            "ImageNet classifier, Caffe conventions",
            "BGR, 0–255, mean [104, 117, 123], no scaling; centred square crop, area resize to \
             224 × 224. Verified on SqueezeNet 1.0 of the ONNX Model Zoo (input data_0, output \
             softmaxout_1 [1, 1000, 1, 1], already a softmax): the RGB ImageNet statistics give \
             wrong classes for this model.",
            json!({
                "task": "classification",
                "preprocessing": {
                    "input": "data_0", "element": "f32", "layout": "nchw", "channels": "bgr",
                    "crop": "center_square",
                    "resize": {"mode": "stretch", "width": 224, "height": 224, "interpolation": "area"},
                    "scale": 1.0, "mean": [104.0, 117.0, 123.0], "std": [1.0, 1.0, 1.0]
                },
                "postprocessing": classify("softmaxout_1", json!([1, -1]), "none")
            }),
        ),
        SourcePreset::new(
            "imagenet_torchvision",
            "ImageNet classifier, torchvision conventions",
            "RGB, 0–1, ImageNet mean and standard deviation, centred square crop, area resize to \
             224 × 224, logits decoded with softmax. Set the input and output names to the \
             model's.",
            json!({
                "task": "classification",
                "preprocessing": {
                    "input": "input", "element": "f32", "layout": "nchw", "channels": "rgb",
                    "crop": "center_square",
                    "resize": {"mode": "stretch", "width": 224, "height": 224, "interpolation": "area"},
                    "scale": 1.0 / 255.0, "mean": IMAGENET_MEAN, "std": IMAGENET_STD
                },
                "postprocessing": classify("output", json!([1, -1]), "softmax")
            }),
        ),
        SourcePreset::new(
            "ssd_tensorflow",
            "Object detector, TensorFlow Object Detection API export",
            "u8 RGB NHWC at the image's own size (the model resizes inside); boxes [top, left, \
             bottom, right] as fractions; classes are COCO ids; overlapping boxes are already \
             suppressed inside the model, so the IoU threshold is 1 (no second NMS). Verified on \
             SSD MobileNet v1 of the ONNX Model Zoo with labels_file coco_labels.txt.",
            json!({
                "task": "detection",
                "preprocessing": {"input": "inputs", "element": "u8", "layout": "nhwc", "channels": "rgb"},
                "postprocessing": {
                    "decoder": "ai.detect",
                    "outputs": {"boxes": "detection_boxes", "scores": "detection_scores", "classes": "detection_classes"},
                    "reshape": {"boxes": [-1, 4], "scores": [-1], "classes": [-1]},
                    "parameters": {
                        "format": "yxyx", "normalized": true, "labels": {"model": "labels"},
                        "score_threshold": 0.5, "iou_threshold": 1.0, "max_count": 100,
                        "reference": {"preprocessed": "image"}
                    },
                    "publish": ["detections", "count"]
                }
            }),
        ),
        SourcePreset::new(
            "fcn_torchvision",
            "Semantic segmentation, torchvision FCN / DeepLab export",
            "RGB, 0–1, ImageNet mean and standard deviation, area resize to 480 × 360 (the label \
             map has this resolution, placed in the source's frame); scores at the input's \
             resolution. Verified on FCN ResNet-50 of the ONNX Model Zoo (output out, 21 VOC \
             classes).",
            json!({
                "task": "segmentation",
                "preprocessing": {
                    "input": "input", "element": "f32", "layout": "nchw", "channels": "rgb",
                    "resize": {"mode": "stretch", "width": 480, "height": 360, "interpolation": "area"},
                    "scale": 1.0 / 255.0, "mean": IMAGENET_MEAN, "std": IMAGENET_STD
                },
                "postprocessing": {
                    "decoder": "ai.segment.semantic",
                    "outputs": {"scores": "out"},
                    "parameters": {"activation": "none", "reference": {"preprocessed": "image"}},
                    "publish": ["labels", "mask", "cells"]
                }
            }),
        ),
        SourcePreset::new(
            "ppocr_recognition",
            "Text-line recognition, PaddleOCR (PP-OCRv5)",
            "BGR, bilinear resize to height 48 keeping the aspect ratio (ceil, floor above 320), \
             (v/255 − 0.5)/0.5, right padding with 0 to 320; greedy CTC with blank 0, the \
             dictionary as labels and a trailing space. Verified on en_PP-OCRv5_mobile_rec (input \
             x, output fetch_name_0) with labels_file holding its character_dict.",
            json!({
                "task": "ocr",
                "preprocessing": {
                    "input": "x", "element": "f32", "layout": "nchw", "channels": "bgr",
                    "resize": {"mode": "height", "height": 48, "interpolation": "bilinear", "rounding": "ceil_up_to_pad"},
                    "scale": 1.0 / 255.0, "mean": [0.5, 0.5, 0.5], "std": [0.5, 0.5, 0.5],
                    "pad": {"min_width": 320, "value": 0.0}
                },
                "postprocessing": {
                    "decoder": "ai.ocr.ctc_decode",
                    "outputs": {"scores": "fetch_name_0"},
                    "parameters": {"characters": {"model": "labels"}, "trailing": " ", "blank": 0, "softmax": false},
                    "publish": ["text", "score"]
                }
            }),
        ),
    ]
}

/// The starter workflow of a model resource named `path` in the workflow.
pub fn starter(record: &ModelRecord, path: &str) -> Result<Json, ResourceError> {
    let post = Postprocessing::parse(&record.postprocessing)?.ok_or_else(|| {
        ResourceError::new(
            "no-postprocessing",
            format!(
                "model {} {} records no postprocessing: name its decoder in the resource",
                record.id, record.version
            ),
        )
    })?;
    if crate::preprocess::Preprocessing::parse(&record.preprocessing)
        .map_err(|e| ResourceError::new("invalid-preprocessing", e.message))?
        .is_none()
    {
        return Err(ResourceError::new(
            "no-preprocessing",
            format!(
                "model {} {} records no preprocessing",
                record.id, record.version
            ),
        ));
    }
    let connect = |node: &str, port: &str| json!({"connection": {"node": node, "port": port}});
    let mut nodes = Map::new();
    let mut outputs = Map::new();
    nodes.insert("load".into(), json!({"type": "std.image.load", "type_version": 1, "inputs": {"path": {"input": "image_path"}}}));
    nodes.insert(
        "model".into(),
        json!({"type": "ai.model.open", "type_version": 1, "inputs": {
            "path": {"const": path}, "version": {"const": record.version}, "sha256": {"const": record.sha256}
        }}),
    );
    nodes.insert("info".into(), json!({"type": "ai.model.info", "type_version": 1, "inputs": {"model": connect("model", "model")}}));
    nodes.insert(
        "preprocess".into(),
        json!({"type": "ai.preprocess", "type_version": 1, "inputs": {"model": connect("model", "model"), "image": connect("load", "image")}}),
    );
    nodes.insert(
        "infer".into(),
        json!({"type": "ai.infer", "type_version": 1, "inputs": {"model": connect("model", "model"), "inputs": connect("preprocess", "inputs")}}),
    );
    let mut decoder_inputs = Map::new();
    for (port, name) in &post.outputs {
        let get = format!("output_{port}");
        nodes.insert(
            get.clone(),
            json!({"type": "ai.tensor_map.get", "type_version": 1, "inputs": {"map": connect("infer", "outputs"), "name": {"const": name}}}),
        );
        let mut source = get.clone();
        if let Some(shape) = post.reshape.get(port) {
            source = format!("reshape_{port}");
            nodes.insert(
                source.clone(),
                json!({"type": "std.tensor.reshape", "type_version": 1, "inputs": {"tensor": connect(&get, "tensor"), "shape": {"const": shape}}}),
            );
        }
        outputs.insert(
            format!("raw_{port}"),
            json!({"type": "core.tensor", "description": format!("The model output `{name}`."), "source": {"node": get, "port": "tensor"}}),
        );
        // An expression accepts a tensor where an optional tensor is expected.
        decoder_inputs.insert(
            port.clone(),
            json!({"expression": format!("${source}.tensor")}),
        );
    }
    for (port, value) in &post.parameters {
        let binding = match value.as_object() {
            Some(o) if o.contains_key("model") => {
                connect("info", o["model"].as_str().unwrap_or_default())
            }
            Some(o) => connect("preprocess", o["preprocessed"].as_str().unwrap_or_default()),
            None => json!({"const": value}),
        };
        decoder_inputs.insert(port.clone(), binding);
    }
    nodes.insert(
        "decode".into(),
        json!({"type": post.decoder, "type_version": 1, "inputs": decoder_inputs}),
    );
    for port in &post.publish {
        // The host completes the type from the decoder's definition.
        outputs.insert(
            port.clone(),
            json!({"description": format!("The decoder's `{port}`."), "source": {"node": "decode", "port": port}}),
        );
    }
    outputs.insert(
        "model_version".into(),
        json!({"type": "core.string", "description": "The model version that ran.", "source": {"node": "info", "port": "version"}}),
    );
    outputs.insert(
        "model_image".into(),
        json!({"type": "core.image", "description": "The image the model saw, in the source's frame.", "source": {"node": "preprocess", "port": "image"}}),
    );
    outputs.insert(
        "input_tensor".into(),
        json!({"type": "core.tensor", "description": "The preprocessed input tensor.", "source": {"node": "preprocess", "port": "tensor"}}),
    );
    let name = if record.name.is_empty() {
        &record.id
    } else {
        &record.name
    };
    Ok(json!({
        "format": "openvision.workflow",
        "format_version": 5,
        "name": format!("Test {name} {}", record.version),
        "description": format!(
            "Runs model {} {} on one image as its resource records: preprocessing, inference and the decoder {}. \
             Created by the Model Manager; an ordinary workflow to edit.",
            record.id, record.version, post.decoder
        ),
        "inputs": {"image_path": {"type": "core.string", "description": "The image to run the model on.", "default": ""}},
        "outputs": outputs,
        "nodes": nodes
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_preset_is_a_valid_configuration() {
        for preset in presets() {
            let p = &preset.options;
            assert!(
                crate::preprocess::Preprocessing::parse(&p["preprocessing"])
                    .unwrap()
                    .is_some(),
                "{}",
                preset.id
            );
            assert!(
                Postprocessing::parse(&p["postprocessing"])
                    .unwrap()
                    .is_some(),
                "{}",
                preset.id
            );
            assert!(crate::resource::TASKS.contains(&p["task"].as_str().unwrap()));
        }
    }

    #[test]
    fn postprocessing_is_checked() {
        for (spec, code) in [
            (json!({"outputs": {"scores": "y"}}), "decoder"),
            (json!({"decoder": "ai.classify"}), "outputs"),
            (
                json!({"decoder": "ai.classify", "outputs": {"scores": "y"}, "reshape": {"boxes": [1]}}),
                "boxes",
            ),
            (
                json!({"decoder": "ai.classify", "outputs": {"scores": "y"}, "parameters": {"labels": {"x": 1}}}),
                "labels",
            ),
            (
                json!({"decoder": "ai.classify", "outputs": {"scores": "y"}, "colour": 1}),
                "colour",
            ),
        ] {
            let e = Postprocessing::parse(&spec).unwrap_err();
            assert_eq!(e.code, "invalid-postprocessing");
            assert!(e.message.contains(code), "{code}: {}", e.message);
        }
        assert_eq!(Postprocessing::parse(&json!({})).unwrap(), None);
    }
}
