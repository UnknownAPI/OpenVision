//! Version control against the installed git, in repositories of their own.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use ov_core::Registry;
use ov_core::data::DataError;

use ov_workbench::{Request, Workbench};
use serde_json::{Value, json};

struct Repo(PathBuf);

impl Repo {
    /// A repository in a folder with a space, or a folder without one.
    fn folder(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("ov git {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join("line")).unwrap();
        Self(at)
    }
    fn new(name: &str) -> Self {
        let repo = Self::folder(name);
        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "A Person"),
            ("user.email", "person@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }
    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join("line").join(name), text).unwrap();
    }
    fn ask(&self, mut request: Value) -> Result<Value, DataError> {
        request["folder"] = json!(self.0.join("line"));
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        let request: Request = serde_json::from_value(request).unwrap();
        ov_data::unwatched(|watch| Workbench::new(Arc::new(registry)).ask(request, watch))
    }
    fn ok(&self, request: Value) -> Value {
        self.ask(request.clone())
            .unwrap_or_else(|e| panic!("{request}: {}", e.message))
    }
    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }
    fn index(&self) -> String {
        self.ok(json!({"op": "git_status"}))["status"]["index"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `load → dark → count`, with a level and what else is given.
fn workflow(threshold: i64, change: impl FnOnce(&mut Value)) -> String {
    let mut w = json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Part",
        "nodes": {
            "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "a.pgm"}}},
            "dark": {"type": "std.image.threshold", "type_version": 1, "inputs": {
                "image": {"connection": {"node": "load", "port": "image"}},
                "threshold": {"const": threshold},
            }},
            "count": {"type": "std.mask.count", "type_version": 1, "inputs": {}},
        },
    });
    w["nodes"].as_object_mut().unwrap().remove("count");
    change(&mut w);
    serde_json::to_string_pretty(&w).unwrap()
}
const WORKFLOW: &str = "part.ovflow.json";

fn names(status: &Value, what: &str) -> Vec<String> {
    (status["status"]["files"].as_array().unwrap().iter())
        .filter(|f| !f[what].is_null() && f[what] != false)
        .map(|f| f["path"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_folder_without_a_repository_is_said_to_have_none() {
    let plain = Repo::folder("none");
    let answer = plain.ok(json!({"op": "git_status"}));
    assert!(answer["status"].is_null());
    assert_eq!(answer["without"][0], "no-repository");
    let e = plain.ask(json!({"op": "git_history"})).unwrap_err();
    assert_eq!(e.code, "no-repository");
}

#[test]
fn files_are_staged_summed_up_committed_and_found_again() {
    let repo = Repo::new("cycle");
    repo.write(WORKFLOW, &workflow(120, |_| {}));
    repo.write("notes.txt", "one\n");
    let all = json!({"op": "git_stage", "paths": [WORKFLOW, "notes.txt"]});
    let status = repo.ok(all);
    assert_eq!(names(&status, "staged"), ["notes.txt", WORKFLOW]);
    // Before the first commit something can be left out as well.
    let status = repo.ok(json!({"op": "git_unstage", "paths": ["notes.txt"]}));
    assert_eq!(names(&status, "untracked"), ["notes.txt"]);
    let proposal = repo.ok(json!({"op": "git_propose"}));
    assert_eq!(proposal["subject"], "Added part.ovflow.json");
    let index = proposal["index"].clone();
    let id =
        repo.ok(json!({"op": "git_commit", "message": "# First\n\nWith *stars*", "index": index}));
    // A line that begins with # is no comment here.
    assert!(
        repo.git(&["log", "-1", "--format=%B"])
            .starts_with("# First\n\nWith *stars*")
    );

    repo.write(WORKFLOW, &workflow(145, |_| {}));
    let compare = json!({"op": "git_compare", "path": WORKFLOW, "from": "head", "to": "working"});
    let answer = repo.ok(compare);
    assert_eq!(
        answer["sentences"],
        json!(["Changed dark.threshold from 120 to 145"])
    );
    assert_eq!(answer["workflow"]["impact"]["nodes"], json!(["dark"]));
    repo.ok(json!({"op": "git_stage", "paths": [WORKFLOW]}));
    let proposal = repo.ok(json!({"op": "git_propose"}));
    assert_eq!(
        proposal["subject"],
        "part: Changed dark.threshold from 120 to 145"
    );
    let index = proposal["index"].clone();

    // What was staged since was not looked at.
    repo.ok(json!({"op": "git_stage", "paths": ["notes.txt"]}));
    let late = json!({"op": "git_commit", "message": "x", "index": index});
    assert_eq!(
        repo.ask(late.clone()).unwrap_err().code,
        "git-index-changed"
    );
    repo.ok(json!({"op": "git_unstage", "paths": ["notes.txt"]}));
    repo.ok(late);

    let history = repo.ok(json!({"op": "git_history", "path": WORKFLOW}));
    let commits = history["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[1]["id"], id);
    assert_eq!(commits[0]["author"], "A Person");
    let files = repo.ok(json!({"op": "git_files", "commit": commits[0]["id"]}));
    assert_eq!(files, json!([{"path": WORKFLOW, "state": "modified"}]));
    let files = repo.ok(json!({"op": "git_files", "commit": id}));
    assert_eq!(files[0]["state"], "added");
    // The earlier state can be opened, and the file itself is untouched.
    let was = repo.ok(json!({"op": "git_version", "path": WORKFLOW, "version": id}));
    assert_eq!(
        std::fs::read_to_string(was.as_str().unwrap()).unwrap(),
        workflow(120, |_| {})
    );
    let between =
        json!({"op": "git_compare", "path": WORKFLOW, "from": id, "to": commits[0]["id"]});
    assert_eq!(
        repo.ok(between)["sentences"][0],
        "Changed dark.threshold from 120 to 145"
    );
    let branches = repo.ok(json!({"op": "git_branches"}));
    assert_eq!(
        (&branches[0]["name"], &branches[0]["current"]),
        (&json!("main"), &json!(true))
    );
}

#[test]
fn other_files_are_compared_by_lines_and_renames_are_followed() {
    let repo = Repo::new("lines");
    repo.write("notes.txt", "one\ntwo\nthree\nfour\n");
    repo.commit_all("notes");
    repo.write("notes.txt", "one\n2\nthree\nfour\n");
    let compare =
        json!({"op": "git_compare", "path": "notes.txt", "from": "index", "to": "working"});
    let text = repo.ok(compare)["text"].as_str().unwrap().to_owned();
    assert!(text.contains("-two") && text.contains("+2"), "{text}");
    repo.git(&["mv", "line/notes.txt", "line/said.txt"]);
    let status = repo.ok(json!({"op": "git_status"}));
    assert_eq!(status["status"]["files"][0]["from"], "notes.txt");
    let proposal = repo.ok(json!({"op": "git_propose"}));
    assert_eq!(proposal["subject"], "Renamed notes.txt to said.txt");
}

#[test]
fn only_the_canvas_is_said_to_be_only_the_canvas() {
    let repo = Repo::new("canvas");
    let layout = |x: i32| {
        json!({"format": "openvision.layout", "format_version": 1, "nodes": {"load": {"x": x, "y": 0}}}).to_string()
    };
    repo.write(WORKFLOW, &workflow(120, |_| {}));
    repo.write("part.ovflow.layout.json", &layout(0));
    repo.commit_all("part");
    repo.write("part.ovflow.layout.json", &layout(50));
    repo.ok(json!({"op": "git_stage", "paths": ["part.ovflow.layout.json"]}));
    let subject = repo.ok(json!({"op": "git_propose"}))["subject"].clone();
    assert_eq!(subject, "part: Moved things on the canvas only");
}

#[test]
fn hooks_and_ignored_files_are_respected_and_paths_stay_in_the_folder() {
    let repo = Repo::new("hooks");
    repo.write(".gitignore", "*.tmp\n");
    repo.write("x.tmp", "x");
    repo.write("a.txt", "a");
    std::fs::write(repo.0.join("outside.txt"), "o").unwrap();
    let hook = repo.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho 'not on a Friday' >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let status = repo.ok(json!({"op": "git_status"}));
    assert_eq!(names(&status, "untracked"), [".gitignore", "a.txt"]);
    let e = repo
        .ask(json!({"op": "git_stage", "paths": ["x.tmp"]}))
        .unwrap_err();
    assert_eq!(e.code, "git-refused");
    assert!(e.message.contains("ignored"), "{}", e.message);
    for path in [
        "../outside.txt",
        "/etc/passwd",
        "a/../../outside.txt",
        ":/outside.txt",
        ":(top)outside.txt",
    ] {
        assert!(
            repo.ask(json!({"op": "git_stage", "paths": [path]}))
                .is_err(),
            "{path}"
        );
    }
    repo.ok(json!({"op": "git_stage", "paths": ["a.txt"]}));
    let commit = json!({"op": "git_commit", "message": "a", "index": repo.index()});
    let e = repo.ask(commit).unwrap_err();
    assert!(e.message.contains("not on a Friday"), "{}", e.message);
    assert_eq!(
        names(&repo.ok(json!({"op": "git_status"})), "staged"),
        ["a.txt"]
    );
    // What else is staged is said: the commit would have it too.
    repo.git(&["add", "outside.txt"]);
    let status = repo.ok(json!({"op": "git_status"}));
    assert_eq!(status["status"]["staged_elsewhere"], json!(["outside.txt"]));
    for version in ["main", "--all", "HEAD"] {
        let asked = json!({"op": "git_version", "path": "a.txt", "version": version});
        assert_eq!(repo.ask(asked).unwrap_err().code, "invalid-version");
    }
}

/// Two branches change the workflow; a merge leaves it in conflict.
fn conflict(name: &str, ours: &str, theirs: &str) -> Repo {
    let repo = Repo::new(name);
    repo.write(WORKFLOW, &workflow(120, |_| {}));
    repo.commit_all("base");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.write(WORKFLOW, theirs);
    repo.commit_all("theirs");
    repo.git(&["checkout", "-q", "main"]);
    repo.write(WORKFLOW, ours);
    repo.commit_all("ours");
    repo.git(&["merge", "other"]);
    let status = repo.ok(json!({"op": "git_status"}));
    assert_eq!(status["status"]["underway"], "merge");
    assert_eq!(names(&status, "conflicted"), [WORKFLOW]);
    repo
}

#[test]
fn what_one_side_changed_goes_together_and_what_both_changed_is_decided() {
    let blur = |w: &mut Value| {
        w["nodes"]["dark"]["inputs"]["mode"] = json!({"const": "binary_inverse"});
    };
    let path = |w: &mut Value| {
        w["nodes"]["load"]["inputs"]["path"] = json!({"const": "b.pgm"});
    };
    let repo = conflict("merge", &workflow(130, path), &workflow(145, blur));
    let before = std::fs::read_to_string(repo.0.join("line").join(WORKFLOW)).unwrap();
    assert!(before.contains("<<<<<<<"));
    let view = repo.ok(json!({"op": "git_conflict", "path": WORKFLOW}));
    assert_eq!(
        view["theirs"],
        json!(["Changed dark.mode from the default to binary_inverse"])
    );
    assert_eq!(
        view["ours"],
        json!(["Changed load.path from a.pgm to b.pgm"])
    );
    let conflicts = view["merge"]["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1);
    let id = conflicts[0]["id"].as_str().unwrap();
    assert_eq!(
        view["conflicts"][id][0],
        "Changed dark.threshold from 120 to 145"
    );

    let undecided = json!({"op": "git_resolve", "path": WORKFLOW, "decided": {}});
    assert_eq!(repo.ask(undecided).unwrap_err().code, "conflict-undecided");
    let after = || std::fs::read_to_string(repo.0.join("line").join(WORKFLOW)).unwrap();
    assert_eq!(
        after(),
        before,
        "nothing is written before everything is decided"
    );
    let decided = json!({"op": "git_resolve", "path": WORKFLOW, "decided": {id: "theirs"}});
    repo.ok(decided);
    let written: Value = serde_json::from_str(&after()).unwrap();
    let inputs = &written["nodes"]["dark"]["inputs"];
    assert_eq!(inputs["threshold"]["const"], 145);
    assert_eq!(inputs["mode"]["const"], "binary_inverse");
    assert_eq!(written["nodes"]["load"]["inputs"]["path"]["const"], "b.pgm");
    // Nothing was staged by that: the person looks at it first.
    let status = repo.ok(json!({"op": "git_status"}));
    assert_eq!(names(&status, "conflicted"), [WORKFLOW]);
    repo.ok(json!({"op": "git_stage", "paths": [WORKFLOW]}));
    repo.ok(json!({"op": "git_commit", "message": "Merge other", "index": repo.index()}));
    let status = repo.ok(json!({"op": "git_status"}));
    assert!(status["status"]["underway"].is_null());
}

#[test]
fn a_node_one_side_needs_and_the_other_took_away_is_a_conflict_and_no_broken_workflow() {
    let without = |w: &mut Value| {
        let nodes = w["nodes"].as_object_mut().unwrap();
        nodes.remove("dark");
    };
    let uses = |w: &mut Value| {
        w["nodes"]["total"] = json!({
            "type": "std.image.count_nonzero", "type_version": 1,
            "inputs": {"image": {"connection": {"node": "dark", "port": "image"}}},
        });
    };
    let repo = conflict("needs", &workflow(120, without), &workflow(145, uses));
    let view = repo.ok(json!({"op": "git_conflict", "path": WORKFLOW}));
    let conflicts = view["merge"]["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 2, "{view:#}");
    let resolve = |which: &str| {
        let decided: std::collections::BTreeMap<_, _> = (conflicts.iter())
            .map(|c| (c["id"].as_str().unwrap(), which))
            .collect();
        repo.ask(json!({"op": "git_resolve", "path": WORKFLOW, "decided": decided}))
    };
    for conflict in conflicts {
        assert_eq!(conflict["why"], "this side took dark away");
    }
    let before = std::fs::read_to_string(repo.0.join("line").join(WORKFLOW)).unwrap();
    // Taken over without the node it needs, it could not run.
    let e = resolve("theirs").unwrap_err();
    println!("{}: {}", e.code, e.message);
    let after = std::fs::read_to_string(repo.0.join("line").join(WORKFLOW)).unwrap();
    assert_eq!(after, before);
    resolve("ours").unwrap();
}
