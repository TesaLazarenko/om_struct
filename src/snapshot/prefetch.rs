// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Reading of files in other threads while the loader follows imports.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use super::loader::is_not_imported;
use super::read_facts::read_facts;
use crate::file_cache::{FileCache, Stamp};
use crate::project::{Layout, MANIFEST};
use crate::python_files::python_files;
use crate::syntax::{FileFacts, Shared};
use crate::threads::parsers;

/// Runs `load` while other threads parse the files that it most probably needs next: those of Odoo
/// itself, then those of modules in the order of loading. The loader finds them in the cache and
/// parses itself what is not there yet.
pub(super) fn with_prefetch<R>(
    layout: &Layout,
    cache: &FileCache<FileFacts>,
    load: impl FnOnce() -> R,
) -> R {
    if parsers() == 0 {
        return load();
    }
    let core = layout.odoo.join("odoo");
    let modules = layout
        .order
        .iter()
        .filter_map(|name| layout.modules.get(name));
    let folders = std::iter::once(&*core).chain(modules.map(|module| &*module.path));
    let queue = Queue {
        folders: Mutex::new(folders),
        files: Mutex::default(),
    };
    let is_loaded = AtomicBool::new(false);
    let work = || {
        let shared = Shared::default();
        while !is_loaded.load(Ordering::Relaxed)
            && let Some(path) = queue.next()
        {
            if let Some(stamp) = Stamp::of(&path) {
                // The loader meets the same error and reports it.
                let _ = read_facts(cache, &path.into(), stamp, &shared);
            }
        }
    };
    thread::scope(|scope| {
        for _ in 0..parsers() {
            // The loader reads the files itself when a thread cannot start.
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
        let loaded = load();
        is_loaded.store(true, Ordering::Relaxed);
        loaded
    })
}

/// Files of folders in the order of the folders.
struct Queue<Folders> {
    folders: Mutex<Folders>,
    files: Mutex<VecDeque<PathBuf>>,
}

impl<'f, Folders: Iterator<Item = &'f Path>> Queue<Folders> {
    /// The next file. A folder is opened when no files are left from the folders before it.
    fn next(&self) -> Option<PathBuf> {
        loop {
            if let Some(file) = lock(&self.files).pop_front() {
                return Some(file);
            }
            let folder = lock(&self.folders).next()?;
            let found = imported_files(folder);
            lock(&self.files).extend(found);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn imported_files(folder: &Path) -> Vec<PathBuf> {
    let is_skipped = |inner: &Path| is_not_imported(inner) || inner == folder.join("addons");
    let mut files = python_files(folder, is_skipped);
    files.retain(|path| !path.ends_with(MANIFEST));
    files
}
