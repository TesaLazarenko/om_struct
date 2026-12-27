// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Work with many files in several threads. The loader finds those parsed ahead in the cache.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::cache::{FileCache, Stamp, read_facts};
use crate::files::python_files;
use crate::project::Layout;
use crate::syntax::FileFacts;

/// More threads wait for each other rather than work.
const MAX_THREADS: usize = 8;

const NOT_IMPORTED: [&str; 5] = ["tests", "static", "migrations", "upgrades", "node_modules"];

/// Parses the files of Odoo itself and those that modules most probably import. A wrong guess
/// costs only time, but with one processor that is time lost.
pub(super) fn prefetch(layout: &Layout, cache: &FileCache<FileFacts>) {
    if thread_count() == 1 {
        return;
    }
    let core = layout.odoo.join("odoo");
    let modules = layout.modules.values().map(|module| &*module.path);
    let folders: Vec<&Path> = std::iter::once(&*core).chain(modules).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(folder) = folders.get(next.fetch_add(1, Ordering::Relaxed)) {
            read_folder(folder, cache);
        }
    };
    thread::scope(|scope| {
        for _ in 0..thread_count() {
            // The loader reads the files itself when a thread cannot start.
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
    });
}

/// Whether one of the files has another stamp now.
pub(super) fn is_any_changed(files: &[(PathBuf, Option<Stamp>)]) -> bool {
    let is_changed = |(path, stamp): &(PathBuf, Option<Stamp>)| Stamp::of(path) != *stamp;
    let part = files.len().div_ceil(thread_count()).max(1);
    thread::scope(|scope| {
        let search = |files: &'_ [_]| files.iter().any(is_changed);
        let mut parts = files.chunks(part);
        let own = parts.next().unwrap_or_default();
        let others: Vec<_> = parts
            .map(|files| {
                let started = thread::Builder::new().spawn_scoped(scope, move || search(files));
                (files, started)
            })
            .collect();
        let is_own_changed = search(own);
        others
            .into_iter()
            .fold(is_own_changed, |found, (files, started)| {
                let other = started.ok().and_then(|thread| thread.join().ok());
                found | other.unwrap_or_else(|| search(files))
            })
    })
}

fn thread_count() -> usize {
    thread::available_parallelism().map_or(1, |count| count.get().min(MAX_THREADS))
}

fn read_folder(folder: &Path, cache: &FileCache<FileFacts>) {
    let is_skipped = |inner: &Path| is_not_imported(inner) || inner == folder.join("addons");
    for path in python_files(folder, is_skipped) {
        if !path.ends_with("__manifest__.py")
            && let Some(stamp) = Stamp::of(&path)
        {
            read_facts(cache, &path, stamp);
        }
    }
}

/// Whether Odoo does not import this folder of a module when it starts.
pub(super) fn is_not_imported(folder: &Path) -> bool {
    NOT_IMPORTED.iter().any(|name| folder.ends_with(name))
}
