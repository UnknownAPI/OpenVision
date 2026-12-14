//! Work of which only the latest request counts (ADR 0080).
//!
//! Somebody drags a slider and every step asks for a preview. [`Latest`]
//! waits until the requests pause, runs one at a time, asks the one that
//! runs to stop when a newer one has come, and never starts those in
//! between. It hands results back in the order of requests or not at all.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ov_core::{CancellationToken, threads};

type Work = Box<dyn FnOnce(&CancellationToken) + Send>;

struct Waiting {
    number: u64,
    due: Instant,
    work: Work,
}

#[derive(Default)]
struct State {
    asked: u64,
    waiting: Option<Waiting>,
    running: Option<(u64, CancellationToken)>,
    /// A thread is there and looks for work.
    served: bool,
    started: u64,
    dropped: u64,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What became of requests, to measure with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LatestCounts {
    pub asked: u64,
    pub started: u64,
    /// Replaced before they started.
    pub dropped: u64,
}

/// Runs the latest of many requests.
#[derive(Clone)]
pub struct Latest {
    shared: Arc<Shared>,
    pause: Duration,
}

impl Latest {
    /// A request starts when none has followed it for `pause`.
    pub fn new(pause: Duration) -> Self {
        Self {
            shared: Arc::default(),
            pause,
        }
    }

    /// Asks for `work` in place of everything asked for before. It is given
    /// a token that is cancelled when a later request comes; the number says
    /// with [`Latest::is_latest`] whether its answer still counts.
    pub fn ask(&self, work: impl FnOnce(&CancellationToken) + Send + 'static) -> u64 {
        let mut state = self.shared.state();
        state.asked += 1;
        let number = state.asked;
        if let Some((_, cancel)) = &state.running {
            cancel.cancel();
        }
        let waiting = Waiting {
            number,
            due: Instant::now() + self.pause,
            work: Box::new(work),
        };
        if state.waiting.replace(waiting).is_some() {
            state.dropped += 1;
        }
        if !state.served {
            state.served = true;
            let shared = Arc::clone(&self.shared);
            std::thread::spawn(move || serve(&shared));
        }
        drop(state);
        self.shared.changed.notify_all();
        number
    }

    pub fn is_latest(&self, number: u64) -> bool {
        self.shared.state().asked == number
    }

    /// Nothing asked for so far counts any more: what waits is forgotten and
    /// what runs is asked to stop.
    pub fn forget(&self) {
        let mut state = self.shared.state();
        state.asked += 1;
        if state.waiting.take().is_some() {
            state.dropped += 1;
        }
        if let Some((_, cancel)) = &state.running {
            cancel.cancel();
        }
        drop(state);
        self.shared.changed.notify_all();
    }

    /// Waits until nothing runs and nothing waits. False when that took
    /// longer than `at_most`.
    pub fn settle(&self, at_most: Duration) -> bool {
        let until = Instant::now() + at_most;
        let mut state = self.shared.state();
        while state.waiting.is_some() || state.running.is_some() {
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return false;
            };
            state = (self.shared.changed.wait_timeout(state, left))
                .map_or_else(|e| e.into_inner().0, |(state, _)| state);
        }
        true
    }

    pub fn counts(&self) -> LatestCounts {
        let state = self.shared.state();
        LatestCounts {
            asked: state.asked,
            started: state.started,
            dropped: state.dropped,
        }
    }
}

/// Runs what is due, one after the other, and ends when nothing waits.
fn serve(shared: &Shared) {
    let mut state = shared.state();
    loop {
        let Some(waiting) = &state.waiting else {
            state.served = false;
            shared.changed.notify_all();
            return;
        };
        if let Some(left) = waiting.due.checked_duration_since(Instant::now()) {
            if !left.is_zero() {
                state = (shared.changed.wait_timeout(state, left))
                    .map_or_else(|e| e.into_inner().0, |(state, _)| state);
                continue;
            }
        }
        let Some(Waiting { number, work, .. }) = state.waiting.take() else {
            continue;
        };
        let cancel = CancellationToken::new();
        state.running = Some((number, cancel.clone()));
        state.started += 1;
        drop(state);
        // Somebody looks at the screen: before work nobody waits for. A
        // panic is that of one request; the next is served.
        let run = std::panic::AssertUnwindSafe(|| threads::urgent(|| work(&cancel)));
        drop(std::panic::catch_unwind(run));
        state = shared.state();
        state.running = None;
        shared.changed.notify_all();
    }
}
