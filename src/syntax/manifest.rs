// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `__manifest__.py` and `release.py`.

use ruff_python_ast::{Expr, Stmt};

use super::evaluate::{Scope, evaluate, evaluate_literal};
use super::facts::{AutoInstall, LineProblem, ManifestFacts};
use super::parsed;
use super::shared::Shared;
use super::source_text::SourceText;
use crate::text::Name;
use crate::value::Value;

/// Reads a manifest: a file with one dictionary literal.
pub(crate) fn parse_manifest(text: &str) -> Result<ManifestFacts, LineProblem> {
    let module = parsed(text);
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    if let Some(problem) = super::first_error(&module, &source) {
        return Err(problem);
    }
    let [Stmt::Expr(statement)] = &**module.suite() else {
        return Err(not_a_dictionary());
    };
    match evaluate_literal(&source, &statement.value) {
        Value::Dict(items) => manifest_facts(&items),
        _ => Err(not_a_dictionary()),
    }
}

fn not_a_dictionary() -> LineProblem {
    LineProblem {
        line: 1,
        message: "the file must hold one dictionary literal".into(),
    }
}

fn manifest_facts(items: &[(Value, Value)]) -> Result<ManifestFacts, LineProblem> {
    let find = |name: &str| {
        let item = items.iter().rfind(|(key, _)| key.as_str() == Some(name));
        item.map(|(_, value)| value)
    };
    let depends = names(find("depends")).ok_or_else(|| LineProblem {
        line: 1,
        message: "`depends` must be a list of module names".into(),
    })?;
    let truth = |name, default| {
        find(name)
            .map_or(Some(default), Value::truth)
            .unwrap_or(default)
    };
    let auto_install = match find("auto_install") {
        Some(list @ (Value::List(_) | Value::Tuple(_))) => {
            AutoInstall::When(names(Some(list)).unwrap_or_default())
        }
        _ if truth("auto_install", false) => AutoInstall::When(depends.clone()),
        _ => AutoInstall::No,
    };
    Ok(ManifestFacts {
        installable: truth("installable", true),
        auto_install,
        version: find("version").map(|value| match value {
            Value::Str(text) => text.clone(),
            other => other.to_string().into(),
        }),
        depends,
        data: names(find("data")).unwrap_or_default(),
        pre_init_hook: find("pre_init_hook").and_then(|value| value.as_str().map(Into::into)),
        post_init_hook: find("post_init_hook").and_then(|value| value.as_str().map(Into::into)),
        uninstall_hook: find("uninstall_hook").and_then(|value| value.as_str().map(Into::into)),
        category: find("category").and_then(|value| value.as_str().map(Into::into)),
    })
}

fn names(value: Option<&Value>) -> Option<Vec<Name>> {
    match value {
        None | Some(Value::None) => Some(Vec::new()),
        Some(Value::List(items) | Value::Tuple(items)) => items
            .iter()
            .map(|item| item.as_str().map(Into::into))
            .collect(),
        Some(_) => None,
    }
}

/// The series from `version_info = (18, 0, …)` of `release.py`, for example `18.0`.
pub(crate) fn parse_series(text: &str) -> Option<Name> {
    let module = parsed(text);
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    module.suite().iter().find_map(|statement| {
        let Stmt::Assign(assignment) = statement else {
            return None;
        };
        let is_version = assignment
            .targets
            .iter()
            .filter_map(Expr::as_name_expr)
            .any(|name| name.id.as_str() == "version_info");
        if !is_version {
            return None;
        }
        let Value::Tuple(parts) = evaluate(&source, &assignment.value, Scope::default()) else {
            return None;
        };
        let part = |position: usize| match parts.get(position)? {
            Value::Str(text) => Some(text.to_string()),
            other => Some(other.to_string()),
        };
        Some(format!("{}.{}", part(0)?, part(1)?).into())
    })
}
