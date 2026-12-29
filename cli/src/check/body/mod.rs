// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The code of methods. Only this directory and `unloaded.rs` know the parser.

mod bindings;
mod kinds;
mod walker;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use om_struct::ModuleRef;
use ruff_python_ast::visitor::{Visitor, walk_stmt};
use ruff_python_ast::{ModModule, PySourceType, PythonVersion, Stmt};
use ruff_python_parser::{ParseOptions, Parsed, parse_unchecked, parse_unchecked_source};
use ruff_text_size::{Ranged, TextRange, TextSize};

use self::walker::Walker;
use super::{Check, Subject};

/// Parses with the newest grammar; a broken file gives the part that the parser understood.
pub(super) fn parsed(text: &str) -> Parsed<ModModule> {
    let options = ParseOptions::from(PySourceType::Python)
        .with_target_version(PythonVersion::latest_preview());
    parse_unchecked(text, options)
        .try_into_module()
        .unwrap_or_else(|| parse_unchecked_source("", PySourceType::Python))
}

/// The text of a file with the places of its line breaks.
struct Lines<'t> {
    text: &'t str,
    breaks: Vec<usize>,
}

impl<'t> Lines<'t> {
    fn new(text: &'t str) -> Self {
        let breaks = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n');
        let breaks = breaks.map(|(position, _)| position).collect();
        Self { text, breaks }
    }

    fn line(&self, offset: TextSize) -> u32 {
        let before = self
            .breaks
            .partition_point(|position| *position < offset.to_usize());
        u32::try_from(before + 1).unwrap_or(u32::MAX)
    }

    /// The code in one line.
    fn source(&self, range: TextRange) -> String {
        let code = self.text.get(range.to_std_range()).unwrap_or_default();
        code.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

impl<'v> Check<'v> {
    /// Checks the code of all classes of the module.
    pub(super) fn bodies(&self, module: ModuleRef<'_>) {
        let Some(module) = self.seen.view.snapshot().module(module.name()) else {
            return;
        };
        let mut files: BTreeMap<&Path, Vec<Subject<'v>>> = BTreeMap::new();
        for class in module.definitions() {
            if let Some(subject) = self.subject(class) {
                files
                    .entry(class.location().path())
                    .or_default()
                    .push(subject);
            }
        }
        for (path, subjects) in files {
            let bytes = fs::read(path).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            // The library counts lines without the byte order mark in the same way.
            let module = parsed(&text);
            let lines = Lines::new(&text);
            let mut classes = Classes {
                check: self,
                subjects: &subjects,
                lines: &lines,
                path,
            };
            classes.visit_body(module.suite());
        }
    }
}

/// Finds the classes of models among the statements of a file.
struct Classes<'c, 'v> {
    check: &'c Check<'v>,
    subjects: &'c [Subject<'v>],
    lines: &'c Lines<'c>,
    path: &'c Path,
}

impl<'a> Visitor<'a> for Classes<'_, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::ClassDef(class) => {
                let line = self.lines.line(class.name.start());
                let mut subjects = self.subjects.iter();
                if let Some(subject) =
                    subjects.find(|subject| subject.class.location().line() == line)
                {
                    let mut walker = Walker::new(self.check, *subject, self.lines, self.path);
                    walker.class(class);
                }
            }
            Stmt::FunctionDef(_) => {}
            _ => walk_stmt(self, statement),
        }
    }
}
