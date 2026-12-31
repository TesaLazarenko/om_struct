// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The same work with many items, shared between threads.

use std::num::NonZeroUsize;
use std::panic::resume_unwind;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// More threads that parse files wait for memory rather than work.
const MAX_PARSERS: usize = 8;

/// The usual stack of a main thread, so that deeply nested code fits into every thread.
const STACK_SIZE: usize = 8 << 20;

/// The helpers that work now in the whole process.
static BUSY: AtomicUsize = AtomicUsize::new(0);

/// The threads that the process may use at once.
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The right to run one more thread, until it is dropped.
struct Permit;

impl Permit {
    /// No more than `wanted`, and with those of others no more than there are processors: work that
    /// is started inside of other work takes only what is free.
    fn take(wanted: usize) -> Vec<Self> {
        let limit = thread_count() - 1;
        let free = |busy: usize| wanted.min(limit.saturating_sub(busy));
        let taken = BUSY.try_update(Ordering::Relaxed, Ordering::Relaxed, |busy| {
            Some(busy + free(busy))
        });
        let count = taken.map_or(0, free);
        std::iter::repeat_with(|| Self).take(count).collect()
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The results of `act` for all items, in the order of the items. Every thread takes the next
/// item when it is free; very short work is better given in chunks.
pub fn map<T: Sync, R: Send>(items: &[T], act: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let permits = Permit::take(items.len().saturating_sub(1));
    if permits.is_empty() {
        return items.iter().map(act).collect();
    }
    let next = AtomicUsize::new(0);
    let take = || {
        let position = next.fetch_add(1, Ordering::Relaxed);
        Some((position, act(items.get(position)?)))
    };
    let run = || std::iter::from_fn(take).collect::<Vec<_>>();
    let mut done = thread::scope(|scope| {
        // Whatever a thread that cannot start would do is left to the others.
        let started: Vec<_> = permits
            .into_iter()
            .filter_map(|permit| {
                let helper = thread::Builder::new().stack_size(STACK_SIZE);
                let work = move || {
                    let _permit = permit;
                    run()
                };
                helper.spawn_scoped(scope, work).ok()
            })
            .collect();
        let mut done = run();
        for helper in started {
            done.extend(helper.join().unwrap_or_else(|panic| resume_unwind(panic)));
        }
        done
    });
    done.sort_by_key(|(position, _)| *position);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Lets the whole process work in no more threads than this, the one that asks included. Without
/// it there are as many as [`processors`], and never more.
pub fn set_limit(count: NonZeroUsize) {
    LIMIT.store(count.get(), Ordering::Relaxed);
}

/// The processors that this process may use.
#[must_use]
pub fn processors() -> usize {
    static COUNT: LazyLock<usize> =
        LazyLock::new(|| thread::available_parallelism().map_or(1, usize::from));
    *COUNT
}

/// How many threads are worth starting for parsing, beside the one that follows imports.
pub(crate) fn parsers() -> usize {
    if thread_count() == 1 {
        return 0;
    }
    let others = LIMIT.load(Ordering::Relaxed) - 1;
    processors().min(others).min(MAX_PARSERS)
}

fn thread_count() -> usize {
    processors().min(LIMIT.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn results_keep_the_order_of_items() {
        for count in [0, 1, 2, 64] {
            let items: Vec<usize> = (0..count).collect();
            let doubled: Vec<_> = items.iter().map(|item| item * 2).collect();
            // The first items take the longest, so they are done after later ones.
            let double = |item: &usize| {
                thread::sleep(Duration::from_millis(5_u64.saturating_sub(*item as u64)));
                item * 2
            };
            assert_eq!(map(&items, double), doubled);
        }
    }

    #[test]
    fn work_inside_of_other_work_takes_only_free_processors() {
        let most = AtomicUsize::new(0);
        let inner = |_: &usize| {
            most.fetch_max(BUSY.load(Ordering::Relaxed), Ordering::Relaxed);
            thread::sleep(Duration::from_millis(1));
        };
        let items: Vec<usize> = (0..32).collect();
        let done = map(&items, |_| map(&items, inner).len());
        assert_eq!(done, vec![items.len(); items.len()]);
        assert!(most.into_inner() < thread_count());
    }

    #[test]
    #[should_panic(expected = "of an item")]
    fn a_panic_in_a_thread_is_not_lost() {
        map(&[1, 2, 3, 4], |item| {
            assert!(*item != 3, "of an item");
        });
    }
}
