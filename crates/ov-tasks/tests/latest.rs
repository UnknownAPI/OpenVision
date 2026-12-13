//! Of many requests the latest counts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use ov_tasks::{Latest, LatestCounts};

const LONG: Duration = Duration::from_secs(20);

#[test]
fn what_was_replaced_before_it_started_never_runs() {
    let latest = Latest::new(Duration::from_millis(300));
    let seen = Arc::new(Mutex::new(Vec::new()));
    for step in 0..20 {
        let seen = Arc::clone(&seen);
        latest.ask(move |_| seen.lock().unwrap().push(step));
    }
    assert!(latest.settle(LONG));
    assert_eq!(*seen.lock().unwrap(), [19]);
    let counts = LatestCounts {
        asked: 20,
        started: 1,
        dropped: 19,
    };
    assert_eq!(latest.counts(), counts);
}

#[test]
fn what_runs_is_asked_to_stop_and_only_one_runs_at_a_time() {
    let latest = Latest::new(Duration::ZERO);
    let running = Arc::new(Barrier::new(2));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (inside, log) = (Arc::clone(&running), Arc::clone(&seen));
    let first = latest.ask(move |cancel| {
        inside.wait();
        let until = Instant::now() + LONG;
        while !cancel.is_cancelled() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        log.lock().unwrap().push(("first", cancel.is_cancelled()));
    });
    running.wait();
    assert!(latest.is_latest(first));
    let log = Arc::clone(&seen);
    let second = latest.ask(move |cancel| {
        log.lock().unwrap().push(("second", cancel.is_cancelled()));
    });
    assert!(latest.settle(LONG));
    assert!(!latest.is_latest(first) && latest.is_latest(second));
    assert_eq!(*seen.lock().unwrap(), [("first", true), ("second", false)]);
}

#[test]
fn a_request_that_panics_or_is_forgotten_does_no_harm() {
    let latest = Latest::new(Duration::from_millis(5));
    latest.ask(|_| panic!("a preview failed"));
    assert!(latest.settle(LONG));
    let number = latest.ask(|_| panic!("never started"));
    latest.forget();
    assert!(latest.settle(LONG) && !latest.is_latest(number));
    let done = Arc::new(Mutex::new(false));
    let set = Arc::clone(&done);
    latest.ask(move |_| *set.lock().unwrap() = true);
    assert!(latest.settle(LONG));
    assert!(*done.lock().unwrap());
}
