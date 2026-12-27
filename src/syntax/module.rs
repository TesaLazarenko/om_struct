// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Statements of a module.

use std::slice;
use std::sync::Arc;

use ruff_python_ast::{
    Expr, ExprAttribute, ExprCall, Stmt, StmtAssign, StmtImport, StmtImportFrom, StmtTry,
};
use ruff_text_size::Ranged;
use rustc_hash::FxHashMap;

use super::bindings::Bindings;
use super::class::{class_facts, content_of};
use super::evaluate::{Source, dotted_name, evaluate};
use super::facts::{ClassFacts, Condition, Statement, Step, WrittenContent, WrittenMember};
use super::names::{Names, assigned, branches};
use crate::text::{Name, Place};
use crate::value::Value;

pub(super) fn steps(source: &Source<'_>, body: &[Stmt], bindings: &Bindings<'_>) -> Vec<Step> {
    let mut module = ModuleBody {
        source,
        bindings,
        names: Names::new(bindings, None),
        contents: FxHashMap::default(),
        classes: FxHashMap::default(),
        conditions: Vec::new(),
        tries: 0,
        steps: Vec::new(),
    };
    module.collect(body);
    module.steps
}

struct ModuleBody<'s, 't> {
    source: &'s Source<'t>,
    bindings: &'s Bindings<'s>,
    names: Names<'s>,
    /// What an assigned name would be as a member: `setattr(Model, 'x', name)`.
    contents: FxHashMap<Name, WrittenContent>,
    /// Positions of classes in `steps`.
    classes: FxHashMap<Name, usize>,
    conditions: Vec<Condition>,
    tries: usize,
    steps: Vec<Step>,
}

impl ModuleBody<'_, '_> {
    fn collect(&mut self, body: &[Stmt]) {
        for statement in body {
            match statement {
                Stmt::Import(import) => self.import(import),
                Stmt::ImportFrom(import) => self.import_from(import),
                Stmt::ClassDef(class) => {
                    let facts = class_facts(self.source, class, self.names.values(), self.bindings);
                    self.names.forget(&facts.name);
                    self.classes.insert(facts.name.clone(), self.steps.len());
                    self.push(Statement::Class(facts));
                }
                Stmt::FunctionDef(function) => self.rebind(function.name.as_str()),
                Stmt::Assign(assignment) => self.assignment(assignment),
                Stmt::AnnAssign(assignment) => {
                    let target = slice::from_ref(&*assignment.target);
                    self.assign(target, assignment.value.as_deref());
                }
                Stmt::AugAssign(assignment) => {
                    let is_certain = self.conditions.is_empty();
                    self.names.add(self.source, assignment, is_certain);
                }
                Stmt::Expr(statement) => {
                    if let Expr::Call(call) = &*statement.value {
                        self.call(call);
                    }
                }
                _ => self.compound(statement),
            }
        }
    }

    fn compound(&mut self, statement: &Stmt) {
        if matches!(statement, Stmt::For(_) | Stmt::While(_) | Stmt::Match(_)) {
            self.names.forget_set_by(statement);
        }
        match statement {
            Stmt::If(branch) => {
                for body in branches(self.source, branch) {
                    self.collect_when(Condition::Perhaps, body);
                }
            }
            Stmt::Match(block) => {
                for case in &block.cases {
                    self.collect_when(Condition::Perhaps, &case.body);
                }
            }
            Stmt::With(block) => {
                let targets = block
                    .items
                    .iter()
                    .filter_map(|item| item.optional_vars.as_ref());
                targets.for_each(|target| self.assign(slice::from_ref(&**target), None));
                self.collect(&block.body);
            }
            Stmt::For(block) => {
                self.assign(slice::from_ref(&*block.target), None);
                self.collect_when(Condition::Perhaps, &block.body);
            }
            Stmt::While(block) => self.collect_when(Condition::Perhaps, &block.body),
            Stmt::Try(block) => self.attempt(block),
            _ => {}
        }
    }

    fn collect_when(&mut self, condition: Condition, body: &[Stmt]) {
        self.conditions.push(condition);
        self.collect(body);
        self.conditions.pop();
    }

    fn attempt(&mut self, block: &StmtTry) {
        let number = self.tries;
        self.tries += 1;
        let is_silent = !block.handlers.is_empty();
        if is_silent {
            self.collect_when(Condition::Trying(number), &block.body);
            self.collect_when(Condition::Trying(number), &block.orelse);
        } else {
            self.collect(&block.body);
        }
        for handler in &block.handlers {
            let handler = &handler.as_except_handler();
            let body = handler.map_or(&[][..], |handler| &handler.body);
            self.collect_when(Condition::Failed(number), body);
        }
        self.collect(&block.finalbody);
    }

    fn push(&mut self, statement: Statement) {
        self.steps.push(Step {
            conditions: self.conditions.clone(),
            statement,
        });
    }

    fn import(&mut self, import: &StmtImport) {
        for alias in &import.names {
            self.push(Statement::Import {
                path: alias.name.as_str().into(),
                alias: alias.asname.as_ref().map(|name| name.as_str().into()),
            });
        }
    }

    fn import_from(&mut self, import: &StmtImportFrom) {
        // The parser puts an empty name where it expects one.
        let written = import.names.iter().filter(|alias| !alias.name.is_empty());
        for alias in written.clone() {
            self.names
                .forget(alias.asname.as_ref().unwrap_or(&alias.name));
        }
        let names = written.map(|alias| {
            let renamed = alias.asname.as_ref().map(|name| name.as_str().into());
            (alias.name.as_str().into(), renamed)
        });
        self.push(Statement::ImportFrom {
            level: import.level,
            path: import.module.as_ref().map(|path| path.as_str().into()),
            names: names.collect(),
            line: self.source.line(import.range()),
        });
    }

    fn rebind(&mut self, name: &str) {
        self.names.forget(name);
        self.contents.insert(name.into(), WrittenContent::Computed);
        self.classes.remove(name);
        self.push(Statement::Rebind(name.into()));
    }

    fn assignment(&mut self, assignment: &StmtAssign) {
        if let Expr::Call(call) = &*assignment.value {
            self.call(call);
        }
        let attributes = assignment.targets.iter();
        for attribute in attributes.filter_map(Expr::as_attribute_expr) {
            self.set_attribute(attribute, assignment);
        }
        self.assign(&assignment.targets, Some(&assignment.value));
    }

    fn set_attribute(&mut self, attribute: &ExprAttribute, assignment: &StmtAssign) {
        if let Some(owner) = dotted_name(&attribute.value) {
            let name = Name::from(attribute.attr.as_str());
            let place = self
                .source
                .place(attribute.attr.range(), assignment.range());
            self.set_member(&owner, Some(&name), place, &assignment.value);
        }
    }

    /// Every target gets its value; `None` when only code knows it.
    fn assign(&mut self, targets: &[Expr], value: Option<&Expr>) {
        let pairs = targets.iter().flat_map(|target| assigned(target, value));
        let pairs = pairs.map(|(name, value)| (name, value.map(|value| self.read(value))));
        for (name, value) in pairs.collect::<Vec<_>>() {
            let name = name.id.as_str();
            let Some((value, known, content)) = value else {
                self.rebind(name);
                continue;
            };
            self.classes.remove(name);
            self.contents.insert(name.into(), content);
            let is_certain = self.conditions.is_empty();
            self.names.set(name, known, is_certain);
            self.push(match dotted_name(value) {
                Some(target) => Statement::Alias {
                    name: name.into(),
                    target,
                },
                None => self.constant(name),
            });
        }
    }

    fn read<'e>(&self, value: &'e Expr) -> (&'e Expr, Value, WrittenContent) {
        let known = evaluate(self.source, value, self.names.scope());
        let content = content_of(self.source, value, &known, self.names.scope());
        (value, known, content)
    }

    /// What other files get when they import the name.
    fn constant(&self, name: &str) -> Statement {
        let name = Name::from(name);
        match self.names.values().get(&name) {
            None | Some(Value::Computed(_)) => Statement::Rebind(name),
            Some(value) => Statement::Constant {
                outer: value.computed_names(),
                value: Arc::new(value.clone()),
                name,
            },
        }
    }

    fn content(&self, value: &Expr) -> WrittenContent {
        let assigned = value
            .as_name_expr()
            .and_then(|name| self.contents.get(name.id.as_str()));
        assigned.cloned().unwrap_or_else(|| self.read(value).2)
    }

    /// A call may add members to the classes of this file that it receives.
    fn call(&mut self, call: &ExprCall) {
        let callee = dotted_name(&call.func).unwrap_or_default();
        if let ("setattr", [owner, name, value]) = (&*callee, &*call.arguments.args) {
            let Some(owner) = dotted_name(owner) else {
                return;
            };
            let known = evaluate(self.source, name, self.names.scope());
            let member = known.as_str().map(Name::from);
            let place = self.source.place(name.range(), call.range());
            self.set_member(&owner, member.as_ref(), place, value);
            return;
        }
        if callee == "__import__".into() || callee.rsplit('.').next() == Some("import_module") {
            self.dynamic_import(call);
        }
        if callee.ends_with(".__set_name__") {
            return;
        }
        let named = call.arguments.keywords.iter().map(|keyword| &keyword.value);
        for argument in call.arguments.args.iter().chain(named) {
            if let Some(name) = argument.as_name_expr()
                && let Some(class) = self.class_mut(name.id.as_str())
            {
                class.has_runtime_members = true;
            }
        }
    }

    /// Notes an import that may bring models: anything but a written name of an outside package.
    fn dynamic_import(&mut self, call: &ExprCall) {
        let path = call.arguments.args.first();
        let path = path.map(|path| evaluate(self.source, path, self.names.scope()));
        let is_outside = path
            .as_ref()
            .and_then(|path| path.as_str())
            .is_some_and(|path| {
                !path.starts_with('.') && path != "odoo" && !path.starts_with("odoo.")
            });
        if !is_outside {
            let line = self.source.line(call.range());
            self.push(Statement::DynamicImport { line });
        }
    }

    /// `owner.name = value`; `name` is `None` when code computes it.
    fn set_member(&mut self, owner: &str, name: Option<&Name>, place: Place, value: &Expr) {
        let content = self.content(value);
        let Some(class) = self.class_mut(owner) else {
            self.push(Statement::SetAttribute {
                owner: owner.into(),
                name: name.cloned(),
                value: dotted_name(value),
            });
            return;
        };
        match name.cloned() {
            Some(name) => class.members.push(WrittenMember {
                name,
                place,
                content,
            }),
            None => class.has_runtime_members = true,
        }
    }

    fn class_mut(&mut self, name: &str) -> Option<&mut ClassFacts> {
        let position = *self.classes.get(name)?;
        match self.steps.get_mut(position) {
            Some(Step {
                statement: Statement::Class(class),
                ..
            }) => Some(class),
            _ => None,
        }
    }
}
