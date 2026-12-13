//! A worker that does what it should not: the test starts itself again as
//! the program of a manifest, with the behaviour as its argument. Only
//! public API is used; a real worker is tested in
//! `crates/ov-cli/tests/training.rs`.

// Clippy allows these in functions marked as tests; here are none.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ov_core::Image;
use ov_core::data::DataError;
use ov_core::training::{
    PreparedData, PreparedSample, PreparedSet, TrainingBackend, TrainingEvent, TrainingHost,
    TrainingJob,
};
use ov_train::worker::{MANIFEST_FILE, Worker};
use serde_json::{Value, json};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).is_some_and(|a| a == "worker") {
        return worker(&arguments[2]);
    }
    // `cargo test -- <name>` as with any other test.
    let filter = arguments[1..].iter().find(|a| !a.starts_with('-'));
    let tests: &[(&str, fn())] = &[
        ("it_is_asked_and_listened_to", it_is_asked_and_listened_to),
        ("another_protocol_is_refused", another_protocol_is_refused),
        ("its_errors_have_their_codes", its_errors_have_their_codes),
        ("a_crash_is_told_with_its_last_words", a_crash_is_told),
        ("nonsense_ends_it", nonsense_ends_it),
        ("it_sees_only_what_it_may_see", it_sees_only_what_it_may_see),
        ("it_is_cancelled", it_is_cancelled),
        ("a_deaf_one_is_ended", a_deaf_one_is_ended),
        ("none_is_left_behind", none_is_left_behind),
        (
            "what_is_not_installed_is_said",
            what_is_not_installed_is_said,
        ),
    ];
    for (name, test) in tests {
        if filter.is_none_or(|f| name.contains(f.as_str())) {
            test();
            println!("test {name} ... ok");
        }
    }
}

/// The program at the other end.
fn worker(behaviour: &str) {
    let say = |v: Value| {
        println!("{v}");
        let _ = std::io::stdout().flush();
    };
    let done = |id: &Value, result: Value| say(json!({"type": "done", "id": id, "result": result}));
    for line in std::io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let id = &request["id"];
        match request["type"].as_str().unwrap() {
            "hello" if behaviour == "old" => done(id, json!({"protocol": 99})),
            "hello" => done(id, json!({"protocol": 1})),
            "environment" => {
                let seen: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
                done(
                    id,
                    json!({"worker": "fake", "worker_version": "1", "system": seen.join(";"),
                           "threads": 1, "devices": [], "packages": {}}),
                );
            }
            "cancel" if behaviour == "deaf" => {}
            "cancel" => say(json!({"type": "cancelled"})),
            "check" => match behaviour {
                "refuses" => say(json!({"type": "failed", "id": id, "error":
                    {"code": "unsupported-size", "message": "32 at least"}})),
                "crashes" => {
                    eprintln!("out of everything");
                    std::process::exit(7);
                }
                "chatters" => println!("Epoch 1/10"),
                "floods" => println!("{}", "x".repeat(3 << 20)),
                // Works for ever, and listens or not.
                "works" | "deaf" => say(json!({"type": "log", "level": "info", "text": "begun"})),
                _ => {
                    say(json!({"type": "log", "level": "info", "text": "looking"}));
                    say(json!({"type": "a-later-invention", "x": 1}));
                    done(
                        id,
                        json!({"warnings": [{"code": "few", "message": "few pictures"}], "facts": {}}),
                    );
                }
            },
            other => panic!("{other}"),
        }
    }
}

struct Data(PreparedSet);

impl PreparedData for Data {
    fn folder(&self) -> &Path {
        Path::new(".")
    }
    fn about(&self) -> &PreparedSet {
        &self.0
    }
    fn picture(&self, _: &str) -> Result<Image, DataError> {
        unreachable!("a worker reads files")
    }
    fn tensor(&self, _: &PreparedSample) -> Result<ov_core::Tensor, DataError> {
        unreachable!("a worker reads files")
    }
}

#[derive(Default)]
struct Host {
    events: Mutex<Vec<TrainingEvent>>,
    cancel: AtomicBool,
    /// Cancels as soon as the worker has begun.
    impatient: bool,
}

impl TrainingHost for Host {
    fn event(&self, event: TrainingEvent) {
        if self.impatient {
            self.cancel.store(true, Ordering::Relaxed);
        }
        self.events.lock().unwrap().push(event);
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ov-train-worker")
        .join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn fake(behaviour: &str) -> Worker {
    with(behaviour, std::env::current_exe().unwrap(), &json!({}))
}

fn with(behaviour: &str, program: PathBuf, more: &Value) -> Worker {
    let folder = folder(behaviour);
    let command = json!([program, "worker", behaviour]);
    let mut manifest = json!({
        "format": "openvision.training-worker", "format_version": 1, "protocol": 1,
        "id": "test.fake", "name": "Fake", "version": "1.0.0", "description": "A test.",
        "licence": "Apache-2.0", "remote": false, "resumes": false,
        "command": {"windows": command, "unix": command},
        "environment": ["OV_TEST_SHOWN"],
        "architectures": "architectures.json",
    });
    for (key, value) in more.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    std::fs::write(
        folder.join("architectures.json"),
        r#"{"architectures": []}"#,
    )
    .unwrap();
    let file = folder.join(MANIFEST_FILE);
    std::fs::write(&file, manifest.to_string()).unwrap();
    Worker::open(&file).unwrap()
}

fn check(worker: &Worker, host: &Host) -> Result<Vec<String>, DataError> {
    let job: TrainingJob = serde_json::from_value(json!({
        "architecture": "a", "data": ".", "out": ".", "parameters": {},
        "initialization": {"id": "random"}, "seed": 1, "device": "cpu", "precision": "fp32",
    }))
    .unwrap();
    let set: PreparedSet = serde_json::from_value(json!({
        "format": "openvision.prepared-data", "format_version": 1, "task": "classification",
        "classes": [], "size": [8, 8], "parts": {"training": [], "validation": []},
        "normalization": {"channels": "rgb", "scale": 1.0, "mean": [0, 0, 0], "std": [1, 1, 1]},
    }))
    .unwrap();
    Ok(worker
        .check(&job, &Data(set), host)?
        .warnings
        .into_iter()
        .map(|w| w.message)
        .collect())
}

fn refused(behaviour: &str) -> DataError {
    check(&fake(behaviour), &Host::default()).unwrap_err()
}

fn it_is_asked_and_listened_to() {
    let host = Host::default();
    assert_eq!(check(&fake("good"), &host).unwrap(), ["few pictures"]);
    let events = host.events.lock().unwrap();
    assert!(matches!(&events[0], TrainingEvent::Log { text, .. } if text == "looking"));
    // What this version does not know is told and does not end the work.
    let TrainingEvent::Log { level, text } = &events[1] else {
        panic!("{events:?}")
    };
    assert!(
        level == "warning" && text.contains("a-later-invention"),
        "{text}"
    );
}

fn another_protocol_is_refused() {
    assert_eq!(refused("old").code, "unsupported-protocol");
    // The same before it is started.
    let folder = folder("newer");
    std::fs::write(
        folder.join("architectures.json"),
        r#"{"architectures": []}"#,
    )
    .unwrap();
    let mut manifest: Value = serde_json::to_value(fake("good").manifest()).unwrap();
    manifest["protocol"] = 2.into();
    let file = folder.join(MANIFEST_FILE);
    std::fs::write(&file, manifest.to_string()).unwrap();
    let refusal = Worker::open(&file).err().unwrap();
    assert_eq!(refusal.code, "unsupported-protocol");
}

fn its_errors_have_their_codes() {
    let e = refused("refuses");
    assert_eq!((&*e.code, &*e.message), ("unsupported-size", "32 at least"));
}

fn a_crash_is_told() {
    let e = refused("crashes");
    assert_eq!(e.code, "worker-ended");
    assert!(e.message.contains("out of everything"), "{}", e.message);
    assert!(e.message.contains('7'), "{}", e.message);
}

fn nonsense_ends_it() {
    let e = refused("chatters");
    assert_eq!(e.code, "invalid-answer");
    let e = refused("floods");
    assert_eq!(e.code, "invalid-answer");
    assert!(e.message.contains("more than"), "{}", e.message);
}

fn it_sees_only_what_it_may_see() {
    // Set by cargo for this process, named nowhere in the manifest.
    assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok());
    let seen = fake("good").environment().unwrap().system;
    assert!(
        seen.split(';').any(|v| v.eq_ignore_ascii_case("PATH")),
        "{seen}"
    );
    assert!(!seen.contains("CARGO"), "{seen}");
}

fn it_is_cancelled() {
    let host = Host {
        impatient: true,
        ..Host::default()
    };
    let begun = Instant::now();
    assert_eq!(check(&fake("works"), &host).unwrap_err().code, "cancelled");
    assert!(begun.elapsed() < Duration::from_secs(20));
}

fn a_deaf_one_is_ended() {
    let host = Host {
        impatient: true,
        ..Host::default()
    };
    let e = check(&fake("deaf"), &host).unwrap_err();
    assert_eq!(e.code, "cancelled");
    assert!(e.message.contains("had to be ended"), "{}", e.message);
}

/// The program is gone after every answer, good or bad: its file can be
/// replaced, which Windows refuses while it runs.
fn none_is_left_behind() {
    let name = format!("copy{}", std::env::consts::EXE_SUFFIX);
    for behaviour in ["good", "refuses", "crashes", "chatters", "works"] {
        let program = folder("left").join(&name);
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let host = Host {
            impatient: behaviour == "works",
            ..Host::default()
        };
        let _ = check(&with(behaviour, program.clone(), &json!({})), &host);
        // An antivirus may look at it for a moment.
        let begun = Instant::now();
        while let Err(e) = std::fs::remove_file(&program) {
            assert!(
                begun.elapsed() < Duration::from_secs(10),
                "{behaviour}: {e}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn what_is_not_installed_is_said() {
    let setup = json!({"setup": [{
        "id": "cpu", "title": "For the processor", "command": ["uv", "sync"], "needs": "uv",
        "sources": ["https://pypi.org"], "download_mb": 250, "disk_mb": 900,
    }]});
    let worker = with("missing", "no/such/program".into(), &setup);
    let e = worker.environment().unwrap_err();
    assert_eq!(e.code, "environment-missing");
    assert!(
        e.message.contains("ov train setup test.fake") && e.message.contains("250 MB"),
        "{}",
        e.message
    );
}
