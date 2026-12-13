//! Training over a connection: what is sent, when it may be, and what
//! happens when one end goes away. Both ends are in this process and speak
//! through a real socket of this computer.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use ov_core::CancellationToken;
use ov_data::{Author, Dataset, Watch, unwatched};
use ov_train::experiment::{Definition, Status, Trial};
use ov_train::models::Stage;
use ov_train::remote::{Remote, RemoteExtension, Server};
use ov_train::transfer::{allowed, forbid, transfer};
use serde_json::json;

const TOKEN: &str = "a token of this test, long enough to be one";

struct Running {
    stop: Arc<AtomicBool>,
    told: Arc<Mutex<Vec<String>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    address: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn serve(root: &Path) -> Running {
    std::fs::write(root.join("token"), TOKEN).unwrap();
    let backend = (registry().training_backends().get("example.training"))
        .unwrap()
        .clone();
    let server = Server::new(
        "127.0.0.1:0",
        &root.join("token"),
        backend,
        &root.join("server"),
    )
    .unwrap();
    let address = server.address().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let told = Arc::new(Mutex::new(Vec::new()));
    let (s, t) = (stop.clone(), told.clone());
    let thread = std::thread::spawn(move || {
        let tell = |text: &str| t.lock().unwrap().push(text.to_owned());
        server.run(&|| s.load(Ordering::Relaxed), &tell).unwrap();
    });
    Running {
        stop,
        told,
        thread: Some(thread),
        address,
    }
}

fn remote(root: &Path, address: &str) -> RemoteExtension {
    let file = root.join("remote.json");
    let about = json!({
        "id": "openvision.remote.test", "name": "Test server", "address": address,
        "token_file": "token", "place": "the other end of this test",
    });
    std::fs::write(&file, about.to_string()).unwrap();
    RemoteExtension::new(Arc::new(Remote::open(&file).unwrap()))
}

fn there(epochs: u32) -> Definition {
    let mut d = definition(json!({"epochs": epochs}));
    d.backend = "openvision.remote.test".into();
    d
}

#[test]
fn pictures_leave_only_when_a_person_allows_it() {
    let root = folder();
    let server = serve(&root.0);
    let mut d = dataset_in(&root.0, registry_with(&[&remote(&root.0, &server.address)]));
    let backends = backends(&d);
    let create =
        |d: &Dataset| Trial::create(d, there(20), Default::default(), &backends, &me()).unwrap();
    let refused = create(&d);
    let e = unwatched(|w| refused.run(&mut d, &backends, &me(), w)).unwrap_err();
    assert_eq!(e.code, "transfer-not-allowed");
    assert!(e.message.contains("48 pictures"), "{}", e.message);
    // It was asked what it is, and got nothing.
    let asked = |s: &Running| s.told.lock().unwrap().clone();
    assert!(
        asked(&server)
            .iter()
            .all(|o| o == "describe" || o == "done")
    );
    assert!(!root.0.join("server/files").exists());

    let trial = create(&d);
    let agent = Author::agent("a program");
    let allow = |d: &Dataset, by: &Author, yes: bool| {
        unwatched(|w| transfer(d, trial.id(), yes, &backends, by, w))
    };
    assert_eq!(allow(&d, &agent, true).unwrap_err().code, "person-required");
    // To ask what would be sent is not to allow it.
    let wanted = allow(&d, &agent, false).unwrap().unwrap();
    assert_eq!((wanted.pictures, wanted.by), (48, None));
    assert!(allowed(&d).unwrap().is_empty());
    let given = allow(&d, &me(), true).unwrap().unwrap();
    assert_eq!(given.by, Some(me()));

    unwatched(|w| trial.run(&mut d, &backends, &me(), w)).unwrap();
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Completed);
    // The checkpoints are here, with the checksums the other end said.
    let best = &state.outcome.unwrap().best;
    let bytes = ov_data::read(&trial.folder().join(&best.file)).unwrap();
    assert_eq!(ov_data::digest(&bytes), best.sha256);
    assert!(trial.events().unwrap().len() > 20);
    let here = trained(&mut d, definition(json!({"epochs": 20})));
    assert_eq!(
        here.state().unwrap().outcome.unwrap().best.sha256,
        best.sha256
    );

    // A model is made there and proven here.
    let model = export(&d, &trial).unwrap();
    assert_eq!(model.model.stage, Stage::Compatible);
    // Jobs leave nothing behind but the files they brought.
    let left: Vec<String> = std::fs::read_dir(root.0.join("server"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["files"]);

    // What was allowed can be taken back.
    forbid(&d, &given.backend, &given.data).unwrap();
    let again = create(&d);
    let e = unwatched(|w| again.run(&mut d, &backends, &me(), w)).unwrap_err();
    assert_eq!(e.code, "transfer-not-allowed");
}

#[test]
fn a_remote_training_is_cancelled() {
    let root = folder();
    let server = serve(&root.0);
    let mut d = dataset_in(&root.0, registry_with(&[&remote(&root.0, &server.address)]));
    let backends = backends(&d);
    let trial = Trial::create(&d, there(100_000), Default::default(), &backends, &me()).unwrap();
    unwatched(|w| transfer(&d, trial.id(), true, &backends, &me(), w)).unwrap();
    let cancel = CancellationToken::new();
    let begun = AtomicBool::new(false);
    let e = std::thread::scope(|s| {
        s.spawn(|| {
            while !begun.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
                let state = trial.state().unwrap();
                begun.store(!state.checkpoints.is_empty(), Ordering::Relaxed);
            }
            cancel.cancel();
        });
        let watch = Watch {
            cancel: &cancel,
            progress: &|_, _| {},
        };
        trial.run(&mut d, &backends, &me(), &watch).unwrap_err()
    });
    assert_eq!(e.code, "cancelled");
    let state = trial.state().unwrap();
    assert_eq!(state.status, Status::Cancelled);
    // What it had learned until then came back with the answer.
    assert!(!state.checkpoints.is_empty());
    for c in &state.checkpoints {
        let bytes = ov_data::read(&trial.folder().join(&c.file)).unwrap();
        assert_eq!(ov_data::digest(&bytes), c.sha256);
    }
    // The other end stopped, too, and answers again.
    let again = Trial::create(&d, there(3), Default::default(), &backends, &me()).unwrap();
    unwatched(|w| again.run(&mut d, &backends, &me(), w)).unwrap();
}

#[test]
fn strangers_and_other_computers_are_refused() {
    let root = folder();
    let server = serve(&root.0);
    // No address of another computer, whatever the file says.
    std::fs::write(
        root.0.join("far.json"),
        json!({"id": "openvision.remote.far", "name": "Far", "address": "192.0.2.1:7001",
               "token_file": "token", "place": "far away"})
        .to_string(),
    )
    .unwrap();
    let far = Remote::open(&root.0.join("far.json")).err().unwrap();
    assert_eq!(far.code, "remote-not-local");
    let backend = registry()
        .training_backends()
        .get("example.training")
        .unwrap()
        .clone();
    let open = Server::new(
        "0.0.0.0:0",
        &root.0.join("token"),
        backend,
        &root.0.join("x"),
    );
    assert_eq!(open.err().unwrap().code, "remote-not-local");

    let ask = |message: serde_json::Value| -> serde_json::Value {
        let mut s = TcpStream::connect(&server.address).unwrap();
        let bytes = message.to_string();
        s.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
        s.write_all(bytes.as_bytes()).unwrap();
        let mut size = [0; 4];
        s.read_exact(&mut size).unwrap();
        let mut answer = vec![0; u32::from_le_bytes(size) as usize];
        s.read_exact(&mut answer).unwrap();
        serde_json::from_slice(&answer).unwrap()
    };
    let protocol = ov_train::remote::PROTOCOL;
    let wrong = ask(json!({"protocol": protocol, "token": "guess", "op": "describe"}));
    assert_eq!(wrong["code"], "wrong-token");
    let old = ask(json!({"protocol": "openvision.remote-training/0", "token": TOKEN}));
    assert_eq!(old["code"], "unsupported-protocol");

    // A path that leads out of the folder of a job is not taken.
    let mut s = TcpStream::connect(&server.address).unwrap();
    let mut say = |message: serde_json::Value| {
        let bytes = message.to_string();
        s.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
        s.write_all(bytes.as_bytes()).unwrap();
    };
    say(json!({"protocol": protocol, "token": TOKEN, "op": "train"}));
    say(json!({"job": {}, "files": [
        {"part": "data", "path": "../../evil", "sha256": "0".repeat(64), "bytes": 1}
    ]}));
    let mut text = String::new();
    let mut answer = Vec::new();
    s.read_to_end(&mut answer).unwrap();
    text.push_str(&String::from_utf8_lossy(&answer));
    assert!(text.contains("is not taken"), "{text}");
}
