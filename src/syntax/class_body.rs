// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Class bodies.

use std::slice;

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{self as ast, Expr, Stmt, StmtClassDef, StmtFunctionDef, StmtTry};
use ruff_text_size::{Ranged, TextRange};
use rustc_hash::FxHashMap;

use super::evaluate::{Scope, arguments, call_facts, evaluate};
use super::facts::{ClassFacts, WrittenContent, WrittenMembers};
use super::known_values::KnownValues;
use super::name_changes::NameChanges;
use super::source_text::SourceText;
use super::statements::{assigned, branches, items};
use crate::field_parameters::FLAGS;
use crate::member::{Binding, Decorator, MethodFacts};
use crate::signature::{Parameter, ParameterKind, Signature};
use crate::text::{Name, Place};
use crate::value::Value;

/// The method of `res.groups` with the ids of groups that do not give `base.group_user_regular`.
const LIGHT_GROUPS: &str = "_get_light_group_xmlids";

/// Attributes that decide which model a class builds, and defaults of field classes.
const KEPT_ATTRIBUTES: [&str; 11] = [
    "_name",
    "_inherit",
    "_inherits",
    "_abstract",
    "_transient",
    "_auto",
    "_log_access",
    "_register",
    "type",
    "_check_inherits_access",
    LIGHT_GROUPS,
];

pub(super) fn class_facts(
    source: &SourceText<'_>,
    class: &StmtClassDef,
    module_names: &FxHashMap<Name, Value>,
    changes: &NameChanges<'_>,
) -> ClassFacts {
    let mut body = ClassBody {
        source,
        class_name: class.name.as_str(),
        known: KnownValues::new(changes, Some(module_names)),
        is_certain: true,
        members: WrittenMembers::default(),
        has_runtime_members: !class.decorator_list.is_empty(),
    };
    body.collect(&class.body);
    body.collect_from_methods(class);
    body.members.shrink_to_fit();
    let bases = class.arguments.iter().flat_map(|arguments| &arguments.args);
    let mut names = body.known.into_values();
    let attributes = KEPT_ATTRIBUTES
        .into_iter()
        .chain(FLAGS)
        .filter_map(|name| names.remove_entry(name))
        .collect();
    ClassFacts {
        name: source.name(&class.name),
        place: source.place(class.name.range(), class.range()),
        bases: bases.map(|base| base_name(source, base)).collect(),
        attributes,
        members: body.members,
        has_runtime_members: body.has_runtime_members,
    }
}

/// The dotted name of a base; `Field[int]` is `Field`.
fn base_name(source: &SourceText<'_>, base: &Expr) -> Name {
    let generic = base
        .as_subscript_expr()
        .map_or(base, |subscript| &subscript.value);
    source
        .dotted_name(generic)
        .unwrap_or_else(|| source.expression(base))
}

/// `__name` becomes `_Class__name`, as Python does inside a class.
fn mangled(source: &SourceText<'_>, class_name: &str, name: &str) -> Name {
    let owner = class_name.trim_start_matches('_');
    if name.starts_with("__") && !name.ends_with("__") && !owner.is_empty() {
        source.name(&format!("_{owner}{name}"))
    } else {
        source.name(name)
    }
}

struct ClassBody<'s, 't> {
    source: &'s SourceText<'t>,
    class_name: &'s str,
    known: KnownValues<'s>,
    /// False in a branch that may not run.
    is_certain: bool,
    members: WrittenMembers,
    has_runtime_members: bool,
}

impl ClassBody<'_, '_> {
    fn collect(&mut self, body: &[Stmt]) {
        for statement in body {
            match statement {
                Stmt::FunctionDef(function) => self.method(function),
                Stmt::Assign(assignment) => {
                    let value = Some(&*assignment.value);
                    self.assign(&assignment.targets, value, assignment.range());
                }
                Stmt::AnnAssign(assignment) => {
                    if assignment.value.is_some() {
                        self.assign(
                            slice::from_ref(&*assignment.target),
                            assignment.value.as_deref(),
                            assignment.range(),
                        );
                    }
                }
                Stmt::AugAssign(assignment) => {
                    self.known.add(self.source, assignment, self.is_certain);
                }
                Stmt::ClassDef(class) => {
                    let place = self.source.place(class.name.range(), class.range());
                    self.push(&class.name, place, WrittenContent::Attribute);
                }
                Stmt::Expr(expression) => self.note_namespace(expression.range()),
                Stmt::If(branch) => {
                    for body in branches(self.source, branch) {
                        self.collect_branch(body);
                    }
                }
                Stmt::Try(block) => self.attempt(block),
                Stmt::Pass(_) => {}
                _ => {
                    self.has_runtime_members = true;
                    self.known.forget_set_by(statement);
                }
            }
        }
    }

    fn collect_branch(&mut self, body: &[Stmt]) {
        let outer = std::mem::replace(&mut self.is_certain, false);
        self.collect(body);
        self.is_certain = outer;
    }

    fn attempt(&mut self, block: &StmtTry) {
        self.collect_branch(&block.body);
        self.collect_branch(&block.orelse);
        for handler in &block.handlers {
            if let Some(handler) = handler.as_except_handler() {
                self.collect_branch(&handler.body);
            }
        }
        self.collect(&block.finalbody);
    }

    /// `locals()` in a class body adds members with computed names.
    fn note_namespace(&mut self, range: TextRange) {
        let text = self.source.slice(range);
        self.has_runtime_members |= text.contains("locals()") || text.contains("vars()");
    }

    fn push(&mut self, name: &str, place: Place, content: WrittenContent) {
        let name = mangled(self.source, self.class_name, name);
        self.members.set(name, place, content);
    }

    /// `statement` is the range of the whole assignment.
    fn assign(&mut self, targets: &[Expr], value: Option<&Expr>, statement: TextRange) {
        for target in targets.iter().filter(|target| target.is_subscript_expr()) {
            self.note_namespace(target.range());
        }
        let pairs = targets.iter().flat_map(|target| assigned(target, value));
        let pairs = pairs.map(|(target, value)| {
            (
                target,
                value.map(|value| read(self.source, value, self.known.scope())),
            )
        });
        for (target, value) in pairs.collect::<Vec<_>>() {
            let name = target.id.as_str();
            let place = self.source.place(target.range(), statement);
            let Some((value, known, content)) = value else {
                self.known.forget(name);
                self.push(name, place, WrittenContent::Computed);
                continue;
            };
            self.known.set(name, known, self.is_certain);
            self.push(name, place, content);
            if name == "__slots__" {
                self.slots(value, statement);
            }
        }
    }

    /// Adds the attributes of records that `__slots__` names.
    fn slots(&mut self, value: &Expr, statement: TextRange) {
        let names = items(value).unwrap_or(slice::from_ref(value));
        for name in names.iter().filter_map(Expr::as_string_literal_expr) {
            let place = self.source.place(name.range(), statement);
            self.push(name.value.to_str(), place, WrittenContent::Attribute);
        }
    }

    fn method(&mut self, function: &StmtFunctionDef) {
        let name = function.name.as_str();
        self.known.forget(name);
        if name == LIGHT_GROUPS
            && let Some(names) = returned_names(self.source, function)
        {
            self.known.set(name, names, self.is_certain);
        }
        if !is_property_accessor(function) {
            let facts = method_facts(self.source, function);
            let place = self.source.place(function.name.range(), function.range());
            self.push(name, place, WrittenContent::Method(facts));
        }
    }

    /// Adds what the methods of the class set on the class itself.
    fn collect_from_methods(&mut self, class: &StmtClassDef) {
        let text = self.source.slice(class.range());
        let own = format!("{}.", self.class_name);
        let marks = ["setattr", "cls.", "type(self).", "__class__.", &own];
        if !marks.iter().any(|mark| text.contains(mark)) {
            return;
        }
        let mut search = OwnAssignments {
            source: self.source,
            class_name: self.class_name,
            names: Vec::new(),
            has_computed_names: false,
        };
        search.visit_body(&class.body);
        self.has_runtime_members |= search.has_computed_names;
        for (name, place) in search.names {
            if self.members.all.get(&name).is_none() {
                self.members.set(name, place, WrittenContent::Computed);
            }
        }
    }
}

/// The list that a function returns when it does nothing else. `*super()…()` stays in it as a
/// computed item.
fn returned_names(source: &SourceText<'_>, function: &StmtFunctionDef) -> Option<Value> {
    let is_text = |statement: &&Stmt| {
        let expression = statement.as_expr_stmt();
        expression.is_some_and(|statement| statement.value.is_string_literal_expr())
    };
    let mut body = function.body.iter().skip_while(is_text);
    let (Some(Stmt::Return(statement)), None) = (body.next(), body.next()) else {
        return None;
    };
    let names = items(statement.value.as_ref()?)?.iter();
    let names = names.map(|item| evaluate(source, item, Scope::default()));
    Some(Value::List(names.collect()))
}

/// What an assigned expression makes of a member; `known` is its value.
pub(super) fn content_of(
    source: &SourceText<'_>,
    value: &Expr,
    known: &Value,
    scope: Scope<'_>,
) -> WrittenContent {
    let call = value
        .as_call_expr()
        .and_then(|call| call_facts(source, call, scope));
    match (call, known) {
        (Some(call), _) => WrittenContent::Call(Box::new(call)),
        (None, Value::Computed(_)) => WrittenContent::Computed,
        (None, _) => WrittenContent::Attribute,
    }
}

/// An assigned expression with its value and what it makes of a member.
pub(super) fn read<'e>(
    source: &SourceText<'_>,
    value: &'e Expr,
    scope: Scope<'_>,
) -> (&'e Expr, Value, WrittenContent) {
    let known = evaluate(source, value, scope);
    let content = content_of(source, value, &known, scope);
    (value, known, content)
}

/// `@name.setter` and its kin change a property that already exists.
fn is_property_accessor(function: &StmtFunctionDef) -> bool {
    function.decorator_list.iter().any(|decorator| {
        let Expr::Attribute(attribute) = &decorator.expression else {
            return false;
        };
        let is_accessor = matches!(attribute.attr.as_str(), "setter" | "deleter" | "getter");
        let owner = attribute
            .value
            .as_name_expr()
            .map(|owner| owner.id.as_str());
        is_accessor && owner == Some(function.name.as_str())
    })
}

fn method_facts(source: &SourceText<'_>, function: &StmtFunctionDef) -> MethodFacts {
    if is_plain(function) {
        let plain = &source.shared.plain_method;
        let facts = plain.get_or_init(|| written_method(source, function));
        return facts.clone();
    }
    written_method(source, function)
}

/// Whether the method takes only `self` and says nothing more.
fn is_plain(function: &StmtFunctionDef) -> bool {
    let is_self = |parameter: &ast::ParameterWithDefault| {
        parameter.name().as_str() == "self"
            && parameter.default.is_none()
            && parameter.parameter.annotation.is_none()
    };
    let parameters = &function.parameters;
    function.decorator_list.is_empty()
        && function.returns.is_none()
        && parameters.len() == 1
        && parameters.args.first().is_some_and(is_self)
}

fn written_method(source: &SourceText<'_>, function: &StmtFunctionDef) -> MethodFacts {
    let decorators: Vec<_> = function
        .decorator_list
        .iter()
        .map(|decorator| decorator_facts(source, &decorator.expression))
        .collect();
    let signature = Signature {
        parameters: parameters(source, &function.parameters),
        returns: function
            .returns
            .as_deref()
            .map(|returns| source.expression(returns)),
    };
    MethodFacts::new(binding(&decorators), signature, decorators)
}

fn decorator_facts(source: &SourceText<'_>, expression: &Expr) -> Decorator {
    let call = expression.as_call_expr();
    let called = call.and_then(|call| Some((source.dotted_name(&call.func)?, call)));
    let Some((name, call)) = called else {
        return Decorator {
            name: source.expression(expression),
            arguments: Vec::new(),
            has_unpack: false,
        };
    };
    let (mut arguments, has_unpack) = arguments(source, call, Scope::default());
    arguments.shrink_to_fit();
    Decorator {
        name,
        arguments,
        has_unpack,
    }
}

fn binding(decorators: &[Decorator]) -> Binding {
    let mut changes =
        decorators
            .iter()
            .filter_map(|decorator| match decorator.name.rsplit('.').next()? {
                "classmethod" => Some(Binding::Class),
                "staticmethod" => Some(Binding::Static),
                "property" | "cached_property" | "lazy_property" | "classproperty"
                | "lazy_classproperty" => Some(Binding::Property),
                _ => None,
            });
    changes.next_back().unwrap_or(Binding::Instance)
}

fn parameters(source: &SourceText<'_>, parameters: &ast::Parameters) -> Vec<Parameter> {
    let with_default = |kind| {
        move |parameter: &ast::ParameterWithDefault| Parameter {
            default: parameter
                .default
                .as_deref()
                .map(|default| evaluate(source, default, Scope::default())),
            ..plain_parameter(source, &parameter.parameter, kind)
        }
    };
    let variadic = |parameter: &Option<Box<ast::Parameter>>, kind| {
        parameter
            .as_deref()
            .map(|parameter| plain_parameter(source, parameter, kind))
    };
    let mut result = Vec::with_capacity(parameters.len());
    result.extend(
        parameters
            .posonlyargs
            .iter()
            .map(with_default(ParameterKind::PositionalOnly)),
    );
    result.extend(
        parameters
            .args
            .iter()
            .map(with_default(ParameterKind::PositionalOrKeyword)),
    );
    result.extend(variadic(&parameters.vararg, ParameterKind::VarPositional));
    result.extend(
        parameters
            .kwonlyargs
            .iter()
            .map(with_default(ParameterKind::KeywordOnly)),
    );
    result.extend(variadic(&parameters.kwarg, ParameterKind::VarKeyword));
    result
}

fn plain_parameter(
    source: &SourceText<'_>,
    parameter: &ast::Parameter,
    kind: ParameterKind,
) -> Parameter {
    Parameter {
        name: source.name(parameter.name.as_str()),
        kind,
        default: None,
        annotation: parameter
            .annotation
            .as_deref()
            .map(|text| source.expression(text)),
    }
}

/// Finds `cls.name = …` and `setattr(cls, name, …)` in methods.
struct OwnAssignments<'s, 't> {
    source: &'s SourceText<'t>,
    class_name: &'s str,
    names: Vec<(Name, Place)>,
    has_computed_names: bool,
}

impl OwnAssignments<'_, '_> {
    fn is_own_class(&self, expression: &Expr) -> bool {
        let text = self.source.slice(expression.range());
        matches!(text, "cls" | "type(self)" | "self.__class__") || text == self.class_name
    }
}

impl<'a> Visitor<'a> for OwnAssignments<'_, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        if let Stmt::Assign(assignment) = statement {
            for target in assignment
                .targets
                .iter()
                .filter_map(Expr::as_attribute_expr)
            {
                if self.is_own_class(&target.value) {
                    let name = mangled(self.source, self.class_name, target.attr.as_str());
                    let place = self.source.place(target.attr.range(), assignment.range());
                    self.names.push((name, place));
                }
            }
        }
        walk_stmt(self, statement);
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Expr::Call(call) = expression
            && self.source.dotted_name(&call.func).as_deref() == Some("setattr")
            && let [owner, name, ..] = &*call.arguments.args
            && self.is_own_class(owner)
        {
            match name.as_string_literal_expr() {
                Some(name) => {
                    let place = self.source.place(name.range(), call.range());
                    self.names
                        .push((self.source.name(name.value.to_str()), place));
                }
                None => self.has_computed_names = true,
            }
        }
        walk_expr(self, expression);
    }
}
