//! Parses files ahead in several threads. The loader then finds them in the cache.

use std::path::Path;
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
    let threads = thread::available_parallelism().map_or(1, usize::from);
    if threads == 1 {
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
        for _ in 0..threads.min(MAX_THREADS) {
            // The loader reads the files itself when a thread cannot start.
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
    });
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
