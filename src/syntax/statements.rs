// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parts of statements.

use ruff_python_ast::{Expr, ExprList, ExprName, ExprTuple, Stmt, StmtIf};

use super::source_text::SourceText;

/// The names that an assignment sets, with their values where they can be told apart.
pub(super) fn assigned<'e>(
    target: &'e Expr,
    value: Option<&'e Expr>,
) -> Vec<(&'e ExprName, Option<&'e Expr>)> {
    if let Expr::Name(name) = target {
        return vec![(name, value)];
    }
    let targets = items(target).unwrap_or_default();
    let is_plain = |items: &&[Expr]| !items.iter().any(Expr::is_starred_expr);
    let values = value
        .and_then(items)
        .filter(is_plain)
        .filter(|values| values.len() == targets.len() && is_plain(&targets));
    let found = targets.iter().enumerate().flat_map(|(position, target)| {
        let target = match target {
            Expr::Starred(starred) => &starred.value,
            _ => target,
        };
        assigned(target, values.and_then(|values| values.get(position)))
    });
    found.collect()
}

/// The parts of a tuple or a list.
pub(super) fn items(expression: &Expr) -> Option<&[Expr]> {
    match expression {
        Expr::Tuple(ExprTuple { elts, .. }) | Expr::List(ExprList { elts, .. }) => Some(elts),
        _ => None,
    }
}

/// The bodies of `if` that may run: those for type checkers never do.
pub(super) fn branches<'s>(source: &SourceText<'_>, branch: &'s StmtIf) -> Vec<&'s [Stmt]> {
    let test = source.expression(&branch.test);
    let is_for_checkers = matches!(&*test, "TYPE_CHECKING" | "typing.TYPE_CHECKING");
    let first = (!is_for_checkers).then_some(&*branch.body);
    let others = branch.elif_else_clauses.iter().map(|clause| &*clause.body);
    first.into_iter().chain(others).collect()
}
