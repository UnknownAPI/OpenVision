//! Pictures for a measurement system study whose truth is known: ten parts
//! with holes of different diameters, laid down three times by each of three
//! people, before the camera of `examples/calibration/bench.ovcalib.json`.
//! Writes the pictures and `records.jsonl` (the diameters are its reference
//! measurements) into a folder.
//!
//! What differs between the people is how they work, not the result: one lays
//! the part straight, one turns it, one lays it aside and has worse light and
//! focus. What that does to the diameter comes out of the measurement.
//!
//! ```sh
//! cargo run --release -p ov-calib-studio --example measurement_study -- <folder>
//! ```

use std::path::Path;

use ov_calib::camera::{Camera, Pose3d, Vector3, rotation};
use ov_calib::draw::{Exposure, simulate_surface};
use ov_calib::record::Length;
use ov_core::CancellationToken;
use serde_json::json;

/// What the parts deviate from 10 mm, in millimetres.
const PARTS: [f64; 10] = [
    -0.31, -0.22, -0.14, -0.07, -0.02, 0.03, 0.08, 0.16, 0.23, 0.29,
];
const TRIALS: u64 = 3;

struct Person {
    name: &'static str,
    at: [f64; 2],
    turn: f64,
    light: f64,
    blur: f64,
}

const PEOPLE: [Person; 3] = [
    Person {
        name: "straight",
        at: [4.0, 6.0],
        turn: 0.0,
        light: 0.9,
        blur: 0.7,
    },
    Person {
        name: "turned",
        at: [9.0, 3.0],
        turn: 0.12,
        light: 0.85,
        blur: 0.8,
    },
    Person {
        name: "aside",
        at: [1.0, 9.0],
        turn: -0.05,
        light: 0.75,
        blur: 1.0,
    },
];

/// Numbers from 0 to 1 that are the same on every computer (SplitMix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn about(&mut self, middle: f64, reach: f64) -> f64 {
        middle + reach * (2.0 * self.next() - 1.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args().nth(1).ok_or("name a folder")?;
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder)?;
    // The bench of `scenes::SceneSet::Plane`.
    let camera = Camera::pinhole([640, 480], 1200.0, 1200.0, 320.0, 240.0);
    let r = rotation([0.3, 0.0, 0.0]) * rotation([0.0, 0.1, 0.0]) * rotation([0.0, 0.0, 0.05]);
    let t = Vector3::new(0.0, 0.0, 190.0) - r * Vector3::new(32.0, 24.0, 0.0);
    let pose = Pose3d::new("target", "camera", &r, &t, Length::mm(1.0));
    let mut random = Random(8);
    let mut records = String::new();
    let mut seed = 100;
    for trial in 1..=TRIALS {
        for person in &PEOPLE {
            for (i, deviation) in PARTS.iter().enumerate() {
                let diameter = 10.0 + deviation;
                // Nobody lays a part down twice in the same place.
                let at = person.at.map(|v| random.about(v, 0.4));
                let turn = random.about(person.turn, 0.015);
                seed += 1;
                let exposure = Exposure {
                    light: random.about(person.light, 0.02),
                    blur: person.blur,
                    noise: 0.015,
                    seed,
                    ..Exposure::default()
                };
                let surface = |p: [f64; 2]| {
                    let (s, c) = turn.sin_cos();
                    let d = [p[0] - at[0], p[1] - at[1]];
                    let q = [c * d[0] + s * d[1], c * d[1] - s * d[0]];
                    let inside = |x: [f64; 2], size: [f64; 2]| {
                        (0..2).all(|k| q[k] > x[k] && q[k] < x[k] + size[k])
                    };
                    let hole = |x: f64, y: f64, d: f64| (q[0] - x).hypot(q[1] - y) < 0.5 * d;
                    let dark = inside([0.0, 0.0], [56.0, 36.0])
                        && !hole(12.0, 18.0, diameter)
                        && !hole(46.0, 10.0, 6.0)
                        && !inside([26.0, 24.0], [16.0, 4.0]);
                    if dark { exposure.dark } else { exposure.light }
                };
                let image = simulate_surface(
                    &surface,
                    &camera,
                    &pose,
                    &exposure,
                    &CancellationToken::new(),
                )?;
                let name = format!("part_{:02}_{}_{trial}.pgm", i + 1, person.name);
                let mut bytes = format!("P5\n{} {}\n255\n", image.width(), image.height());
                let pixels = image.data();
                let mut file = std::mem::take(&mut bytes).into_bytes();
                file.extend_from_slice(pixels);
                std::fs::write(folder.join(&name), file)?;
                let record = json!({
                    "image": name,
                    "group": format!("part {:02}", i + 1),
                    "metadata": {"operator": person.name, "trial": trial},
                    "annotations": [{"class": "hole", "measurement": {
                        "quantity": "diameter", "unit": "mm", "kind": "synthetic",
                        "value": diameter, "uncertainty": 0.0, "lower": 9.8, "upper": 10.2,
                    }}],
                });
                records.push_str(&format!("{record}\n"));
            }
        }
    }
    std::fs::write(folder.join("records.jsonl"), records)?;
    println!(
        "{} pictures in {}",
        PARTS.len() * PEOPLE.len() * TRIALS as usize,
        folder.display()
    );
    Ok(())
}
