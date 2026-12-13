//! A person trains from the command line with the backend of the example
//! extension: the whole way from a definition to a released model and the
//! next samples to look at, without Python. That real networks are trained
//! is tested in `training.rs`.

#![allow(clippy::unwrap_used)]

#[path = "../../ov-train/tests/common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

struct Desk {
    folder: common::Folder,
}

impl Desk {
    fn ov(&self, args: &[&str]) -> (i32, Value) {
        let done = Command::new(env!("CARGO_BIN_EXE_ov"))
            .current_dir(&self.folder.0)
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let text = String::from_utf8(done.stdout).unwrap();
        let answer = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{args:?}: {e}\n{}", String::from_utf8_lossy(&done.stderr)));
        (done.status.code().unwrap(), answer)
    }

    fn train(&self, args: &[&str]) -> Value {
        let (code, answer) = self.ov(&[&["train"], args].concat());
        assert_eq!(code, 0, "{args:?}: {answer:#}");
        answer
    }

    fn refused(&self, args: &[&str], code: &str) {
        let (exit, answer) = self.ov(&[&["train"], args].concat());
        assert_eq!(
            (exit, &answer["error"]["code"]),
            (2, &json!(code)),
            "{args:?}"
        );
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.0.join(name)
    }
}

const TEST: &str = r#"{"is":"partition","partition":"test"}"#;

#[test]
fn from_a_definition_to_a_released_model_and_the_next_samples() {
    let folder = common::folder();
    drop(common::dataset(&folder.0));
    let d = Desk { folder };

    // What there is.
    let backends = d.train(&["backends"])["answer"].clone();
    let ids: Vec<_> = backends
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains(&"example.training") && ids.contains(&"openvision.torch"),
        "{ids:?}"
    );
    assert!(d.train(&["environment", "example.training"])["problem"].is_null());
    let architecture = d.train(&["architecture", "example.training", "example.linear"]);
    assert!(
        architecture["parameters"]
            .as_array()
            .is_some_and(|p| !p.is_empty())
    );
    let tasks = d.train(&["tasks", "sides"])["answer"].clone();
    let fits = |t: &str| {
        tasks
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["task"] == t && x["problem"].is_null())
    };
    assert!(fits("classification") && !fits("detection"));

    // A definition is checked before anything is written down.
    let outline = [
        "outline",
        "sides",
        "classification",
        "--architecture",
        "example.linear",
        "--set",
        "parameters.epochs=40",
        "--set",
        "picture.width=10",
        "--set",
        "picture.height=8",
        "--set",
        "name=Sides",
    ];
    let definition = d.train(&outline);
    std::fs::write(d.file("definition.json"), definition.to_string()).unwrap();
    d.train(&["check", "sides", "@definition.json", "--thorough"]);
    assert_eq!(d.train(&["list", "sides"])["answer"], json!([]));
    let mut wrong = definition.clone();
    wrong["parameters"]["epochs"] = json!(-1);
    let (code, answer) = d.ov(&["train", "check", "sides", &wrong.to_string()]);
    assert_ne!(code, 0, "{answer}");
    d.refused(&["run", "sides", "t0009"], "unknown-experiment");

    // One is written down, and trained by its id.
    assert_eq!(
        d.train(&["create", "sides", "@definition.json"])["experiment"]["id"],
        "t0001"
    );
    let done = d.train(&["run", "sides", "t0001"]);
    assert_eq!(done["state"]["status"], "completed");
    let curves = d.train(&["show", "sides", "t0001", "--curves"]);
    assert_eq!(curves["training.loss"].as_array().map(Vec::len), Some(40));
    assert!(
        d.train(&["show", "sides", "t0001", "--log", "5"])
            .is_object()
    );
    d.refused(&["run", "sides", "t0001"], "experiment-ran");

    // Others are made of it.
    let copy = d.train(&[
        "duplicate",
        "sides",
        "t0001",
        "--set",
        "parameters.learning_rate=0.02",
    ]);
    assert_eq!(
        copy["experiment"]["origin"]["experiment"], "t0001",
        "{copy:#}"
    );
    let swept = d.train(&[
        "sweep",
        "sides",
        "t0001",
        "--vary",
        "parameters.learning_rate=[0.01,0.05]",
    ]);
    assert_eq!(
        swept["answer"].as_array().map(Vec::len),
        Some(2),
        "{swept:#}"
    );
    let configuration = d.train(&["show", "sides", "t0001", "--configuration"]);
    std::fs::write(d.file("again.json"), configuration.to_string()).unwrap();
    let again = d.train(&["repeat", "sides", "again.json"]);
    let id = again["experiment"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{again:#}"))
        .to_owned();
    d.train(&["run", "sides", &id]);
    let end = |e: &str| d.train(&["show", "sides", e])["state"]["metrics"].clone();
    assert_eq!(end("t0001"), end(&id), "the same data, values and seed");
    let compared = d.train(&["compare", "sides", "t0001", "t0002"]);
    assert!(compared.to_string().contains("learning_rate"), "{compared}");
    d.train(&["report", "sides", "t0001", "--to", "report.md"]);
    assert!(
        std::fs::read_to_string(d.file("report.md"))
            .unwrap()
            .contains("t0001")
    );

    // A model, what it is worth, and its release.
    let model = d.train(&["export", "sides", "t0001"]);
    assert_eq!(
        (&model["id"], &model["stage"]),
        (&json!("m0001"), &json!("compatible"))
    );
    d.refused(&["approve", "sides", "m0001"], "not-evaluated");
    let last = d.train(&["evaluate", "sides", "m0001", "--where", TEST]);
    assert_eq!(
        (&last["samples"], &last["trained_with"]),
        (&json!(12), &json!(0))
    );
    let study = d
        .ov(&["eval", "show", "sides", last["study"].as_str().unwrap()])
        .1;
    let metrics = study["summary"]["levels"][0]["metrics"].as_array().unwrap();
    let accuracy = metrics
        .iter()
        .find(|m| m["id"] == "labels.accuracy")
        .unwrap();
    assert_eq!(accuracy["value"]["value"], 1.0);
    let approved = d.train(&["approve", "sides", "m0001", "--note", "for the trial line"]);
    assert_eq!(approved["stage"], "approved");
    assert_eq!(d.train(&["retire", "sides", "m0001"])["stage"], "retired");

    // What to look at next: only samples nobody annotated, none locked.
    let pool = d.file("pool");
    std::fs::create_dir(&pool).unwrap();
    // The bright part moves from the left to the right.
    for i in 0..10u32 {
        let image = image::RgbImage::from_fn(40, 24, |x, y| {
            let v = 60 + 110 * u32::from((4 * i..4 * i + 16).contains(&(x + 8))) + (x * y) % 23;
            image::Rgb([v as u8, (v / 2 + 20) as u8, (255 - v) as u8])
        });
        image.save(pool.join(format!("p{i}.png"))).unwrap();
    }
    // One that is like a picture somebody annotated: it would teach little.
    std::fs::create_dir(d.file("again")).unwrap();
    let mut like = image::open(d.file("pictures/000-left.png"))
        .unwrap()
        .to_rgb8();
    like.pixels_mut().for_each(|p| p.0[1] += 2);
    like.save(d.file("again/like.png")).unwrap();
    assert_eq!(d.ov(&["data", "import", "sides", "again"]).0, 0);
    let (code, imported) = d.ov(&["data", "import", "sides", "pool"]);
    assert_eq!(code, 0, "{imported:#}");
    let chosen = d.train(&[
        "select",
        "sides",
        "3",
        "--selector",
        "openvision.margin",
        "--model",
        "m0001",
        "--by",
        "Ada",
    ]);
    assert_eq!(
        chosen["selection"]["chosen"].as_array().map(Vec::len),
        Some(3),
        "{chosen:#}"
    );
    assert_eq!(chosen["selection"]["population"]["locked"], 12);
    assert_eq!(chosen["selection"]["by"]["name"], "Ada");
    assert_eq!(d.train(&["queue", "sides", "s0001"])["open"], 3);
    // Asked for all of them, the one that is like an annotated one stays out.
    let all = d.train(&["select", "sides", "11"])["selection"].clone();
    assert_eq!(all["chosen"].as_array().map(Vec::len), Some(10));
    assert_eq!(all["population"]["alike_annotated"], 1);

    // Everything above is an operation, and `do` knows them all.
    let table = d.train(&["operations"])["operations"].clone();
    assert!(table.as_array().unwrap().len() > 30);
    assert!(d.train(&["do", "sides", r#"{"op":"selectors"}"#])["answer"].is_array());
    d.refused(&["do", "sides", r#"{"op":"no_such"}"#], "invalid-argument");
}
