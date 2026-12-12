//! What the registry offers: nodes found by what they take and give.

use ov_calib::calibration::Calibration;
use ov_calib::observation::Observation;
use ov_calib::record::Part;
use ov_calib::target::Target;
use ov_core::{Capabilities, InputDefinition, NodeDefinition, Registry, Type, core_types};
use serde::Serialize;

use crate::run::file_type;

/// What a method is for.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MethodKind {
    /// Describes a target from its settings.
    Target,
    /// Finds a target in an image.
    Detector,
    /// Computes a calibration from views.
    Estimator,
    /// Judges a calibration with other views.
    Validator,
}

/// A setting of a method.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MethodInput {
    pub definition: InputDefinition,
    /// The suffix of files it can be read from (`.ovcalib.json`).
    pub file: Option<String>,
}

/// A node that takes part in a calibration.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Method {
    pub kind: MethodKind,
    pub node: String,
    pub name: String,
    pub description: String,
    /// Its settings; what the studio supplies is not among them.
    pub inputs: Vec<MethodInput>,
}

fn views() -> Type {
    Type::list(Observation::ty())
}

/// The method a node is, if it is one: which inputs the studio supplies and
/// that nothing else without a default is asked for.
pub fn kind_of(d: &NodeDefinition) -> Option<MethodKind> {
    if !d.type_params.is_empty() {
        return None;
    }
    let gives = |ty: &Type| d.outputs.iter().any(|o| o.ty == *ty);
    let takes = |ty: &Type| d.inputs.iter().filter(|i| i.ty == *ty).count();
    let image = Type::from(core_types::IMAGE);
    let others_have_defaults = |supplied: &[&Type]| {
        d.inputs
            .iter()
            .all(|i| i.default.is_some() || supplied.contains(&&i.ty))
    };
    if gives(&Observation::ty())
        && takes(&image) == 1
        && takes(&Target::ty()) == 1
        && others_have_defaults(&[&image, &Target::ty()])
    {
        Some(MethodKind::Detector)
    } else if gives(&Calibration::ty())
        && takes(&views()) == 1
        && takes(&Calibration::ty()) == 1
        && others_have_defaults(&[&views(), &Calibration::ty()])
    {
        Some(MethodKind::Validator)
    } else if gives(&Calibration::ty()) && takes(&views()) == 1 && others_have_defaults(&[&views()])
    {
        Some(MethodKind::Estimator)
    } else if gives(&Target::ty())
        && takes(&image) == 0
        && takes(&Observation::ty()) == 0
        && takes(&Target::ty()) == 0
        && d.capabilities == Capabilities::PURE
    {
        Some(MethodKind::Target)
    } else {
        None
    }
}

/// Every method of the registry, by kind and identifier.
pub fn methods(registry: &Registry) -> Vec<Method> {
    let mut all: Vec<Method> = registry
        .nodes()
        .filter(|n| {
            // What reads a target from a file is no way to describe one.
            !registry.resource_formats().any(|f| {
                f.format
                    .loader
                    .as_ref()
                    .is_some_and(|l| l.node == n.definition.id)
            })
        })
        .filter_map(|n| {
            let d = &n.definition;
            let kind = kind_of(d)?;
            Some(Method {
                kind,
                node: d.id.as_str().to_owned(),
                name: d.display_name.clone(),
                description: d.description.clone(),
                inputs: d
                    .inputs
                    .iter()
                    .filter(|i| !supplied(kind, i))
                    .map(|i| MethodInput {
                        definition: i.clone(),
                        file: file_type(&i.ty)
                            .id()
                            .and_then(|id| registry.resource_format(id))
                            .map(|f| f.format.suffix.clone()),
                    })
                    .collect(),
            })
        })
        .collect();
    all.sort_by_key(|m| m.kind as u8);
    all
}

/// Whether the studio gives an input its value.
pub(crate) fn supplied(kind: MethodKind, i: &InputDefinition) -> bool {
    match kind {
        MethodKind::Target => false,
        MethodKind::Detector => {
            i.ty.is(&core_types::IMAGE) || i.ty == Target::ty() || i.id.as_str() == "view"
        }
        MethodKind::Estimator => i.ty == views(),
        MethodKind::Validator => i.ty == views() || i.ty == Calibration::ty(),
    }
}
