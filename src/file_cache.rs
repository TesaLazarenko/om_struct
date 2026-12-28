// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What was read from files, until they change.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use rustc_hash::FxHashMap;

/// What was read from files, by path; a file is read again when its size or time of change
/// differs.
#[derive(Debug)]
pub(crate) struct FileCache<T> {
    files: Mutex<Files<T>>,
}

type Files<T> = FxHashMap<Arc<Path>, (Stamp, Arc<T>)>;

/// The size and the time of change of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Stamp {
    changed: SystemTime,
    size: u64,
}

impl<T> Default for FileCache<T> {
    fn default() -> Self {
        Self {
            files: Mutex::default(),
        }
    }
}

impl<T> FileCache<T> {
    /// What the file with this current stamp holds. An error of reading is not remembered.
    pub(crate) fn read(
        &self,
        path: &Arc<Path>,
        stamp: Stamp,
        parse: impl FnOnce(Vec<u8>) -> T,
    ) -> io::Result<Arc<T>> {
        if let Some(known) = self.known(path, stamp) {
            return Ok(known);
        }
        let parsed = Arc::new(parse(fs::read(path)?));
        let entry = (stamp, Arc::clone(&parsed));
        self.lock().insert(Arc::clone(path), entry);
        Ok(parsed)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    fn known(&self, path: &Path, stamp: Stamp) -> Option<Arc<T>> {
        let files = self.lock();
        let (known, parsed) = files.get(path)?;
        (*known == stamp).then(|| Arc::clone(parsed))
    }

    fn lock(&self) -> MutexGuard<'_, Files<T>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Stamp {
    /// `None` when there is no such file.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        metadata.is_file().then(|| Self {
            changed: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            size: metadata.len(),
        })
    }
}
