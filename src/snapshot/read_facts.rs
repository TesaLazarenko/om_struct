// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Files of Python to facts, also those that cannot be read as text.

use std::io;
use std::path::Path;
use std::sync::Arc;

use crate::file_cache::{FileCache, Stamp};
use crate::syntax::{Breakage, FileFacts, Shared, mentioned_models, parse_file};

/// The facts of a Python file.
pub(super) fn read_facts(
    cache: &FileCache<FileFacts>,
    path: &Arc<Path>,
    stamp: Stamp,
    shared: &Shared,
) -> io::Result<Arc<FileFacts>> {
    cache.read(path, stamp, |bytes| facts(bytes, shared))
}

fn facts(bytes: Vec<u8>, shared: &Shared) -> FileFacts {
    match String::from_utf8(bytes) {
        Ok(text) => parse_file(&text, shared),
        Err(error) => {
            let text = String::from_utf8_lossy(error.as_bytes()).into_owned();
            let breakage = Breakage {
                line: 1,
                message: "the file is not UTF-8".into(),
                mentioned: mentioned_models(&text),
            };
            FileFacts {
                breakage: Some(breakage),
                ..parse_file(&text, shared)
            }
        }
    }
}

/// The facts of a file that cannot be read: it is broken as a whole.
pub(super) fn unreadable(error: &io::Error) -> FileFacts {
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
