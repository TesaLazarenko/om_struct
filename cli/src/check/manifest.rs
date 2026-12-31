// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The files of data that the manifest names and those that it does not.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use om_struct::{ACCESS_MODELS, ModuleRef};
use ruff_python_ast::visitor::{Visitor, walk_expr};
use ruff_python_ast::{Expr, ExprStringLiteral};
use ruff_text_size::Ranged;

use super::Check;
use super::body::{Lines, parsed};
use super::values::model_of_table;

impl Check<'_> {
    pub(super) fn files_of_data(&self, module: ModuleRef<'_>) {
        let manifest = module.path().join("__manifest__.py");
        let text = fs::read_to_string(&manifest).unwrap_or_default();
        let tree = parsed(&text);
        let mut strings = Strings::default();
        strings.visit_body(tree.suite());
        let lines = Lines::new(&text);
        for file in module.data() {
            let problem = if module.path().join(file).is_file() {
                // The check of records tells about these models itself.
                let model = model_of_table(Path::new(file));
                let model = model.filter(|model| !ACCESS_MODELS.contains(model));
                let problem = model.and_then(|model| self.missing_model(model));
                problem.map(|problem| {
                    format!("{file}: the name of the file tells the model of its lines, but there is {problem}")
                })
            } else {
                Some(format!("no file {file}"))
            };
            if let Some(problem) = problem {
                let written = strings.found.iter().find(|written| written.value == *file);
                let line = written.map_or(1, |written| lines.line(written.start()));
                self.report(&manifest, line, format!("data: {problem}"));
            }
        }
        let named: BTreeSet<_> = strings
            .found
            .iter()
            .map(|written| module.path().join(written.value.to_str()))
            .collect();
        for file in files_of_rights(&module.path().join("security")) {
            if !named.contains(&file) {
                let text = "not in data of __manifest__.py, so Odoo does not read it";
                self.report(&file, 1, text.to_owned());
            }
        }
    }
}

/// All texts of the manifest.
#[derive(Default)]
struct Strings<'a> {
    found: Vec<&'a ExprStringLiteral>,
}

impl<'a> Visitor<'a> for Strings<'a> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Expr::StringLiteral(text) = expression {
            self.found.push(text);
        }
        walk_expr(self, expression);
    }
}

/// The files of a directory with records of groups and access.
fn files_of_rights(directory: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    let files = entries.map(|entry| entry.path());
    files.filter(|path| has_rights(path)).collect()
}

fn has_rights(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(name) = name.strip_suffix(".csv") {
        let model = name.split('-').next().unwrap_or(name);
        return ACCESS_MODELS.contains(&model);
    }
    if !name.ends_with(".xml") {
        return false;
    }
    let text = fs::read_to_string(path).unwrap_or_default();
    ACCESS_MODELS.iter().any(|model| {
        text.contains(&format!("model=\"{model}\"")) || text.contains(&format!("model='{model}'"))
    })
}
