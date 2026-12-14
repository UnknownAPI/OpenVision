//! One budget of threads for the whole process (ADR 0074).
//!
//! Everything that computes on more than one thread asks here first: the
//! scheduler of the engine, loops, a matcher that scans an image in bands, a
//! dataset evaluated sample by sample, an inference backend with threads of
//! its own. The calling thread is always there; what is leased is *extra*
//! threads. Asking never waits: a caller gets what is free, possibly nothing,
//! and then does the work itself. Layers inside each other therefore share
//! the processors instead of multiplying their threads, and nothing can wait
//! for a thread that waits for it.
//!
//! How many threads take part never changes a result. Code that splits work
//! joins the parts in the order of the work, not of completion.

use std::cell::Cell;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};
use std::time::Duration;

/// How many threads may compute at the same time; 0: as many as the machine
/// has processors for this process.
static CAPACITY: AtomicUsize = AtomicUsize::new(0);
/// Extra threads leased now.
static LEASED: AtomicUsize = AtomicUsize::new(0);
/// Extra threads only urgent work may lease.
static RESERVED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Whether what this thread does is urgent.
    static URGENT: Cell<bool> = const { Cell::new(false) };
}

/// Keeps `threads` of the budget for work somebody waits for ([`urgent`]);
/// 0, the default: none. Threads already leased are not taken away.
pub fn set_reserved(threads: usize) {
    RESERVED.store(threads, Ordering::Relaxed);
}

/// Does work somebody waits for: it, and the work it gives to other threads
/// here, may also lease the threads [`set_reserved`] keeps.
pub fn urgent<R>(work: impl FnOnce() -> R) -> R {
    with_urgency(true, work)
}

fn with_urgency<R>(urgent: bool, work: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            URGENT.set(self.0);
        }
    }
    let _back = Back(URGENT.replace(urgent));
    work()
}

/// The most extra threads leased at the same time so far.
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn processors() -> usize {
    static COUNT: LazyLock<usize> =
        LazyLock::new(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    *COUNT
}

/// How many threads of this process may compute at the same time.
pub fn capacity() -> usize {
    match CAPACITY.load(Ordering::Relaxed) {
        0 => processors(),
        n => n,
    }
}

/// Sets [`capacity`] for the process; 0: one per processor. Threads already
/// leased are not taken away.
pub fn set_capacity(threads: usize) {
    CAPACITY.store(threads, Ordering::Relaxed);
}

/// How the budget is used now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ThreadUse {
    pub capacity: usize,
    pub leased: usize,
    pub peak_leased: usize,
}

pub fn usage() -> ThreadUse {
    ThreadUse {
        capacity: capacity(),
        leased: LEASED.load(Ordering::Relaxed),
        peak_leased: PEAK.load(Ordering::Relaxed),
    }
}

/// Extra threads somebody may use until this is dropped.
#[derive(Debug)]
pub struct Lease {
    extra: usize,
}

impl Lease {
    /// Extra threads granted, beside the calling one.
    pub fn extra(&self) -> usize {
        self.extra
    }

    /// Threads that may compute, the calling one included.
    pub fn threads(&self) -> usize {
        self.extra + 1
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        LEASED.fetch_sub(self.extra, Ordering::AcqRel);
    }
}

/// Leases up to `extra` threads beside the calling one: as many as are free.
pub fn lease(extra: usize) -> Lease {
    let reserved = if URGENT.get() {
        0
    } else {
        RESERVED.load(Ordering::Relaxed)
    };
    let limit = capacity().saturating_sub(1 + reserved);
    let mut used = LEASED.load(Ordering::Relaxed);
    loop {
        let granted = extra.min(limit.saturating_sub(used));
        if granted == 0 {
            return Lease { extra: 0 };
        }
        let after = used + granted;
        match LEASED.compare_exchange_weak(used, after, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => {
                PEAK.fetch_max(after, Ordering::Relaxed);
                return Lease { extra: granted };
            }
            Err(now) => used = now,
        }
    }
}

/// Counts threads a library runs by itself and that cannot be fewer (a
/// session prepared with a number of threads), so that others take less.
pub fn occupy(extra: usize) -> Lease {
    LEASED.fetch_add(extra, Ordering::AcqRel);
    Lease { extra }
}

/// Splits `0..count` into contiguous parts of at least `smallest` items, runs
/// `part` on each, on as many threads as are free and at most `most`, and
/// returns the results in the order of the parts. A panic in a part is raised
/// again here.
pub fn in_parts<R: Send>(
    count: usize,
    smallest: usize,
    most: usize,
    part: impl Fn(Range<usize>) -> R + Sync,
) -> Vec<R> {
    if count == 0 {
        return Vec::new();
    }
    let wanted = (count / smallest.max(1)).clamp(1, most.max(1));
    let lease = lease(wanted - 1);
    let size = count.div_ceil(lease.threads());
    if lease.extra() == 0 {
        return vec![part(0..count)];
    }
    let part = &part;
    let urgent = URGENT.get();
    std::thread::scope(|scope| {
        let others: Vec<_> = (size..count)
            .step_by(size)
            .map(|start| {
                scope.spawn(move || with_urgency(urgent, || part(start..(start + size).min(count))))
            })
            .collect();
        let mut results = Vec::with_capacity(others.len() + 1);
        results.push(part(0..size.min(count)));
        for other in others {
            results.push(
                other
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            );
        }
        results
    })
}

/// A buffer of `rows` rows of `length` values each, every row filled by
/// `fill(row, values)`, which returns false to stop everything (a run that was
/// cancelled): then there is no buffer. Bands of at least `smallest` rows are
/// filled at the same time where threads are free.
pub fn fill_rows<T: Copy + Default + Send>(
    rows: usize,
    length: usize,
    smallest: usize,
    fill: impl Fn(usize, &mut [T]) -> bool + Sync,
) -> Option<Vec<T>> {
    let mut values = vec![T::default(); rows * length];
    if values.is_empty() {
        return Some(values);
    }
    // Each row is written by one part only, so nobody waits for a lock.
    let slots: Vec<_> = values.chunks_exact_mut(length).map(Mutex::new).collect();
    let whole = in_parts(rows, smallest, 16, |band| {
        band.into_iter().all(|row| {
            slots[row]
                .lock()
                .is_ok_and(|mut values| fill(row, &mut values))
        })
    });
    drop(slots);
    whole.into_iter().all(|whole| whole).then_some(values)
}

type Job = Box<dyn FnOnce() + Send>;

/// Threads that wait for jobs instead of ending, so that starting one costs a
/// wake-up and not a thread.
struct Pool {
    state: Mutex<PoolState>,
    wake: Condvar,
}

#[derive(Default)]
struct PoolState {
    jobs: VecDeque<Job>,
    /// Threads waiting for a job.
    idle: usize,
}

static POOL: LazyLock<Pool> = LazyLock::new(|| Pool {
    state: Mutex::new(PoolState::default()),
    wake: Condvar::new(),
});

/// How long a thread waits for another job before it ends.
const IDLE: Duration = Duration::from_secs(10);

/// Runs `job` on a thread of the process's pool with the leased threads of
/// `lease`, which is given back when the job ends, however it ends. The lease
/// has to hold a thread ([`lease`]`(1)` with `extra() == 1`): that is why a job
/// never waits for another one to end. If the system gives no thread, the job
/// runs here.
pub fn run_on(lease: Lease, job: impl FnOnce() + Send + 'static) {
    let urgent = URGENT.get();
    let job: Job = Box::new(move || {
        let _lease = lease;
        // A panic must not end a thread others count on.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_urgency(urgent, job);
        }));
    });
    let mut state = POOL.state.lock().unwrap_or_else(PoisonError::into_inner);
    state.jobs.push_back(job);
    if state.idle >= state.jobs.len() {
        drop(state);
        POOL.wake.notify_one();
        return;
    }
    drop(state);
    let started = std::thread::Builder::new()
        .name("openvision-worker".to_owned())
        .spawn(work);
    if started.is_err() {
        let job = {
            let mut state = POOL.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.jobs.pop_back()
        };
        if let Some(job) = job {
            job();
        }
    }
}

fn work() {
    let mut state = POOL.state.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if let Some(job) = state.jobs.pop_front() {
            drop(state);
            job();
            state = POOL.state.lock().unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        state.idle += 1;
        let (next, waited) = POOL
            .wake
            .wait_timeout(state, IDLE)
            .unwrap_or_else(PoisonError::into_inner);
        state = next;
        state.idle -= 1;
        if waited.timed_out() && state.jobs.is_empty() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    // The budget belongs to the process: the tests of this module that look
    // at its numbers run one after the other.
    static ALONE: Mutex<()> = Mutex::new(());

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[test]
    fn a_lease_gives_what_is_free_and_gives_it_back() {
        let _alone = alone();
        set_capacity(4);
        let first = lease(2);
        assert_eq!((first.extra(), first.threads()), (2, 3));
        let second = lease(5);
        assert_eq!(second.extra(), 1);
        assert_eq!(lease(1).extra(), 0);
        drop(first);
        assert_eq!(lease(5).extra(), 2);
        drop(second);
        let library = occupy(7);
        assert_eq!(lease(1).extra(), 0);
        drop(library);
        assert_eq!(usage().leased, 0);
        set_capacity(0);
    }

    #[test]
    fn what_somebody_waits_for_finds_threads_others_leave() {
        let _alone = alone();
        set_capacity(6);
        set_reserved(2);
        let background = lease(9);
        assert_eq!(background.extra(), 3);
        assert_eq!(lease(9).extra(), 0);
        assert_eq!(urgent(|| lease(9).extra()), 2);
        // Work it hands to other threads is as urgent, and they are not after.
        let seen = urgent(|| {
            let (send, receive) = mpsc::channel();
            run_on(lease(1), move || send.send(URGENT.get()).unwrap());
            let parts = in_parts(2, 1, 2, |_| URGENT.get());
            (receive.recv().unwrap(), parts)
        });
        assert!(seen.0 && seen.1.into_iter().all(|u| u));
        assert!(!URGENT.get());
        drop(background);
        set_reserved(0);
        set_capacity(0);
    }

    #[test]
    fn parts_come_back_in_order_whatever_the_number_of_threads() {
        let _alone = alone();
        for capacity in [1, 2, 3, 8] {
            set_capacity(capacity);
            let parts = in_parts(101, 5, 16, |range| range.map(|i| i * i).collect::<Vec<_>>());
            assert!(parts.len() <= capacity);
            let all: Vec<usize> = parts.into_iter().flatten().collect();
            assert_eq!(all, (0..101).map(|i| i * i).collect::<Vec<_>>());
        }
        assert!(in_parts(0, 1, 4, |r| r.len()).is_empty());
        set_capacity(0);
    }

    #[test]
    fn rows_are_filled_in_their_places_or_not_at_all() {
        let _alone = alone();
        for capacity in [1, 5] {
            set_capacity(capacity);
            let filled = fill_rows(23, 3, 2, |row, values: &mut [u32]| {
                values.fill(row as u32);
                true
            });
            assert_eq!(
                filled.unwrap(),
                (0..69).map(|i| i / 3).collect::<Vec<u32>>()
            );
            assert!(fill_rows(23, 3, 2, |row, _: &mut [u8]| row != 20).is_none());
            assert!(
                fill_rows(5, 0, 1, |_, _: &mut [u8]| true)
                    .unwrap()
                    .is_empty()
            );
            assert!(
                fill_rows(0, 5, 1, |_, _: &mut [u8]| true)
                    .unwrap()
                    .is_empty()
            );
        }
        set_capacity(0);
    }

    #[test]
    fn a_panic_in_a_part_reaches_the_caller_and_returns_the_threads() {
        let _alone = alone();
        set_capacity(4);
        let result = std::panic::catch_unwind(|| {
            in_parts(40, 1, 4, |range| assert!(range.start < 30, "part")).len()
        });
        assert!(result.is_err());
        assert_eq!(usage().leased, 0);
        set_capacity(0);
    }

    #[test]
    fn jobs_run_on_other_threads_and_survive_a_panic() {
        let _alone = alone();
        set_capacity(3);
        let (send, receive) = mpsc::channel();
        for i in 0..20 {
            loop {
                let lease = lease(1);
                if lease.extra() == 1 {
                    let send = send.clone();
                    run_on(lease, move || {
                        assert!(i != 7, "job");
                        send.send((i, std::thread::current().id())).unwrap();
                    });
                    break;
                }
                std::thread::yield_now();
            }
        }
        drop(send);
        let mut seen: Vec<_> = receive.iter().collect();
        assert!(
            seen.iter()
                .all(|(_, id)| *id != std::thread::current().id())
        );
        seen.sort_by_key(|(i, _)| *i);
        let numbers: Vec<i32> = seen.iter().map(|(i, _)| *i).collect();
        assert_eq!(numbers, (0..20).filter(|i| *i != 7).collect::<Vec<_>>());
        set_capacity(0);
    }
}
