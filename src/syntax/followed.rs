// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Plain changes of records in the body of a function: `env.ref('id').active = False`.

use std::collections::BTreeSet;

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Expr, Stmt};
use ruff_text_size::Ranged;
use rustc_hash::FxHashMap;

use super::data::{values_in_code, write_in_code};
use super::source_text::SourceText;
use crate::record::RecordValue;
use crate::text::{Name, Place};

/// External ids of records in variables.
pub(super) type Variables = FxHashMap<Name, Vec<Name>>;

/// New values of a record.
#[derive(Debug)]
pub(crate) struct RecordWrite {
    pub(crate) xmlid: Name,
    pub(crate) values: Vec<(Name, RecordValue)>,
    pub(crate) place: Place,
}

/// A body with its writes and what is left of it.
#[derive(Debug, Default)]
pub(super) struct FollowedBody<'a> {
    pub(super) writes: Vec<RecordWrite>,
    /// The statements that are not followed.
    pub(super) rest: Vec<&'a Stmt>,
    /// The records that these statements take from variables.
    pub(super) used: BTreeSet<Name>,
}

/// Follows the statements that always run, one after another.
pub(super) fn follow<'a>(source: &SourceText<'_>, body: &'a [Stmt]) -> FollowedBody<'a> {
    let mut found = FollowedBody::default();
    let mut variables = Variables::default();
    let mut may_end = false;
    for statement in body {
        if !may_end && follow_one(source, statement, &mut variables, &mut found.writes) {
            continue;
        }
        let mut effects = Effects::default();
        effects.visit_stmt(statement);
        for name in &effects.names {
            found
                .used
                .extend(variables.get(*name).into_iter().flatten().cloned());
        }
        variables.retain(|name, _| !effects.stored.contains(&**name));
        may_end |= effects.may_end;
        found.rest.push(statement);
    }
    found
}

/// Whether nothing of the statement is left out.
fn follow_one(
    source: &SourceText<'_>,
    statement: &Stmt,
    variables: &mut Variables,
    writes: &mut Vec<RecordWrite>,
) -> bool {
    let written = match statement {
        Stmt::Pass(_) => return true,
        Stmt::Expr(expression) if expression.value.is_string_literal_expr() => return true,
        Stmt::Expr(expression) => write_in_code(source, &expression.value, variables),
        Stmt::Assign(assignment) => match &assignment.targets[..] {
            [Expr::Name(name)] => {
                let records = super::data::records_in_code(source, &assignment.value, variables);
                let Some(records) = records else {
                    return false;
                };
                variables.insert(source.name(&name.id), records);
                return true;
            }
            [Expr::Attribute(field)] => values_in_code(source, field, &assignment.value, variables),
            _ => None,
        },
        _ => None,
    };
    let Some((records, values)) = written else {
        return false;
    };
    let place = source.place(statement.range(), statement.range());
    writes.extend(records.into_iter().map(|xmlid| RecordWrite {
        xmlid,
        values: values.clone(),
        place,
    }));
    true
}

/// What a statement that is not followed does with variables.
#[derive(Default)]
struct Effects<'a> {
    names: BTreeSet<&'a str>,
    stored: BTreeSet<&'a str>,
    /// Whether the function may end there.
    may_end: bool,
}

impl<'a> Visitor<'a> for Effects<'a> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        self.may_end |= matches!(statement, Stmt::Return(_) | Stmt::Raise(_));
        walk_stmt(self, statement);
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Some(name) = expression.as_name_expr() {
            self.names.insert(&name.id);
            if name.ctx.is_store() {
                self.stored.insert(&name.id);
            }
        }
        walk_expr(self, expression);
    }
}
