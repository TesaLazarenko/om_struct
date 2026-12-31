// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Functions of a file with the words in them, to find code that changes groups and access rights.

use std::collections::BTreeSet;

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Expr, Stmt, StmtFunctionDef};
use ruff_text_size::Ranged;

use super::followed::{RecordWrite, follow};
use super::parsed;
use super::shared::Shared;
use super::source_text::SourceText;
use crate::text::{Name, Place};

/// Fields that hold the links between groups.
const LINK_FIELDS: [&str; 2] = ["implied_ids", "implied_by_ids"];
/// Methods that write these fields.
const LINK_METHODS: [&str; 2] = ["_apply_group", "_remove_group"];

/// The functions and the imports of one Python file.
#[derive(Debug, Default)]
pub(crate) struct CodeFacts {
    pub(crate) functions: Vec<FunctionFacts>,
    pub(crate) imports: Vec<ImportedName>,
}

/// What a function may do with access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Effect {
    /// It writes links between groups.
    ChangesGroups,
    /// It writes `active`.
    WritesActive,
    /// It refuses with `AccessError`.
    RefusesAccess,
}

/// A function of a module or a method.
#[derive(Debug)]
pub(crate) struct FunctionFacts {
    pub(crate) name: Name,
    pub(crate) is_method: bool,
    pub(crate) place: Place,
    /// Variables, attributes and named arguments.
    pub(crate) names: BTreeSet<Name>,
    pub(crate) strings: BTreeSet<Name>,
    pub(crate) effects: BTreeSet<Effect>,
    /// `None` when it changes no record in a plain way.
    pub(crate) followed: Option<Box<Followed>>,
}

/// Plain changes of records in a function and what the rest of it does.
#[derive(Debug)]
pub(crate) struct Followed {
    pub(crate) writes: Vec<RecordWrite>,
    pub(crate) rest: FunctionFacts,
}

/// `from .path import original as name`.
#[derive(Debug)]
pub(crate) struct ImportedName {
    pub(crate) level: u32,
    pub(crate) path: Option<Name>,
    pub(crate) original: Name,
    pub(crate) name: Name,
}

impl FunctionFacts {
    pub(crate) fn has_effect(&self, effect: Effect) -> bool {
        self.effects.contains(&effect)
    }

    /// Whether it may switch a group or a record on or off.
    pub(crate) fn may_switch(&self) -> bool {
        self.has_effect(Effect::ChangesGroups) || self.has_effect(Effect::WritesActive)
    }

    pub(crate) fn has_name(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Whether a name or a word of a string is this one.
    pub(crate) fn mentions(&self, word: &str) -> bool {
        let is_part = |character: char| character.is_alphanumeric() || character == '_';
        let has_word = |text: &Name| {
            let mut words = text.split(|character| !is_part(character));
            words.any(|part| part == word)
        };
        self.has_name(word) || self.strings.iter().any(has_word)
    }
}

/// Whether some function of the file may write links between groups or `active`.
pub(crate) fn may_switch(text: &[u8]) -> bool {
    let marks = LINK_FIELDS.iter().chain(&LINK_METHODS).chain(&["active"]);
    marks
        .into_iter()
        .any(|mark| memchr::memmem::find(text, mark.as_bytes()).is_some())
}

pub(crate) fn parse_code(text: &str) -> CodeFacts {
    let module = parsed(text);
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    let mut facts = CodeFacts::default();
    collect(&source, module.suite(), false, &mut facts);
    facts
}

/// What a call takes with `**`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unpacked {
    /// The result of a function with this dotted name.
    Call(Name),
    /// A variable.
    Name(Name),
}

/// What calls in a statement take with `**`; `None` when it is something else or when a list is
/// unpacked with `*`.
pub(crate) fn unpacked_values(statement: &str) -> Option<Vec<Unpacked>> {
    let shared = Shared::default();
    let source = SourceText::new(statement, &shared);
    let module = parsed(statement);
    let mut search = UnpackedSearch::default();
    search.visit_body(module.suite());
    let values = search.values.iter().map(|value| match value {
        Expr::Call(call) => source.dotted_name(&call.func).map(Unpacked::Call),
        value => source.dotted_name(value).map(Unpacked::Name),
    });
    let values = values.collect::<Option<Vec<_>>>()?;
    (!search.has_star).then_some(values)
}

fn collect(source: &SourceText<'_>, body: &[Stmt], in_class: bool, facts: &mut CodeFacts) {
    for statement in body {
        match statement {
            Stmt::FunctionDef(function) => {
                facts
                    .functions
                    .push(function_facts(source, function, in_class));
            }
            Stmt::ClassDef(class) => collect(source, &class.body, true, facts),
            Stmt::ImportFrom(import) => {
                facts
                    .imports
                    .extend(import.names.iter().map(|alias| ImportedName {
                        level: import.level,
                        path: import.module.as_ref().map(|path| source.name(path)),
                        original: source.name(&alias.name),
                        name: source.name(alias.asname.as_ref().unwrap_or(&alias.name)),
                    }));
            }
            Stmt::If(branch) => {
                collect(source, &branch.body, in_class, facts);
                for clause in &branch.elif_else_clauses {
                    collect(source, &clause.body, in_class, facts);
                }
            }
            Stmt::Try(block) => {
                for branch in [&block.body, &block.orelse, &block.finalbody] {
                    collect(source, branch, in_class, facts);
                }
                for handler in &block.handlers {
                    if let Some(handler) = handler.as_except_handler() {
                        collect(source, &handler.body, in_class, facts);
                    }
                }
            }
            _ => {}
        }
    }
}

fn function_facts(
    source: &SourceText<'_>,
    function: &StmtFunctionDef,
    is_method: bool,
) -> FunctionFacts {
    let read = |statements: &mut dyn Iterator<Item = &Stmt>| {
        let mut words = Words {
            source,
            facts: FunctionFacts {
                name: source.name(&function.name),
                is_method,
                place: source.place(function.name.range(), function.range()),
                names: BTreeSet::new(),
                strings: BTreeSet::new(),
                effects: BTreeSet::new(),
                followed: None,
            },
        };
        statements.for_each(|statement| words.visit_stmt(statement));
        words.facts
    };
    let mut facts = read(&mut function.body.iter());
    let body = follow(source, &function.body);
    if !body.writes.is_empty() {
        let mut rest = read(&mut body.rest.into_iter());
        rest.strings.extend(body.used);
        facts.followed = Some(Box::new(Followed {
            writes: body.writes,
            rest,
        }));
    }
    facts
}

/// `AccessError(…)` or `exceptions.AccessError(…)`.
fn is_access_error(raised: &Expr) -> bool {
    match raised {
        Expr::Call(call) => is_access_error(&call.func),
        Expr::Attribute(attribute) => attribute.attr.as_str() == "AccessError",
        Expr::Name(name) => name.id.as_str() == "AccessError",
        _ => false,
    }
}

/// Collects the words of a body.
struct Words<'s, 't> {
    source: &'s SourceText<'t>,
    facts: FunctionFacts,
}

impl Words<'_, '_> {
    fn note(&mut self, is_found: bool, effect: Effect) {
        if is_found {
            self.facts.effects.insert(effect);
        }
    }

    fn note_written(&mut self, field: &str) {
        self.note(LINK_FIELDS.contains(&field), Effect::ChangesGroups);
        self.note(field == "active", Effect::WritesActive);
    }

    fn note_target(&mut self, target: &Expr) {
        if let Some(attribute) = target.as_attribute_expr() {
            self.note_written(&attribute.attr);
        }
    }
}

impl<'a> Visitor<'a> for Words<'_, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::Assign(assignment) => {
                for target in &assignment.targets {
                    self.note_target(target);
                }
            }
            Stmt::AugAssign(assignment) => self.note_target(&assignment.target),
            Stmt::Raise(raised) => {
                let is_refusal = raised.exc.as_deref().is_some_and(is_access_error);
                self.note(is_refusal, Effect::RefusesAccess);
            }
            _ => {}
        }
        walk_stmt(self, statement);
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        match expression {
            Expr::Name(name) => {
                self.facts.names.insert(self.source.name(&name.id));
            }
            Expr::Attribute(attribute) => {
                let is_link = LINK_METHODS.contains(&attribute.attr.as_str());
                self.note(is_link, Effect::ChangesGroups);
                self.facts.names.insert(self.source.name(&attribute.attr));
            }
            Expr::StringLiteral(text) => {
                let text = self.source.name(text.value.to_str());
                self.facts.strings.insert(text);
            }
            Expr::Call(call) => {
                let names = call.arguments.keywords.iter();
                let names = names.filter_map(|keyword| keyword.arg.as_ref());
                self.facts
                    .names
                    .extend(names.map(|name| self.source.name(name)));
            }
            Expr::Dict(dict) => {
                for key in dict.items.iter().filter_map(|item| item.key.as_ref()) {
                    if let Some(key) = key.as_string_literal_expr() {
                        self.note_written(key.value.to_str());
                    }
                }
            }
            _ => {}
        }
        walk_expr(self, expression);
    }
}

/// Collects what calls take with `**`.
#[derive(Default)]
struct UnpackedSearch<'a> {
    values: Vec<&'a Expr>,
    has_star: bool,
}

impl<'a> Visitor<'a> for UnpackedSearch<'a> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Some(call) = expression.as_call_expr() {
            self.has_star |= call.arguments.args.iter().any(Expr::is_starred_expr);
            let unpacked = call.arguments.keywords.iter();
            let unpacked = unpacked.filter(|keyword| keyword.arg.is_none());
            self.values.extend(unpacked.map(|keyword| &keyword.value));
        }
        walk_expr(self, expression);
    }
}
