// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Files with models that Odoo never reads because nothing imports them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use om_struct::ModuleRef;
use ruff_python_ast::{Expr, Stmt};

use super::body::parsed;
use crate::files::python_files;

/// Directories that Odoo reads in other ways.
pub(super) const OTHER: [&str; 6] = [
    "tests",
    "migrations",
    "upgrades",
    "static",
    "scripts",
    "node_modules",
];

pub(super) fn files_with_models(module: ModuleRef<'_>) -> Vec<PathBuf> {
    let read: BTreeSet<_> = module
        .definitions()
        .map(|class| class.location().path())
        .collect();
    let files = python_files(module.path(), &OTHER).into_iter();
    files
        .filter(|path| !read.contains(&**path) && has_models(path))
        .collect()
}

fn has_models(path: &Path) -> bool {
    let bytes = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    text.contains("models.") && parsed(&text).suite().iter().any(is_model)
}

fn is_model(statement: &Stmt) -> bool {
    let Stmt::ClassDef(class) = statement else {
        return false;
    };
    let is_model_base = |base: &Expr| {
        let Expr::Attribute(base) = base else {
            return false;
        };
        let is_kind = matches!(&*base.attr, "Model" | "TransientModel" | "AbstractModel");
        is_kind
            && base
                .value
                .as_name_expr()
                .is_some_and(|name| name.id == "models")
    };
    class.bases().iter().any(is_model_base)
}
