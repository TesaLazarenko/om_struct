// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in calls of a Python file.

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Expr, ExprCall, ExprStringLiteral, Stmt};
use ruff_text_size::{Ranged, TextRange};

use super::text::{asked, is_list_of_groups};
use super::{GroupName, GroupUseKind, QUESTIONS, STRING};
use crate::syntax::parsed;
use crate::syntax::shared::Shared;
use crate::syntax::source_text::SourceText;
use crate::text::Name;

/// Arguments of fields, which are read together with the fields.
const FIELD_ARGUMENTS: [&str; 3] = ["groups", "group", "implied_group"];

/// Names of groups in calls of a Python file.
pub(crate) fn parse_questions(text: &str) -> Vec<GroupName> {
    if !text.contains("group") && !text.contains(".ref(") {
        return Vec::new();
    }
    let module = parsed(text);
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    let mut calls = Calls {
        source: &source,
        function: None,
        taker: STRING.into(),
        found: Vec::new(),
    };
    calls.visit_body(module.suite());
    calls.found
}

struct Calls<'s, 't> {
    source: &'s SourceText<'t>,
    function: Option<Name>,
    /// The method or the argument that takes the strings which are visited now.
    taker: Name,
    found: Vec<GroupName>,
}

/// What takes a string.
struct Taker<'t> {
    name: &'t str,
    /// Whether the string is certainly a list of groups.
    needs_group: bool,
    /// Whether the string is an external id.
    needs_id: bool,
    /// The call, or the string itself when no call takes it directly.
    place: TextRange,
}

impl<'a> Calls<'_, '_> {
    fn call(&mut self, call: &'a ExprCall) {
        let method = match &*call.func {
            Expr::Attribute(attribute) => attribute.attr.as_str(),
            Expr::Name(name) => name.id.as_str(),
            _ => STRING,
        };
        self.visit_expr(&call.func);
        for argument in &call.arguments.args {
            self.taken_by(method, argument, call);
        }
        for keyword in &call.arguments.keywords {
            let name = keyword.arg.as_ref().map_or(STRING, |name| name.as_str());
            if self.function.is_some() || !FIELD_ARGUMENTS.contains(&name) {
                self.taken_by(name, &keyword.value, call);
            }
        }
    }

    fn taken_by(&mut self, taker: &str, argument: &'a Expr, call: &ExprCall) {
        if let Some(list) = argument.as_string_literal_expr() {
            let taker = Taker {
                name: taker,
                needs_group: QUESTIONS.contains(&taker),
                needs_id: taker == "ref",
                place: call.range(),
            };
            self.names(list, &taker);
            return;
        }
        if let Some(choice) = argument.as_if_expr() {
            self.visit_expr(&choice.test);
            self.taken_by(taker, &choice.body, call);
            self.taken_by(taker, &choice.orelse, call);
            return;
        }
        let around = std::mem::replace(&mut self.taker, taker.into());
        self.visit_expr(argument);
        self.taker = around;
    }

    /// Adds the names of a string.
    fn names(&mut self, list: &ExprStringLiteral, taker: &Taker<'_>) {
        let text = list.value.to_str();
        if !taker.needs_group && !taker.needs_id && !is_list_of_groups(text) {
            return;
        }
        let names = asked(text).filter(|asked| !taker.needs_id || asked.group.contains('.'));
        for asked in names {
            self.found.push(GroupName {
                group: asked.group,
                kind: GroupUseKind::Code,
                model: None,
                owner: self.function.clone(),
                used_by: taker.name.into(),
                is_excluded: asked.is_excluded,
                is_removed: false,
                part: None,
                is_certain: taker.needs_group,
                place: self.source.place(list.range(), taker.place),
            });
        }
    }
}

impl<'a> Visitor<'a> for Calls<'_, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        let Some(function) = statement.as_function_def_stmt() else {
            walk_stmt(self, statement);
            return;
        };
        let name = Some(function.name.as_str().into());
        let around = std::mem::replace(&mut self.function, name);
        walk_stmt(self, statement);
        self.function = around;
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        match expression {
            Expr::Call(call) => self.call(call),
            Expr::StringLiteral(list) => {
                let taker = self.taker.clone();
                self.names(
                    list,
                    &Taker {
                        name: &taker,
                        needs_group: false,
                        needs_id: false,
                        place: list.range(),
                    },
                );
            }
            _ => walk_expr(self, expression),
        }
    }
}
