// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Goes through the code of a class and checks the names in it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;

use om_struct::{Lookup, MemberContent};
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{
    Comprehension, Decorator, ExceptHandler, Expr, ExprAttribute, ExprCall, ExprLambda,
    ExprSubscript, Parameters, Stmt, StmtClassDef, StmtFunctionDef, StmtTry,
};
use ruff_text_size::{Ranged, TextSize};

use super::Lines;
use super::arguments::Owner;
use super::bindings::{Bindings, Source, string, targets};
use super::kind::Kind;
use super::kinds::{Layer, Scope};
use super::names::FileNames;
use crate::check::signature::refusal;
use crate::check::{Check, Subject, may_have_more};
use crate::perspective::Optional;

pub(super) struct Walker<'c, 'a, 'v> {
    pub(super) check: &'c Check<'v>,
    /// `None` in the code outside of models.
    pub(super) subject: Option<Subject<'v>>,
    pub(super) lines: &'c Lines<'c>,
    pub(super) path: &'c Path,
    pub(super) scope: Scope<'c, 'a, 'v>,
    guarded: BTreeSet<&'a str>,
    guarded_in: BTreeSet<(&'a str, &'a str)>,
    /// What the method uses only when a module is installed.
    optional: Optional,
    /// How many `try` around the code catch a missing name.
    pub(super) catching: usize,
}

impl<'c, 'a, 'v> Walker<'c, 'a, 'v> {
    pub(super) fn new(
        check: &'c Check<'v>,
        subject: Option<Subject<'v>>,
        lines: &'c Lines<'c>,
        file: Rc<FileNames>,
        path: &'c Path,
    ) -> Self {
        Self {
            check,
            subject,
            lines,
            path,
            scope: Scope::new(check, file, subject),
            guarded: BTreeSet::new(),
            guarded_in: BTreeSet::new(),
            optional: Optional::default(),
            catching: 0,
        }
    }

    pub(super) fn class(&mut self, class: &'a StmtClassDef) {
        for statement in &class.body {
            match statement {
                Stmt::Assign(assign) => {
                    if let [Expr::Name(target)] = &*assign.targets {
                        self.class_attribute(&target.id, &assign.value);
                    }
                }
                Stmt::AnnAssign(assign) => {
                    if let (Expr::Name(target), Some(value)) = (&*assign.target, &assign.value) {
                        self.class_attribute(&target.id, value);
                    }
                }
                _ => {}
            }
            self.visit_stmt(statement);
        }
    }

    pub(super) fn report(&self, place: TextSize, text: String) {
        if self.catching == 0 {
            self.check.report(self.path, self.lines.line(place), text);
        }
    }

    /// Reports the problem under the name of the place where it is.
    fn report_in(&self, place: TextSize, what: &str, problem: Option<String>) {
        if let Some(problem) = problem {
            self.report(place, format!("{what}: {problem}"));
        }
    }

    /// Whether the method asks about the name, or about a module that adds it, before use.
    pub(super) fn is_asked(&self, name: &str) -> bool {
        self.guarded.contains(name) || self.check.seen.is_optional(&self.optional, name)
    }

    /// `_order`, `_rec_name` and the like name fields, `_inherits` the links.
    fn class_attribute(&self, name: &str, value: &'a Expr) {
        let Some(Subject { model, .. }) = self.subject else {
            return;
        };
        if let Expr::Call(call) = value {
            return self.domain_of_field(name, call);
        }
        let texts: Vec<_> = match (name, value) {
            ("_order", _) => string(value).into_iter().flat_map(ordered_fields).collect(),
            ("_rec_name" | "_parent_name" | "_active_name" | "_date_name" | "_fold_name", _) => {
                string(value).into_iter().collect()
            }
            ("_rec_names_search", Expr::List(list)) => {
                list.elts.iter().filter_map(string).collect()
            }
            ("_rec_names_search", Expr::Tuple(tuple)) => {
                tuple.elts.iter().filter_map(string).collect()
            }
            ("_inherits", Expr::Dict(links)) => {
                let links = links.items.iter();
                links.filter_map(|item| string(&item.value)).collect()
            }
            _ => return,
        };
        let owner = Owner {
            model,
            is_self: true,
        };
        for path in texts {
            self.report_in(value.start(), name, self.broken(owner, path));
        }
    }

    pub(super) fn function(&mut self, function: &'a StmtFunctionDef) {
        let is_method = self.scope.layers.is_empty();
        let first_kind = self.subject.filter(|_| is_method).and_then(|_| {
            let decorators = &function.decorator_list;
            if decorators.iter().any(|one| is_named(one, "classmethod")) {
                return self.scope.own_class();
            }
            let is_static = decorators.iter().any(|one| is_named(one, "staticmethod"));
            self.scope.own_records().filter(|_| !is_static)
        });
        let mut parameters = self.parameters(&function.parameters);
        let first = function.parameters.posonlyargs.first();
        if let Some(first) = first
            .or(function.parameters.args.first())
            .filter(|_| first_kind.is_some())
        {
            parameters.insert(first.name().as_str(), first_kind);
        }
        if self.subject.is_none()
            && let Some(env @ None) = parameters.get_mut("env")
        {
            *env = Some(Kind::Environment);
        }
        let bindings = Bindings::of(&function.body);
        if is_method {
            self.guarded.clone_from(&bindings.guarded);
            self.guarded_in.clone_from(&bindings.guarded_in);
            self.optional = self
                .check
                .seen
                .optional(&bindings.optional, &bindings.guarded);
        }
        self.scope.enter(&parameters, &bindings);
        self.visit_body(&function.body);
        self.scope.leave();
    }

    /// The parameters with what their annotations tell.
    fn parameters(&self, parameters: &'a Parameters) -> Layer<'a, 'v> {
        let mut layer = names_of(parameters);
        for parameter in parameters.iter_non_variadic_params() {
            let annotation = parameter.annotation();
            let kind = annotation.and_then(|annotation| self.scope.annotated(annotation));
            layer.insert(parameter.name().as_str(), kind);
        }
        layer
    }

    fn lambda(&mut self, lambda: &'a ExprLambda, first: Option<Kind<'v>>) {
        let parameters = lambda.parameters.as_deref();
        let mut layer = parameters.map_or_default(names_of);
        let named = parameters.and_then(|parameters| parameters.args.first());
        if let Some(named) = named {
            let is_of_field = self.scope.layers.is_empty() && named.name().as_str() == "self";
            let own = self.scope.own_records().filter(|_| is_of_field);
            layer.insert(named.name().as_str(), first.or(own));
        }
        self.scope.layers.push(layer);
        self.visit_expr(&lambda.body);
        self.scope.layers.pop();
    }

    fn comprehension(&mut self, parts: &[&'a Expr], generators: &'a [Comprehension]) {
        self.scope.layers.push(BTreeMap::new());
        for generator in generators {
            self.visit_expr(&generator.iter);
            let layer: Vec<_> = targets(&generator.target, Source::Item(&generator.iter))
                .into_iter()
                .map(|(name, binding)| (name, self.scope.bound(&binding)))
                .collect();
            if let Some(current) = self.scope.layers.last_mut() {
                current.extend(layer);
            }
            for condition in &generator.ifs {
                self.visit_expr(condition);
            }
        }
        for part in parts {
            self.visit_expr(part);
        }
        self.scope.layers.pop();
    }

    fn attribute(&self, attribute: &ExprAttribute) {
        let written = attribute.attr.as_str();
        let is_guarded = self.is_asked(written)
            || matches!(&*attribute.value, Expr::Name(variable)
                if self.guarded_in.contains(&(&*variable.id, written)));
        if is_guarded || is_of_python(written) {
            return;
        }
        let name = self.mangled(written);
        let place = attribute.attr.start();
        match self.scope.kind(&attribute.value) {
            Some(Kind::Records { model, is_self }) if !(Owner { model, is_self }).is_open() => {
                let problem = self.check.missing_member(&model, &name);
                let problem =
                    problem.filter(|_| !(is_self && self.check.seen.heirs_have(&model, &name)));
                self.report_in(place, &format!(".{written}"), problem);
            }
            Some(Kind::Class(model)) if name != "mro" && !may_have_more(&model) => {
                let problem = self.check.missing_member(&model, &name);
                let problem = problem.filter(|_| !self.check.seen.heirs_have(&model, &name));
                self.report_in(place, &format!(".{written}"), problem);
            }
            Some(Kind::Super) => self.attribute_of_super(place, written, &name),
            Some(Kind::AnyRecords) => {
                self.doubt_if(!self.is_of_base(&name), place, &attribute.value, written);
            }
            Some(Kind::Items(_) | Kind::Tuple(_) | Kind::Map(..)) => {
                self.doubt_if(true, place, &attribute.value, written);
            }
            Some(Kind::Records { model, .. } | Kind::Class(model)) => {
                let is_missing = name != "mro" && matches!(model.member(&name), Lookup::Absent);
                self.doubt_if(is_missing, place, &attribute.value, written);
            }
            None => self.doubt_if(
                self.is_doubtful(&attribute.value),
                place,
                &attribute.value,
                written,
            ),
            _ => {}
        }
    }

    /// Whether every model has the name.
    pub(super) fn is_of_base(&self, name: &str) -> bool {
        let base = self.check.seen.view.model("base").found();
        base.is_some_and(|base| base.member(name).found().is_some())
    }

    fn attribute_of_super(&self, place: TextSize, written: &str, name: &str) {
        let (Some(Subject { model, .. }), Some(reached)) = (self.subject, &self.scope.reached)
        else {
            return;
        };
        let mut reached = reached.iter();
        if may_have_more(&model) || reached.any(|class| class.get().member(name).is_some()) {
            return;
        }
        let problem = match model.member(name) {
            Lookup::Found(_) => {
                let adding = self.check.seen.adding_modules(&model, name);
                let hint = adding.map_or_else(String::new, |adding| adding.tail());
                Some(format!(
                    "nothing that it reaches from here has {written}{hint}"
                ))
            }
            Lookup::Absent => Some(self.check.no_member(&model, name)),
            Lookup::Unknown(_) => None,
        };
        self.report_in(place, &format!("super().{written}"), problem);
    }

    /// `__name` in a class is `_Class__name`.
    fn mangled(&self, name: &str) -> String {
        match self.subject {
            Some(Subject { class, .. }) if name.starts_with("__") && !name.ends_with("__") => {
                format!("_{}{name}", class.class_name().trim_start_matches('_'))
            }
            _ => name.to_owned(),
        }
    }

    /// Whether the expression may be records although their model is not evident.
    pub(super) fn is_doubtful(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Name(name) => self.scope.has_variable(&name.id),
            Expr::Attribute(attribute) => {
                let is_of_odoo = matches!(&*attribute.attr, "_fields" | "_cr" | "pool")
                    || matches!(self.scope.kind(&attribute.value), Some(Kind::Environment));
                !is_of_odoo && self.is_doubtful(&attribute.value)
            }
            Expr::Subscript(subscript) => self.is_doubtful(&subscript.value),
            Expr::Call(call) => match &*call.func {
                Expr::Attribute(method)
                    if matches!(self.scope.kind(&method.value), Some(Kind::Environment)) =>
                {
                    method.attr.as_str() == "ref"
                }
                Expr::Attribute(method) => self.is_doubtful(&method.value),
                _ => false,
            },
            _ => false,
        }
    }

    fn doubt_if(&self, is_doubtful: bool, place: TextSize, owner: &Expr, name: &str) {
        if is_doubtful && self.subject.is_some() && self.catching == 0 && !is_python_name(name) {
            let owner = self.lines.source(owner.range());
            let what = format!("{owner}.{name}");
            self.check
                .doubt(self.path, self.lines.line(place), what, name);
        }
    }

    fn subscript(&self, subscript: &ExprSubscript) {
        let Some(key) = string(&subscript.slice).filter(|key| !self.is_asked(key)) else {
            return;
        };
        let place = subscript.slice.start();
        match self.scope.kind(&subscript.value) {
            // Outside of models `env` may be something else, but names of models have dots.
            Some(Kind::Environment)
                if (self.subject.is_some() || key.contains('.'))
                    && self.scope.is_own_environment(&subscript.value) =>
            {
                let problem = self.check.missing_model(key);
                self.report_in(place, "env", problem);
            }
            Some(Kind::Records { model, is_self }) => {
                let problem = self.broken(Owner { model, is_self }, key);
                self.report_in(place, &format!("['{key}']"), problem);
            }
            _ => {}
        }
    }

    /// Names in the arguments of a call. The first argument gets back when it is a lambda whose
    /// parameter is a record.
    fn call(&self, call: &'a ExprCall) -> Option<(&'a ExprLambda, Kind<'v>)> {
        let Expr::Attribute(method) = &*call.func else {
            return None;
        };
        let Some(owner) = self.scope.kind(&method.value) else {
            self.doubtful_arguments(call, method);
            return None;
        };
        let name = method.attr.as_str();
        let first = call.arguments.args.first();
        let first = first.or_else(|| Some(&call.arguments.keywords.first()?.value));
        let takes_records = matches!(name, "filtered" | "mapped" | "sorted" | "grouped");
        let lambda = first
            .filter(|_| takes_records)
            .and_then(Expr::as_lambda_expr);
        let (model, is_self) = match owner {
            Kind::Records { model, is_self } => (model, is_self),
            Kind::Super => {
                self.call_of_super(call, name);
                (self.subject?.model, true)
            }
            Kind::AnyRecords => {
                self.doubtful_arguments(call, method);
                return Some((lambda?, Kind::AnyRecords));
            }
            _ => return None,
        };
        if let Some(lambda) = lambda {
            return Some((lambda, Kind::Records { model, is_self }));
        }
        self.arguments(Owner { model, is_self }, name, call);
        None
    }

    /// Whether the next method takes the arguments of `super().method(...)`.
    fn call_of_super(&self, call: &ExprCall, name: &str) {
        let arguments = &call.arguments;
        let names = arguments
            .keywords
            .iter()
            .map(|keyword| keyword.arg.as_ref());
        let names: Option<Vec<_>> = names.map(|name| Some(name?.as_str())).collect();
        let (Some(names), Some(reached)) = (names, &self.scope.reached) else {
            return;
        };
        if arguments.args.iter().any(Expr::is_starred_expr) || is_of_python(name) {
            return;
        }
        let mangled = self.mangled(name);
        let mut next = reached
            .iter()
            .filter_map(|class| class.get().member(&mangled));
        if let Some(next) = next.next()
            && let MemberContent::Method(method) = next.content()
            && let Some(problem) = refusal(method, arguments.args.len(), &names)
        {
            let written = next.extent().map(|extent| self.check.seen.lines(&extent));
            let text = format!(
                "super().{name}(): {name}{} in {} {problem}",
                method.signature(),
                written.unwrap_or_default()
            );
            self.report(call.func.end(), text);
        }
    }

    fn attempt(&mut self, attempt: &'a StmtTry) {
        let catches = attempt.handlers.iter().any(catches_missing_name);
        self.catching += usize::from(catches);
        self.visit_body(&attempt.body);
        self.catching -= usize::from(catches);
        for handler in &attempt.handlers {
            self.visit_except_handler(handler);
        }
        self.visit_body(&attempt.orelse);
        self.visit_body(&attempt.finalbody);
    }
}

impl<'a> Visitor<'a> for Walker<'_, 'a, '_> {
    fn visit_stmt(&mut self, statement: &'a Stmt) {
        match statement {
            Stmt::FunctionDef(function) => self.function(function),
            Stmt::ClassDef(_) => {}
            Stmt::Try(attempt) => self.attempt(attempt),
            _ => walk_stmt(self, statement),
        }
    }

    fn visit_expr(&mut self, expression: &'a Expr) {
        match expression {
            Expr::Lambda(lambda) => return self.lambda(lambda, None),
            Expr::ListComp(list) => return self.comprehension(&[&list.elt], &list.generators),
            Expr::SetComp(set) => return self.comprehension(&[&set.elt], &set.generators),
            Expr::Generator(items) => return self.comprehension(&[&items.elt], &items.generators),
            Expr::DictComp(dict) => {
                let key = dict.key.as_deref();
                let parts: Vec<_> = key.into_iter().chain([&*dict.value]).collect();
                return self.comprehension(&parts, &dict.generators);
            }
            Expr::Call(call) => {
                if let Some((lambda, records)) = self.call(call) {
                    self.visit_expr(&call.func);
                    self.lambda(lambda, Some(records));
                    let named = call.arguments.keywords.iter().map(|keyword| &keyword.value);
                    let others = call.arguments.args.iter().chain(named);
                    others
                        .filter(|other| other.range() != lambda.range())
                        .for_each(|argument| self.visit_expr(argument));
                    return;
                }
            }
            Expr::Attribute(attribute) => self.attribute(attribute),
            Expr::Subscript(subscript) => self.subscript(subscript),
            _ => {}
        }
        walk_expr(self, expression);
    }
}

#[derive(Default)]
struct Names<'a>(Vec<&'a str>);

impl<'a> Visitor<'a> for Names<'a> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        if let Expr::Name(name) = expression {
            self.0.push(&name.id);
        }
        walk_expr(self, expression);
    }
}

fn names_of<'v>(parameters: &Parameters) -> Layer<'_, 'v> {
    let names = parameters
        .iter()
        .map(|parameter| (parameter.name().as_str(), None));
    names.collect()
}

fn is_named(decorator: &Decorator, name: &str) -> bool {
    let written = decorator.expression.as_name_expr();
    written.is_some_and(|written| written.id == name)
}

fn catches_missing_name(handler: &ExceptHandler) -> bool {
    let ExceptHandler::ExceptHandler(handler) = handler;
    let mut names = Names::default();
    match handler.type_.as_deref() {
        Some(caught) => names.visit_expr(caught),
        None => return true,
    }
    names
        .0
        .iter()
        .any(|name| matches!(*name, "AttributeError" | "KeyError"))
}

/// The fields of `_order`: `date desc, "sequence", partner_id.name`.
pub(super) fn ordered_fields(order: &str) -> impl Iterator<Item = &str> {
    order.split(',').filter_map(|part| {
        let name = part.split_whitespace().next()?.trim_matches('"');
        let name = name.split(['.', ':']).next()?;
        let is_name = name
            .chars()
            .all(|letter| letter.is_alphanumeric() || letter == '_');
        (is_name && !name.is_empty()).then_some(name)
    })
}

/// Names of every Python object, and those that a recordset keeps outside of its classes.
pub(super) fn is_of_python(name: &str) -> bool {
    let is_special = name.starts_with("__") && name.ends_with("__");
    is_special || matches!(name, "env" | "pool" | "_ids" | "_prefetch_ids" | "_fields")
}

/// Names of strings, dates, files, documents and the like, which are not records.
fn is_python_name(name: &str) -> bool {
    static NAMES: LazyLock<BTreeSet<&str>> =
        LazyLock::new(|| include_str!("python_names.txt").lines().collect());
    NAMES.contains(name)
}
