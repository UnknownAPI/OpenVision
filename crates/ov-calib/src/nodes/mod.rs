//! The extension: types, nodes, files, overlays and plots. Nodes read
//! their inputs, call the library beside this module and hand out what it
//! gives; nothing is computed here.

mod estimate;
mod files;
mod form;
mod geometry;
mod marks;
mod metrology;
mod show;
mod space;
mod targets;

use ov_core::{
    ExecContext, Extension, ExtensionId, ExtensionManifest, Image, InputDefinition, Literal,
    MAPPING, MappingValue, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, RegistryError, SDK_VERSION, Type, TypeDefinition, Value, Version, core_types,
    stateless,
};

use crate::calibration::{Calibration, Quality, Residual, Setup, Status};
use crate::camera::{Camera, CameraModel, Pose3d};
use crate::conform::{
    AngleRepeatability, AreaRepeatability, Decision, LengthRepeatability, Missing, Outcome, Repeat,
    Rule,
};
use crate::intrinsics::ViewQuality;
use crate::measure::{
    AngleResult, AreaResult, Contribution, Distribution, Evaluation, LengthResult, Propagation,
    ResultStatus,
};
use crate::observation::{Observation, ObservationSet, Recipe};
use crate::planar::{Handedness, KnownDistance, PlanarModel};
use crate::record::{Part, wrong};
use crate::target::{Target, TargetKind};

pub use files::{CALIBRATION_FORMAT, OBSERVATIONS_FORMAT, TARGET_FORMAT};
pub use metrology::RegionMeasurement;
pub use show::{Coverage, ResidualSet, ViewSet};
pub use space::{Point3d, Ray, View};

/// The extension `openvision.calibration`.
pub struct CalibrationExtension;

impl Extension for CalibrationExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.calibration"),
            name: "Calibration and Metrology".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Calibration targets and their detection, planar and camera calibration, \
                          physical measurements, uncertainty and conformance."
                .into(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        types(r)?;
        files::register(r);
        show::register(r);
        targets::register(r);
        estimate::register(r);
        space::register(r);
        metrology::register(r);
        form::register(r);
        marks::register(r);
        Ok(())
    }
}

/// What every value of a type keeps, in words and as a test.
type Check<T> = (&'static str, fn(&T) -> Result<(), String>);

/// Registers a structure with its check.
fn structure<T: Part + 'static>(r: &mut Registrar, definition: TypeDefinition, check: Check<T>) {
    let (text, check) = check;
    r.register_invariant(definition.id.clone(), text, move |v: &Value| {
        check(&T::from_value(v)?)
    });
    r.register_type(definition);
}

/// A type is registered after those of its fields.
fn types(r: &mut Registrar) -> Result<(), RegistryError> {
    for definition in [
        TargetKind::definition(),
        CameraModel::definition(),
        PlanarModel::definition(),
        Handedness::definition(),
        crate::fit::Placement::definition(),
        Status::definition(),
        ResultStatus::definition(),
        Evaluation::definition(),
        Distribution::definition(),
        Propagation::definition(),
        Rule::definition(),
        Missing::definition(),
        Outcome::definition(),
        Repeat::definition(),
        space::Keep::definition(),
        Recipe::definition(),
        Quality::definition(),
        Residual::definition(),
        Decision::definition(),
        LengthRepeatability::definition(),
        AreaRepeatability::definition(),
        AngleRepeatability::definition(),
        ResidualSet::definition(),
        Coverage::definition(),
        Point3d::definition(),
        Ray::definition(),
        View::definition(),
    ] {
        r.register_type(definition);
    }
    for (definition, category) in [
        (Setup::definition(), "Calibration/Files"),
        (KnownDistance::definition(), "Calibration/Plane"),
        (Contribution::definition(), "Metrology/Uncertainty"),
    ] {
        r.register_struct_nodes(&definition, category)?;
        r.register_type(definition);
    }
    structure(
        r,
        Target::definition(),
        (
            "A target has an identity, finite coordinates and as many features as its grid.",
            Target::check,
        ),
    );
    structure(
        r,
        Camera::definition(),
        (
            "Focal lengths and image size are positive, every parameter is finite.",
            Camera::check,
        ),
    );
    structure(
        r,
        Pose3d::definition(),
        (
            "The rotation is a proper orthogonal matrix and the unit is positive.",
            Pose3d::check,
        ),
    );
    structure(
        r,
        Observation::definition(),
        (
            "Identities are unique; image and target positions are as many as identities.",
            Observation::check,
        ),
    );
    structure(
        r,
        ObservationSet::definition(),
        (
            "Every view shows the set's target and has a name of its own.",
            ObservationSet::check,
        ),
    );
    structure(
        r,
        Calibration::definition(),
        (
            "It has a camera, a plane or both, and its matrices can be inverted.",
            Calibration::check,
        ),
    );
    structure(
        r,
        LengthResult::definition(),
        (
            "It has a value exactly when its status is valid.",
            LengthResult::check,
        ),
    );
    structure(
        r,
        AreaResult::definition(),
        (
            "It has a value exactly when its status is valid.",
            AreaResult::check,
        ),
    );
    structure(
        r,
        AngleResult::definition(),
        (
            "It has a value exactly when its status is valid.",
            AngleResult::check,
        ),
    );
    for definition in [
        ViewQuality::definition(),
        ViewSet::definition(),
        RegionMeasurement::definition(),
    ] {
        r.register_type(definition);
    }
    r.register_struct_nodes(&Camera::definition(), "Calibration/Camera")?;
    // A calibration is used wherever a mapping is asked for.
    r.register_conversion(Calibration::TYPE, MAPPING, true, |v: &Value| {
        let c = Calibration::from_value(v).map_err(NodeError::internal)?;
        files::usable(&c)?;
        Ok(c.mapping()?.into_mapping().into_value())
    });
    Ok(())
}

// ------------------------------------------------- declaring a node

impl Part for MappingValue {
    fn ty() -> Type {
        MAPPING.into()
    }
    fn to_value(&self) -> Value {
        self.clone().into_value()
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        MappingValue::read(value)
            .cloned()
            .map_err(|_| wrong::<Self>(value))
    }
}

impl Part for Image {
    fn ty() -> Type {
        core_types::IMAGE.into()
    }
    fn to_value(&self) -> Value {
        Value::Image(self.clone())
    }
    fn from_value(value: &Value) -> Result<Self, String> {
        match value {
            Value::Image(i) => Ok(i.clone()),
            other => Err(wrong::<Self>(other)),
        }
    }
}

fn node(id: &'static str, name: &str, category: &str, text: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_category(category)
        .with_description(text)
}

/// Ports by the Rust type they carry.
trait Ports: Sized {
    fn input(self, i: InputDefinition) -> Self;
    fn output(self, o: OutputDefinition) -> Self;
    fn takes<T: Part>(self, id: &'static str, name: &str, text: &str) -> Self {
        self.input(port::<T>(id, name, text))
    }
    fn takes_or<T: Part>(
        self,
        id: &'static str,
        name: &str,
        text: &str,
        default: impl Constant,
    ) -> Self {
        self.input(port::<T>(id, name, text).with_default(default.literal()))
    }
    /// An input few people change.
    fn tuned<T: Part>(
        self,
        id: &'static str,
        name: &str,
        text: &str,
        default: impl Constant,
    ) -> Self {
        self.input(
            port::<T>(id, name, text)
                .with_default(default.literal())
                .advanced(),
        )
    }
    fn gives<T: Part>(self, id: &'static str, name: &str, text: &str) -> Self {
        self.output(
            OutputDefinition::new(PortId::from_static(id), name, T::ty()).with_description(text),
        )
    }
}

fn port<T: Part>(id: &'static str, name: &str, text: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, T::ty()).with_description(text)
}

impl Ports for NodeDefinition {
    fn input(self, i: InputDefinition) -> Self {
        self.with_input(i)
    }
    fn output(self, o: OutputDefinition) -> Self {
        self.with_output(o)
    }
}

/// What a default may be written as.
trait Constant {
    fn literal(self) -> Literal;
}
impl Constant for Literal {
    fn literal(self) -> Literal {
        self
    }
}
impl Constant for f64 {
    fn literal(self) -> Literal {
        Literal::Float(self)
    }
}
impl Constant for i64 {
    fn literal(self) -> Literal {
        Literal::Int(self)
    }
}
impl Constant for bool {
    fn literal(self) -> Literal {
        Literal::Bool(self)
    }
}

/// The default `none` of an optional input.
const NONE: Literal = Literal::Null;

fn text(t: &str) -> Literal {
    Literal::String(t.into())
}

fn millimetres(v: f64) -> Literal {
    Literal::Map(
        [
            ("value".to_owned(), Literal::Float(v)),
            ("unit".to_owned(), Literal::String("mm".into())),
        ]
        .into(),
    )
}

fn degrees(v: f64) -> Literal {
    Literal::Map(
        [
            ("value".to_owned(), Literal::Float(v)),
            ("unit".to_owned(), Literal::String("deg".into())),
        ]
        .into(),
    )
}

type Run = fn(&mut ExecContext<'_>) -> Result<(), NodeError>;

fn add(r: &mut Registrar, definition: NodeDefinition, run: Run) {
    r.register_node(definition, stateless(run));
}

fn get<T: Part>(ctx: &ExecContext<'_>, port: &str) -> Result<T, NodeError> {
    T::from_value(ctx.input_value(port)?)
        .map_err(|e| NodeError::invalid_input(format!("{port}: {e}")))
}

fn put<T: Part>(ctx: &mut ExecContext<'_>, port: &str, value: &T) -> Result<(), NodeError> {
    ctx.set_output(port, value.to_value())
}

fn refuse(code: &str, message: impl Into<String>) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}
