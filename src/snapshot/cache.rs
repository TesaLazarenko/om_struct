//! Facts of files, kept between snapshots of one project.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crate::syntax::{Breakage, FileFacts, mentioned_models, parse_file};

/// Facts by path; a file is read again when its size or time of change differs.
#[derive(Debug, Default)]
pub(crate) struct FactsCache {
    files: Mutex<HashMap<PathBuf, Cached>>,
}

#[derive(Debug)]
struct Cached {
    stamp: Stamp,
    facts: Arc<FileFacts>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    changed: SystemTime,
    size: u64,
}

impl FactsCache {
    pub(crate) fn read(&self, path: &Path) -> Arc<FileFacts> {
        let stamp = match stamp(path) {
            Ok(stamp) => stamp,
            Err(error) => return Arc::new(unreadable(&error)),
        };
        if let Some(facts) = self.known(path, stamp) {
            return facts;
        }
        let facts = match fs::read(path) {
            Ok(bytes) => Arc::new(facts(bytes)),
            Err(error) => return Arc::new(unreadable(&error)),
        };
        let cached = Cached {
            stamp,
            facts: Arc::clone(&facts),
        };
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        files.insert(path.to_owned(), cached);
        facts
    }

    fn known(&self, path: &Path, stamp: Stamp) -> Option<Arc<FileFacts>> {
        let files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let cached = files.get(path)?;
        (cached.stamp == stamp).then(|| Arc::clone(&cached.facts))
    }
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    let metadata = fs::metadata(path)?;
    Ok(Stamp {
        changed: metadata.modified()?,
        size: metadata.len(),
    })
}

fn facts(bytes: Vec<u8>) -> FileFacts {
    match String::from_utf8(bytes) {
        Ok(text) => parse_file(&text),
        Err(error) => {
            let text = String::from_utf8_lossy(error.as_bytes()).into_owned();
            let breakage = Breakage {
                line: 1,
                message: "the file is not UTF-8".into(),
                mentioned: Some(mentioned_models(&text)),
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
        statements: Vec::new(),
        breakage: Some(breakage),
    }
}
