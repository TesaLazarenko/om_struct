// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The same work with many items, shared between threads.

use std::panic::resume_unwind;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// More threads that parse files wait for memory rather than work.
const MAX_PARSERS: usize = 8;

/// The results of `act` for all items, in the order of the items. Every thread takes the next
/// item when it is free; very short work is better given in chunks.
pub(crate) fn map<T: Sync, R: Send>(items: &[T], act: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let helpers = thread_count().min(items.len()).saturating_sub(1);
    if helpers == 0 {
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
        let started: Vec<_> = (0..helpers)
            .filter_map(|_| thread::Builder::new().spawn_scoped(scope, run).ok())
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

/// How many threads are worth starting for parsing; 1 means that it goes faster without them.
pub(crate) fn parsers() -> usize {
    thread_count().min(MAX_PARSERS)
}

fn thread_count() -> usize {
    static COUNT: LazyLock<usize> =
        LazyLock::new(|| thread::available_parallelism().map_or(1, usize::from));
    *COUNT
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
            // Work that takes a while, so that every thread gets a part of the items.
            let double = |item: &usize| {
                thread::sleep(Duration::from_millis(1));
                item * 2
            };
            assert_eq!(map(&items, double), doubled);
        }
    }
}
