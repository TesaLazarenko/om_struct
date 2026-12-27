//! Parses files ahead in several threads. The loader then finds them in the cache.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::cache::{FileCache, Stamp, read_facts};
use crate::project::{Layout, Module};
use crate::syntax::FileFacts;

/// More threads wait for each other rather than work.
const MAX_THREADS: usize = 8;

/// Folders of a module that it does not import when Odoo starts.
const NOT_IMPORTED: [&str; 4] = ["tests", "static", "migrations", "upgrades"];

/// Parses the files that modules most probably import. A wrong guess costs only time, but with
/// one processor that is time lost.
pub(super) fn prefetch(layout: &Layout, cache: &FileCache<FileFacts>) {
    let threads = thread::available_parallelism().map_or(1, usize::from);
    if threads == 1 {
        return;
    }
    let modules: Vec<&Module> = layout.modules.values().collect();
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(module) = modules.get(next.fetch_add(1, Ordering::Relaxed)) {
            read_folder(&module.path, cache);
        }
    };
    thread::scope(|scope| {
        for _ in 0..threads.min(MAX_THREADS) {
            scope.spawn(work);
        }
    });
}

fn read_folder(folder: &Path, cache: &FileCache<FileFacts>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.extension().is_some_and(|extension| extension == "py") {
            if name != "__manifest__.py"
                && let Some(stamp) = Stamp::of(&path)
            {
                read_facts(cache, &path, stamp);
            }
        } else if !NOT_IMPORTED.iter().any(|other| name == *other) && path.is_dir() {
            read_folder(&path, cache);
        }
    }
}
