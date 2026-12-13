//! What a node prepares once and uses in every run.
//!
//! Some nodes turn an input that hardly ever changes (a pattern model, a table,
//! a calibration) into something they can work with, and that can take longer
//! than the work itself. A [`Memo`] keeps the last few of these by what they
//! were made from. It changes no result: the same key gives what would be
//! computed again, and a failure is not kept.

use std::sync::{Arc, Mutex, PoisonError};

use crate::identity::ContentKey;

/// The last few prepared values by the key of what they were made from; meant
/// for a `static`. The key has to hold everything the value depends on.
#[derive(Debug)]
pub struct Memo<T> {
    limit: usize,
    /// Last used last.
    kept: Mutex<Vec<(ContentKey, Arc<T>)>>,
}

impl<T> Memo<T> {
    /// Keeps at most `limit` values.
    pub const fn new(limit: usize) -> Self {
        Self {
            limit,
            kept: Mutex::new(Vec::new()),
        }
    }

    /// The value for `key`, made with `make` unless it is here. Two threads
    /// that need a new value at the same moment both make it.
    pub fn get_or<E>(
        &self,
        key: ContentKey,
        make: impl FnOnce() -> Result<T, E>,
    ) -> Result<Arc<T>, E> {
        let lock = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut kept = lock();
            if let Some(at) = kept.iter().position(|(other, _)| *other == key) {
                let found = kept.remove(at);
                let value = Arc::clone(&found.1);
                kept.push(found);
                return Ok(value);
            }
        }
        let made = Arc::new(make()?);
        let mut kept = lock();
        kept.retain(|(other, _)| *other != key);
        while !kept.is_empty() && kept.len() >= self.limit {
            kept.remove(0);
        }
        if self.limit > 0 {
            kept.push((key, Arc::clone(&made)));
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::KeyBuilder;

    #[test]
    fn the_last_used_stay_and_failures_do_not() {
        static MEMO: Memo<u64> = Memo::new(2);
        let key = |n: u64| KeyBuilder::new("test").number(n).finish();
        let mut made = Vec::new();
        let mut get = |n: u64| {
            let value = MEMO.get_or(key(n), || {
                made.push(n);
                if n == 9 { Err("no") } else { Ok(n * 10) }
            });
            value.map(|v| *v)
        };
        assert_eq!(
            [get(1), get(2), get(1), get(3)],
            [Ok(10), Ok(20), Ok(10), Ok(30)]
        );
        // 2 was used longest ago and went.
        assert_eq!([get(1), get(2)], [Ok(10), Ok(20)]);
        assert_eq!([get(9), get(9)], [Err("no"), Err("no")]);
        assert_eq!(made, [1, 2, 3, 2, 9, 9]);
    }
}
