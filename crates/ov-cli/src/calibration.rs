//! `ov calibration`: the calibration studio without a screen. Every
//! command is a few calls of `ov-calib-studio`, which the desktop and MCP
//! use as well; nothing is computed here.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use ov_calib_studio::scenes::{SceneSet, write_scenes};
use ov_calib_studio::{
    About, Correction, JudgingViews, MeasureRequest, MeasureTool, MethodChoice, MethodKind,
    Progress, Runner, Source, Studio, StudioCommand, StudioError, Task, TransformDirection,
    check_image, compare, correct, mark_calibration, measure_on, methods, read_calibration,
    read_observations, save_calibration, save_png, transform, validate_with,
};
use ov_core::{CancellationToken, Literal, PortId, Registry, Value};
use ov_engine::Overwrite;
use serde::Serialize;

use super::{Failure, describe_resource, print_json, split_assignment};

/// A failure that keeps the studio's stable code.
struct Coded(Failure);

impl From<StudioError> for Coded {
    fn from(e: StudioError) -> Self {
        Self(Failure::new(e.code, e.message))
    }
}

impl From<Failure> for Coded {
    fn from(f: Failure) -> Self {
        Self(f)
    }
}

/// A method of the registry and its settings.
#[derive(clap::Args)]
pub struct MethodArgs {
    /// The node that does it (`ov calibration methods` lists them).
    #[arg(long, value_name = "NODE")]
    method: Option<String>,
    /// A setting: JSON, a word, or a quantity such as `8 mm`. Repeatable.
    #[arg(long = "set", short = 's', value_name = "ID=VALUE")]
    settings: Vec<String>,
    /// A setting read from a resource file. Repeatable.
    #[arg(long = "file", value_name = "ID=FILE")]
    files: Vec<String>,
}

#[derive(Subcommand)]
pub enum CalibrationAction {
    /// The ways to describe a target, to find it and to compute a
    /// calibration, extensions' included, with their settings.
    Methods {
        #[arg(long)]
        json: bool,
    },
    /// Describe a calibration target, save it and draw it for printing.
    Target {
        /// The target file to write (`board.ovtarget.json`).
        #[arg(long)]
        to: PathBuf,
        #[command(flatten)]
        method: MethodArgs,
        /// Also draw it: `.svg` in millimetres, or `.png`.
        #[arg(long, value_name = "FILE")]
        draw: Option<PathBuf>,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Look for the target in images and keep what was found as a project
    /// (an observation file). Without images: look again in all of it.
    /// Exit 1 if the target was not found in every image.
    Detect {
        /// The project (`bench.ovobservations.json`), made with --target.
        project: PathBuf,
        /// Images to compute the calibration from.
        images: Vec<PathBuf>,
        /// Images kept apart to validate it. Repeatable.
        #[arg(long = "check", value_name = "IMAGE")]
        check: Vec<PathBuf>,
        /// The target file, for a new project.
        #[arg(long)]
        target: Option<PathBuf>,
        #[command(flatten)]
        method: MethodArgs,
        #[arg(long)]
        json: bool,
    },
    /// Change a project: a studio command as JSON or `@file.json`
    /// (`{"type":"exclude_features","view":"a","features":[3],"reason":"dirt"}`).
    /// Several are applied as one, or none.
    Edit {
        project: PathBuf,
        #[arg(required = true)]
        commands: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Compute the calibration of a project, validate it with the views
    /// kept apart, and save it. Exit 1 if it misses a limit given or the
    /// validation could not be made; then nothing is saved.
    Fit {
        project: PathBuf,
        /// The calibration file to write (`bench.ovcalib.json`).
        #[arg(long)]
        to: Option<PathBuf>,
        #[command(flatten)]
        method: MethodArgs,
        /// Refuse a larger root mean square error of the fit, in pixels.
        #[arg(long, value_name = "PX")]
        max_rms: Option<f64>,
        /// Refuse a larger one of the validation, or none.
        #[arg(long, value_name = "PX")]
        max_validation_rms: Option<f64>,
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long, default_value = "")]
        author: String,
        /// The date (2026-12-31).
        #[arg(long, default_value = "")]
        created: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Judge a calibration with the validation views of a project.
    /// Exit 1 if a limit is missed.
    Validate {
        calibration: PathBuf,
        project: PathBuf,
        /// Use every view: only when none took part in the calibration.
        #[arg(long)]
        all_views: bool,
        #[arg(long, value_name = "PX")]
        max_rms: Option<f64>,
        /// Save the calibration with this validation.
        #[arg(long)]
        to: Option<PathBuf>,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Read a target, project or calibration and say what it holds. With
    /// --image: whether that image can belong to the calibration (exit 1
    /// if not). An invalidated calibration exits 1.
    Inspect {
        file: PathBuf,
        #[arg(long)]
        image: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Positions from the image to the plane or elsewhere. Exit 1 if one
    /// has no answer.
    Transform {
        calibration: PathBuf,
        /// Positions `X,Y`; after `--` if one begins with a minus.
        #[arg(required = true)]
        points: Vec<String>,
        #[arg(long, value_enum, default_value_t = DirectionArg::ImageToPlane)]
        direction: DirectionArg,
        /// Also outside the calibrated region.
        #[arg(long)]
        extrapolate: bool,
        #[arg(long)]
        json: bool,
    },
    /// Measure between positions of the image on the calibrated plane.
    /// With limits: exit 1 unless it conforms.
    Measure {
        calibration: PathBuf,
        #[arg(long, value_enum)]
        tool: ToolArg,
        /// Positions `X,Y` in the image, in the order the tool needs.
        #[arg(required = true)]
        points: Vec<String>,
        /// The standard deviation of each coordinate in pixels.
        #[arg(long, value_name = "PX")]
        sigma: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        lower: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        upper: Option<f64>,
        /// How limits are judged: `simple`, `guarded_acceptance`,
        /// `guarded_rejection` or `uncertainty_interval`.
        #[arg(long)]
        rule: Option<String>,
        #[arg(long)]
        extrapolate: bool,
        #[arg(long)]
        json: bool,
    },
    /// Write a corrected image as PNG.
    Correct {
        calibration: PathBuf,
        image: PathBuf,
        #[arg(long)]
        to: PathBuf,
        #[arg(long, value_enum, default_value_t = CorrectionArg::Plane)]
        what: CorrectionArg,
        #[arg(long)]
        json: bool,
    },
    /// How two calibrations differ, and by how much over the region both
    /// hold in. Exit 1 if more than --max apart or not comparable there.
    Compare {
        first: PathBuf,
        second: PathBuf,
        /// The largest distance allowed, in the first one's plane unit.
        #[arg(long)]
        max: Option<f64>,
        #[arg(long)]
        json: bool,
    },
    /// Approve, invalidate or mark a calibration file.
    Status {
        calibration: PathBuf,
        /// `approved`, `invalidated`, …
        status: String,
        /// Who and why.
        #[arg(long)]
        note: String,
        #[arg(long)]
        json: bool,
    },
    /// The calibration for a surface parallel to its plane: the target lay on
    /// the table, the part is measured on its top. Needs a plane computed
    /// with a camera.
    AtHeight {
        calibration: PathBuf,
        /// How much nearer to the camera the surface is (`5 mm`); negative:
        /// further away.
        #[arg(long, allow_hyphen_values = true)]
        height: String,
        /// The standard uncertainty of the height (`0.05 mm`).
        #[arg(long)]
        uncertainty: String,
        /// The file to write (`*.ovcalib.json`).
        #[arg(long)]
        to: PathBuf,
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Write simulated pictures of a target (and of a flat part) with their
    /// truth, to try a calibration without a camera. They say nothing about
    /// a real one.
    Simulate {
        /// The folder to write into.
        #[arg(long)]
        to: PathBuf,
        #[arg(long, value_enum, default_value_t = SceneArg::Plane)]
        scene: SceneArg,
        /// Width and height.
        #[arg(long, default_value = "640x480", value_name = "WxH")]
        size: String,
        /// The noise's standard deviation as a share of the full range.
        #[arg(long, default_value_t = 0.005)]
        noise: f64,
        #[arg(long)]
        json: bool,
    },
    /// Write the estimation of a project as an ordinary workflow.
    Workflow {
        project: PathBuf,
        #[arg(long)]
        to: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum SceneArg {
    /// A plane, parts on it, and a moved target to validate.
    Plane,
    /// Many views for a camera with lens distortion.
    Camera,
    /// The same lens over a table, and a part 8 mm thick on it.
    Thick,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum DirectionArg {
    ImageToPlane,
    PlaneToImage,
    ImageToUndistorted,
    UndistortedToImage,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum ToolArg {
    Distance,
    PointLine,
    Width,
    Angle,
    Path,
    Area,
    Circle,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum CorrectionArg {
    Plane,
    Undistorted,
    PlaneMask,
    UndistortedMask,
}

impl CalibrationAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Methods { json }
            | Self::Target { json, .. }
            | Self::Detect { json, .. }
            | Self::Edit { json, .. }
            | Self::Fit { json, .. }
            | Self::Validate { json, .. }
            | Self::Inspect { json, .. }
            | Self::Transform { json, .. }
            | Self::Measure { json, .. }
            | Self::Correct { json, .. }
            | Self::Compare { json, .. }
            | Self::Status { json, .. }
            | Self::AtHeight { json, .. }
            | Self::Simulate { json, .. }
            | Self::Workflow { json, .. } => *json,
        }
    }
}

type Outcome = Result<ExitCode, Coded>;

fn refused(code: &'static str, message: String) -> Coded {
    Coded(Failure::new(code, message))
}

fn yes(ok: bool) -> Outcome {
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn mode(overwrite: bool) -> Overwrite {
    if overwrite {
        Overwrite::Replace
    } else {
        Overwrite::Refuse
    }
}

/// Paths of the command line start where it was called; those of a
/// project start at its file.
fn here(path: &Path) -> Result<PathBuf, Failure> {
    std::path::absolute(path).map_err(|e| Failure::new("unreadable-file", e.to_string()))
}

/// `5 mm`.
fn length(text: &str) -> Result<ov_calib::record::Length, Failure> {
    let bad = || {
        Failure::new(
            "invalid-argument",
            format!("`{text}` is no length like `5 mm`"),
        )
    };
    let text = text.trim();
    let at = text
        .find(|c: char| c.is_ascii_alphabetic() || c == 'µ')
        .ok_or_else(bad)?;
    let (value, unit) = text.split_at(at);
    let l = ov_calib::record::Length::new(value.trim().parse().map_err(|_| bad())?, unit);
    l.metres().map_err(|_| bad())?;
    Ok(l)
}

fn positions(texts: &[String]) -> Result<Vec<[f64; 2]>, Failure> {
    texts
        .iter()
        .map(|t| {
            let bad = || Failure::new("invalid-argument", format!("`{t}` is no position `X,Y`"));
            let (x, y) = t.split_once(',').ok_or_else(bad)?;
            let n = |s: &str| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(bad)
            };
            Ok([n(x)?, n(y)?])
        })
        .collect()
}

/// A setting as its type wants it: `8 mm` for a quantity, text as it is
/// for a string, else JSON or a word.
fn literal(registry: &Registry, ty: &ov_core::Type, text: &str) -> Literal {
    let string = Literal::String(text.to_owned());
    if registry.value_from_literal(&string, ty).is_ok() {
        return string;
    }
    if let Ok(l) = serde_json::from_str::<Literal>(text) {
        return l;
    }
    if let Some((number, unit)) = text.trim().split_once(' ')
        && let Ok(v) = number.parse::<f64>()
    {
        return Literal::Map(
            [
                ("value".to_owned(), Literal::Float(v)),
                ("unit".to_owned(), Literal::String(unit.trim().to_owned())),
            ]
            .into(),
        );
    }
    string
}

impl MethodArgs {
    fn given(&self) -> bool {
        self.method.is_some() || !self.settings.is_empty() || !self.files.is_empty()
    }

    /// The method with these settings over those of `base` if it stays the
    /// same method.
    fn over(&self, registry: &Registry, base: &MethodChoice) -> Result<MethodChoice, Failure> {
        let mut m = match &self.method {
            Some(node) if *node != base.node => MethodChoice {
                node: node.clone(),
                ..MethodChoice::default()
            },
            _ => base.clone(),
        };
        let known = methods(registry);
        for text in &self.settings {
            let (id, value) = split_assignment(text)?;
            let l = known
                .iter()
                .find(|k| k.node == m.node)
                .and_then(|k| {
                    k.inputs
                        .iter()
                        .find(|i| i.definition.id.as_str() == id)
                        .map(|i| literal(registry, &i.definition.ty, value))
                })
                // Unknown: the studio says so.
                .unwrap_or_else(|| Literal::String(value.to_owned()));
            m.files.remove(id);
            m.inputs.insert(id.to_owned(), l);
        }
        for text in &self.files {
            let (id, file) = split_assignment(text)?;
            m.inputs.remove(id);
            m.files.insert(id.to_owned(), here(Path::new(file))?);
        }
        Ok(m)
    }
}

pub fn calibration(registry: Registry, action: CalibrationAction) -> Result<ExitCode, Failure> {
    carry_out(registry, action).map_err(|e| e.0)
}

fn carry_out(registry: Registry, action: CalibrationAction) -> Outcome {
    let registry = Arc::new(registry);
    let cancel = CancellationToken::new();
    let runner = Runner::new(registry.clone(), Path::new("."));
    match action {
        CalibrationAction::Methods { json } => {
            let all = methods(&registry);
            if json {
                print_json(
                    "openvision.calibration-methods",
                    &serde_json::json!({ "methods": all }),
                )?;
            } else {
                for m in &all {
                    let kind = match m.kind {
                        MethodKind::Target => "target",
                        MethodKind::Detector => "detect",
                        MethodKind::Estimator => "fit",
                        MethodKind::Validator => "check",
                    };
                    println!("{kind:<7} {} — {}", m.node, m.name);
                    for i in &m.inputs {
                        println!(
                            "          {}: {}{}",
                            i.definition.id.as_str(),
                            i.definition.ty,
                            if i.definition.default.is_none() {
                                " (required)"
                            } else {
                                ""
                            }
                        );
                    }
                }
            }
            yes(true)
        }
        CalibrationAction::Target {
            to,
            method,
            draw,
            overwrite,
            json,
        } => {
            let base = MethodChoice {
                node: "calib.target.grid".into(),
                ..MethodChoice::default()
            };
            let mut s = Studio::new(registry.clone());
            let method = method.over(&registry, &base)?;
            s.apply(&StudioCommand::MakeTarget { method }, 0)?;
            s.save_target(&to, mode(overwrite))?;
            if let Some(file) = &draw {
                draw_target(&s, &runner, file, overwrite, &cancel)?;
            }
            let info = ov_engine::inspect_resource(&registry, &to)
                .map_err(|e| Failure::new(e.code, e.message))?;
            if json {
                print_json("openvision.calibration-target", &info)?;
            } else {
                describe_resource("saved", &info);
            }
            yes(true)
        }
        CalibrationAction::Detect {
            project,
            images,
            check,
            target,
            method,
            json,
        } => {
            let exists = project.exists();
            let mut s = match (&target, exists) {
                (Some(_), true) => {
                    return Err(refused(
                        "resource-exists",
                        format!(
                            "{} exists and has its target; leave out --target",
                            project.display()
                        ),
                    ));
                }
                (None, false) => {
                    return Err(refused(
                        "no-target",
                        "a new project needs --target FILE".to_owned(),
                    ));
                }
                (None, true) => Studio::open(registry.clone(), &project)?,
                (Some(t), false) => {
                    let mut s = Studio::new(registry.clone());
                    s.apply(&StudioCommand::LoadTarget { path: here(t)? }, 0)?;
                    s
                }
            };
            if method.given() {
                let method = method.over(&registry, &s.view().detector)?;
                s.apply(&StudioCommand::SetDetector { method }, s.revision())?;
            }
            let before = s.view().views.len();
            let mut problems = Vec::new();
            if images.is_empty() && check.is_empty() {
                problems.extend(s.run(Task::Detect { views: Vec::new() }, &cancel)?.1);
            }
            for (list, validation) in [(&images, false), (&check, true)] {
                if !list.is_empty() {
                    let images = list.iter().map(|p| here(p)).collect::<Result<_, _>>()?;
                    let task = Task::AddViews { images, validation };
                    problems.extend(s.run(task, &cancel)?.1);
                }
            }
            let v = s.save(&project, Overwrite::Refuse)?;
            let from = if images.is_empty() && check.is_empty() {
                0
            } else {
                before
            };
            let touched = &v.views[from.min(v.views.len())..];
            let ok = problems.is_empty() && touched.iter().all(|v| v.detected);
            if json {
                let problems: Vec<_> = problems
                    .iter()
                    .map(|(i, e)| serde_json::json!({ "image": i, "error": e }))
                    .collect();
                print_json(
                    "openvision.calibration-detection",
                    &serde_json::json!({
                        "project": project,
                        "all_found": ok,
                        "views": touched,
                        "problems": problems,
                    }),
                )?;
            } else {
                for v in touched {
                    println!(
                        "{:<24} {:<12} {:>4} features{}",
                        v.name,
                        v.status,
                        v.features.len(),
                        if v.validation { "  (validation)" } else { "" }
                    );
                }
                for (i, e) in &problems {
                    println!("{i}: {e}");
                }
            }
            yes(ok)
        }
        CalibrationAction::Edit {
            project,
            commands,
            json,
        } => {
            let mut s = Studio::open(registry, &project)?;
            let parsed = commands
                .iter()
                .map(|text| {
                    let text = match text.strip_prefix('@') {
                        Some(file) => super::read(Path::new(file))?,
                        None => text.clone(),
                    };
                    serde_json::from_str::<StudioCommand>(&text)
                        .map_err(|e| Failure::new("invalid-argument", format!("{text}: {e}")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            s.apply_all(&parsed, s.revision(), false)?;
            let v = s.save(&project, Overwrite::Refuse)?;
            if json {
                print_json("openvision.calibration-project", &v)?;
            } else {
                println!(
                    "{} views, {} commands applied",
                    v.views.len(),
                    commands.len()
                );
            }
            yes(true)
        }
        CalibrationAction::Fit {
            project,
            to,
            method,
            max_rms,
            max_validation_rms,
            name,
            author,
            created,
            notes,
            overwrite,
            json,
        } => {
            let mut s = Studio::open(registry.clone(), &project)?;
            if method.given() {
                let method = method.over(&registry, &s.view().estimator)?;
                s.apply(&StudioCommand::SetEstimator { method }, s.revision())?;
                s.save(&project, Overwrite::Refuse)?;
            }
            let done = s
                .prepare(Task::Estimate)
                .run(&cancel, &Progress::default())?;
            let v = s.commit(done)?;
            let fit = v
                .fit
                .ok_or_else(|| Failure::new("internal", "nothing was computed"))?;
            let mut missed = Vec::new();
            let over = |v: Option<f64>, limit: Option<f64>| {
                limit.is_some_and(|l| v.is_none_or(|v| v.is_nan() || v > l))
            };
            if over(Some(fit.rms), max_rms) {
                missed.push(format!("the fit's RMS is {:.4} px", fit.rms));
            }
            if over(fit.validation_rms, max_validation_rms) {
                missed.push(match fit.validation_rms {
                    Some(v) => format!("the validation's RMS is {v:.4} px"),
                    None => "there is no validation".to_owned(),
                });
            }
            if fit.validation_rms.is_some() && fit.status == "fitted" {
                missed.push("the validation's error is above its limit (max_rms)".to_owned());
            }
            if let Some(e) = &fit.validation_problem {
                missed.push(format!("it could not be validated: {e}"));
            }
            let saved = match &to {
                Some(to) if missed.is_empty() => Some(s.save_calibration(
                    to,
                    &About {
                        name,
                        author,
                        created,
                        notes,
                    },
                    mode(overwrite),
                )?),
                _ => None,
            };
            let ok = missed.is_empty();
            if json {
                print_json(
                    "openvision.calibration-fit",
                    &serde_json::json!({
                        "accepted": ok, "missed": missed, "fit": fit, "saved": saved,
                        "views": v.views,
                    }),
                )?;
            } else {
                println!(
                    "{}: RMS {:.4} px, max {:.4} px, {} positions",
                    fit.method, fit.rms, fit.max, fit.points
                );
                match (fit.validation_rms, &fit.validation_plane_rms) {
                    (Some(r), Some(p)) => println!("validation: RMS {r:.4} px, {p} on the plane"),
                    (Some(r), None) => println!("validation: RMS {r:.4} px"),
                    _ => println!("validation: none"),
                }
                for w in fit.warnings.iter().chain(&fit.validation_warnings) {
                    println!("warning: {w}");
                }
                for m in &missed {
                    println!("refused: {m}");
                }
                if let Some(s) = &saved {
                    println!("saved {} as {}", s.reference, s.path.display());
                }
            }
            yes(ok)
        }
        CalibrationAction::Validate {
            calibration,
            project,
            all_views,
            max_rms,
            to,
            overwrite,
            json,
        } => {
            let c = read_calibration(&registry, &calibration)?;
            let set = read_observations(&registry, &project)?;
            let which = if all_views {
                JudgingViews::All
            } else {
                JudgingViews::Validation
            };
            let report = validate_with(&runner, &c, &set, which, &cancel)?;
            let ok = max_rms.is_none_or(|l| report.rms <= l);
            if let Some(to) = &to
                && ok
            {
                save_calibration(&registry, &report.calibration, to, mode(overwrite))?;
            }
            if json {
                print_json(
                    "openvision.calibration-validation",
                    &serde_json::json!({ "accepted": ok, "validation": report }),
                )?;
            } else {
                println!(
                    "{}: RMS {:.4} px, max {:.4} px, {} positions in {} views{}",
                    report.reference,
                    report.rms,
                    report.max,
                    report.points,
                    report.views,
                    report
                        .plane_rms
                        .map(|p| format!(", {p} on the plane"))
                        .unwrap_or_default()
                );
                for w in &report.warnings {
                    println!("warning: {w}");
                }
            }
            yes(ok)
        }
        CalibrationAction::Inspect { file, image, json } => {
            let info = ov_engine::inspect_resource(&registry, &file)
                .map_err(|e| Failure::new(e.code, e.message))?;
            let is_calibration = info.format.format == "openvision.calibration";
            let mut reason = None;
            if is_calibration {
                let c = read_calibration(&registry, &file)?;
                if c.status == ov_calib::calibration::Status::Invalidated {
                    reason = Some(format!("invalidated: {}", c.status_note));
                } else if let Some(i) = &image {
                    reason = check_image(&runner, &c, &here(i)?, &cancel)?;
                }
            } else if image.is_some() {
                return Err(refused(
                    "invalid-argument",
                    "--image needs a calibration file".to_owned(),
                ));
            }
            if json {
                print_json(
                    "openvision.calibration-inspection",
                    &serde_json::json!({
                        "resource": info, "usable": reason.is_none(), "reason": reason,
                    }),
                )?;
            } else {
                describe_resource("checked", &info);
                if let Some(r) = &reason {
                    println!("not usable: {r}");
                }
            }
            yes(reason.is_none())
        }
        CalibrationAction::Transform {
            calibration,
            points,
            direction,
            extrapolate,
            json,
        } => {
            let c = read_calibration(&registry, &calibration)?;
            let direction = match direction {
                DirectionArg::ImageToPlane => TransformDirection::ImageToPlane,
                DirectionArg::PlaneToImage => TransformDirection::PlaneToImage,
                DirectionArg::ImageToUndistorted => TransformDirection::ImageToUndistorted,
                DirectionArg::UndistortedToImage => TransformDirection::UndistortedToImage,
            };
            let out = transform(&c, &positions(&points)?, direction, extrapolate)?;
            let ok = out.iter().all(|p| p.to.is_some());
            if json {
                print_json(
                    "openvision.calibration-transform",
                    &serde_json::json!({
                        "calibration": c.reference(), "unit": c.unit.unit, "points": out,
                    }),
                )?;
            } else {
                for p in &out {
                    match (&p.to, &p.problem) {
                        (Some(q), _) => println!("{},{}", q[0], q[1]),
                        (_, Some(e)) => println!("{},{}: {e}", p.from[0], p.from[1]),
                        _ => {}
                    }
                }
            }
            yes(ok)
        }
        CalibrationAction::Measure {
            calibration,
            tool,
            points,
            sigma,
            lower,
            upper,
            rule,
            extrapolate,
            json,
        } => {
            let c = read_calibration(&registry, &calibration)?;
            let request = MeasureRequest {
                tool: match tool {
                    ToolArg::Distance => MeasureTool::Distance,
                    ToolArg::PointLine => MeasureTool::PointLine,
                    ToolArg::Width => MeasureTool::Width,
                    ToolArg::Angle => MeasureTool::Angle,
                    ToolArg::Path => MeasureTool::Path,
                    ToolArg::Area => MeasureTool::Area,
                    ToolArg::Circle => MeasureTool::Circle,
                },
                points: positions(&points)?,
                sigma,
                extrapolate,
                lower,
                upper,
                rule,
            };
            let m = measure_on(&c, &request, &cancel)?;
            let ok = m.value.is_some() && m.outcome.as_deref().is_none_or(|o| o == "pass");
            if json {
                print_json("openvision.calibration-measurement", &m)?;
            } else {
                match m.value {
                    Some(v) => println!(
                        "{v:.5} {}{}",
                        m.unit,
                        m.expanded
                            .map(|e| format!(" ± {e:.5} (k = {})", m.coverage_factor))
                            .unwrap_or_default()
                    ),
                    None => println!("{}: {}", m.status, m.reason),
                }
                for n in &m.not_evaluated {
                    println!("not in the uncertainty: {n}");
                }
                if let (Some(o), Some(d)) = (&m.outcome, &m.decision) {
                    println!("{o}: {d}");
                }
            }
            yes(ok)
        }
        CalibrationAction::Correct {
            calibration,
            image,
            to,
            what,
            json,
        } => {
            let c = read_calibration(&registry, &calibration)?;
            let what = match what {
                CorrectionArg::Plane => Correction::Plane,
                CorrectionArg::Undistorted => Correction::Undistorted,
                CorrectionArg::PlaneMask => Correction::PlaneMask,
                CorrectionArg::UndistortedMask => Correction::UndistortedMask,
            };
            let image = runner.image(&here(&image)?, &cancel)?;
            let out = correct(&runner, &c, image, what, &cancel)?;
            save_png(&out, &to)?;
            if json {
                print_json(
                    "openvision.calibration-image",
                    &serde_json::json!({
                        "path": to, "width": out.width(), "height": out.height(),
                        "frame": out.frame(),
                    }),
                )?;
            } else {
                println!("{} × {} px: {}", out.width(), out.height(), to.display());
            }
            yes(true)
        }
        CalibrationAction::Compare {
            first,
            second,
            max,
            json,
        } => {
            let d = compare(
                &read_calibration(&registry, &first)?,
                &read_calibration(&registry, &second)?,
            );
            let ok = max.is_none_or(|l| d.plane_max.is_some_and(|m| m <= l));
            if json {
                print_json("openvision.calibration-comparison", &d)?;
            } else {
                println!("{} — {}", d.first, d.second);
                for t in &d.differences {
                    println!("  {t}");
                }
                match (d.plane_rms, d.plane_max) {
                    (Some(r), Some(m)) => println!(
                        "  on the plane: RMS {r:.5} {u}, max {m:.5} {u} at {} positions",
                        d.positions,
                        u = d.unit
                    ),
                    _ => println!("  no common plane region"),
                }
                for p in &d.parameters {
                    println!(
                        "  {}: {} — {}{}",
                        p.name,
                        p.first,
                        p.second,
                        p.deviations
                            .map(|s| format!(" ({s:.1} standard deviations)"))
                            .unwrap_or_default()
                    );
                }
            }
            yes(ok)
        }
        CalibrationAction::Status {
            calibration,
            status,
            note,
            json,
        } => {
            let saved = mark_calibration(&runner, &calibration, &status, &note)?;
            if json {
                print_json("openvision.calibration-status", &Marked { saved, status })?;
            } else {
                println!("{} is {status}", saved.reference);
            }
            yes(true)
        }
        CalibrationAction::AtHeight {
            calibration,
            height,
            uncertainty,
            to,
            overwrite,
            json,
        } => {
            let c = read_calibration(&registry, &calibration)?
                .at_height(&length(&height)?, &length(&uncertainty)?)
                .map_err(|e| refused(e.code, e.message))?;
            let saved = save_calibration(&registry, &c, &to, mode(overwrite))?;
            if json {
                print_json(
                    "openvision.calibration-height",
                    &Marked {
                        saved,
                        status: c.status.id().to_owned(),
                    },
                )?;
            } else {
                println!("{} written to {}", saved.reference, to.display());
            }
            yes(true)
        }
        CalibrationAction::Simulate {
            to,
            scene,
            size,
            noise,
            json,
        } => {
            let sides = size
                .split_once('x')
                .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
                .ok_or_else(|| {
                    refused(
                        "invalid-argument",
                        format!("`{size}` is no size like 640x480"),
                    )
                })?;
            let set = match scene {
                SceneArg::Plane => SceneSet::Plane,
                SceneArg::Camera => SceneSet::Camera,
                SceneArg::Thick => SceneSet::Thick,
            };
            let (truth, files) = write_scenes(&registry, &to, set, sides, noise, &cancel)?;
            if json {
                print_json(
                    "openvision.calibration-scenes",
                    &serde_json::json!({ "files": files, "truth": truth }),
                )?;
            } else {
                for f in &files {
                    println!("{}", f.display());
                }
                println!("{}", truth.note);
            }
            yes(true)
        }
        CalibrationAction::Workflow { project, to, json } => {
            let s = Studio::open(registry, &project)?;
            let named = relative_to(&to, &project)?;
            let w = s.recalibration_workflow(&named)?;
            if to.exists() {
                return Err(refused(
                    "workflow-exists",
                    format!("`{}` exists; choose another name", to.display()),
                ));
            }
            let text = w.to_json().map_err(|e| super::Failure(e.to_string()))?;
            ov_engine::write_replacing(&to, &text)
                .map_err(|e| Failure::new("unwritable-file", e.to_string()))?;
            if json {
                print_json(
                    "openvision.calibration-workflow",
                    &serde_json::json!({ "path": to, "observations": named }),
                )?;
            } else {
                println!("{}", to.display());
            }
            yes(true)
        }
    }
}

#[derive(Serialize)]
struct Marked {
    #[serde(flatten)]
    saved: ov_calib_studio::SavedCalibration,
    status: String,
}

/// The project as a workflow at `to` names it.
fn relative_to(to: &Path, project: &Path) -> Result<String, Failure> {
    let (to, project) = (here(to)?, here(project)?);
    let folder = to.parent().unwrap_or(Path::new(""));
    let path = project.strip_prefix(folder).unwrap_or(&project);
    Ok(path.to_string_lossy().replace('\\', "/"))
}

fn draw_target(
    s: &Studio,
    runner: &Runner,
    file: &Path,
    overwrite: bool,
    cancel: &CancellationToken,
) -> Result<(), Coded> {
    use ov_calib::record::Part;
    let target = s
        .target()
        .ok_or_else(|| Failure::new("no-target", "no target"))?;
    let port = |p: &str| PortId::new(p).map_err(|e| super::Failure(e.to_string()));
    let out = runner.run(
        "calib.target.draw",
        &[(port("target")?, Source::Value(target.to_value()))].into(),
        cancel,
    )?;
    if overwrite && file.exists() {
        std::fs::remove_file(file).map_err(|e| Failure::new("unwritable-file", e.to_string()))?;
    }
    let svg = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    match (svg, out.get(&port("svg")?), out.get(&port("image")?)) {
        (true, Some(Value::String(text)), _) => {
            if file.exists() {
                return Err(refused(
                    "resource-exists",
                    format!("`{}` exists already", file.display()),
                ));
            }
            ov_engine::write_replacing(file, text)
                .map_err(|e| refused("unwritable-file", e.to_string()))
        }
        (false, _, Some(Value::Image(i))) => Ok(save_png(i, file)?),
        _ => Err(refused("internal", "the target was not drawn".into())),
    }
}
