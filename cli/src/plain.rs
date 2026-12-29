// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names that ordinary Python classes define: helpers of modules and the insides of Odoo.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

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
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            let is_other = matches!(&*name, "addons" | "tests" | "static" | "migrations");
            if !is_other && !name.starts_with('.') {
                each_line(&path, take);
            }
        } else if name.ends_with(".py") {
            let bytes = fs::read(&path).unwrap_or_default();
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::trim_start)
                .for_each(&mut *take);
        }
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
