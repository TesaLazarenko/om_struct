// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What an expression evidently is: a recordset of a known model, `env` or `super()`.

use std::collections::{BTreeMap, BTreeSet};

use om_struct::{Lookup, ModelRef, View};
use ruff_python_ast::{Expr, ExprCall, Operator};

use super::bindings::{Binding, Bindings, string};
use crate::check::Subject;
use crate::path::{Walk, comodel, walk};

#[derive(Clone, Copy)]
pub(super) enum Kind<'v> {
    /// A recordset. `is_self` tells that its real model may be an heir of this one.
    Records {
        model: ModelRef<'v>,
        is_self: bool,
    },
    Environment,
    Super,
}

/// The variables of a function, a lambda or a comprehension. `None` is for those whose model is
/// not evident.
pub(super) type Layer<'a, 'v> = BTreeMap<&'a str, Option<Kind<'v>>>;

/// The variables around an expression.
pub(super) struct Scope<'a, 'v> {
    view: &'v View,
    subject: Option<Subject<'v>>,
    pub(super) layers: Vec<Layer<'a, 'v>>,
    imported: BTreeSet<&'a str>,
}

impl Kind<'_> {
    /// The kind of a variable that is either of the two; `None` when they differ.
    fn joined(self, other: Self) -> Option<Self> {
        match (self, other) {
            (
                Self::Records { model, is_self },
                Self::Records {
                    model: other,
                    is_self: is_also_self,
                },
            ) => (model.name() == other.name()).then_some(Self::Records {
                model,
                is_self: is_self || is_also_self,
            }),
            (Self::Environment, Self::Environment) => Some(Self::Environment),
            _ => None,
        }
    }
}

impl<'a, 'v> Scope<'a, 'v> {
    pub(super) fn new(view: &'v View, subject: Option<Subject<'v>>) -> Self {
        Self {
            view,
            subject,
            layers: Vec::new(),
            imported: BTreeSet::new(),
        }
    }

    pub(super) fn own_records(&self) -> Option<Kind<'v>> {
        let model = self.subject?.model;
        Some(Kind::Records {
            model,
            is_self: true,
        })
    }

    /// Adds the variables of a function. A variable has a model only when all its assignments
    /// give the same one.
    pub(super) fn enter(&mut self, parameters: &Layer<'a, 'v>, bindings: &Bindings<'a>) {
        let mut names: BTreeMap<&'a str, Vec<Binding<'a>>> = BTreeMap::new();
        for (name, binding) in &bindings.found {
            names.entry(name).or_default().push(*binding);
        }
        self.imported.extend(&bindings.imported);
        let mut layer = parameters.clone();
        layer.extend(
            names
                .keys()
                .filter(|name| !parameters.contains_key(*name))
                .map(|name| (*name, None)),
        );
        self.layers.push(layer);
        // At first unknown values are passed over, so that `x = x | y` does not hide the model.
        while self.refine(&names, parameters, false) {}
        while self.refine(&names, parameters, true) {}
    }

    /// Computes the variables again; true when something became known (or unknown, when strict).
    fn refine(
        &mut self,
        names: &BTreeMap<&'a str, Vec<Binding<'a>>>,
        parameters: &Layer<'a, 'v>,
        is_strict: bool,
    ) -> bool {
        let mut has_changed = false;
        for (name, bindings) in names {
            let current = self.variable(name);
            if current.is_some() != is_strict {
                continue;
            }
            let given = parameters.get(name).map(|kind| (*kind).ok_or(()));
            let assigned = bindings
                .iter()
                .map(|binding| self.bound(*binding).ok_or(()));
            let kinds: Vec<_> = given.into_iter().chain(assigned).collect();
            if is_strict && kinds.iter().any(Result::is_err) {
                self.set(name, None);
                has_changed = true;
                continue;
            }
            let mut known = kinds.into_iter().flatten();
            let first = known.next();
            let joined = known.fold(first, |joined, kind| joined?.joined(kind));
            if joined.is_some() != is_strict {
                self.set(name, joined);
                has_changed = true;
            }
        }
        has_changed
    }

    fn set(&mut self, name: &'a str, kind: Option<Kind<'v>>) {
        if let Some(layer) = self.layers.last_mut() {
            layer.insert(name, kind);
        }
    }

    fn bound(&self, binding: Binding<'a>) -> Option<Kind<'v>> {
        match binding {
            Binding::Value(value) => self.kind(value),
            Binding::Item(items) => self.item(items),
            Binding::Opaque => None,
        }
    }

    /// Whether the name is a variable of the function and not something imported.
    pub(super) fn has_variable(&self, name: &str) -> bool {
        !self.imported.contains(name) && self.layers.iter().any(|layer| layer.contains_key(name))
    }

    fn variable(&self, name: &str) -> Option<Kind<'v>> {
        let mut layers = self.layers.iter().rev();
        *layers.find_map(|layer| layer.get(name))?
    }

    /// What a loop over the expression gives.
    pub(super) fn item(&self, items: &Expr) -> Option<Kind<'v>> {
        self.kind(items)
            .filter(|kind| matches!(kind, Kind::Records { .. }))
    }

    pub(super) fn kind(&self, expression: &Expr) -> Option<Kind<'v>> {
        match expression {
            Expr::Name(name) => self.variable(&name.id),
            Expr::Attribute(attribute) => match self.kind(&attribute.value) {
                Some(owner) => self.attribute(owner, &attribute.attr),
                None => (attribute.attr.as_str() == "env").then_some(Kind::Environment),
            },
            Expr::Subscript(subscript) => {
                let key = string(&subscript.slice);
                match (self.kind(&subscript.value)?, key) {
                    (Kind::Environment, Some(model)) => self.model(model),
                    (records @ Kind::Records { .. }, None) if is_position(&subscript.slice) => {
                        Some(records)
                    }
                    (Kind::Records { model, .. }, Some(field)) => self.related(model, field),
                    _ => None,
                }
            }
            Expr::Call(call) => self.call(call),
            Expr::Named(named) => self.kind(&named.value),
            Expr::BinOp(operation) => {
                let is_union = matches!(
                    operation.op,
                    Operator::BitOr | Operator::BitAnd | Operator::Add | Operator::Sub
                );
                let left = self.kind(&operation.left).filter(|_| is_union)?;
                left.joined(self.kind(&operation.right)?)
            }
            Expr::BoolOp(operation) => {
                let mut kinds = operation.values.iter().map(|value| self.kind(value));
                let first = kinds.next()?;
                kinds.fold(first, |joined, kind| joined?.joined(kind?))
            }
            Expr::If(choice) => self.kind(&choice.body)?.joined(self.kind(&choice.orelse)?),
            _ => None,
        }
    }

    /// Whether `env` is surely of this Odoo. The owner of another one may be a connection to a
    /// server, which has its own models.
    pub(super) fn is_own_environment(&self, environment: &Expr) -> bool {
        let Expr::Attribute(attribute) = environment else {
            return true;
        };
        let owner = attribute.value.as_name_expr();
        owner.is_some_and(|owner| matches!(&*owner.id, "self" | "cls" | "request"))
            || self.kind(&attribute.value).is_some()
    }

    fn model(&self, name: &str) -> Option<Kind<'v>> {
        let model = self.view.model(name).found()?;
        Some(Kind::Records {
            model,
            is_self: false,
        })
    }

    /// The records at the end of a path of fields.
    pub(super) fn related(&self, model: ModelRef<'v>, path: &str) -> Option<Kind<'v>> {
        let Walk::Field(steps) = walk(self.view, model, path) else {
            return None;
        };
        let model = comodel(self.view, steps.last()?)?;
        Some(Kind::Records {
            model,
            is_self: false,
        })
    }

    fn attribute(&self, kind: Kind<'v>, name: &str) -> Option<Kind<'v>> {
        match (kind, name) {
            (Kind::Environment, "user") => self.model("res.users"),
            (Kind::Environment, "company" | "companies") => self.model("res.company"),
            (Kind::Records { .. }, "env") => Some(Kind::Environment),
            (Kind::Records { .. }, "_origin") => Some(kind),
            (Kind::Records { model, .. }, _) => match model.field(name) {
                Lookup::Found(_) => self.related(model, name),
                _ => None,
            },
            _ => None,
        }
    }

    fn call(&self, call: &ExprCall) -> Option<Kind<'v>> {
        let arguments = &call.arguments;
        let method = match &*call.func {
            Expr::Name(name) if name.id == "super" => {
                let is_own = match arguments.args.first() {
                    None => true,
                    Some(Expr::Name(class)) => {
                        let own = self.subject.map(|subject| subject.class.class_name());
                        own.is_some_and(|own| class.id == *own)
                    }
                    Some(_) => false,
                };
                return is_own.then_some(Kind::Super);
            }
            Expr::Attribute(method) => method,
            _ => return None,
        };
        let owner = self.kind(&method.value)?;
        match (owner, &*method.attr) {
            (Kind::Super, name) if gives_same_model(name) => self.own_records(),
            (Kind::Records { .. }, name) if gives_same_model(name) => Some(owner),
            (Kind::Records { model, .. }, "mapped") => {
                self.related(model, string(arguments.args.first()?)?)
            }
            (Kind::Records { .. }, "env") => Some(Kind::Environment),
            _ => None,
        }
    }
}

/// Whether `records[key]` gives records of the same model; a variable may hold the name of a field.
fn is_position(key: &Expr) -> bool {
    match key {
        Expr::Slice(_) | Expr::NumberLiteral(_) => true,
        Expr::UnaryOp(operation) => is_position(&operation.operand),
        _ => false,
    }
}

fn gives_same_model(method: &str) -> bool {
    matches!(
        method,
        "browse"
            | "concat"
            | "copy"
            | "create"
            | "ensure_one"
            | "exists"
            | "filtered"
            | "filtered_domain"
            | "new"
            | "search"
            | "search_fetch"
            | "sorted"
            | "sudo"
            | "union"
            | "with_company"
            | "with_context"
            | "with_env"
            | "with_prefetch"
            | "with_user"
    )
}
