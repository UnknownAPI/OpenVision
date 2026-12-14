//! The lifecycle of tasks from outside: what runs when, how it stops, and
//! what is known afterwards, also to another program.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use ov_data::{Author, Result, error};
use ov_tasks::{Limits, Priority, Running, TaskNeeds, TaskSpec, TaskStatus, Tasks};
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(20);

fn spec(title: &str) -> TaskSpec {
    TaskSpec::new("test.work", title, Author::person("Ada"))
}

fn one() -> Limits {
    Limits {
        at_once: 1,
        ..Limits::default()
    }
}

/// Work that runs until it is asked to stop.
fn until_stopped(running: &Running<'_>) -> Result<Value> {
    running.watch(|w| {
        (w.progress)(1, 2);
        while !w.cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    error("cancelled", "it was stopped")
}

fn until(what: impl Fn() -> bool) {
    for _ in 0..4000 {
        if what() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it did not happen");
}

#[test]
fn a_task_says_where_it_is_and_what_came_of_it() {
    let tasks = Tasks::new("test", Limits::default());
    let (go, wait) = mpsc::channel::<()>();
    let made = tasks.start(spec("import"), move |running| {
        running.progress(3, 10);
        running.waiting("the other side");
        wait.recv().unwrap();
        running.stage("writes");
        running.result(json!({"dataset": "plates"}));
        Ok(json!({"samples": 10}))
    });
    let id = made.unwrap().id;
    until(|| tasks.get(&id).unwrap().status == TaskStatus::Waiting);
    let seen = tasks.get(&id).unwrap();
    assert_eq!((seen.progress.done, seen.progress.of), (3, 10));
    assert_eq!(seen.progress.stage.as_deref(), Some("the other side"));
    assert!(seen.started.is_some() && seen.ended.is_none());
    go.send(()).unwrap();
    let done = tasks.wait(&id, LONG).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.result, Some(json!({"dataset": "plates"})));
    // The answer is given once and is not in the record.
    until(|| {
        tasks
            .answer(&id)
            .is_some_and(|a| a.unwrap() == json!({"samples": 10}))
    });
    assert!(tasks.answer(&id).is_none());
    assert_eq!(tasks.get("k0009").unwrap_err().code, "unknown-task");
}

#[test]
fn what_fails_says_why_and_a_panic_stays_inside() {
    let tasks = Tasks::new("test", Limits::default());
    let failed = tasks.start(spec("a"), |_| error("no-samples", "there are none"));
    let panicked = tasks.start(spec("b"), |_| panic!("on purpose"));
    let code = |id: &str| {
        let r = tasks.wait(id, LONG).unwrap();
        assert_eq!(r.status, TaskStatus::Failed);
        r.failure.unwrap().code
    };
    assert_eq!(code(&failed.unwrap().id), "no-samples");
    assert_eq!(code(&panicked.unwrap().id), "task-panicked");
}

#[test]
fn stopping_is_asked_for_and_then_happens_or_does_not() {
    let tasks = Tasks::new("test", one());
    let runs = tasks.start(spec("runs"), until_stopped).unwrap().id;
    let begun = Arc::new(AtomicBool::new(false));
    let flag = begun.clone();
    let waits = tasks.start(spec("waits"), move |_| {
        flag.store(true, Ordering::Relaxed);
        Ok(Value::Null)
    });
    let waits = waits.unwrap();
    assert_eq!(waits.status, TaskStatus::Queued);
    assert_eq!(waits.waits_for.as_deref(), Some("1 other tasks run"));
    // One that waits never begins.
    assert_eq!(
        tasks.cancel(&waits.id).unwrap().status,
        TaskStatus::Cancelled
    );
    until(|| tasks.get(&runs).unwrap().status == TaskStatus::Running);
    assert!(tasks.cancel(&runs).unwrap().cancel_requested.is_some());
    assert_eq!(
        tasks.wait(&runs, LONG).unwrap().status,
        TaskStatus::Cancelled
    );
    assert!(!begun.load(Ordering::Relaxed));

    // Work that does not look is asked, and ends as it ends.
    let (go, wait) = mpsc::channel::<()>();
    let deaf = tasks.start(spec("deaf"), move |running| {
        wait.recv().unwrap();
        running.stage("still at it");
        Ok(Value::Null)
    });
    let deaf = deaf.unwrap().id;
    assert_eq!(tasks.cancel(&deaf).unwrap().status, TaskStatus::Cancelling);
    let short = tasks.wait(&deaf, Duration::from_millis(50)).unwrap();
    assert_eq!(short.status, TaskStatus::Cancelling);
    go.send(()).unwrap();
    let done = tasks.wait(&deaf, LONG).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(done.cancel_requested.is_some());
}

/// Records which titles began, one after the other.
struct Order(Arc<Mutex<Vec<String>>>);

impl Order {
    fn work(&self, title: &str) -> impl FnOnce(&Running<'_>) -> Result<Value> + Send + 'static {
        let (all, title) = (self.0.clone(), title.to_owned());
        move |_| {
            all.lock().unwrap().push(title);
            Ok(Value::Null)
        }
    }

    fn begun(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

#[test]
fn the_urgent_go_first_and_a_person_does_not_wait_for_the_rest() {
    let tasks = Tasks::new("test", one());
    let order = Order(Arc::default());
    let first = tasks.start(spec("first"), until_stopped).unwrap().id;
    let background = spec("background").with_priority(Priority::Background);
    tasks.start(background, order.work("background")).unwrap();
    tasks.start(spec("normal"), order.work("normal")).unwrap();
    let preview = spec("preview").with_priority(Priority::Interactive);
    let preview = tasks.start(preview, order.work("preview")).unwrap().id;
    assert_eq!(
        tasks.wait(&preview, LONG).unwrap().status,
        TaskStatus::Completed
    );
    assert_eq!(order.begun(), ["preview"]);
    tasks.cancel(&first).unwrap();
    until(|| order.begun().len() == 3);
    assert_eq!(order.begun(), ["preview", "normal", "background"]);
}

#[test]
fn budgets_hold_and_nothing_waits_for_ever() {
    let limits = Limits {
        at_once: 8,
        memory_mb: 1000,
        ..Limits::default()
    };
    let tasks = Tasks::new("test", limits);
    let memory = |mb| TaskNeeds {
        memory_mb: mb,
        ..TaskNeeds::default()
    };
    let (now, most) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let held = |mb: u32| {
        let (now, most) = (now.clone(), most.clone());
        move |_: &Running<'_>| {
            let at = now.fetch_add(mb, Ordering::SeqCst) + mb;
            most.fetch_max(at, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
            now.fetch_sub(mb, Ordering::SeqCst);
            Ok(Value::Null)
        }
    };
    let mut all = Vec::new();
    for mb in [600, 300, 1000, 300, 300, 600, 200] {
        let made = tasks.start(spec("m").with_needs(memory(mb)), held(mb));
        all.push(made.unwrap().id);
    }
    for id in &all {
        assert_eq!(tasks.wait(id, LONG).unwrap().status, TaskStatus::Completed);
    }
    assert!(most.load(Ordering::SeqCst) <= 1000);
    let e = tasks.start(spec("huge").with_needs(memory(1001)), |_| Ok(Value::Null));
    assert_eq!(e.unwrap_err().code, "over-budget");

    // One at a time on the same dataset, whatever else there is room for.
    let on = |what: &str| TaskNeeds {
        alone_on: Some(what.into()),
        ..TaskNeeds::default()
    };
    let a = tasks.start(spec("a").with_needs(on("plates")), until_stopped);
    let a = a.unwrap().id;
    let b = tasks.start(spec("b").with_needs(on("plates")), |_| Ok(Value::Null));
    let b = b.unwrap();
    assert_eq!(b.status, TaskStatus::Queued);
    assert!(b.waits_for.unwrap().contains(&a));
    let c = tasks.start(spec("c").with_needs(on("other")), |_| Ok(Value::Null));
    let c = c.unwrap().id;
    assert_eq!(tasks.wait(&c, LONG).unwrap().status, TaskStatus::Completed);
    tasks.cancel(&a).unwrap();
    assert_eq!(
        tasks.wait(&b.id, LONG).unwrap().status,
        TaskStatus::Completed
    );

    // A backend has one place unless somebody says more.
    let gpu = TaskNeeds {
        backend: Some("gpu".into()),
        ..TaskNeeds::default()
    };
    let d = tasks.start(spec("d").with_needs(gpu.clone()), until_stopped);
    let e = tasks.start(spec("e").with_needs(gpu), |_| Ok(Value::Null));
    assert_eq!(e.unwrap().status, TaskStatus::Queued);
    tasks.cancel(&d.unwrap().id).unwrap();
}

#[test]
fn closing_stops_what_runs_and_takes_nothing_new() {
    let tasks = Tasks::new("test", one());
    let runs = tasks.start(spec("runs"), until_stopped).unwrap().id;
    let waits = tasks.start(spec("waits"), until_stopped).unwrap().id;
    assert!(tasks.shut_down(LONG));
    for id in [&runs, &waits] {
        assert_eq!(tasks.get(id).unwrap().status, TaskStatus::Cancelled);
    }
    let late = tasks.start(spec("late"), until_stopped).unwrap_err();
    assert_eq!(late.code, "shutting-down");

    // What does not stop in time is said to be interrupted, not cancelled.
    let tasks = Tasks::new("test", one());
    let (go, wait) = mpsc::channel::<()>();
    let deaf = tasks.start(spec("deaf"), move |_| {
        let _ = wait.recv();
        Ok(Value::Null)
    });
    until(|| {
        tasks
            .get(&deaf.as_ref().unwrap().id)
            .unwrap()
            .status
            .is_active()
    });
    assert!(!tasks.shut_down(Duration::from_millis(30)));
    let status = tasks.get(&deaf.unwrap().id).unwrap().status;
    assert_eq!(status, TaskStatus::Interrupted);
    drop(go);
}

#[test]
fn work_on_the_callers_thread_is_a_task_too() {
    let tasks = Tasks::new("test", one());
    let here = std::thread::current().id();
    let (seen, inner) = (Mutex::new(None), tasks.clone());
    let answer = tasks.run_here(spec("here"), |running| {
        *seen.lock().unwrap() = Some(inner.get(&running.id()).unwrap().status);
        assert_eq!(std::thread::current().id(), here);
        Ok(42)
    });
    assert_eq!(answer.unwrap(), 42);
    assert_eq!(*seen.lock().unwrap(), Some(TaskStatus::Preparing));
    assert_eq!(tasks.list()[0].status, TaskStatus::Completed);
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn records_outlive_the_program_and_do_not_claim_to_run() {
    let folder = std::env::temp_dir().join(format!("ov-tasks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let folder = Folder(folder);
    let tasks = Tasks::kept_in("test", Limits::default(), &folder.0).unwrap();
    let done = tasks.start(spec("done"), |r| {
        r.result(json!({"study": "e0001"}));
        Ok(Value::Null)
    });
    let done = done.unwrap().id;
    tasks.wait(&done, LONG).unwrap();

    // A program that is gone: nobody writes its file any more.
    let mut lost = tasks.get(&done).unwrap();
    lost.id = "k0007".into();
    lost.status = TaskStatus::Running;
    lost.ended = None;
    lost.program.process = u32::MAX;
    let text = serde_json::to_string(&lost).unwrap();
    std::fs::write(folder.0.join("k0007.json"), text).unwrap();

    let other = Tasks::kept_in("other", Limits::default(), &folder.0).unwrap();
    let all = other.list();
    assert_eq!(all.len(), 2);
    assert_eq!(
        (all[0].id.as_str(), all[0].status),
        ("k0007", TaskStatus::Interrupted)
    );
    assert_eq!(all[1].result, Some(json!({"study": "e0001"})));
    // Numbers go on after what is there.
    let next = other.start(spec("next"), |_| Ok(Value::Null)).unwrap();
    assert_eq!(next.id, "k0008");

    // Another program asks, and the one that works hears it.
    let runs = tasks.start(spec("runs"), until_stopped).unwrap().id;
    assert!(!other.get(&runs).unwrap().status.is_over());
    other.cancel(&runs).unwrap();
    assert_eq!(
        other.wait(&runs, LONG).unwrap().status,
        TaskStatus::Cancelled
    );
}
