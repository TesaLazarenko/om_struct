// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What an expression evidently is, by the variables around it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use om_struct::{Definition, ModelRef};
use ruff_python_ast::{Expr, Operator};

use super::bindings::{Binding, Bindings, Source, string};
use super::kind::Kind;
use super::names::FileNames;
use super::origins::Origin;
use crate::check::{Check, Subject};
use crate::path::{Walk, comodel, walk};

/// The variables of a function, a lambda or a comprehension. `None` is for those whose model is
/// not evident.
pub(super) type Layer<'a, 'v> = BTreeMap<&'a str, Option<Kind<'v>>>;

/// The variables around an expression.
pub(super) struct Scope<'c, 'a, 'v> {
    pub(super) check: &'c Check<'v>,
    /// The names of the file around.
    pub(super) file: Rc<FileNames>,
    pub(super) subject: Option<Subject<'v>>,
    pub(super) layers: Vec<Layer<'a, 'v>>,
    /// The classes that `super()` reaches; `None` when their order is not known.
    pub(super) reached: Option<Vec<Definition>>,
    /// The names that a function imports, with the number of its layer.
    imported: BTreeSet<(usize, &'a str)>,
}

impl<'c, 'a, 'v> Scope<'c, 'a, 'v> {
    pub(super) fn new(
        check: &'c Check<'v>,
        file: Rc<FileNames>,
        subject: Option<Subject<'v>>,
    ) -> Self {
        let order = subject.and_then(|Subject { class, model }| {
            let order = model.linearization_after(&class)?;
            (!order.has_conflict && model.gaps().is_empty()).then_some(order)
        });
        Self {
            check,
            file,
            subject,
            layers: Vec::new(),
            reached: order.map(|order| order.classes.into_iter().skip(1).collect()),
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

    pub(super) fn own_class(&self) -> Option<Kind<'v>> {
        Some(Kind::Class(self.subject?.model))
    }

    pub(super) fn annotated(&self, annotation: &Expr) -> Option<Kind<'v>> {
        let own = self.own_records();
        self.check.annotated(&self.file, annotation, own.as_ref())
    }

    /// Adds the variables of a function. A variable has a model only when all its assignments
    /// give the same one.
    pub(super) fn enter(&mut self, parameters: &Layer<'a, 'v>, bindings: &Bindings<'a>) {
        let mut names: BTreeMap<&'a str, Vec<Binding<'a>>> = BTreeMap::new();
        for (name, binding) in &bindings.found {
            names.entry(name).or_default().push(binding.clone());
        }
        let depth = self.layers.len();
        let imported = bindings.imported.iter().map(|name| (depth, *name));
        self.imported.extend(imported);
        let mut layer = parameters.clone();
        layer.extend(
            names
                .keys()
                .chain(&bindings.imported)
                .filter(|name| !parameters.contains_key(*name))
                .map(|name| (*name, None)),
        );
        self.layers.push(layer);
        // At first unknown values are passed over, so that `x = x | y` does not hide the model.
        while self.refine(&names, parameters, false) {}
        while self.refine(&names, parameters, true) {}
    }

    /// Removes the variables of the function.
    pub(super) fn leave(&mut self) {
        self.layers.pop();
        let depth = self.layers.len();
        self.imported.retain(|(layer, _)| *layer < depth);
    }

    /// Computes the variables again; true when something became known or, when strict, less known.
    /// A strict step only weakens what is known, so the steps come to an end.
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
            let given = parameters.get(name).map(|kind| kind.clone().ok_or(()));
            let assigned = bindings
                .iter()
                .map(|binding| (binding, self.bound(binding)))
                .filter(|(binding, kind)| kind.is_some() || !binding.is_declaration())
                .map(|(_, kind)| kind.ok_or(()));
            let kinds: Vec<_> = given.into_iter().chain(assigned).collect();
            if is_strict && kinds.iter().any(Result::is_err) {
                self.set(name, None);
                has_changed = true;
                continue;
            }
            let mut known = kinds.into_iter().flatten();
            let first = known.next();
            let joined = known.fold(first, |joined, kind| joined?.joined(kind));
            let joined = match &current {
                Some(current) => joined.and_then(|kind| current.clone().joined(kind)),
                None => joined,
            };
            if joined != current {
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

    pub(super) fn bound(&self, binding: &Binding<'a>) -> Option<Kind<'v>> {
        let whole = match binding.source {
            Source::Value(value) => self.kind(value),
            Source::Item(items) => self.item(items),
            Source::Annotated(annotation, value) => {
                let value = value.and_then(|value| self.kind(value));
                match (self.annotated(annotation), value) {
                    (_, Some(records @ Kind::Records { .. })) => Some(records),
                    (None, value) => value,
                    (annotated, _) => annotated,
                }
            }
            Source::Opaque => None,
        };
        let mut positions = binding.positions.iter();
        positions.try_fold(whole?, |kind, position| kind.part(*position))
    }

    /// Whether the name is a variable of the function and not something imported.
    pub(super) fn has_variable(&self, name: &str) -> bool {
        let mut layers = self.layers.iter();
        let depth = layers.rposition(|layer| layer.contains_key(name));
        depth.is_some_and(|depth| !self.imported.contains(&(depth, name)))
    }

    fn variable(&self, name: &str) -> Option<Kind<'v>> {
        let mut layers = self.layers.iter().rev();
        layers.find_map(|layer| layer.get(name))?.clone()
    }

    /// What a loop over the expression gives.
    pub(super) fn item(&self, items: &Expr) -> Option<Kind<'v>> {
        self.kind(items)?.item()
    }

    pub(super) fn kind(&self, expression: &Expr) -> Option<Kind<'v>> {
        match expression {
            Expr::Name(name) if self.has_variable(&name.id) => self.variable(&name.id),
            Expr::Name(_) => self.foreign(expression),
            Expr::Attribute(attribute) => match self.kind(&attribute.value) {
                _ if attribute.attr.as_str() == "env" => Some(Kind::Environment),
                Some(owner) => self.attribute(&owner, &attribute.attr),
                None => self.foreign(expression),
            },
            Expr::Subscript(subscript) => {
                self.subscript(&self.kind(&subscript.value)?, &subscript.slice)
            }
            Expr::Tuple(tuple) if !tuple.elts.iter().any(Expr::is_starred_expr) => {
                let parts = tuple.elts.iter();
                Some(Kind::tuple(parts.map(|part| self.kind(part))))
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
                Kind::common(operation.values.iter().map(|value| self.kind(value)))
            }
            Expr::If(choice) => self.kind(&choice.body)?.joined(self.kind(&choice.orelse)?),
            _ => None,
        }
    }

    /// Whether `env` is surely of this Odoo. The owner of another one may be a connection to a
    /// server, which has its own models.
    pub(super) fn is_own_environment(&self, environment: &Expr) -> bool {
        let attribute = match environment {
            Expr::Call(call) => return self.is_own_environment(&call.func),
            Expr::Attribute(attribute) if attribute.attr.as_str() == "env" => attribute,
            _ => return true,
        };
        let owner = attribute.value.as_name_expr();
        owner.is_some_and(|owner| matches!(&*owner.id, "self" | "cls" | "request"))
            || matches!(
                self.kind(&attribute.value),
                Some(
                    Kind::Records { .. }
                        | Kind::AnyRecords
                        | Kind::Class(_)
                        | Kind::Environment
                        | Kind::Super
                )
            )
    }

    pub(super) fn model(&self, name: &str) -> Option<Kind<'v>> {
        let model = self.check.seen.view.model(name).found()?;
        Some(Kind::Records {
            model,
            is_self: false,
        })
    }

    /// The records at the end of a path of fields.
    pub(super) fn related(&self, model: ModelRef<'v>, path: &str) -> Option<Kind<'v>> {
        let Walk::Field(steps) = walk(&self.check.seen.view, model, path) else {
            return None;
        };
        let model = comodel(&self.check.seen.view, steps.last()?)?;
        Some(Kind::Records {
            model,
            is_self: false,
        })
    }

    /// A part of another package: `requests.codes`.
    fn foreign(&self, expression: &Expr) -> Option<Kind<'v>> {
        let origin = self.origin(expression)?;
        matches!(origin, Origin::Foreign).then_some(Kind::Foreign)
    }

    /// Where a name of the file comes from; variables hide the names of the file.
    pub(super) fn origin(&self, expression: &Expr) -> Option<Origin> {
        let mut first = expression;
        while let Expr::Attribute(attribute) = first {
            first = &attribute.value;
        }
        let name = first.as_name_expr()?;
        let is_of_file = !self.has_variable(&name.id);
        is_of_file.then(|| self.check.origin(&self.file, expression))?
    }

    fn subscript(&self, owner: &Kind<'v>, key: &Expr) -> Option<Kind<'v>> {
        match (owner, string(key)) {
            (Kind::Environment, Some(model)) => self.model(model),
            (Kind::Environment, None) => Some(self.model_by(key).unwrap_or(Kind::AnyRecords)),
            (Kind::Records { .. } | Kind::AnyRecords, None) if is_position(key) => {
                Some(owner.clone())
            }
            (Kind::Records { model, .. }, Some(field)) => self.related(*model, field),
            (Kind::Items(_), None) if key.is_slice_expr() => Some(owner.clone()),
            (Kind::Items(item), None) => (**item).clone(),
            (Kind::Map(_, value), _) => (**value).clone(),
            (Kind::Tuple(parts), None) => {
                let position = key.as_number_literal_expr()?.value.as_int()?.as_usize()?;
                parts.get(position)?.clone()
            }
            (Kind::Foreign, _) => Some(Kind::Foreign),
            _ => None,
        }
    }

    /// `env[records._name]` is of the same model as the records.
    fn model_by(&self, key: &Expr) -> Option<Kind<'v>> {
        let attribute = key.as_attribute_expr()?;
        let is_name = attribute.attr.as_str() == "_name";
        let owner = is_name.then(|| self.kind(&attribute.value))??;
        matches!(owner, Kind::Records { .. }).then_some(owner)
    }

    fn attribute(&self, owner: &Kind<'v>, name: &str) -> Option<Kind<'v>> {
        match (owner, name) {
            (Kind::Environment, "user") => self.model("res.users"),
            (Kind::Environment, "company" | "companies") => self.model("res.company"),
            (Kind::Records { .. } | Kind::AnyRecords, "_origin") => Some(owner.clone()),
            (Kind::Records { model, .. }, _) => {
                if model.field(name).found().is_some() {
                    return self.related(*model, name);
                }
                let called = model.method(name).found()?.definitions();
                self.returned(called, true, Some(owner))
            }
            // A field of a class is its description and not a value.
            (Kind::Class(model), _) => model.field(name).found().map(|_| Kind::Object),
            (Kind::Foreign, _) => Some(Kind::Foreign),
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
