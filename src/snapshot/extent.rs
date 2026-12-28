// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The lines of a class or a member and their text.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::error::Error;
use crate::file_cache::Stamp;
use crate::text::{LineIndex, Place};

/// The whole lines that a definition takes in its file, from the first decorator to the last
/// statement. Extents are equal when they come from the same state of the same file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Extent {
    path: Arc<Path>,
    stamp: Stamp,
    start_line: u32,
    end_line: u32,
}

impl Extent {
    pub(super) fn new(path: Arc<Path>, stamp: Stamp, place: Place) -> Self {
        Self {
            path,
            stamp,
            start_line: place.first_line,
            end_line: place.last_line,
        }
    }

    /// The file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The first line, counted from 1.
    #[must_use]
    pub fn start_line(&self) -> u32 {
        self.start_line
    }

    /// The last line, which belongs to the definition too.
    #[must_use]
    pub fn end_line(&self) -> u32 {
        self.end_line
    }

    /// Reads these lines from the file as they are written, with their indentation and without the
    /// last line break. Bytes that are not UTF-8 are replaced. In a file with a syntax error the
    /// last line is a guess.
    ///
    /// # Errors
    ///
    /// [`Error::ChangedFile`] when the file is not the one that the snapshot was made from: call
    /// [`Project::snapshot`](crate::Project::snapshot) again. [`Error::UnreadableFile`] when the
    /// system does not let read it.
    pub fn text(&self) -> Result<String, Error> {
        let bytes = fs::read(&self.path);
        let path = || self.path.to_path_buf();
        if Stamp::of(&self.path) != Some(self.stamp) {
            return Err(Error::ChangedFile { path: path() });
        }
        let bytes = bytes.map_err(|error| Error::UnreadableFile {
            path: path(),
            message: error.to_string(),
        })?;
        let text = String::from_utf8_lossy_owned(bytes);
        let index = LineIndex::new(&text);
        Ok(index.lines(&text, self.start_line, self.end_line).into())
    }
}

impl fmt::Display for Extent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            path,
            start_line,
            end_line,
            ..
        } = self;
        write!(formatter, "{}:{start_line}-{end_line}", path.display())
    }
}
