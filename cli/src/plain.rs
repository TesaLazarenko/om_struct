// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names that ordinary Python classes define: helpers of modules and the insides of Odoo.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::files::python_files;

/// Names of the functions in the Python files of a module.
pub(crate) fn of_module(folder: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    each_line(folder, &mut |line| {
        found.extend(function(line).map(str::to_owned));
    });
    found
}

/// Names of the functions and attributes in the Python files of Odoo itself, without its modules.
pub(crate) fn of_framework(folder: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    each_line(folder, &mut |line| {
        found.extend(
            function(line)
                .or_else(|| attribute(line))
                .map(str::to_owned),
        );
    });
    found
}

fn each_line(folder: &Path, take: &mut impl FnMut(&str)) {
    let skipped = ["addons", "tests", "static", "migrations", "node_modules"];
    for path in python_files(folder, &skipped) {
        let bytes = fs::read(path).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        text.lines().map(str::trim_start).for_each(&mut *take);
    }
}

/// The name in `def name(...)`.
fn function(line: &str) -> Option<&str> {
    let line = line.strip_prefix("async ").unwrap_or(line);
    Some(identifier(line.strip_prefix("def ")?).0)
}

/// The name in `self.name = ...`, `name = ...` and `name: ...`.
fn attribute(line: &str) -> Option<&str> {
    let (name, rest) = identifier(line.strip_prefix("self.").unwrap_or(line));
    let rest = rest.trim_start();
    let is_assigned = rest.starts_with(':') || rest.starts_with('=') && !rest.starts_with("==");
    (is_assigned && !name.is_empty()).then_some(name)
}

fn identifier(text: &str) -> (&str, &str) {
    let end = text.find(|letter: char| !letter.is_alphanumeric() && letter != '_');
    text.split_at(end.unwrap_or(text.len()))
}
