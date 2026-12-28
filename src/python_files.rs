// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The search for Python files.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Python files in a folder and below it, sorted. Folders that `is_skipped` names are not opened,
/// and a link is followed only once, so links cannot make a loop.
pub(crate) fn python_files(folder: &Path, is_skipped: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut linked = BTreeSet::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "py") {
                found.push(path);
                continue;
            }
            let mut is_new_link = || {
                path.is_dir() && fs::canonicalize(&path).is_ok_and(|target| linked.insert(target))
            };
            let is_folder = entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() || (kind.is_symlink() && is_new_link()));
            if is_folder && !is_skipped(&path) {
                waiting.push(path);
            }
        }
    }
    found.sort_unstable_by(|left, right| left.as_os_str().cmp(right.as_os_str()));
    found
}
