// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Class bodies.

use std::slice;
use std::sync::Arc;

use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{self as ast, Expr, Stmt, StmtClassDef, StmtFunctionDef, StmtTry};
use ruff_text_size::{Ranged, TextRange};
use rustc_hash::FxHashMap;

use super::bindings::Bindings;
use super::evaluate::{Scope, Source, call_facts, dotted_name, evaluate};
use super::facts::{ClassFacts, WrittenContent, WrittenMember};
use super::names::{Names, assigned, branches, items};
use crate::member::{Binding, Decorator, MethodFacts, Parameter, ParameterKind, Signature};
use crate::text::{Name, Place};
use crate::value::Value;

/// Attributes that decide which model a class builds, and defaults of field classes.
const KEPT_ATTRIBUTES: [&str; 14] = [
    "_name",
    "_inherit",
    "_inherits",
    "_abstract",
    "_transient",
    "_auto",
    "_log_access",
    "_register",
    "type",
    "store",
    "readonly",
    "required",
    "copy",
    "company_dependent",
];

pub(super) fn class_facts(
    source: &Source<'_>,
    class: &StmtClassDef,
    module_names: &FxHashMap<Name, Value>,
    bindings: &Bindings<'_>,
) -> ClassFacts {
    let mut body = ClassBody {
        source,
        class_name: class.name.as_str(),
        names: Names::new(bindings, Some(module_names)),
        is_certain: true,
        members: Vec::new(),
        has_runtime_members: !class.decorator_list.is_empty(),
    };
    body.collect(&class.body);
    body.collect_from_methods(class);
    let bases = class.arguments.iter().flat_map(|arguments| &arguments.args);
    let mut names = body.names.into_values();
    let attributes = KEPT_ATTRIBUTES
        .into_iter()
        .filter_map(|name| names.remove_entry(name))
        .collect();
    ClassFacts {
        name: class.name.as_str().into(),
        place: source.place(class.name.range(), class.range()),
        bases: bases.map(|base| base_name(source, base)).collect(),
        attributes: Arc::new(attributes),
        members: body.members,
        has_runtime_members: body.has_runtime_members,
    }
}

/// The dotted name of a base; `Field[int]` is `Field`.
fn base_name(source: &Source<'_>, base: &Expr) -> Name {
    let generic = base
        .as_subscript_expr()
        .map_or(base, |subscript| &subscript.value);
    dotted_name(generic).unwrap_or_else(|| source.expression(base))
}

/// `__name` becomes `_Class__name`, as Python does inside a class.
fn mangled(class_name: &str, name: &str) -> Name {
    let owner = class_name.trim_start_matches('_');
    if name.starts_with("__") && !name.ends_with("__") && !owner.is_empty() {
        format!("_{owner}{name}").into()
    } else {
        name.into()
    }
}

struct ClassBody<'s, 't> {
    source: &'s Source<'t>,
    class_name: &'s str,
    names: Names<'s>,
    /// False in a branch that may not run.
    is_certain: bool,
    members: Vec<WrittenMember>,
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
                    self.names.add(self.source, assignment, self.is_certain);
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
                    self.names.forget_set_by(statement);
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
        self.members.push(WrittenMember {
            name: mangled(self.class_name, name),
            place,
            content,
        });
    }

    /// `statement` is the range of the whole assignment.
    fn assign(&mut self, targets: &[Expr], value: Option<&Expr>, statement: TextRange) {
        for target in targets.iter().filter(|target| target.is_subscript_expr()) {
            self.note_namespace(target.range());
        }
        let pairs = targets.iter().flat_map(|target| assigned(target, value));
        let pairs = pairs.map(|(target, value)| (target, value.map(|value| self.read(value))));
        for (target, value) in pairs.collect::<Vec<_>>() {
            let name = target.id.as_str();
            let place = self.source.place(target.range(), statement);
            let Some((value, known, content)) = value else {
                self.names.forget(name);
                self.push(name, place, WrittenContent::Computed);
                continue;
            };
            self.names.set(name, known, self.is_certain);
            self.push(name, place, content);
            if name == "__slots__" {
                self.slots(value, statement);
            }
        }
    }

    fn read<'e>(&self, value: &'e Expr) -> (&'e Expr, Value, WrittenContent) {
        let known = evaluate(self.source, value, self.names.scope());
        let content = content_of(self.source, value, &known, self.names.scope());
        (value, known, content)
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
        self.names.forget(name);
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
            if self.members.iter().all(|member| member.name != name) {
                self.members.push(WrittenMember {
                    name,
                    place,
                    content: WrittenContent::Computed,
                });
            }
        }
    }
}

/// What an assigned expression makes of a member; `known` is its value.
pub(super) fn content_of(
    source: &Source<'_>,
    value: &Expr,
    known: &Value,
    scope: Scope<'_>,
) -> WrittenContent {
    let call = value
        .as_call_expr()
        .and_then(|call| call_facts(source, call, scope));
    match (call, known) {
        (Some(call), _) => WrittenContent::Call(call),
        (None, Value::Computed(_)) => WrittenContent::Computed,
        (None, _) => WrittenContent::Attribute,
    }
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

fn method_facts(source: &Source<'_>, function: &StmtFunctionDef) -> MethodFacts {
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

fn decorator_facts(source: &Source<'_>, expression: &Expr) -> Decorator {
    let call = expression.as_call_expr();
    match call.and_then(|call| call_facts(source, call, Scope::default())) {
        Some(call) => Decorator {
            name: call.callee,
            arguments: call.arguments,
            has_unpack: call.has_unpack,
        },
        None => Decorator {
            name: source.expression(expression),
            arguments: Vec::new(),
            has_unpack: false,
        },
    }
}

fn binding(decorators: &[Decorator]) -> Binding {
    let mut bindings =
        decorators
            .iter()
            .filter_map(|decorator| match decorator.name.rsplit('.').next()? {
                "classmethod" => Some(Binding::Class),
                "staticmethod" => Some(Binding::Static),
                "property" | "cached_property" | "lazy_property" | "classproperty"
                | "lazy_classproperty" => Some(Binding::Property),
                _ => None,
            });
    bindings.next_back().unwrap_or(Binding::Instance)
}

fn parameters(source: &Source<'_>, parameters: &ast::Parameters) -> Vec<Parameter> {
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
    source: &Source<'_>,
    parameter: &ast::Parameter,
    kind: ParameterKind,
) -> Parameter {
    Parameter {
        name: parameter.name.as_str().into(),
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
    source: &'s Source<'t>,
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
                    let name = mangled(self.class_name, target.attr.as_str());
                    let place = self.source.place(target.attr.range(), assignment.range());
                    self.names.push((name, place));
                }
            }
        }
        walk_stmt(self, statement);
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Expr::Call(call) = expression
            && dotted_name(&call.func).as_deref() == Some("setattr")
            && let [owner, name, ..] = &*call.arguments.args
            && self.is_own_class(owner)
        {
            match name.as_string_literal_expr() {
                Some(name) => {
                    let place = self.source.place(name.range(), call.range());
                    self.names.push((name.value.to_str().into(), place));
                }
                None => self.has_computed_names = true,
            }
        }
        walk_expr(self, expression);
    }
}
