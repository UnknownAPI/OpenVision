//! What a workflow takes and gives, with what a dataset can do with it:
//! for setting up proposals, assistance and studies without knowing the
//! workflow's nodes.

use ov_core::data::Shapes;
use ov_core::{InterfaceId, Literal, Registry, Type, VariableId, core_types};
use ov_engine::VariableScope;
use serde::Serialize;

use crate::{InputSource, WorkflowSource};

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowInterface {
    pub name: String,
    pub inputs: Vec<InterfaceInput>,
    /// Configuration variables, which a setup can set.
    pub variables: Vec<InterfaceVariable>,
    pub outputs: Vec<InterfaceOutput>,
    /// Works with a learned model: proposals are the model's.
    pub uses_model: bool,
    /// Why it cannot run as it is.
    pub problems: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InterfaceInput {
    pub id: InterfaceId,
    #[serde(rename = "type")]
    pub ty: Type,
    pub description: String,
    /// It has no default and is not optional: it must get something.
    pub required: bool,
    /// What an input of this type and name usually gets.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub usual: Option<InputSource>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InterfaceVariable {
    pub id: VariableId,
    #[serde(rename = "type")]
    pub ty: Type,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<Literal>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InterfaceOutput {
    pub id: InterfaceId,
    #[serde(rename = "type")]
    pub ty: Type,
    pub description: String,
    /// It, its items or one of its fields is drawn: it can become
    /// annotations with a place.
    pub placed: bool,
    /// The fields of it or of its items.
    pub fields: Vec<String>,
}

fn inner(ty: &Type) -> &Type {
    let mut at = ty;
    while let Some(item) = at
        .argument_of(&core_types::LIST)
        .or_else(|| at.argument_of(&core_types::OPTIONAL))
    {
        at = item;
    }
    at
}

impl WorkflowSource {
    pub fn interface(&self, registry: &Registry) -> WorkflowInterface {
        let shapes = Shapes::new(registry);
        let drawn = |ty: &Type| ty.id().is_some_and(|id| shapes.is_geometry(id));
        let paints = |ty: &Type| {
            ty.id()
                .and_then(|id| registry.overlay(id))
                .is_some_and(|o| o.paints())
        };
        let inputs = self.workflow.inputs.iter().map(|(id, input)| {
            let item = inner(&input.ty);
            let many = input.ty.argument_of(&core_types::LIST).is_some();
            let name = id.as_str().to_ascii_lowercase();
            let negative = ["negative", "background", "exclude"]
                .iter()
                .any(|n| name.contains(n));
            let usual = if many && item.id().is_some_and(|id| id.as_str() == "std.point2d") {
                Some(if negative {
                    InputSource::NegativePoints
                } else {
                    InputSource::PositivePoints
                })
            } else if many {
                None
            } else if item.is(&core_types::IMAGE) {
                Some(InputSource::Image { role: None })
            } else if paints(item) {
                Some(InputSource::Mask)
            } else if drawn(item) {
                Some(InputSource::Box)
            } else {
                None
            };
            InterfaceInput {
                id: id.clone(),
                ty: input.ty.clone(),
                description: input.description.clone(),
                required: input.default.is_none()
                    && input.ty.argument_of(&core_types::OPTIONAL).is_none(),
                usual,
            }
        });
        let variables = self.workflow.variables.iter();
        let variables = variables.filter(|(_, v)| v.scope == VariableScope::Configuration);
        let outputs = self.workflow.outputs.iter().map(|(id, output)| {
            let item = inner(&output.ty);
            let fields = item
                .id()
                .and_then(|id| registry.type_def(id))
                .map(|d| d.fields().to_vec())
                .unwrap_or_default();
            InterfaceOutput {
                id: id.clone(),
                ty: output.ty.clone(),
                description: output.description.clone(),
                placed: drawn(item) || fields.iter().any(|f| drawn(&f.ty)),
                fields: fields.iter().map(|f| f.id.to_string()).collect(),
            }
        });
        let compiled = ov_engine::compile(&self.workflow, registry);
        WorkflowInterface {
            name: self.workflow.name.clone(),
            inputs: inputs.collect(),
            variables: variables
                .map(|(id, v)| InterfaceVariable {
                    id: id.clone(),
                    ty: v.ty.clone(),
                    description: v.description.clone(),
                    value: v.value.clone(),
                })
                .collect(),
            outputs: outputs.collect(),
            uses_model: self.uses_model(registry),
            problems: compiled
                .diagnostics
                .iter()
                .filter(|d| d.is_error())
                .map(ToString::to_string)
                .collect(),
        }
    }
}
