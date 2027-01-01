// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the names of a Python file stand for: its functions, its classes and its imports.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ruff_python_ast::visitor::{Visitor, walk_stmt};
use ruff_python_ast::{Expr, Identifier, Stmt, StmtImport, StmtImportFrom};

/// Something imported: `from ..lib import settings` is two levels up, `lib` and `settings`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Import {
    /// How many dots stand before the name; 0 is for an absolute one.
    pub(super) level: u32,
    pub(super) module: String,
    /// What is taken from the module; `None` when it is the module itself.
    pub(super) name: Option<String>,
}

#[derive(Default)]
pub(super) struct FileNames {
    pub(super) path: PathBuf,
    /// The functions of the file with the annotations of what they return.
    pub(super) functions: BTreeMap<String, Option<Expr>>,
    pub(super) classes: Vec<String>,
    imports: BTreeMap<String, Import>,
    /// Imports inside of functions; `None` when two functions give the name to different things.
    inner_imports: BTreeMap<String, Option<Import>>,
    /// How many functions and classes are around.
    depth: usize,
}

impl FileNames {
    pub(super) fn new(path: &Path, body: &[Stmt]) -> Self {
        let mut names = Self {
            path: path.to_owned(),
            ..Self::default()
        };
        names.visit_body(body);
        names
    }

    pub(super) fn import(&self, name: &str) -> Option<&Import> {
        let of_file = self.imports.get(name);
        of_file.or_else(|| self.inner_imports.get(name)?.as_ref())
    }

    fn add(&mut self, name: &str, import: Import) {
        if self.depth == 0 {
            self.imports.insert(name.to_owned(), import);
            return;
        }
        let known = self.inner_imports.entry(name.to_owned());
        known
            .and_modify(|known| {
                if known.as_ref() != Some(&import) {
                    *known = None;
                }
            })
            .or_insert(Some(import));
    }

    fn modules(&mut self, statement: &StmtImport) {
        for alias in &statement.names {
            let first = alias.name.split('.').next().unwrap_or_default();
            let (name, module) = alias
                .asname
                .as_ref()
                .map_or((first, first), |name| (name.as_str(), alias.name.as_str()));
            let import = Import {
                level: 0,
                module: module.to_owned(),
                name: None,
            };
            self.add(name, import);
        }
    }

    fn members(&mut self, statement: &StmtImportFrom) {
        let module = statement.module.as_ref().map_or("", Identifier::as_str);
        for alias in &statement.names {
            let import = Import {
                level: statement.level,
                module: module.to_owned(),
                name: Some(alias.name.to_string()),
            };
            self.add(alias.asname.as_ref().unwrap_or(&alias.name), import);
        }
    }
}

impl Visitor<'_> for FileNames {
    fn visit_stmt(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Import(import) => self.modules(import),
            Stmt::ImportFrom(import) => self.members(import),
            Stmt::FunctionDef(function) => {
                if self.depth == 0 {
                    let returned = function.returns.as_deref().filter(|_| !function.is_async);
                    self.functions
                        .insert(function.name.to_string(), returned.cloned());
                }
                self.depth += 1;
                self.visit_body(&function.body);
                self.depth -= 1;
            }
            Stmt::ClassDef(class) => {
                if self.depth == 0 {
                    self.classes.push(class.name.to_string());
                }
                self.depth += 1;
                self.visit_body(&class.body);
                self.depth -= 1;
            }
            _ => walk_stmt(self, statement),
        }
    }

    /// Statements are enough: no expression holds an import.
    fn visit_expr(&mut self, _: &Expr) {}
}
