//! A calibration project: its state, the commands that change it and the
//! tasks that compute for it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ov_calib::calibration::{Calibration, Residual, Setup, Status};
use ov_calib::nodes::{Coverage, ResidualSet};
use ov_calib::observation::{Observation, ObservationSet, Recipe};
use ov_calib::record::{Length, Part};
use ov_calib::target::Target;
use ov_core::{CancellationToken, Image, Literal, PortId, Registry, ResourceSummary, Value};
use ov_engine::{Binding, Overwrite, Workflow, export_resource, import_resource};
use serde::{Deserialize, Serialize};

use crate::methods::{Method, MethodKind, kind_of, methods, supplied};
use crate::run::{Outputs, Result, Runner, Source, StudioError};

/// The node of the standard methods chosen when nobody chose.
const DETECTOR: &str = "calib.target.detect";
const ESTIMATOR: &str = "calib.planar.estimate";
const VALIDATE: &str = "calib.calibration.validate";
/// Images kept decoded.
const MAX_IMAGES: usize = 4;
const MAX_UNDO: usize = 100;
/// The status of a view nothing was looked for in yet.
pub const NOT_SEARCHED: &str = "not-searched";

/// A method with its settings.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MethodChoice {
    /// The node type; empty: the standard one.
    #[serde(default)]
    pub node: String,
    /// Settings that differ from their defaults.
    #[serde(default)]
    pub inputs: BTreeMap<String, Literal>,
    /// Settings read from files, by input.
    #[serde(default)]
    pub files: BTreeMap<String, PathBuf>,
}

impl MethodChoice {
    fn to_recipe(&self) -> Recipe {
        let json = |empty: bool, text: serde_json::Result<String>| {
            if empty {
                String::new()
            } else {
                text.unwrap_or_default()
            }
        };
        Recipe {
            node: self.node.clone(),
            inputs: json(self.inputs.is_empty(), serde_json::to_string(&self.inputs)),
            files: json(self.files.is_empty(), serde_json::to_string(&self.files)),
        }
    }

    pub(crate) fn from_recipe(r: &Recipe) -> Result<Self> {
        fn read<T: Default + serde::de::DeserializeOwned>(text: &str) -> Result<T> {
            if text.is_empty() {
                return Ok(T::default());
            }
            serde_json::from_str(text).map_err(|e| {
                StudioError::new(
                    "invalid-observations-file",
                    format!("the settings of a method are not readable: {e}"),
                )
            })
        }
        Ok(Self {
            node: r.node.clone(),
            inputs: read(&r.inputs)?,
            files: read(&r.files)?,
        })
    }

    /// The inputs of the node, as the runner takes them.
    pub(crate) fn sources(&self) -> Result<BTreeMap<PortId, Source>> {
        let id = |k: &String| {
            PortId::new(k).map_err(|e| StudioError::new("unknown-parameter", e.to_string()))
        };
        let mut out = BTreeMap::new();
        for (k, v) in &self.inputs {
            out.insert(id(k)?, Source::Constant(v.clone()));
        }
        for (k, v) in &self.files {
            out.insert(id(k)?, Source::File(v.clone()));
        }
        Ok(out)
    }
}

/// A change of a project.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum StudioCommand {
    /// The project's name and notes.
    Describe {
        name: String,
        notes: String,
    },
    /// The camera and lens as they were set.
    SetSetup {
        setup: SetupView,
    },
    /// Describes the target with a method of kind `target`. Views keep
    /// their images and lose what was found of another target.
    MakeTarget {
        method: MethodChoice,
    },
    /// Reads the target from a file.
    LoadTarget {
        path: PathBuf,
    },
    /// How targets are looked for.
    SetDetector {
        method: MethodChoice,
    },
    /// How the calibration is computed.
    SetEstimator {
        method: MethodChoice,
    },
    /// How the views kept apart judge it.
    SetValidator {
        method: MethodChoice,
    },
    RemoveViews {
        views: Vec<String>,
    },
    /// Moves views to those that only validate, or back.
    SetRole {
        views: Vec<String>,
        validation: bool,
    },
    /// Uses a view or leaves it out, with the reason.
    UseView {
        view: String,
        used: bool,
        #[serde(default)]
        reason: String,
    },
    /// Leaves features of a view out, with the reason.
    ExcludeFeatures {
        view: String,
        features: Vec<i64>,
        #[serde(default)]
        reason: String,
    },
    IncludeFeatures {
        view: String,
        features: Vec<i64>,
    },
    /// Moves a feature to where a person sees it, or adds one the detector
    /// did not find. What it had found is kept.
    PlaceFeature {
        view: String,
        feature: i64,
        at: [f64; 2],
        #[serde(default)]
        reason: String,
    },
    /// Takes a correction back.
    RestoreFeature {
        view: String,
        feature: i64,
    },
    /// Marks the calibration: approved, invalidated …
    SetStatus {
        status: String,
        note: String,
    },
}

/// What takes time.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    /// Reads images, adds them as views and looks for the target.
    AddViews {
        images: Vec<PathBuf>,
        #[serde(default)]
        validation: bool,
    },
    /// Looks for the target again; empty: in every view.
    Detect {
        #[serde(default)]
        views: Vec<String>,
    },
    /// Computes the calibration and validates it with the views kept apart.
    Estimate,
}

/// The set-up as a frontend edits it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetupView {
    pub camera: String,
    pub lens: String,
    pub focus: String,
    pub aperture: String,
    pub focal_setting: String,
    /// 0: unknown.
    pub binning: i64,
    pub orientation: String,
    /// In millimetres.
    pub working_distance: Option<f64>,
    pub notes: String,
}

impl SetupView {
    fn of(s: &Setup) -> Self {
        Self {
            camera: s.camera.clone(),
            lens: s.lens.clone(),
            focus: s.focus.clone(),
            aperture: s.aperture.clone(),
            focal_setting: s.focal_setting.clone(),
            binning: s.binning,
            orientation: s.orientation.clone(),
            working_distance: s
                .working_distance
                .as_ref()
                .and_then(|l| l.metres().ok())
                .map(|m| m * 1e3),
            notes: s.notes.clone(),
        }
    }

    fn into_setup(self) -> Setup {
        Setup {
            camera: self.camera,
            lens: self.lens,
            focus: self.focus,
            aperture: self.aperture,
            focal_setting: self.focal_setting,
            binning: self.binning,
            orientation: self.orientation,
            working_distance: self.working_distance.map(Length::mm),
            notes: self.notes,
        }
    }
}

#[derive(Clone)]
struct View {
    seen: Observation,
    validation: bool,
}

/// What an estimation gave.
#[derive(Clone)]
pub(crate) struct Fit {
    pub calibration: Calibration,
    pub outputs: Arc<Outputs>,
    pub residuals: Vec<Residual>,
    pub checked: Vec<Residual>,
    /// Why the views kept apart could not validate it.
    problem: Option<StudioError>,
    /// What it was computed from.
    basis: String,
}

#[derive(Clone)]
pub(crate) struct Project {
    name: String,
    notes: String,
    setup: Setup,
    pub target: Option<Target>,
    detector: MethodChoice,
    estimator: MethodChoice,
    validator: MethodChoice,
    views: Vec<View>,
    pub fit: Option<Fit>,
}

impl Project {
    fn empty() -> Self {
        let standard = |node: &str| MethodChoice {
            node: node.into(),
            ..MethodChoice::default()
        };
        Self {
            name: String::new(),
            notes: String::new(),
            setup: Setup::unknown(),
            target: None,
            detector: standard(DETECTOR),
            estimator: standard(ESTIMATOR),
            validator: standard(VALIDATE),
            views: Vec::new(),
            fit: None,
        }
    }

    pub fn view(&self, name: &str) -> Result<&Observation> {
        self.views
            .iter()
            .find(|v| v.seen.view == name)
            .map(|v| &v.seen)
            .ok_or_else(|| unknown_view(name))
    }

    fn view_mut(&mut self, name: &str) -> Result<&mut View> {
        self.views
            .iter_mut()
            .find(|v| v.seen.view == name)
            .ok_or_else(|| unknown_view(name))
    }

    fn part(&self, validation: bool) -> Vec<Observation> {
        self.views
            .iter()
            .filter(|v| v.validation == validation)
            .map(|v| v.seen.clone())
            .collect()
    }

    /// Identifies what a calibration is computed from.
    fn basis(&self) -> String {
        let text = serde_json::to_string(&(
            &self.target,
            &self.estimator,
            &self.validator,
            self.part(false),
            self.part(true),
            &self.setup,
        ));
        ov_core::checksum::sha256_text(text.unwrap_or_default().as_bytes())
    }

    fn set(&self) -> Result<ObservationSet> {
        Ok(ObservationSet {
            name: self.name.clone(),
            target: self.target.clone().ok_or_else(no_target)?,
            fitting: self.part(false),
            validation: self.part(true),
            detection: self.detector.to_recipe(),
            estimation: self.estimator.to_recipe(),
            checking: self.validator.to_recipe(),
            setup: self.setup.clone(),
            notes: self.notes.clone(),
        })
    }
}

fn unknown_view(name: &str) -> StudioError {
    StudioError::new("unknown-view", format!("there is no view `{name}`"))
}

fn no_target() -> StudioError {
    StudioError::new("no-target", "describe the calibration target first")
}

fn bad_view(e: String) -> StudioError {
    StudioError::new("invalid-observation", e)
}

/// A path as it is stored and shown. The prefix Windows gives resolved
/// paths is left out: with slashes it would name nothing.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    let plain = text
        .strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(&text);
    plain.replace('\\', "/")
}

/// One view as a frontend shows it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewState {
    pub name: String,
    pub image: String,
    pub validation: bool,
    pub width: i64,
    pub height: i64,
    pub detected: bool,
    /// `ok`, `not-searched`, or why the target was not found.
    pub status: String,
    pub detector: String,
    /// Identities of the features found, in the order of their positions.
    pub features: Vec<i64>,
    pub positions: Vec<[f64; 2]>,
    pub included: bool,
    pub excluded: Vec<i64>,
    pub corrected: Vec<i64>,
    pub reason: String,
    pub sharpness: Option<f64>,
    pub contrast: Option<f64>,
    /// Of the last estimation or validation, in pixels.
    pub rms: Option<f64>,
    pub max: Option<f64>,
    /// Another view of the same image file.
    pub duplicate_of: Option<String>,
}

/// The target in a few facts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TargetView {
    pub reference: String,
    pub kind: String,
    pub features: u32,
    pub summary: ResourceSummary,
}

/// A calibration as the project computed it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FitView {
    pub reference: String,
    pub method: String,
    pub status: String,
    pub has_plane: bool,
    pub has_camera: bool,
    /// The symbol of the plane's unit.
    pub unit: String,
    /// Something it was computed from has changed since.
    pub stale: bool,
    pub rms: f64,
    pub max: f64,
    pub points: i64,
    pub excluded: i64,
    pub warnings: Vec<String>,
    /// In pixels, of the views kept apart.
    pub validation_rms: Option<f64>,
    pub validation_max: Option<f64>,
    pub validation_points: Option<i64>,
    /// Root mean square distance on the plane, with its unit.
    pub validation_plane_rms: Option<String>,
    pub validation_warnings: Vec<String>,
    /// Why there is no validation although views were kept apart.
    pub validation_problem: Option<StudioError>,
    /// Everything else, as any resource shows it.
    pub summary: ResourceSummary,
}

/// All a frontend shows of a project.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StudioView {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    pub file: Option<String>,
    pub modified: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub name: String,
    pub notes: String,
    pub setup: SetupView,
    pub target: Option<TargetView>,
    pub detector: MethodChoice,
    pub estimator: MethodChoice,
    pub validator: MethodChoice,
    pub views: Vec<ViewState>,
    pub fit: Option<FitView>,
}

/// How far a task has come, for whoever watches it from another thread.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU32,
    total: AtomicU32,
}

impl Progress {
    /// Steps done and steps in all.
    pub fn get(&self) -> (u32, u32) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }
    fn start(&self, total: usize) {
        self.done.store(0, Ordering::Relaxed);
        self.total
            .store(u32::try_from(total).unwrap_or(u32::MAX), Ordering::Relaxed);
    }
    fn step(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }
}

/// A task taken out of the studio, so that it can run without holding it.
pub struct Prepared {
    runner: Runner,
    project: Project,
    revision: u64,
    task: Task,
}

/// What a task gave, for [`Studio::commit`].
pub struct Done {
    project: Project,
    revision: u64,
    /// Views whose image could not be read or used, with the reason.
    pub problems: Vec<(String, StudioError)>,
}

/// Where a calibration was saved.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SavedCalibration {
    pub path: PathBuf,
    pub reference: String,
    pub checksum: String,
}

/// A calibration project being worked on.
pub struct Studio {
    runner: Runner,
    project: Project,
    revision: u64,
    saved: u64,
    file: Option<PathBuf>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    images: Vec<(PathBuf, Image)>,
    decider: Decider,
}

impl Studio {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            runner: Runner::new(registry, Path::new(".")),
            project: Project::empty(),
            revision: 0,
            saved: 0,
            file: None,
            undo: Vec::new(),
            redo: Vec::new(),
            images: Vec::new(),
            decider: Decider::Person,
        }
    }

    /// Who makes the changes from now on; an agent may not take the
    /// decisions of a person (`may_set_status`).
    pub fn set_decider(&mut self, by: Decider) {
        self.decider = by;
    }

    /// Opens an observation file as a project.
    pub fn open(registry: Arc<Registry>, path: &Path) -> Result<Self> {
        let (value, _) = import_resource(&registry, path)?;
        let set = ObservationSet::from_value(&value)
            .map_err(|e| StudioError::new("wrong-resource-type", e))?;
        let folder = path.parent().unwrap_or(Path::new("")).to_owned();
        let mut s = Self::new(registry);
        s.runner.base = if folder.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            folder
        };
        let project = Project {
            name: set.name,
            notes: set.notes,
            setup: set.setup,
            target: Some(set.target),
            detector: MethodChoice::from_recipe(&set.detection)?,
            estimator: MethodChoice::from_recipe(&set.estimation)?,
            validator: MethodChoice::from_recipe(&set.checking)?,
            views: set
                .fitting
                .into_iter()
                .map(|v| (v, false))
                .chain(set.validation.into_iter().map(|v| (v, true)))
                .map(|(seen, validation)| View { seen, validation })
                .collect(),
            fit: None,
        };
        let empty = Project::empty();
        s.project = project;
        if s.project.detector.node.is_empty() {
            s.project.detector = empty.detector;
        }
        if s.project.estimator.node.is_empty() {
            s.project.estimator = empty.estimator;
        }
        if s.project.validator.node.is_empty() {
            s.project.validator = empty.validator;
        }
        s.file = Some(path.to_owned());
        Ok(s)
    }

    pub fn registry(&self) -> &Arc<Registry> {
        self.runner.registry()
    }

    pub fn runner(&self) -> &Runner {
        &self.runner
    }

    pub(crate) fn project(&self) -> &Project {
        &self.project
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn target(&self) -> Option<&Target> {
        self.project.target.as_ref()
    }

    /// The last calibration, stale or not.
    pub fn calibration(&self) -> Option<&Calibration> {
        self.project.fit.as_ref().map(|f| &f.calibration)
    }

    /// Every method of the registry.
    pub fn methods(&self) -> Vec<Method> {
        methods(self.registry())
    }

    fn set(&mut self, project: Project) -> StudioView {
        self.undo
            .push(std::mem::replace(&mut self.project, project));
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.revision += 1;
        self.view()
    }

    pub fn undo(&mut self) -> Result<StudioView> {
        let last = self
            .undo
            .pop()
            .ok_or_else(|| StudioError::new("nothing-to-undo", "there is nothing to undo"))?;
        self.redo.push(std::mem::replace(&mut self.project, last));
        self.revision += 1;
        Ok(self.view())
    }

    pub fn redo(&mut self) -> Result<StudioView> {
        let next = self
            .redo
            .pop()
            .ok_or_else(|| StudioError::new("nothing-to-undo", "there is nothing to redo"))?;
        self.undo.push(std::mem::replace(&mut self.project, next));
        self.revision += 1;
        Ok(self.view())
    }

    /// Applies a change made for the revision `expected`, all or nothing.
    pub fn apply(&mut self, command: &StudioCommand, expected: u64) -> Result<StudioView> {
        self.check_revision(expected)?;
        let mut p = self.project.clone();
        self.change(&mut p, command)?;
        Ok(self.set(p))
    }

    /// Applies several commands as one change, or none of them. With
    /// `dry_run` the answer is what would be, and nothing changes.
    pub fn apply_all(
        &mut self,
        commands: &[StudioCommand],
        expected: u64,
        dry_run: bool,
    ) -> Result<StudioView> {
        self.check_revision(expected)?;
        let mut p = self.project.clone();
        for c in commands {
            self.change(&mut p, c)?;
        }
        if dry_run {
            let now = std::mem::replace(&mut self.project, p);
            let v = self.view();
            self.project = now;
            return Ok(v);
        }
        if commands.is_empty() {
            return Ok(self.view());
        }
        Ok(self.set(p))
    }

    /// Where relative paths of a project without a file start.
    pub fn set_base(&mut self, base: &Path) {
        self.runner.base = base.to_owned();
    }

    /// The limits of every run the project makes.
    pub fn set_budget(&mut self, budget: ov_engine::Budget) {
        self.runner.budget = budget;
    }

    fn check_revision(&self, expected: u64) -> Result<()> {
        if expected == self.revision {
            return Ok(());
        }
        Err(StudioError::new(
            "stale-revision",
            format!(
                "the project is at revision {}, the change was made for {expected}",
                self.revision
            ),
        ))
    }

    fn change(&self, p: &mut Project, command: &StudioCommand) -> Result<()> {
        match command {
            StudioCommand::Describe { name, notes } => {
                p.name = name.clone();
                p.notes = notes.clone();
            }
            StudioCommand::SetSetup { setup } => p.setup = setup.clone().into_setup(),
            StudioCommand::MakeTarget { method } => {
                self.check_method(method, MethodKind::Target)?;
                let out =
                    self.runner
                        .run(&method.node, &method.sources()?, &CancellationToken::new())?;
                retarget(p, output::<Target>(&out)?);
            }
            StudioCommand::LoadTarget { path } => {
                let (value, _) = import_resource(self.registry(), &self.resolve(path))?;
                let t = Target::from_value(&value)
                    .map_err(|e| StudioError::new("wrong-resource-type", e))?;
                retarget(p, t);
            }
            StudioCommand::SetDetector { method } => {
                self.check_method(method, MethodKind::Detector)?;
                p.detector = method.clone();
            }
            StudioCommand::SetEstimator { method } => {
                self.check_method(method, MethodKind::Estimator)?;
                p.estimator = method.clone();
            }
            StudioCommand::SetValidator { method } => {
                self.check_method(method, MethodKind::Validator)?;
                p.validator = method.clone();
            }
            StudioCommand::RemoveViews { views } => {
                for v in views {
                    p.view(v)?;
                }
                p.views.retain(|v| !views.contains(&v.seen.view));
            }
            StudioCommand::SetRole { views, validation } => {
                for v in views {
                    p.view_mut(v)?.validation = *validation;
                }
            }
            StudioCommand::UseView { view, used, reason } => {
                let v = &mut p.view_mut(view)?.seen;
                if *used {
                    v.include(&[]);
                } else {
                    v.exclude(&[], reason).map_err(bad_view)?;
                }
            }
            StudioCommand::ExcludeFeatures {
                view,
                features,
                reason,
            } => {
                if features.is_empty() {
                    return Err(bad_view("name the features to leave out".into()));
                }
                p.view_mut(view)?
                    .seen
                    .exclude(features, reason)
                    .map_err(bad_view)?;
            }
            StudioCommand::IncludeFeatures { view, features } => {
                if features.is_empty() {
                    return Err(bad_view("name the features to use again".into()));
                }
                p.view_mut(view)?.seen.include(features);
            }
            StudioCommand::PlaceFeature {
                view,
                feature,
                at,
                reason,
            } => {
                let target = p.target.clone().ok_or_else(no_target)?;
                p.view_mut(view)?
                    .seen
                    .place(&target, *feature, *at, reason)
                    .map_err(bad_view)?;
            }
            StudioCommand::RestoreFeature { view, feature } => {
                p.view_mut(view)?.seen.restore(*feature).map_err(bad_view)?;
            }
            StudioCommand::SetStatus { status, note } => {
                let status = Status::from_id(status).ok_or_else(|| {
                    StudioError::new("unknown-status", format!("`{status}` is no status"))
                })?;
                may_set_status(self.decider, status)?;
                let fit = p.fit.as_mut().ok_or_else(no_calibration)?;
                fit.calibration = with_status(&self.runner, &fit.calibration, status, note)?;
            }
        }
        Ok(())
    }

    fn check_method(&self, m: &MethodChoice, kind: MethodKind) -> Result<()> {
        let d = self.runner.definition(&m.node)?;
        if kind_of(d) != Some(kind) {
            return Err(StudioError::new(
                "unknown-method",
                format!("`{}` is no method of this kind", m.node),
            ));
        }
        for name in m.inputs.keys().chain(m.files.keys()) {
            match d.input(name) {
                None => {
                    return Err(StudioError::new(
                        "unknown-parameter",
                        format!("{} has no input `{name}`", m.node),
                    ));
                }
                Some(i) if supplied(kind, i) => {
                    return Err(StudioError::new(
                        "unknown-parameter",
                        format!("the project supplies `{name}`"),
                    ));
                }
                Some(i) => {
                    if let Some(l) = m.inputs.get(name) {
                        self.registry().value_from_literal(l, &i.ty).map_err(|e| {
                            StudioError::new("invalid-parameter", format!("{name}: {e}"))
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    fn resolve(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            path.to_owned()
        } else {
            self.runner.base.join(path)
        }
    }

    // ------------------------------------------------------------ tasks

    /// Takes a task out, to run it without holding the studio.
    pub fn prepare(&self, task: Task) -> Prepared {
        Prepared {
            runner: self.runner.clone(),
            project: self.project.clone(),
            revision: self.revision,
            task,
        }
    }

    /// Accepts what a task gave, unless the project changed meanwhile.
    pub fn commit(&mut self, done: Done) -> Result<StudioView> {
        if done.revision != self.revision {
            return Err(StudioError::new(
                "stale-revision",
                "the project was changed while this was computed",
            ));
        }
        Ok(self.set(done.project))
    }

    /// Prepares, runs and commits a task.
    pub fn run(
        &mut self,
        task: Task,
        cancel: &CancellationToken,
    ) -> Result<(StudioView, Vec<(String, StudioError)>)> {
        let mut done = self.prepare(task).run(cancel, &Progress::default())?;
        let problems = std::mem::take(&mut done.problems);
        Ok((self.commit(done)?, problems))
    }

    // ------------------------------------------------------------ files

    /// Saves the project as an observation file; image paths become
    /// relative to it where they can.
    pub fn save(&mut self, path: &Path, overwrite: Overwrite) -> Result<StudioView> {
        let folder = path.parent().unwrap_or(Path::new("")).to_owned();
        let mut moved = self.project.clone();
        for v in &mut moved.views {
            let image = self.resolve(Path::new(&v.seen.image));
            if !v.seen.image.is_empty() {
                v.seen.image = shown(&relative(&folder, &image));
            }
        }
        for m in [
            &mut moved.detector,
            &mut moved.estimator,
            &mut moved.validator,
        ] {
            for f in m.files.values_mut() {
                *f = PathBuf::from(shown(&relative(&folder, &self.resolve(f))));
            }
        }
        let mode = if self.file.as_deref() == Some(path) {
            Overwrite::Replace
        } else {
            overwrite
        };
        export_resource(self.registry(), &moved.set()?.to_value(), path, mode)?;
        if let Some(fit) = &mut moved.fit {
            // Only how paths are written has changed.
            if fit.basis == self.project.basis() {
                fit.basis = String::new();
            }
        }
        let basis = moved.basis();
        if let Some(fit) = &mut moved.fit
            && fit.basis.is_empty()
        {
            fit.basis = basis;
        }
        self.project = moved;
        self.undo.clear();
        self.redo.clear();
        self.runner.base = if folder.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            folder
        };
        self.file = Some(path.to_owned());
        self.revision += 1;
        self.saved = self.revision;
        Ok(self.view())
    }

    /// Saves the calibration with who made it and when. Refuses a stale
    /// one, and to replace a file unless told to.
    pub fn save_calibration(
        &mut self,
        path: &Path,
        about: &About,
        overwrite: Overwrite,
    ) -> Result<SavedCalibration> {
        let fit = self.project.fit.as_ref().ok_or_else(no_calibration)?;
        if fit.basis != self.project.basis() {
            return Err(StudioError::new(
                "calibration-out-of-date",
                "the views or settings have changed since it was computed: compute it again",
            ));
        }
        let mut c = fit.calibration.clone();
        for (to, from) in [
            (&mut c.name, &about.name),
            (&mut c.author, &about.author),
            (&mut c.created, &about.created),
            (&mut c.notes, &about.notes),
        ] {
            if !from.is_empty() {
                to.clone_from(from);
            }
        }
        let c = c.sealed();
        let raised = match (about.height.trim(), about.height_uncertainty.trim()) {
            ("", "") => None,
            ("", _) | (_, "") => {
                return Err(StudioError::new(
                    "incomplete-height",
                    "a height needs its standard uncertainty (0 mm if it is exact), and the \
                     other way round",
                ));
            }
            (height, uncertainty) => {
                let length =
                    |t: &str| Length::parse(t).map_err(|e| StudioError::new("invalid-argument", e));
                let (h, u) = (length(height)?, length(uncertainty)?);
                let r = c.at_height(&h, &u);
                Some(r.map_err(|e| StudioError::new(e.code, e.message))?)
            }
        };
        let c = raised.clone().unwrap_or(c);
        export_resource(self.registry(), &c.to_value(), path, overwrite)?;
        // The plane's own calibration stays the one on screen.
        if let Some(fit) = self.project.fit.as_mut().filter(|_| raised.is_none()) {
            fit.calibration = c.clone();
        }
        self.revision += 1;
        Ok(SavedCalibration {
            path: path.to_owned(),
            reference: c.reference(),
            checksum: c.checksum,
        })
    }

    /// Saves the target as a file of its own.
    pub fn save_target(&self, path: &Path, overwrite: Overwrite) -> Result<()> {
        let t = self.project.target.as_ref().ok_or_else(no_target)?;
        export_resource(self.registry(), &t.to_value(), path, overwrite)?;
        Ok(())
    }

    /// The estimation as an ordinary workflow that starts from the saved
    /// observation file, named `observations` as the workflow will see it.
    pub fn recalibration_workflow(&self, observations: &str) -> Result<Workflow> {
        recalibration(&self.runner, &self.project.estimator, observations)
    }

    // ------------------------------------------------------------ images

    /// The image of a view, read again when it is not at hand.
    pub fn image(&mut self, view: &str, cancel: &CancellationToken) -> Result<Image> {
        let path = PathBuf::from(&self.project.view(view)?.image);
        if let Some(i) = self.images.iter().position(|(p, _)| *p == path) {
            let hit = self.images.remove(i);
            self.images.push(hit);
        } else {
            let image = self.runner.image(&path, cancel)?;
            if self.images.len() >= MAX_IMAGES {
                self.images.remove(0);
            }
            self.images.push((path, image));
        }
        self.images
            .last()
            .map(|(_, i)| i.clone())
            .ok_or_else(|| StudioError::new("internal", "no image"))
    }

    // ------------------------------------------------------------ view

    pub fn view(&self) -> StudioView {
        let p = &self.project;
        let basis = p.fit.as_ref().map(|_| p.basis());
        let errors = p
            .fit
            .as_ref()
            .map(|f| errors_by_view(f))
            .unwrap_or_default();
        let mut files: BTreeMap<&str, &str> = BTreeMap::new();
        let mut duplicates = BTreeMap::new();
        for v in &p.views {
            if v.seen.image_checksum.is_empty() {
                continue;
            }
            match files.get(v.seen.image_checksum.as_str()) {
                Some(first) => {
                    duplicates.insert(v.seen.view.as_str(), (*first).to_owned());
                }
                None => {
                    files.insert(&v.seen.image_checksum, &v.seen.view);
                }
            }
        }
        StudioView {
            revision: self.revision,
            file: self.file.as_deref().map(shown),
            modified: self.revision != self.saved,
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            name: p.name.clone(),
            notes: p.notes.clone(),
            setup: SetupView::of(&p.setup),
            target: p.target.as_ref().map(|t| TargetView {
                reference: t.reference(),
                kind: t.kind.id().to_owned(),
                features: u32::try_from(t.points.xy.len()).unwrap_or(u32::MAX),
                summary: self.summary(&t.to_value()),
            }),
            detector: p.detector.clone(),
            estimator: p.estimator.clone(),
            validator: p.validator.clone(),
            views: p
                .views
                .iter()
                .map(|v| {
                    let o = &v.seen;
                    let e = errors.get(o.view.as_str());
                    ViewState {
                        name: o.view.clone(),
                        image: o.image.clone(),
                        validation: v.validation,
                        width: o.image_width,
                        height: o.image_height,
                        detected: o.detected,
                        status: o.status.clone(),
                        detector: o.detector.clone(),
                        features: o.ids.clone(),
                        positions: o.image_points.xy.clone(),
                        included: o.included,
                        excluded: o.excluded_ids.clone(),
                        corrected: o.corrected_ids.clone(),
                        reason: o.reason.clone(),
                        sharpness: o.sharpness,
                        contrast: o.contrast,
                        rms: e.map(|e| e.0),
                        max: e.map(|e| e.1),
                        duplicate_of: duplicates.get(o.view.as_str()).cloned(),
                    }
                })
                .collect(),
            fit: p.fit.as_ref().map(|f| {
                let c = &f.calibration;
                let v = c.validation.as_ref();
                FitView {
                    reference: c.reference(),
                    method: c.method.clone(),
                    status: c.status.id().to_owned(),
                    has_plane: c.homography.is_some(),
                    has_camera: c.camera.is_some(),
                    unit: c.unit.unit.clone(),
                    stale: basis.as_deref() != Some(f.basis.as_str()),
                    rms: c.fit.rms,
                    max: c.fit.max,
                    points: c.fit.points,
                    excluded: c.fit.excluded,
                    warnings: c.fit.warnings.clone(),
                    validation_rms: v.map(|q| q.rms),
                    validation_max: v.map(|q| q.max),
                    validation_points: v.map(|q| q.points),
                    validation_plane_rms: v
                        .and_then(|q| q.plane_rms.as_ref())
                        .map(|l| format!("{:.4} {}", l.value, l.unit)),
                    validation_warnings: v.map(|q| q.warnings.clone()).unwrap_or_default(),
                    validation_problem: f.problem.clone(),
                    summary: self.summary(&c.to_value()),
                }
            }),
        }
    }

    fn summary(&self, v: &Value) -> ResourceSummary {
        v.value_type()
            .id()
            .and_then(|id| self.registry().resource_format(id))
            .map(|f| f.codec.summarize(v))
            .unwrap_or_default()
    }
}

/// Who made a calibration, when, and what it is called.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct About {
    pub name: String,
    pub author: String,
    /// The date.
    pub created: String,
    pub notes: String,
    /// How much nearer to the camera than the target the measured surface
    /// is (`5 mm`, negative: further away); empty: the target's plane. The
    /// file then holds a calibration of its own for that surface
    /// ([`Calibration::at_height`]).
    pub height: String,
    /// The standard uncertainty of that height (`0.05 mm`); needed with it.
    pub height_uncertainty: String,
}

fn no_calibration() -> StudioError {
    StudioError::new("no-calibration", "compute the calibration first")
}

/// Another target: what was found of the old one means nothing any more.
fn retarget(p: &mut Project, t: Target) {
    if p.target.as_ref() == Some(&t) {
        return;
    }
    for v in &mut p.views {
        let old = &v.seen;
        let mut o = Observation::missing(
            &t,
            &old.image_points.frame,
            [
                u32::try_from(old.image_width).unwrap_or(1),
                u32::try_from(old.image_height).unwrap_or(1),
            ],
            NOT_SEARCHED,
        );
        o.view.clone_from(&old.view);
        o.image.clone_from(&old.image);
        o.image_checksum.clone_from(&old.image_checksum);
        o.notes.clone_from(&old.notes);
        v.seen = o;
    }
    p.target = Some(t);
    p.fit = None;
}

/// The first output of a type.
fn output<T: Part>(out: &Outputs) -> Result<T> {
    out.values()
        .find(|v| v.value_type() == T::ty())
        .ok_or_else(|| StudioError::new("internal", format!("the method gave no `{}`", T::ty())))
        .and_then(|v| T::from_value(v).map_err(|e| StudioError::new("internal", e)))
}

/// Who asks for a change of status. An agent (a program acting for a
/// person, such as an AI assistant) may withdraw trust, never give it:
/// invalidating and recommending recalibration stop or warn whatever uses
/// the calibration, while approving, validating and setting it back to
/// fitted are a person's decisions, refused here whatever program asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decider {
    Person,
    Agent,
}

/// Refuses what the decider may not set, with `person-required`.
pub fn may_set_status(by: Decider, status: Status) -> Result<()> {
    if by == Decider::Agent && !matches!(status, Status::Invalidated | Status::Recalibrate) {
        return Err(StudioError::new(
            "person-required",
            format!(
                "only a person may set a calibration to `{}`; an agent may only invalidate it or recommend recalibration",
                status.id()
            ),
        ));
    }
    Ok(())
}

pub(crate) fn with_status(
    runner: &Runner,
    c: &Calibration,
    status: Status,
    note: &str,
) -> Result<Calibration> {
    let port = |p: &str| PortId::new(p).map_err(|e| StudioError::new("internal", e.to_string()));
    let out = runner.run(
        "calib.calibration.set_status",
        &[
            (port("calibration")?, Source::Value(c.to_value())),
            (port("status")?, Source::Value(status.to_value())),
            (port("note")?, Source::Value(note.to_owned().to_value())),
        ]
        .into(),
        &CancellationToken::new(),
    )?;
    output(&out)
}

/// Root mean square and largest error of each view, of fit and validation.
fn errors_by_view(f: &Fit) -> BTreeMap<&str, (f64, f64)> {
    let mut sums: BTreeMap<&str, (f64, f64, u32)> = BTreeMap::new();
    for r in f.residuals.iter().chain(&f.checked).filter(|r| r.used) {
        let e = sums.entry(&r.view).or_default();
        *e = (e.0 + r.error * r.error, e.1.max(r.error), e.2 + 1);
    }
    sums.into_iter()
        .map(|(k, (s, m, n))| (k, ((s / f64::from(n)).sqrt(), m)))
        .collect()
}

fn relative(folder: &Path, file: &Path) -> PathBuf {
    let absolute = |p: &Path| {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        PathBuf::from(shown(&p))
    };
    let (folder, file) = (absolute(folder), absolute(file));
    file.strip_prefix(&folder)
        .map(Path::to_owned)
        .unwrap_or(file)
}

/// The workflow that computes a calibration from an observation file.
pub(crate) fn recalibration(
    runner: &Runner,
    estimator: &MethodChoice,
    observations: &str,
) -> Result<Workflow> {
    let d = runner.definition(&estimator.node)?.clone();
    let views = d
        .inputs
        .iter()
        .find(|i| supplied(MethodKind::Estimator, i))
        .ok_or_else(|| StudioError::new("unknown-method", "it takes no views"))?;
    let (mut w, _) = runner.workflow(&estimator.node, &estimator.sources()?)?;
    let internal = |e: ov_core::IdError| StudioError::new("internal", e.to_string());
    let node = |id: &str| ov_core::NodeId::new(id).map_err(internal);
    let port = |id: &str| PortId::new(id).map_err(internal);
    let connect = |n: &str, p: &str| -> Result<Binding> {
        Ok(Binding::Connection {
            node: node(n)?,
            port: port(p)?,
        })
    };
    let mut estimate = w
        .nodes
        .remove(&node("node")?)
        .ok_or_else(|| StudioError::new("internal", "no node"))?;
    estimate
        .inputs
        .insert(views.id.clone(), connect("observations", "fitting")?);
    w.nodes.insert(node("estimate")?, estimate);
    let add = |w: &mut Workflow, id: &str, ty: &str, inputs| -> Result<()> {
        let d = runner.definition(ty)?;
        w.nodes.insert(node(id)?, crate::run::instance(d, inputs));
        Ok(())
    };
    add(
        &mut w,
        "observations",
        "calib.observation.load",
        [(
            port("path")?,
            Binding::Const(Literal::String(observations.to_owned())),
        )]
        .into(),
    )?;
    for o in w.outputs.values_mut() {
        o.source.node = node("estimate")?;
    }
    w.name = "Recalibration".into();
    w.description = "Computes a calibration again from stored observations.".into();
    Ok(w)
}

impl Prepared {
    /// Computes. Cancelling gives the error `cancelled` and changes
    /// nothing.
    pub fn run(mut self, cancel: &CancellationToken, progress: &Progress) -> Result<Done> {
        let mut problems = Vec::new();
        match std::mem::replace(&mut self.task, Task::Estimate) {
            Task::AddViews { images, validation } => {
                self.add(&images, validation, cancel, progress, &mut problems)?;
            }
            Task::Detect { views } => {
                for v in &views {
                    self.project.view(v)?;
                }
                let wanted: Vec<usize> = (0..self.project.views.len())
                    .filter(|i| {
                        views.is_empty() || views.contains(&self.project.views[*i].seen.view)
                    })
                    .collect();
                progress.start(wanted.len());
                for i in wanted {
                    let name = self.project.views[i].seen.view.clone();
                    let path = PathBuf::from(&self.project.views[i].seen.image);
                    match self.runner.image(&path, cancel) {
                        Ok(image) => self.detect(i, image, cancel)?,
                        Err(e) if e.code == "cancelled" => return Err(e),
                        Err(e) => problems.push((name, e)),
                    }
                    progress.step();
                }
            }
            Task::Estimate => {
                progress.start(1);
                let fit = self.estimate(cancel)?;
                self.project.fit = Some(fit);
                progress.step();
            }
        }
        Ok(Done {
            project: self.project,
            revision: self.revision,
            problems,
        })
    }

    fn add(
        &mut self,
        images: &[PathBuf],
        validation: bool,
        cancel: &CancellationToken,
        progress: &Progress,
        problems: &mut Vec<(String, StudioError)>,
    ) -> Result<()> {
        let target = self.project.target.clone().ok_or_else(no_target)?;
        progress.start(images.len());
        let mut names: BTreeSet<String> = self
            .project
            .views
            .iter()
            .map(|v| v.seen.view.clone())
            .collect();
        for path in images {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file = if path.is_absolute() {
                path.clone()
            } else {
                self.runner.base.join(path)
            };
            let read = std::fs::read(&file)
                .map_err(|e| StudioError::new("resource-unreadable", e.to_string()))
                .and_then(|bytes| Ok((bytes, self.runner.image(path, cancel)?)));
            let (bytes, image) = match read {
                Ok(r) => r,
                Err(e) if e.code == "cancelled" => return Err(e),
                Err(e) => {
                    problems.push((shown(path), e));
                    progress.step();
                    continue;
                }
            };
            let mut name = stem.clone();
            let mut n = 2;
            while !names.insert(name.clone()) {
                name = format!("{stem} ({n})");
                n += 1;
            }
            let mut seen = Observation::missing(
                &target,
                image.frame(),
                [image.width(), image.height()],
                NOT_SEARCHED,
            );
            seen.view = name;
            seen.image = shown(path);
            seen.image_checksum = ov_core::checksum::sha256_text(&bytes);
            self.project.views.push(View { seen, validation });
            self.detect(self.project.views.len() - 1, image, cancel)?;
            progress.step();
        }
        Ok(())
    }

    /// Looks for the target in the image of view `i`.
    fn detect(&mut self, i: usize, image: Image, cancel: &CancellationToken) -> Result<()> {
        let target = self.project.target.clone().ok_or_else(no_target)?;
        let method = &self.project.detector;
        let d = self.runner.definition(&method.node)?;
        let mut inputs = method.sources()?;
        let old = &self.project.views[i].seen;
        for input in &d.inputs {
            if !supplied(MethodKind::Detector, input) {
                continue;
            }
            let v = if input.ty == Target::ty() {
                target.to_value()
            } else if input.ty == String::ty() {
                old.view.to_value()
            } else {
                Value::Image(image.clone())
            };
            inputs.insert(input.id.clone(), Source::Value(v));
        }
        let out = self.runner.run(&method.node, &inputs, cancel)?;
        let mut seen: Observation = output(&out)?;
        seen.view.clone_from(&old.view);
        seen.image.clone_from(&old.image);
        seen.image_checksum.clone_from(&old.image_checksum);
        seen.notes.clone_from(&old.notes);
        seen.check().map_err(bad_view)?;
        self.project.views[i].seen = seen;
        Ok(())
    }

    fn estimate(&self, cancel: &CancellationToken) -> Result<Fit> {
        let p = &self.project;
        p.target.as_ref().ok_or_else(no_target)?;
        // The same photograph on both sides validates nothing.
        for v in p.views.iter().filter(|v| v.validation) {
            if let Some(same) = p.views.iter().find(|o| {
                !o.validation
                    && !o.seen.image_checksum.is_empty()
                    && o.seen.image_checksum == v.seen.image_checksum
            }) {
                return Err(StudioError::new(
                    "validation-not-independent",
                    format!(
                        "`{}` and `{}` are the same image: it cannot both make the calibration \
                         and check it",
                        same.seen.view, v.seen.view
                    ),
                ));
            }
        }
        let d = self.runner.definition(&p.estimator.node)?;
        let views = d
            .inputs
            .iter()
            .find(|i| supplied(MethodKind::Estimator, i))
            .ok_or_else(|| StudioError::new("unknown-method", "it takes no views"))?;
        let mut inputs = p.estimator.sources()?;
        inputs.insert(views.id.clone(), Source::Value(p.part(false).to_value()));
        let out = self.runner.run(&p.estimator.node, &inputs, cancel)?;
        let mut calibration: Calibration = output(&out)?;
        calibration.setup = p.setup.clone();
        calibration = calibration.sealed();
        let residuals = output::<ResidualSet>(&out)
            .map(|r| r.items)
            .unwrap_or_default();
        let kept: Vec<Observation> = p
            .part(true)
            .into_iter()
            .filter(|v| v.detected && v.included)
            .collect();
        let (mut checked, mut problem) = (Vec::new(), None);
        if !kept.is_empty() {
            match self.validate(&calibration, &kept, cancel) {
                Ok((c, r)) => {
                    calibration = c;
                    checked = r;
                }
                Err(e) if e.code == "cancelled" => return Err(e),
                Err(e) => problem = Some(e),
            }
        }
        Ok(Fit {
            calibration,
            outputs: Arc::new(out),
            residuals,
            checked,
            problem,
            basis: p.basis(),
        })
    }

    fn validate(
        &self,
        c: &Calibration,
        views: &[Observation],
        cancel: &CancellationToken,
    ) -> Result<(Calibration, Vec<Residual>)> {
        validate(
            &self.runner,
            c,
            views,
            &self.project.validator,
            &self.project.estimator,
            cancel,
        )
    }
}

/// Validates with views. A setting both methods know, such as the diameter
/// of a circle target, is the estimator's unless the validator has its own,
/// so that both predict the same thing.
pub(crate) fn validate(
    runner: &Runner,
    c: &Calibration,
    views: &[Observation],
    validator: &MethodChoice,
    estimator: &MethodChoice,
    cancel: &CancellationToken,
) -> Result<(Calibration, Vec<Residual>)> {
    let node = if validator.node.is_empty() {
        VALIDATE
    } else {
        &validator.node
    };
    let d = runner.definition(node)?;
    let mut inputs = validator.sources()?;
    for (port, source) in estimator.sources()? {
        if d.input(port.as_str())
            .is_some_and(|i| !supplied(MethodKind::Validator, i))
        {
            inputs.entry(port).or_insert(source);
        }
    }
    for i in d
        .inputs
        .iter()
        .filter(|i| supplied(MethodKind::Validator, i))
    {
        let v = if i.ty == Calibration::ty() {
            c.to_value()
        } else {
            views.to_vec().to_value()
        };
        inputs.insert(i.id.clone(), Source::Value(v));
    }
    let out = runner.run(node, &inputs, cancel)?;
    let residuals = output::<ResidualSet>(&out)
        .map(|r| r.items)
        .unwrap_or_default();
    Ok((output(&out)?, residuals))
}

/// Coverage of the fit, for display.
pub(crate) fn coverage(f: &Fit) -> Coverage {
    let seen: Vec<[f64; 2]> = f
        .residuals
        .iter()
        .filter(|r| r.used)
        .map(|r| r.observed.xy())
        .collect();
    Coverage::of(&f.calibration, &seen)
}
