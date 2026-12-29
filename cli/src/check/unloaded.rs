// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Files with models that Odoo never reads because nothing imports them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use om_struct::ModuleRef;
use ruff_python_ast::{Expr, Stmt};

use super::body::parsed;

/// Directories that Odoo reads in other ways.
const OTHER: [&str; 5] = ["tests", "migrations", "upgrades", "static", "scripts"];

pub(super) fn files_with_models(module: ModuleRef<'_>) -> Vec<PathBuf> {
    let read: BTreeSet<_> = module
        .definitions()
        .map(|class| class.location().path())
        .collect();
    let mut found = Vec::new();
    let mut waiting = vec![module.path().to_owned()];
    while let Some(folder) = waiting.pop() {
        for path in entries(&folder) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                if !OTHER.contains(&&*name) && !name.starts_with('.') {
                    waiting.push(path);
                }
            } else if name.ends_with(".py") && !read.contains(&*path) && has_models(&path) {
                found.push(path);
            }
        }
    }
    found.sort_unstable();
    found
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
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
