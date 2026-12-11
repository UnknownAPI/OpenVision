//! Finding D1 of the real-world showcase (branch
//! `claude/real-world-industrial-showcase`,
//! `reports/repro/blobs-tiny-component`): a component of one or two pixels
//! made `std.segment.blobs` set a polygon of fewer than three vertices, and
//! the engine failed the whole run. Here the engine runs the workflow, so
//! every output is checked against its type's invariants.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tiny-components")
}

/// A gray8 PGM of `w` × `h` with the listed pixels at 255.
fn pgm(dir: &Path, name: &str, w: usize, h: usize, set: &[(usize, usize)]) {
    let mut text = format!("P2\n{w} {h}\n255\n");
    for y in 0..h {
        let row: Vec<&str> = (0..w)
            .map(|x| if set.contains(&(x, y)) { "255" } else { "0" })
            .collect();
        text.push_str(&row.join(" "));
        text.push('\n');
    }
    std::fs::write(dir.join(name), text).unwrap();
}

fn run(dir: &Path, path: &str, extra: &[&str]) -> Value {
    let mut args = vec!["run".to_string()];
    args.push(
        dir.join("tiny_components.ovflow.json")
            .display()
            .to_string(),
    );
    args.extend(["-i".into(), format!("path={path}")]);
    for e in extra {
        args.extend(["-i".into(), (*e).to_string()]);
    }
    args.push("--json".into());
    let output = Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(&args)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["status"], "completed",
        "{path} {extra:?}: {report:#}"
    );
    report["outputs"].clone()
}

fn items(v: &Value) -> Vec<Value> {
    v["value"]["items"]
        .as_array()
        .or_else(|| v["items"].as_array())
        .cloned()
        .unwrap_or_default()
}

fn field(v: &Value, name: &str) -> Value {
    v["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .map(|f| f["value"].clone())
        .unwrap_or_else(|| panic!("no field {name} in {v:#}"))
}

/// The vertices of a polygon summary, as (x, y).
fn vertices(polygon: &Value) -> Vec<(f64, f64)> {
    let list = field(polygon, "vertices");
    items(&list)
        .iter()
        .map(|p| {
            (
                field(p, "x").as_f64().unwrap(),
                field(p, "y").as_f64().unwrap(),
            )
        })
        .collect()
}

fn count(out: &Value) -> i64 {
    out["count"]["value"]
        .as_i64()
        .or_else(|| out["count"].as_i64())
        .unwrap()
}

#[test]
fn components_of_one_or_two_pixels_are_blobs_with_cell_outlines() {
    let dir = std::env::temp_dir().join(format!("ov-tiny-components-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        data().join("tiny_components.ovflow.json"),
        dir.join("tiny_components.ovflow.json"),
    )
    .unwrap();
    pgm(&dir, "one.pgm", 6, 5, &[(2, 1)]);
    pgm(&dir, "horizontal.pgm", 6, 5, &[(2, 1), (3, 1)]);
    pgm(&dir, "vertical.pgm", 6, 5, &[(2, 1), (2, 2)]);
    pgm(&dir, "diagonal.pgm", 6, 5, &[(2, 1), (3, 2)]);
    pgm(&dir, "anti_diagonal.pgm", 6, 5, &[(3, 1), (2, 2)]);
    pgm(&dir, "three.pgm", 6, 5, &[(1, 2), (2, 2), (3, 2)]);
    pgm(&dir, "corner.pgm", 6, 5, &[(0, 0), (5, 4)]);
    // A 4 × 3 block with noise: single pixels and a pair around it.
    let mut mixed = vec![(0, 4), (9, 0), (8, 7), (9, 7)];
    for y in 2..5 {
        for x in 3..7 {
            mixed.push((x, y));
        }
    }
    pgm(&dir, "mixed.pgm", 10, 8, &mixed);
    // 60 × 50 with a 10 × 10 square at (20, 10) and a 20 × 10 bar at
    // (40, 30): resized to 6 × 5 they are one pixel and a pair, each pixel
    // 10 × 10 source pixels.
    let mut large = Vec::new();
    for y in 0..50 {
        for x in 0..60 {
            if ((20..30).contains(&x) && (10..20).contains(&y))
                || ((40..60).contains(&x) && (30..40).contains(&y))
            {
                large.push((x, y));
            }
        }
    }
    pgm(&dir, "large.pgm", 60, 50, &large);
    let dir = dir.as_path();

    // One pixel: one blob of area 1; its outline is its cell.
    let out = run(dir, "one.pgm", &[]);
    assert_eq!(count(&out), 1, "{out:#}");
    let blob = &items(&out["blobs"])[0];
    let text = blob.to_string();
    assert!(text.contains("\"pixel_count\""), "{blob:#}");
    // Each pair is one blob (8-connectivity); the diagonal pairs are two
    // blobs of one pixel with 4-connectivity.
    for (file, blobs8, blobs4) in [
        ("horizontal.pgm", 1, 1),
        ("vertical.pgm", 1, 1),
        ("diagonal.pgm", 1, 2),
        ("anti_diagonal.pgm", 1, 2),
        ("three.pgm", 1, 1),
        ("corner.pgm", 2, 2),
        ("mixed.pgm", 4, 4),
    ] {
        let size: &[&str] = if file == "mixed.pgm" {
            &["width=10", "height=8"]
        } else {
            &[]
        };
        assert_eq!(count(&run(dir, file, size)), blobs8, "{file} eight");
        let mut four = size.to_vec();
        four.push("connectivity=four");
        assert_eq!(count(&run(dir, file, &four)), blobs4, "{file} four");
    }
    // min_area keeps the block and rejects the noise, which stays listed.
    let out = run(dir, "mixed.pgm", &["width=10", "height=8", "min_area=3"]);
    assert_eq!(count(&out), 1);
    assert_eq!(items(&out["rejected"]).len(), 3);
    // Resized to 6 × 5, each pixel covers 10 × 10 source pixels (an anomaly
    // map over a larger image): the square is one pixel of area 100 and
    // the bar a pair of area 200, both with valid outlines of their cells
    // in source pixels; min_area in those units decides.
    let out = run(dir, "large.pgm", &[]);
    assert_eq!(count(&out), 2, "{out:#}");
    let areas: Vec<f64> = items(&out["blobs"])
        .iter()
        .map(|b| field(b, "area")["value"].as_f64().unwrap())
        .collect();
    assert_eq!(areas, [100.0, 200.0]);
    // The square's outline is its cell: (20, 10) to (30, 20).
    let square = &items(&out["blobs"])[0];
    let corners = vertices(&field(square, "outline"));
    assert_eq!(
        corners,
        [(20.0, 10.0), (30.0, 10.0), (30.0, 20.0), (20.0, 20.0)]
    );
    let centroid = field(square, "centroid");
    assert_eq!(
        (
            field(&centroid, "x").as_f64().unwrap(),
            field(&centroid, "y").as_f64().unwrap()
        ),
        (25.0, 15.0)
    );
    let out = run(dir, "large.pgm", &["min_area=150"]);
    assert_eq!(count(&out), 1, "only the bar (200) stays");
    assert_eq!(items(&out["rejected"]).len(), 1);
    // The same through the cells of a single pixel at full resolution.
    let out = run(dir, "one.pgm", &[]);
    let corners = vertices(&field(&items(&out["blobs"])[0], "outline"));
    assert_eq!(corners, [(2.0, 1.0), (3.0, 1.0), (3.0, 2.0), (2.0, 2.0)]);
    // A line one pixel wide, of any length, is the rectangle of its cells,
    // not a walk out and back through centres (zero area, repeated vertex).
    let out = run(dir, "three.pgm", &[]);
    let corners = vertices(&field(&items(&out["blobs"])[0], "outline"));
    assert_eq!(corners, [(1.0, 2.0), (4.0, 2.0), (4.0, 3.0), (1.0, 3.0)]);
    // A bent line (the showcase's L) and a block with a spike: walks that
    // visit pixels twice give the boundary of the cells (a simple polygon),
    // not a walk that overlaps itself.
    pgm(
        dir,
        "bent.pgm",
        6,
        5,
        &[(1, 1), (1, 2), (1, 3), (2, 3), (3, 3)],
    );
    let out = run(dir, "bent.pgm", &[]);
    let corners = vertices(&field(&items(&out["blobs"])[0], "outline"));
    assert_eq!(
        corners,
        [
            (1.0, 1.0),
            (2.0, 1.0),
            (2.0, 3.0),
            (4.0, 3.0),
            (4.0, 4.0),
            (1.0, 4.0)
        ]
    );
    let block = |spike: &[(usize, usize)]| {
        let mut set = Vec::new();
        for y in 1..4 {
            for x in 1..4 {
                set.push((x, y));
            }
        }
        set.extend_from_slice(spike);
        set
    };
    // A spike of one pixel is a vertex of a simple walk: the walk stays.
    pgm(dir, "spike1.pgm", 6, 5, &block(&[(4, 2)]));
    let out = run(dir, "spike1.pgm", &[]);
    let corners = vertices(&field(&items(&out["blobs"])[0], "outline"));
    assert!(
        corners
            .iter()
            .all(|&(x, y)| x.fract() == 0.5 && y.fract() == 0.5),
        "{corners:?}"
    );
    // A spike of two goes out and back: the cells.
    pgm(dir, "spike2.pgm", 6, 5, &block(&[(4, 2), (5, 2)]));
    let out = run(dir, "spike2.pgm", &[]);
    let blob = &items(&out["blobs"])[0];
    let corners = vertices(&field(blob, "outline"));
    assert_eq!(
        corners,
        [
            (1.0, 1.0),
            (4.0, 1.0),
            (4.0, 2.0),
            (6.0, 2.0),
            (6.0, 3.0),
            (4.0, 3.0),
            (4.0, 4.0),
            (1.0, 4.0)
        ]
    );
    assert_eq!(field(blob, "pixel_count").as_f64().unwrap(), 11.0);
    std::fs::remove_dir_all(dir).ok();
}
