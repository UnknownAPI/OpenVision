//! What explains OpenVision in OpenVision. The texts are in `content/`; the
//! drawings and the pictures of demonstrations and of the tutorial are drawn here, the same
//! ones each time. An ordinary extension: another one contributes in the same
//! way ([`ov_core::Registrar::register_learning`]).

mod figures;
mod pictures;

use ov_core::learning::{LearningContribution, LearningEntry};
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

pub const EXTENSION_ID: &str = "openvision.learn";

pub struct LearnExtension;

const TEXTS: [(&str, &str); 9] = [
    ("guides", include_str!("../content/guides.json")),
    ("tutorial", include_str!("../content/tutorial.json")),
    (
        "demonstrations",
        include_str!("../content/demonstrations.json"),
    ),
    ("examples", include_str!("../content/examples.json")),
    ("concepts", include_str!("../content/concepts.json")),
    ("algorithms", include_str!("../content/algorithms.json")),
    ("comparisons", include_str!("../content/comparisons.json")),
    ("paths", include_str!("../content/paths.json")),
    ("problems", include_str!("../content/problems.json")),
];

type Files = &'static [(&'static str, &'static [u8])];

macro_rules! files {
    ($folder:literal, $($name:literal),+ $(,)?) => {
        &[$((
            $name,
            include_bytes!(concat!("../../../examples/", $folder, "/", $name)),
        )),+]
    };
}

fn files_of(id: &str) -> Files {
    match id {
        "openvision.example.part-check" => files!(
            "vision-studio",
            "README.md",
            "part_check.ovflow.json",
            "part_check.ovtest.json",
            "parts.ovdata.json",
            "nominal.pgm",
            "translated.pgm",
            "rotated.pgm",
            "short_block.pgm",
            "debris.pgm",
            "missing.pgm",
            "round.pgm",
            "at_edge.pgm",
        ),
        "openvision.example.components" => files!(
            "multi-component",
            "README.md",
            "multi_component.ovflow.json",
            "multi_component.ovtest.json",
            "carriers.ovdata.json",
            "nominal.pgm",
            "defects.pgm",
            "sizes.pgm",
            "empty.pgm",
        ),
        "openvision.example.precision" => files!(
            "precision-measurement",
            "README.md",
            "precision_measurement.ovflow.json",
            "precision_measurement.ovtest.json",
            "nominal.pgm",
            "moved.pgm",
            "wide_slot.pgm",
            "small_hole.pgm",
            "long_plate.pgm",
            "burr.pgm",
            "noisy.pgm",
            "empty.pgm",
        ),
        "openvision.example.localization" => files!(
            "industrial-localization",
            "README.md",
            "edge_localization.ovflow.json",
            "bracket.ovpattern.json",
            "bracket.template.png",
            "reference.pgm",
            "nominal.pgm",
            "rotated.pgm",
            "clutter.pgm",
            "empty.pgm",
        ),
        "openvision.example.calibrated" => files!(
            "calibration",
            "part_inspection.ovflow.json",
            "bench.ovcalib.json",
            "part_good.png",
            "part_turned.png",
            "part_large_hole.png",
            "part_stained.png",
        ),
        "openvision.example.industrial" => files!(
            "industrial-inspection",
            "README.md",
            "industrial_inspection.ovflow.json",
            "reference.pgm",
            "nominal.pgm",
            "broken_bead.pgm",
            "missing_screw.pgm",
            "scratched.pgm",
            "unreadable_code.pgm",
        ),
        _ => &[],
    }
}

/// Where the tutorial begins.
const EMPTY: &str = r#"{
  "format": "openvision.workflow",
  "format_version": 5,
  "name": "Is the plate clean?",
  "nodes": {}
}
"#;

/// Everything this extension explains.
pub fn contributions() -> Result<Vec<LearningContribution>, String> {
    let mut all = Vec::new();
    for (name, text) in TEXTS {
        let entries: Vec<LearningEntry> =
            serde_json::from_str(text).map_err(|e| format!("{name}: {e}"))?;
        for mut entry in entries {
            let id = entry.id.clone();
            entry.figure = figures::of(&id);
            let mut one = LearningContribution::new(entry);
            for (path, bytes) in files_of(&id) {
                one = one.with_file(*path, *bytes);
            }
            one = match id.as_str() {
                "openvision.demo.contrast" => one.with_picture(pictures::steps),
                "openvision.demo.arc" => one.with_picture(pictures::disc),
                "openvision.demo.background" => one.with_picture(pictures::stained),
                "openvision.demo.smoothing" => one.with_picture(pictures::lines),
                "openvision.demo.score" => one.with_picture(pictures::brackets),
                id if id.starts_with("openvision.demo.") => one.with_picture(pictures::worn),
                "openvision.tutorial.first" => one
                    .with_file("first_inspection.ovflow.json", EMPTY.as_bytes())
                    .with_file("clean.pgm", pictures::clean())
                    .with_file("dirty.pgm", pictures::dirty()),
                _ => one,
            };
            all.push(one);
        }
    }
    Ok(all)
}

impl Extension for LearnExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static(EXTENSION_ID),
            name: "Learning".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description:
                "Learning paths, guides, concepts, algorithms and their parameters, comparisons \
                          of methods, problems, demonstrations, examples and a first tutorial."
                    .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let invalid = |reason| RegistryError::InvalidLearning {
            entry: EXTENSION_ID.into(),
            reason,
        };
        for contribution in contributions().map_err(invalid)? {
            registrar.register_learning(contribution);
        }
        Ok(())
    }
}
