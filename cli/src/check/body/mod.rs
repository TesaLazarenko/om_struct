// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The code of methods. Only this directory and `unloaded.rs` know the parser.

mod annotations;
mod arguments;
mod bindings;
mod calls;
mod kind;
mod kinds;
mod names;
mod origins;
mod rules;
mod walker;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use om_struct::{ModelRef, ModuleRef};
use ruff_python_ast::visitor::{Visitor, walk_stmt};
use ruff_python_ast::{ModModule, PySourceType, PythonVersion, Stmt};
use ruff_python_parser::{ParseOptions, Parsed, parse_unchecked, parse_unchecked_source};
use ruff_text_size::{Ranged, TextRange, TextSize};

use self::names::FileNames;
pub(super) use self::origins::Files;
use self::walker::Walker;
use super::unloaded::OTHER;
use super::{Check, Subject};
use crate::files::python_files;

/// What the text of `eval` in a file of data may name.
const EVAL: [&str; 10] = [
    "Command",
    "time",
    "DateTime",
    "datetime",
    "timedelta",
    "relativedelta",
    "version",
    "ref",
    "pytz",
    "obj",
];

/// Parses with the newest grammar; a broken file gives the part that the parser understood.
pub(super) fn parsed(text: &str) -> Parsed<ModModule> {
    let options = ParseOptions::from(PySourceType::Python)
        .with_target_version(PythonVersion::latest_preview());
    parse_unchecked(text, options)
        .try_into_module()
        .unwrap_or_else(|| parse_unchecked_source("", PySourceType::Python))
}

/// The names in the text of `eval` that Odoo does not give to it.
pub(super) fn unknown_names_of_eval(text: &str) -> Vec<String> {
    let tree = parsed(text.trim());
    match &tree.suite()[..] {
        [Stmt::Expr(value)] => rules::unknown_names(&value.value, |name| EVAL.contains(&name)),
        _ => Vec::new(),
    }
}

/// The text of a file with the places of its line breaks.
pub(super) struct Lines<'t> {
    text: &'t str,
    breaks: Vec<usize>,
}

impl<'t> Lines<'t> {
    pub(super) fn new(text: &'t str) -> Self {
        let breaks = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n');
        let breaks = breaks.map(|(position, _)| position).collect();
        Self { text, breaks }
    }

    pub(super) fn line(&self, offset: TextSize) -> u32 {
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
    /// Checks the code of the module: its models and what is around them.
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
        let others = python_files(module.path(), &OTHER);
        for (path, subjects) in &files {
            self.file(path, subjects);
        }
        for path in others.iter().filter(|path| !files.contains_key(&***path)) {
            self.file(path, &[]);
        }
    }

    /// Why paths of fields in the text of a domain break.
    pub(super) fn problems_of_domain(
        &self,
        model: ModelRef<'v>,
        path: &Path,
        text: &str,
    ) -> Vec<String> {
        let tree = parsed(text.trim());
        let lines = Lines::new(text);
        let mut walker = Walker::new(self, None, &lines, Rc::default(), path);
        match &tree.suite()[..] {
            [Stmt::Expr(domain)] => {
                let mut problems = walker.problems_of_domain(model, &domain.value);
                problems.extend(walker.problems_of_rule(&domain.value));
                problems
            }
            _ => Vec::new(),
        }
    }

    fn file(&self, path: &Path, subjects: &[Subject<'v>]) {
        let bytes = fs::read(path).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        // The library counts lines without the byte order mark in the same way.
        let module = parsed(&text);
        let lines = Lines::new(&text);
        let mut classes = Classes {
            check: self,
            subjects,
            lines: &lines,
            file: self.remember(FileNames::new(path, module.suite())),
            path,
        };
        classes.visit_body(module.suite());
    }
}

/// Finds the classes and functions among the statements of a file.
struct Classes<'c, 'v> {
    check: &'c Check<'v>,
    subjects: &'c [Subject<'v>],
    lines: &'c Lines<'c>,
    file: Rc<FileNames>,
    path: &'c Path,
}

impl<'c, 'v> Classes<'c, 'v> {
    fn walker<'a>(&self, subject: Option<Subject<'v>>) -> Walker<'c, 'a, 'v> {
        Walker::new(
            self.check,
            subject,
            self.lines,
            Rc::clone(&self.file),
            self.path,
        )
    }
}

impl<'a> Visitor<'a> for Classes<'_, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::ClassDef(class) => {
                let line = self.lines.line(class.name.start());
                let mut subjects = self.subjects.iter();
                let subject = subjects.find(|subject| subject.class.location().line() == line);
                self.walker(subject.copied()).class(class);
            }
            Stmt::FunctionDef(function) => self.walker(None).function(function),
            _ => walk_stmt(self, statement),
        }
    }
}
