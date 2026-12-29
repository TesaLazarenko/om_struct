// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Goes through the code of a class and checks the names in it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use om_struct::{Definition, Lookup, MemberContent, ModelRef};
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{
    Comprehension, Decorator, ExceptHandler, Expr, ExprAttribute, ExprCall, ExprLambda,
    ExprSubscript, Parameters, Stmt, StmtClassDef, StmtFunctionDef, StmtTry,
};
use ruff_text_size::{Ranged, TextSize};

use super::Lines;
use super::bindings::{Bindings, string};
use super::kinds::{Kind, Layer, Scope};
use crate::check::signature::refusal;
use crate::check::{Check, Subject, may_have_more};
use crate::perspective::Optional;

pub(super) struct Walker<'c, 'a, 'v> {
    check: &'c Check<'v>,
    subject: Subject<'v>,
    lines: &'c Lines<'c>,
    path: &'c Path,
    scope: Scope<'a, 'v>,
    /// The classes that `super()` reaches; `None` when their order is not known.
    reached: Option<Vec<Definition>>,
    guarded: BTreeSet<&'a str>,
    guarded_in: BTreeSet<(&'a str, &'a str)>,
    /// What the method uses only when a module is installed.
    optional: Optional,
    /// How many `try` around the code catch a missing name.
    catching: usize,
}

impl<'c, 'a, 'v> Walker<'c, 'a, 'v> {
    pub(super) fn new(
        check: &'c Check<'v>,
        subject: Subject<'v>,
        lines: &'c Lines<'c>,
        path: &'c Path,
    ) -> Self {
        let order = subject.model.linearization_after(&subject.class);
        let order = order.filter(|order| !order.has_conflict && subject.model.gaps().is_empty());
        Self {
            check,
            subject,
            lines,
            path,
            scope: Scope::new(&check.seen.view, subject),
            reached: order.map(|order| order.classes.into_iter().skip(1).collect()),
            guarded: BTreeSet::new(),
            guarded_in: BTreeSet::new(),
            optional: Optional::default(),
            catching: 0,
        }
    }

    pub(super) fn class(&mut self, class: &'a StmtClassDef) {
        for statement in &class.body {
            if let Stmt::Assign(assign) = statement
                && let [Expr::Name(target)] = &*assign.targets
            {
                self.class_attribute(&target.id, &assign.value);
            }
            self.visit_stmt(statement);
        }
    }

    fn report(&self, place: TextSize, text: String) {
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

    fn is_optional(&self, name: &str) -> bool {
        self.check.seen.is_optional(&self.optional, name)
    }

    /// Whether names of the model are worth checking.
    fn is_open(model: &ModelRef<'_>, is_self: bool) -> bool {
        is_self && may_have_more(model)
    }

    /// `_order`, `_rec_name` and `_rec_names_search` name fields, `_inherits` the links.
    fn class_attribute(&self, name: &str, value: &'a Expr) {
        let model = self.subject.model;
        if may_have_more(&model) {
            return;
        }
        let place = value.start();
        match (name, value) {
            ("_rec_name", _) => {
                let problem = string(value).and_then(|field| self.check.broken_path(model, field));
                self.report_in(place, name, problem);
            }
            ("_order", _) => {
                for field in string(value).into_iter().flat_map(ordered_fields) {
                    self.report_in(place, name, self.check.missing_field(&model, field));
                }
            }
            ("_rec_names_search", Expr::List(list)) => {
                for path in list.elts.iter().filter_map(string) {
                    self.report_in(place, name, self.check.broken_path(model, path));
                }
            }
            ("_inherits", Expr::Dict(links)) => {
                for link in links.items.iter().filter_map(|item| string(&item.value)) {
                    self.report_in(place, name, self.check.missing_field(&model, link));
                }
            }
            _ => {}
        }
    }

    fn function(&mut self, function: &'a StmtFunctionDef) {
        let is_method = self.scope.layers.is_empty();
        let is_bound = is_method && !function.decorator_list.iter().any(is_unbound);
        let mut parameters = names_of(&function.parameters);
        let first = function.parameters.posonlyargs.first();
        if let Some(first) = first
            .or(function.parameters.args.first())
            .filter(|_| is_bound)
        {
            parameters.insert(first.name().as_str(), Some(self.scope.own_records()));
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
        self.scope.layers.pop();
    }

    fn lambda(&mut self, lambda: &'a ExprLambda, first: Option<Kind<'v>>) {
        let parameters = lambda.parameters.as_deref();
        let mut layer = parameters.map_or_default(names_of);
        let named = parameters.and_then(|parameters| parameters.args.first());
        if let Some(named) = named {
            let is_of_field = self.scope.layers.is_empty() && named.name().as_str() == "self";
            let own = is_of_field.then(|| self.scope.own_records());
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
            let item = self.scope.item(&generator.iter);
            let mut layer = Layer::new();
            match &generator.target {
                Expr::Name(name) => {
                    layer.insert(name.id.as_str(), item);
                }
                target => {
                    let mut names = Names::default();
                    names.visit_expr(target);
                    layer.extend(names.0.into_iter().map(|name| (name, None)));
                }
            }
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
        let is_guarded = self.guarded.contains(written)
            || matches!(&*attribute.value, Expr::Name(variable)
                if self.guarded_in.contains(&(&*variable.id, written)));
        if is_guarded || is_of_python(written) || self.is_optional(written) {
            return;
        }
        let name = mangled(written, self.subject.class.class_name());
        let place = attribute.attr.start();
        match self.scope.kind(&attribute.value) {
            Some(Kind::Records { model, is_self }) if !Self::is_open(&model, is_self) => {
                let problem = self.check.missing_member(&model, &name);
                self.report_in(place, &format!(".{written}"), problem);
            }
            Some(Kind::Super) if !may_have_more(&self.subject.model) => {
                let Some(reached) = &self.reached else {
                    return;
                };
                if reached
                    .iter()
                    .any(|class| class.get().member(&name).is_some())
                {
                    return;
                }
                let model = self.subject.model;
                let problem = match model.member(&name) {
                    Lookup::Found(_) => {
                        let adding = self.check.seen.adding_modules(&model, &name);
                        let hint = adding.map_or_else(String::new, |adding| adding.tail());
                        Some(format!(
                            "nothing that it reaches from here has {written}{hint}"
                        ))
                    }
                    Lookup::Absent => Some(self.check.no_member(&model, &name)),
                    Lookup::Unknown(_) => None,
                };
                self.report_in(place, &format!("super().{written}"), problem);
            }
            Some(Kind::Records { model, .. }) => {
                let is_missing = matches!(model.member(&name), Lookup::Absent);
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

    /// Whether the expression may be records although their model is not evident.
    fn is_doubtful(&self, expression: &Expr) -> bool {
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
        if is_doubtful && self.catching == 0 && !is_python_name(name) {
            let owner = self.lines.source(owner.range());
            let what = format!("{owner}.{name}");
            self.check
                .doubt(self.path, self.lines.line(place), what, name);
        }
    }

    /// Names of fields in the arguments of a call whose records are not evident.
    fn doubtful_arguments(&self, call: &ExprCall, method: &ExprAttribute) {
        let name = method.attr.as_str();
        let Some(first) = call.arguments.args.first() else {
            return;
        };
        if self.catching > 0 || !self.is_doubtful(&method.value) {
            return;
        }
        let paths = match name {
            "filtered" | "mapped" | "grouped" => vec![first],
            "create" | "write" => keys_of(first).collect(),
            _ => return,
        };
        for (path, text) in paths
            .into_iter()
            .filter_map(|path| Some((path, string(path)?)))
        {
            let owner = self.lines.source(method.value.range());
            let what = format!("{owner}.{name}('{text}')");
            let line = self.lines.line(path.start());
            for part in text.split('.').filter(|part| !part.is_empty()) {
                if !self.guarded.contains(part) {
                    self.check.doubt(self.path, line, what.clone(), part);
                }
            }
        }
    }

    fn subscript(&self, subscript: &ExprSubscript) {
        let Some(key) = string(&subscript.slice).filter(|key| !self.guarded.contains(key)) else {
            return;
        };
        if self.is_optional(key) {
            return;
        }
        let place = subscript.slice.start();
        match self.scope.kind(&subscript.value) {
            Some(Kind::Environment) => {
                let problem = self.check.missing_model(key);
                self.report_in(place, "env", problem);
            }
            Some(Kind::Records { model, is_self }) if !Self::is_open(&model, is_self) => {
                self.report_in(
                    place,
                    &format!("['{key}']"),
                    self.check.missing_field(&model, key),
                );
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
        let (model, is_self) = match owner {
            Kind::Records { model, is_self } => (model, is_self),
            Kind::Super => {
                self.call_of_super(call, name);
                (self.subject.model, true)
            }
            Kind::Environment => return None,
        };
        let first = call.arguments.args.first()?;
        let takes_records = matches!(name, "filtered" | "mapped" | "sorted" | "grouped");
        if let (Expr::Lambda(lambda), true) = (first, takes_records) {
            return Some((lambda, Kind::Records { model, is_self }));
        }
        if Self::is_open(&model, is_self) {
            return None;
        }
        match name {
            "filtered" | "mapped" | "grouped" => self.path_argument(model, name, first),
            "search" | "search_count" | "search_fetch" | "filtered_domain" => {
                self.domain(model, name, first);
            }
            "create" | "write" | "new" | "copy" | "update" => self.values(model, name, first),
            _ => {}
        }
        None
    }

    fn path_argument(&self, model: ModelRef<'v>, method: &str, path: &Expr) {
        if let Some(text) = string(path).filter(|path| !path.is_empty()) {
            let problem = self.check.broken_path(model, text);
            self.report_in(path.start(), &format!("{method}('{text}')"), problem);
        }
    }

    fn domain(&self, model: ModelRef<'v>, method: &str, domain: &Expr) {
        let terms = domain.as_list_expr().map_or(&[][..], |list| &list.elts);
        for term in terms {
            let parts = match term {
                Expr::Tuple(term) => &term.elts,
                Expr::List(term) => &term.elts,
                _ => continue,
            };
            if let [left, _, _] = &parts[..]
                && let Some(path) = string(left).filter(|path| !self.guarded.contains(path))
            {
                let problem = self.check.broken_path(model, path);
                self.report_in(left.start(), &format!("{method}('{path}')"), problem);
            }
        }
    }

    fn values(&self, model: ModelRef<'v>, method: &str, values: &Expr) {
        for key in keys_of(values) {
            if let Some(name) = string(key).filter(|name| !self.guarded.contains(name)) {
                let problem = self.check.missing_field(&model, name);
                self.report_in(key.start(), &format!("{method}('{name}')"), problem);
            }
        }
    }

    /// Whether the next method takes the arguments of `super().method(...)`.
    fn call_of_super(&self, call: &ExprCall, name: &str) {
        let arguments = &call.arguments;
        let names = arguments
            .keywords
            .iter()
            .map(|keyword| keyword.arg.as_ref());
        let names: Option<Vec<_>> = names.map(|name| Some(name?.as_str())).collect();
        let (Some(names), Some(reached)) = (names, &self.reached) else {
            return;
        };
        if arguments.args.iter().any(Expr::is_starred_expr) || is_of_python(name) {
            return;
        }
        let mangled = mangled(name, self.subject.class.class_name());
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
                    let others = call.arguments.args.iter().skip(1);
                    let named = call.arguments.keywords.iter().map(|keyword| &keyword.value);
                    others
                        .chain(named)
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

/// The keys of the dictionaries that `create` and `write` take.
fn keys_of(values: &Expr) -> impl Iterator<Item = &Expr> {
    let items = match values {
        Expr::List(list) => &list.elts[..],
        Expr::ListComp(list) => std::slice::from_ref(&*list.elt),
        one => std::slice::from_ref(one),
    };
    items
        .iter()
        .filter_map(Expr::as_dict_expr)
        .flat_map(|dict| dict.items.iter().filter_map(|item| item.key.as_ref()))
}

fn is_unbound(decorator: &Decorator) -> bool {
    let name = decorator.expression.as_name_expr();
    name.is_some_and(|name| matches!(name.id.as_str(), "staticmethod" | "classmethod"))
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
fn ordered_fields(order: &str) -> impl Iterator<Item = &str> {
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
fn is_of_python(name: &str) -> bool {
    let is_special = name.starts_with("__") && name.ends_with("__");
    is_special || matches!(name, "env" | "pool" | "_ids" | "_prefetch_ids" | "_fields")
}

/// Names of strings, dates, files, documents and the like, which are not records.
fn is_python_name(name: &str) -> bool {
    static NAMES: LazyLock<BTreeSet<&str>> =
        LazyLock::new(|| include_str!("python_names.txt").lines().collect());
    NAMES.contains(name)
}

/// `__name` in a class is `_Class__name`.
fn mangled(name: &str, class: &str) -> String {
    if name.starts_with("__") && !name.ends_with("__") {
        format!("_{}{name}", class.trim_start_matches('_'))
    } else {
        name.to_owned()
    }
}
