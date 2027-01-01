// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Where a name of a Python file comes from.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ruff_python_ast::Expr;

use super::names::{FileNames, Import};
use super::parsed;
use crate::check::Check;

/// The files that the check has read, `None` for those that are not there.
#[derive(Default)]
pub(in crate::check) struct Files(BTreeMap<PathBuf, Option<Rc<FileNames>>>);

/// What a name stands for.
pub(super) enum Origin {
    /// A part of the standard library or of another package, which knows nothing about records.
    Foreign,
    /// Something of Odoo itself: `odoo.api.Environment`.
    Odoo(String),
    Module(Rc<FileNames>),
    Function(Rc<FileNames>, String),
    Class(Rc<FileNames>, String),
}

/// Modules whose functions and classes give back or hold whatever they are given, records too.
const GENERIC: [&str; 29] = [
    "asyncio",
    "attr",
    "attrs",
    "bisect",
    "builtins",
    "cachetools",
    "collections",
    "concurrent",
    "contextlib",
    "contextvars",
    "copy",
    "dataclasses",
    "functools",
    "gevent",
    "heapq",
    "inspect",
    "itertools",
    "more_itertools",
    "multiprocessing",
    "operator",
    "queue",
    "random",
    "six",
    "threading",
    "toolz",
    "types",
    "typing",
    "typing_extensions",
    "weakref",
];

impl Check<'_> {
    pub(super) fn remember(&self, names: FileNames) -> Rc<FileNames> {
        let names = Rc::new(names);
        let mut files = self.files.borrow_mut();
        files.0.insert(names.path.clone(), Some(Rc::clone(&names)));
        names
    }

    pub(super) fn names_of(&self, path: &Path) -> Option<Rc<FileNames>> {
        if let Some(known) = self.files.borrow().0.get(path) {
            return known.clone();
        }
        let Ok(bytes) = fs::read(path) else {
            self.files.borrow_mut().0.insert(path.to_owned(), None);
            return None;
        };
        let module = parsed(&String::from_utf8_lossy(&bytes));
        Some(self.remember(FileNames::new(path, module.suite())))
    }

    /// Where a name or a dotted name comes from; `None` when that is not evident.
    pub(super) fn origin(&self, file: &Rc<FileNames>, expression: &Expr) -> Option<Origin> {
        match expression {
            Expr::Name(name) => self.origin_of(file, &name.id, &mut Vec::new()),
            Expr::Attribute(attribute) => {
                let owner = self.origin(file, &attribute.value)?;
                self.part(owner, &attribute.attr, &mut Vec::new())
            }
            _ => None,
        }
    }

    /// `passed` are the files whose imports led here, because they may lead in a circle.
    fn origin_of(
        &self,
        file: &Rc<FileNames>,
        name: &str,
        passed: &mut Vec<(PathBuf, String)>,
    ) -> Option<Origin> {
        if file.functions.contains_key(name) {
            return Some(Origin::Function(Rc::clone(file), name.to_owned()));
        }
        if file.classes.iter().any(|class| class == name) {
            return Some(Origin::Class(Rc::clone(file), name.to_owned()));
        }
        let step = (file.path.clone(), name.to_owned());
        if passed.contains(&step) {
            return None;
        }
        passed.push(step);
        self.imported(file, file.import(name)?, passed)
    }

    fn imported(
        &self,
        file: &FileNames,
        import: &Import,
        passed: &mut Vec<(PathBuf, String)>,
    ) -> Option<Origin> {
        let mut parts = import.module.split('.').filter(|part| !part.is_empty());
        let first = if import.level == 0 {
            top(parts.next()?)?
        } else {
            let mut folders = file.path.ancestors();
            self.module_in(folders.nth(usize::try_from(import.level).ok()?)?)?
        };
        let module = parts.try_fold(first, |owner, part| self.inside(owner, part))?;
        match &import.name {
            Some(name) => self.part(module, name, passed),
            None => Some(module),
        }
    }

    /// Something that a module or a class has under the name.
    fn part(
        &self,
        owner: Origin,
        name: &str,
        passed: &mut Vec<(PathBuf, String)>,
    ) -> Option<Origin> {
        let own = match &owner {
            Origin::Module(file) => self.origin_of(file, name, passed),
            _ => None,
        };
        own.or_else(|| self.inside(owner, name))
    }

    /// The next module of a dotted path. Names in `__init__.py` do not hide the files beside it.
    fn inside(&self, owner: Origin, name: &str) -> Option<Origin> {
        match owner {
            Origin::Foreign => Some(Origin::Foreign),
            Origin::Odoo(path) if path == "odoo.addons" => {
                let module = self.seen.view.snapshot().module(name)?;
                self.module_in(module.path())
            }
            Origin::Odoo(path) => Some(Origin::Odoo(format!("{path}.{name}"))),
            Origin::Module(file) => {
                let is_package = file.path.ends_with("__init__.py");
                let folder = file.path.parent().filter(|_| is_package)?;
                let inner = self.names_of(&folder.join(format!("{name}.py")));
                let inner = inner.map(Origin::Module);
                inner.or_else(|| self.module_in(&folder.join(name)))
            }
            Origin::Function(..) | Origin::Class(..) => None,
        }
    }

    /// The package in the directory, which may have no `__init__.py`.
    fn module_in(&self, folder: &Path) -> Option<Origin> {
        let path = folder.join("__init__.py");
        let file = self.names_of(&path).or_else(|| {
            let is_package = folder.is_dir();
            is_package.then(|| self.remember(FileNames::new(&path, &[])))
        })?;
        Some(Origin::Module(file))
    }
}

/// What the first part of an absolute import stands for.
fn top(name: &str) -> Option<Origin> {
    match name {
        "odoo" | "openerp" => Some(Origin::Odoo("odoo".to_owned())),
        _ if GENERIC.contains(&name) => None,
        _ => Some(Origin::Foreign),
    }
}
