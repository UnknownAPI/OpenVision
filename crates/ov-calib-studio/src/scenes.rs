//! Simulated pictures to try a calibration without a camera: a target and
//! a flat part before a camera whose parameters are known, with the truth
//! beside them. They test the computation and show how it is used; they say
//! nothing about any real camera, lens, light or part.

use std::path::{Path, PathBuf};

use ov_calib::camera::{Camera, CameraModel, Pose3d, Vector3, rotation};
use ov_calib::draw::{Exposure, printable, simulate, simulate_surface};
use ov_calib::record::{Length, Part};
use ov_calib::target::{Target, TargetKind};
use ov_core::{CancellationToken, Registry};
use ov_engine::{Overwrite, export_resource};
use serde::{Deserialize, Serialize};

use crate::run::{Result, StudioError, save_png};

/// Which pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneSet {
    /// A tilted camera without distortion over a plane: one view of the
    /// target, one with the target moved on the plane, and flat parts.
    Plane,
    /// Ten views of a target by a lens with distortion, and three more.
    Camera,
    /// The same, then the target on a table and a part `THICKNESS` high in its
    /// place: its top is nearer to the camera than the target was.
    Thick,
}

/// How thick the part of [`SceneSet::Thick`] is, in millimetres.
pub const THICKNESS: f64 = 8.0;

/// A hole of the simulated part.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Hole {
    pub centre: [f64; 2],
    pub diameter: f64,
}

/// The simulated part: a dark plate on a light ground, its measures in
/// millimetres in a frame of its own.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plate {
    pub size: [f64; 2],
    pub holes: Vec<Hole>,
    /// Centre and size of a rectangular slot along x.
    pub slot: [[f64; 2]; 2],
    /// Round stains on the plate, half as bright as the ground.
    pub stains: Vec<Hole>,
    /// Where its origin lies on the plane and how it is turned, in radians.
    pub at: [f64; 2],
    pub turn: f64,
}

impl Plate {
    /// The nominal part.
    pub fn nominal() -> Self {
        Self {
            size: [56.0, 36.0],
            holes: vec![
                Hole {
                    centre: [12.0, 18.0],
                    diameter: 10.0,
                },
                Hole {
                    centre: [46.0, 10.0],
                    diameter: 6.0,
                },
            ],
            slot: [[34.0, 26.0], [16.0, 4.0]],
            stains: Vec::new(),
            at: [4.0, 6.0],
            turn: 0.0,
        }
    }

    fn light(&self, p: [f64; 2], exposure: &Exposure) -> f64 {
        let (s, c) = self.turn.sin_cos();
        let d = [p[0] - self.at[0], p[1] - self.at[1]];
        let q = [c * d[0] + s * d[1], c * d[1] - s * d[0]];
        let on = (0..2).all(|k| q[k] > 0.0 && q[k] < self.size[k]);
        let in_one = |discs: &[Hole]| {
            discs
                .iter()
                .any(|h| (q[0] - h.centre[0]).hypot(q[1] - h.centre[1]) < 0.5 * h.diameter)
        };
        let hole = in_one(&self.holes);
        let [centre, size] = self.slot;
        let slot = (0..2).all(|k| (q[k] - centre[k]).abs() < 0.5 * size[k]);
        if !on || hole || slot {
            exposure.light
        } else if in_one(&self.stains) {
            0.5 * (exposure.dark + exposure.light)
        } else {
            exposure.dark
        }
    }
}

/// One picture and what it shows.
#[derive(Clone, Debug, Serialize)]
pub struct Scene {
    pub file: String,
    /// Kept apart to validate a calibration.
    pub validation: bool,
    /// From the target (or the plane) to the camera.
    pub rotation: [f64; 9],
    pub translation: [f64; 3],
    /// How far above the plane of the target what is seen lies, in
    /// millimetres; in the translation already.
    pub height: f64,
    pub plate: Option<Plate>,
}

/// The truth of a set.
#[derive(Clone, Debug, Serialize)]
pub struct Truth {
    /// What these numbers are: exact for the simulation, nothing more.
    pub note: String,
    pub target: String,
    /// `fx`, `fy`, `cx`, `cy`, then distortion coefficients.
    pub camera: Vec<f64>,
    pub width: u32,
    pub height: u32,
    pub scenes: Vec<Scene>,
}

/// The board of the pictures: 9 × 7 inner corners, 8 mm apart.
pub fn board() -> Result<Target> {
    Ok(printable(
        "simulated-board",
        TargetKind::Checkerboard,
        9,
        7,
        Length::mm(8.0),
        None,
        "",
    )?)
}

const MIDDLE: [f64; 2] = [32.0, 24.0];

/// The target turned by `turn` about its middle, the middle at `shift` and
/// `distance` millimetres before the camera.
fn pose(turn: [f64; 3], shift: [f64; 2], distance: f64) -> Pose3d {
    let r = rotation([turn[0], 0.0, 0.0])
        * rotation([0.0, turn[1], 0.0])
        * rotation([0.0, 0.0, turn[2]]);
    let t =
        Vector3::new(shift[0], shift[1], distance) - r * Vector3::new(MIDDLE[0], MIDDLE[1], 0.0);
    Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
}

/// The target moved by `by` and turned about z on the plane of `pose`.
fn moved(pose: &Pose3d, by: [f64; 2], turn: f64) -> Pose3d {
    let r = pose.r() * rotation([0.0, 0.0, turn]);
    let t = pose.r() * Vector3::new(by[0], by[1], 0.0) + pose.t();
    Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
}

/// The plane of `pose`, whose z axis leads away from the camera, `height`
/// nearer to it.
fn raised(pose: &Pose3d, height: f64) -> Pose3d {
    let t = pose.r() * Vector3::new(0.0, 0.0, -height) + pose.t();
    Pose3d::new("target", "camera", &pose.r(), &t, Length::mm(1.0))
}

/// Writes the pictures, the target file and `truth.json` into a folder.
/// No file is replaced. Gives the truth and the files, the target first.
pub fn write_scenes(
    registry: &Registry,
    folder: &Path,
    set: SceneSet,
    size: [u32; 2],
    noise: f64,
    cancel: &CancellationToken,
) -> Result<(Truth, Vec<PathBuf>)> {
    if size.iter().any(|s| !(320..=8192).contains(s)) {
        return Err(StudioError::new(
            "invalid-argument",
            "an image side has 320 to 8192 pixels",
        ));
    }
    let target = board()?;
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let (camera, views) = match set {
        SceneSet::Plane => {
            let f = 1.875 * w;
            let camera = Camera::pinhole(size, f, f, 0.5 * w, 0.5 * h);
            let first = pose([0.3, 0.1, 0.05], [0.0, 0.0], 190.0);
            let other = moved(&first, [6.0, -4.0], 0.12);
            (
                camera,
                vec![
                    ("plane.png".to_owned(), false, first.clone(), None),
                    ("plane_check.png".to_owned(), true, other, None),
                    (
                        "part_good.png".to_owned(),
                        false,
                        first.clone(),
                        Some(Plate::nominal()),
                    ),
                    ("part_large_hole.png".to_owned(), false, first.clone(), {
                        let mut p = Plate::nominal();
                        p.holes[0].diameter = 10.3;
                        Some(p)
                    }),
                    ("part_stained.png".to_owned(), false, first.clone(), {
                        let mut p = Plate::nominal();
                        p.stains = vec![Hole {
                            centre: [29.0, 11.0],
                            diameter: 5.0,
                        }];
                        Some(p)
                    }),
                    ("part_turned.png".to_owned(), false, first, {
                        let mut p = Plate::nominal();
                        (p.at, p.turn) = ([10.0, 2.0], 0.15);
                        Some(p)
                    }),
                ],
            )
        }
        SceneSet::Camera | SceneSet::Thick => {
            let f = 1.125 * w;
            let camera = Camera::pinhole(size, f, 1.005 * f, 0.5125 * w, 0.49 * h)
                .with_distortion(CameraModel::Brown, &[-0.18, 0.05, 0.001, -0.0005, 0.0]);
            let turns: [([f64; 3], [f64; 2]); 13] = [
                ([0.0, 0.0, 0.0], [0.0, 0.0]),
                ([0.5, 0.0, 0.1], [8.0, 0.0]),
                ([-0.5, 0.1, 0.0], [-8.0, 0.0]),
                ([0.0, 0.5, -0.2], [0.0, 6.0]),
                ([0.1, -0.5, 0.2], [0.0, -6.0]),
                ([0.35, 0.35, 0.8], [0.0, 0.0]),
                ([-0.35, 0.35, 1.5], [4.0, 0.0]),
                ([0.2, 0.0, 0.1], [14.0, 8.0]),
                ([0.0, 0.2, -0.1], [-14.0, -8.0]),
                ([-0.2, -0.2, 3.1], [12.0, -8.0]),
                ([0.3, -0.3, 0.4], [4.0, 2.0]),
                ([-0.3, 0.2, 0.2], [-10.0, 6.0]),
                ([0.15, 0.4, 2.9], [6.0, -6.0]),
            ];
            let mut views: Vec<_> = turns
                .into_iter()
                .enumerate()
                .map(|(i, (turn, shift))| {
                    let check = i >= 10;
                    let name = if check {
                        format!("check_{:02}.png", i - 9)
                    } else {
                        format!("view_{:02}.png", i + 1)
                    };
                    (name, check, pose(turn, shift, 150.0), None)
                })
                .collect();
            if set == SceneSet::Thick {
                let table = pose([0.3, 0.1, 0.05], [0.0, 0.0], 150.0);
                let top = raised(&table, THICKNESS);
                views.push(("table.png".to_owned(), false, table, None));
                views.push((
                    "thick_part.png".to_owned(),
                    false,
                    top,
                    Some(Plate::nominal()),
                ));
            }
            (camera, views)
        }
    };
    std::fs::create_dir_all(folder).map_err(|e| StudioError::new("write-failed", e.to_string()))?;
    let mut files = vec![folder.join("board.ovtarget.json")];
    export_resource(registry, &target.to_value(), &files[0], Overwrite::Refuse)?;
    let mut truth = Truth {
        note: "Simulated: exact for these pictures, no statement about any real camera.".into(),
        target: target.reference(),
        camera: camera.parameters(),
        width: size[0],
        height: size[1],
        scenes: Vec::new(),
    };
    for (i, (name, validation, pose, plate)) in views.into_iter().enumerate() {
        let exposure = Exposure {
            noise,
            seed: i as u64 + 1,
            ..Exposure::default()
        };
        let image = match &plate {
            None => simulate(&target, &camera, &pose, &exposure, cancel)?,
            Some(p) => simulate_surface(
                &|q| p.light(q, &exposure),
                &camera,
                &pose,
                &exposure,
                cancel,
            )?,
        };
        let file = folder.join(&name);
        save_png(&image, &file)?;
        files.push(file);
        let (r, t) = (pose.r(), pose.t());
        truth.scenes.push(Scene {
            file: name,
            validation,
            rotation: std::array::from_fn(|k| r[(k / 3, k % 3)]),
            translation: [t[0], t[1], t[2]],
            height: if set == SceneSet::Thick && plate.is_some() {
                THICKNESS
            } else {
                0.0
            },
            plate,
        });
    }
    let text = serde_json::to_string_pretty(&truth)
        .map_err(|e| StudioError::new("internal", e.to_string()))?;
    let file = folder.join("truth.json");
    if file.exists() {
        return Err(StudioError::new(
            "resource-exists",
            format!("`{}` exists already", file.display()),
        ));
    }
    ov_engine::write_replacing(&file, &(text + "\n"))
        .map_err(|e| StudioError::new("write-failed", e.to_string()))?;
    files.push(file);
    Ok((truth, files))
}
