// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Functions of modules, read only when something asks for code.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::SnapshotData;
use super::class::Class;
use super::extent::Extent;
use super::loader::import_source;
use super::source::SourceFile;
use crate::file_cache::{FileCache, Stamp};
use crate::syntax::{CodeFacts, FunctionFacts, may_switch, parse_code};
use crate::text::Name;
use crate::threads;
use crate::value::Value;

/// A function together with the file that holds it.
#[derive(Clone, Debug)]
pub(crate) struct Function {
    file: Arc<CodeFacts>,
    position: usize,
    path: Arc<Path>,
    stamp: Stamp,
}

impl Function {
    pub(crate) fn facts(&self) -> Option<&FunctionFacts> {
        self.file.functions.get(self.position)
    }

    pub(crate) fn path(&self) -> &Arc<Path> {
        &self.path
    }

    pub(super) fn stamp(&self) -> Stamp {
        self.stamp
    }

    pub(crate) fn extent(&self) -> Option<Extent> {
        let place = self.facts()?.place;
        Some(Extent::new(Arc::clone(&self.path), self.stamp, place))
    }

    /// The functions and methods of the same file that use the name of this one.
    pub(crate) fn callers(&self) -> impl Iterator<Item = &FunctionFacts> {
        let name = self.facts().map(|facts| &*facts.name);
        let functions = self.file.functions.iter();
        functions.filter(move |function| name.is_some_and(|name| function.has_name(name)))
    }

    /// The functions of the same file outside classes.
    pub(crate) fn neighbours(&self) -> impl Iterator<Item = Self> {
        let functions = self.file.functions.iter().enumerate();
        functions
            .filter(|(_, function)| !function.is_method)
            .map(|(position, _)| Self {
                position,
                ..self.clone()
            })
    }
}

impl SnapshotData {
    /// The function that a name stands for in a Python module, also when it is imported there.
    pub(crate) fn function(&self, py_module: &str, name: &str) -> Option<Function> {
        self.function_within(py_module, name, &mut BTreeSet::new())
    }

    /// `asked` has the modules and names where the search was already: imports may go in circles.
    fn function_within(
        &self,
        py_module: &str,
        name: &str,
        asked: &mut BTreeSet<(String, String)>,
    ) -> Option<Function> {
        if !asked.insert((py_module.to_owned(), name.to_owned())) {
            return None;
        }
        let source = self.loaded.sources.get(py_module)?.file()?;
        let file = self.code_of(&source);
        let is_own = |facts: &FunctionFacts| !facts.is_method && &*facts.name == name;
        let own = functions(&source, &file, is_own).next();
        own.or_else(|| {
            let imports = file.imports.iter().rev();
            let mut imports =
                imports.filter(|import| matches!(&*import.name, "*") || &*import.name == name);
            imports.find_map(|import| {
                let path = import.path.as_deref();
                let from = import_source(py_module, source.is_package, import.level, path)?;
                let original = if &*import.name == "*" {
                    name
                } else {
                    &import.original
                };
                self.function_within(&from, original, asked)
            })
        })
    }

    /// The method of a class.
    pub(crate) fn method(&self, class: &Class, name: &str) -> Option<Function> {
        let place = class.members.get(name)?.place;
        let source = SourceFile {
            path: Arc::clone(&class.path),
            stamp: class.stamp,
            is_package: false,
        };
        let file = self.code_of(&source);
        functions(&source, &file, |facts| facts.place == place).next()
    }

    /// The function in the file of a class that a name stands for there.
    pub(crate) fn function_near(&self, class: &Class, name: &str) -> Option<Function> {
        let py_module = class.qualified_name.rsplit_once('.')?.0;
        self.function(py_module, name)
    }

    /// The value of a constant in the file of a class.
    pub(crate) fn constant_near(&self, class: &Class, name: &str) -> Option<Arc<Value>> {
        let py_module = class.qualified_name.rsplit_once('.')?.0;
        self.loaded.constant(py_module, name)
    }

    /// The functions of a module that write links between groups or `active`.
    pub(crate) fn switching_functions(&self, module: &str) -> Vec<Function> {
        let tests = self.layout.modules.get(module);
        let tests = tests.map(|module| module.path.join("tests"));
        let mut files = self.python_files(module);
        files.retain(|source| {
            let is_test = |tests: &PathBuf| source.path.starts_with(tests);
            !tests.as_ref().is_some_and(is_test)
        });
        let mut found = Vec::new();
        for source in files {
            let is_candidate = fs::read(&source.path).is_ok_and(|text| may_switch(&text));
            if is_candidate {
                let file = self.code_of(&source);
                found.extend(functions(&source, &file, FunctionFacts::may_switch));
            }
        }
        found
    }

    /// The Python files of a module that were read, by path.
    pub(super) fn python_files(&self, module: &str) -> Vec<SourceFile> {
        let package = format!("odoo.addons.{module}");
        let is_own = |dotted: &str| {
            let rest = dotted.strip_prefix(&package);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        let sources = self.loaded.sources.iter();
        let mut files: Vec<_> = sources
            .filter(|(dotted, _)| is_own(dotted))
            .filter_map(|(_, source)| source.file())
            .collect();
        files.sort_by(|file, other| file.path.cmp(&other.path));
        files
    }

    /// The same for many modules at once.
    pub(crate) fn all_switching_functions(&self, modules: &[Name]) -> Vec<Vec<Function>> {
        threads::map(modules, |module| self.switching_functions(module))
    }

    fn code_of(&self, source: &SourceFile) -> Arc<CodeFacts> {
        let parse = |bytes: Vec<u8>| parse_code(&String::from_utf8_lossy(&bytes));
        let known = self.code.read(&source.path, source.stamp, parse);
        known.unwrap_or_default()
    }
}

pub(crate) type CodeCache = Arc<FileCache<CodeFacts>>;

/// The functions of a file that fit.
fn functions(
    source: &SourceFile,
    file: &Arc<CodeFacts>,
    is_wanted: impl Fn(&FunctionFacts) -> bool,
) -> impl Iterator<Item = Function> {
    let all = file.functions.iter().enumerate();
    let wanted = all.filter(move |(_, facts)| is_wanted(facts));
    wanted.map(|(position, _)| Function {
        file: Arc::clone(file),
        position,
        path: Arc::clone(&source.path),
        stamp: source.stamp,
    })
}
