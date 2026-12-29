// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! How often a body sets its names and which values it changes in place. What its functions do is
//! not looked at.

use std::collections::BTreeSet;

use ruff_python_ast::visitor::{Visitor, walk_except_handler, walk_expr, walk_pattern, walk_stmt};
use ruff_python_ast::{Alias, ExceptHandler, Expr, ExprName, Pattern, Stmt};
use rustc_hash::{FxHashMap, FxHashSet};

use super::evaluate::MAX_DEPTH;
use crate::text::Name;

/// Methods that change a list, a dictionary or a set in place.
const CHANGING_METHODS: [&str; 15] = [
    "__delitem__",
    "__iadd__",
    "__setitem__",
    "add",
    "append",
    "clear",
    "extend",
    "insert",
    "pop",
    "popitem",
    "remove",
    "reverse",
    "setdefault",
    "sort",
    "update",
];

#[derive(Default)]
pub(super) struct NameChanges<'s> {
    /// How many times the module sets a name; inside another statement it counts twice.
    counts: FxHashMap<&'s str, u32>,
    /// Names that the bodies of classes set.
    of_classes: Vec<&'s str>,
    /// Where the names of the current class start in `of_classes`.
    class_start: usize,
    changed: FxHashSet<&'s str>,
    /// How many `from … import *` there are.
    pub(super) stars: u32,
    /// Statements that are being visited: more than one inside a branch or a loop.
    depth: u32,
    classes: u32,
    /// Expressions that are being visited.
    nesting: u32,
}

impl<'s> NameChanges<'s> {
    pub(super) fn of(body: &'s [Stmt]) -> Self {
        let mut found = Self::default();
        found.visit_body(body);
        found
    }

    /// The names that the statements set, without those of class bodies.
    pub(super) fn names(&self) -> impl Iterator<Item = &'s str> {
        self.counts.keys().copied()
    }

    /// Whether something changes the value of the name in place.
    pub(super) fn is_changed(&self, name: &str) -> bool {
        self.changed.contains(name)
    }

    /// Names of the module whose value depends on the place in the file, on a branch or on a
    /// change in place. `from … import *` may set any name again.
    pub(super) fn unclear(&self) -> BTreeSet<Name> {
        let counts = self.counts.iter();
        let repeated = counts.filter(|(_, count)| **count > 1);
        let mut unclear: Vec<_> = repeated.map(|(name, _)| *name).collect();
        let others = self.of_classes.iter().chain(&self.changed);
        if self.stars > 0 {
            unclear.extend(self.counts.keys());
            unclear.extend(others);
        } else {
            unclear.extend(others.filter(|name| self.counts.contains_key(**name)));
        }
        unclear.into_iter().map(Name::from).collect()
    }

    fn bind(&mut self, name: &'s str) {
        if self.classes > 0 {
            self.of_classes.push(name);
        } else {
            *self.counts.entry(name).or_default() += if self.depth > 1 { 2 } else { 1 };
        }
    }

    /// `name += value` in a class body changes the list of the module, unless the class has its own.
    fn add(&mut self, target: &'s Expr) {
        let own = self.of_classes.get(self.class_start..).unwrap_or_default();
        let is_own = |name: &ExprName| own.contains(&name.id.as_str());
        if self.classes > 0 && !target.as_name_expr().is_some_and(is_own) {
            self.change(target);
        }
    }

    fn change(&mut self, value: &'s Expr) {
        let mut current = value;
        loop {
            current = match current {
                Expr::Subscript(subscript) => &subscript.value,
                Expr::Attribute(attribute) => &attribute.value,
                Expr::Name(name) => {
                    self.changed.insert(name.id.as_str());
                    return;
                }
                _ => return,
            };
        }
    }
}

impl<'s> Visitor<'s> for NameChanges<'s> {
    fn visit_stmt(&mut self, statement: &'s Stmt) {
        let (classes, class_start) = (self.classes, self.class_start);
        match statement {
            Stmt::FunctionDef(function) => {
                self.bind(function.name.as_str());
                return;
            }
            Stmt::ClassDef(class) => {
                self.bind(class.name.as_str());
                self.classes += 1;
                self.class_start = self.of_classes.len();
            }
            Stmt::AugAssign(assignment) => self.add(&assignment.target),
            Stmt::AnnAssign(assignment) if assignment.value.is_none() => return,
            _ => {}
        }
        self.depth += 1;
        walk_stmt(self, statement);
        self.depth -= 1;
        self.classes = classes;
        self.class_start = class_start;
    }

    fn visit_alias(&mut self, alias: &'s Alias) {
        let written = alias.asname.as_ref().unwrap_or(&alias.name).as_str();
        if written == "*" {
            self.stars += 1;
        } else {
            self.bind(written.split('.').next().unwrap_or(written));
        }
    }

    fn visit_except_handler(&mut self, handler: &'s ExceptHandler) {
        let ExceptHandler::ExceptHandler(caught) = handler;
        if let Some(name) = &caught.name {
            self.bind(name.as_str());
        }
        walk_except_handler(self, handler);
    }

    fn visit_pattern(&mut self, pattern: &'s Pattern) {
        let name = match pattern {
            Pattern::MatchAs(pattern) => pattern.name.as_ref(),
            Pattern::MatchStar(pattern) => pattern.name.as_ref(),
            Pattern::MatchMapping(pattern) => pattern.rest(),
            _ => None,
        };
        if let Some(name) = name {
            self.bind(name.as_str());
        }
        walk_pattern(self, pattern);
    }

    fn visit_expr(&mut self, expression: &'s Expr) {
        match expression {
            Expr::Name(name) if !name.ctx.is_load() => self.bind(name.id.as_str()),
            Expr::Subscript(subscript) if !subscript.ctx.is_load() => self.change(expression),
            Expr::Attribute(attribute) if !attribute.ctx.is_load() => self.change(expression),
            Expr::Named(assignment) => self.change(&assignment.target),
            Expr::Call(call) => {
                if let Expr::Attribute(function) = &*call.func
                    && CHANGING_METHODS.contains(&function.attr.as_str())
                {
                    self.change(&function.value);
                }
            }
            _ => {}
        }
        if self.nesting < MAX_DEPTH {
            self.nesting += 1;
            walk_expr(self, expression);
            self.nesting -= 1;
        }
    }
}
