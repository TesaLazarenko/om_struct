// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The Python files of a directory.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// All `*.py` under the directory, without hidden directories and the skipped ones. Links are
/// followed, each directory is read once.
pub(crate) fn python_files(folder: &Path, skipped: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen: BTreeSet<PathBuf> = fs::canonicalize(folder).into_iter().collect();
    let mut waiting = vec![folder.to_owned()];
    while let Some(folder) = waiting.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if path.is_dir() {
                let is_skipped = name.starts_with('.') || skipped.contains(&&*name);
                if !is_skipped && fs::canonicalize(&path).is_ok_and(|real| seen.insert(real)) {
                    waiting.push(path);
                }
            } else if name.ends_with(".py") {
                found.push(path);
            }
        }
    }
    found.sort_unstable();
    found
}
