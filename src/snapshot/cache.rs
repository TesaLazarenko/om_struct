// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Contents of files, kept between snapshots of one project.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crate::syntax::{Breakage, FileFacts, mentioned_models, parse_file};
use rustc_hash::FxHashMap;

/// What was read from files, by path; a file is read again when its size or time of change
/// differs.
#[derive(Debug)]
pub(crate) struct FileCache<T> {
    files: Mutex<FxHashMap<PathBuf, (Stamp, Arc<T>)>>,
}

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
        path: &Path,
        stamp: Stamp,
        parse: impl FnOnce(Vec<u8>) -> T,
    ) -> io::Result<Arc<T>> {
        if let Some(known) = self.known(path, stamp) {
            return Ok(known);
        }
        let parsed = Arc::new(parse(fs::read(path)?));
        let entry = (stamp, Arc::clone(&parsed));
        self.lock().insert(path.to_owned(), entry);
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

    fn lock(&self) -> MutexGuard<'_, FxHashMap<PathBuf, (Stamp, Arc<T>)>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The facts of a Python file; one that cannot be read is broken as a whole.
pub(super) fn read_facts(
    cache: &FileCache<FileFacts>,
    path: &Path,
    stamp: Stamp,
) -> Arc<FileFacts> {
    let read = cache.read(path, stamp, facts);
    read.unwrap_or_else(|error| Arc::new(unreadable(&error)))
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

fn facts(bytes: Vec<u8>) -> FileFacts {
    match String::from_utf8(bytes) {
        Ok(text) => parse_file(&text),
        Err(error) => {
            let text = String::from_utf8_lossy(error.as_bytes()).into_owned();
            let breakage = Breakage {
                line: 1,
                message: "the file is not UTF-8".into(),
                mentioned: mentioned_models(&text),
            };
            FileFacts {
                breakage: Some(breakage),
                ..parse_file(&text)
            }
        }
    }
}

fn unreadable(error: &io::Error) -> FileFacts {
    let breakage = Breakage {
        line: 1,
        message: error.to_string().into(),
        mentioned: None,
    };
    FileFacts {
        breakage: Some(breakage),
        ..FileFacts::default()
    }
}
