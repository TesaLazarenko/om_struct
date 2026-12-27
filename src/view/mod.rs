// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Models as one set of modules sees them.

mod arguments;
mod assemble;
mod fingerprint;
mod gaps;
mod refs;
mod selection;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use self::assemble::{assemble, classes, merge_bases, set_parent};
pub use self::refs::{
    AttributeRef, Delegation, FieldRef, Linearization, MemberRef, MethodRef, ModelRef,
};
use crate::gap::{Gap, Lookup};
use crate::member::{FieldFacts, MemberContent};
use crate::snapshot::{ClassHandle, ModuleRef, Snapshot};
use crate::text::Name;
use crate::value::Value;

/// The models that a module sees. Cloning is cheap; a view is equal only to its clones.
#[derive(Clone, Debug)]
pub struct View {
    data: Arc<ViewData>,
}

#[derive(Debug)]
pub(crate) struct ViewData {
    snapshot: Snapshot,
    /// The modules in the order of loading.
    modules: Vec<Name>,
    registry: Registry,
    /// Broken files with the names that they mention.
    broken: Vec<(BTreeSet<Name>, Gap)>,
}

#[derive(Debug)]
struct Registry {
    models: Vec<Model>,
    positions: BTreeMap<Name, usize>,
    /// Gaps that may hide a model with an unknown name.
    unnamed: Vec<Gap>,
    /// Gaps that may change any model.
    everywhere: Vec<Gap>,
}

/// What a model is stored as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelKind {
    /// Has a table.
    Regular,
    /// Has no table and is only inherited from.
    Abstract,
    /// Has a table that Odoo cleans regularly.
    Transient,
}

/// A base of a model: another model by its position or a class.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Node {
    Model(usize),
    Class(ClassHandle),
}

/// The bases that a model has right after one of its classes is loaded.
#[derive(Debug)]
struct Step {
    class: ClassHandle,
    bases: Vec<Node>,
}

#[derive(Debug)]
struct Model {
    name: Name,
    kind: ModelKind,
    /// The model itself, its classes and the models it inherits from as Python orders them.
    order: Vec<Node>,
    /// One step for each class, in the order of loading.
    steps: Vec<Step>,
    /// The classes in the order of attribute lookup.
    linearization: Vec<ClassHandle>,
    /// `_inherits`: parent models with the fields that lead to them.
    inherits: Vec<(Name, Name)>,
    gaps: Vec<Gap>,
}

impl PartialEq for View {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
    }
}

impl Eq for View {}

impl Hash for View {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.data).hash(state);
    }
}

impl View {
    /// `asked` is the module whose own absence of loading does not matter.
    pub(crate) fn new(snapshot: Snapshot, modules: &BTreeSet<Name>, asked: Option<&Name>) -> Self {
        let data = snapshot.data();
        let order = data
            .layout
            .order
            .iter()
            .filter(|name| modules.contains(*name));
        let order: Vec<_> = order.cloned().collect();
        let mut registry = assemble(data, &order);
        let broken = gaps::spread(data, modules, asked, &mut registry);
        Self {
            data: Arc::new(ViewData {
                modules: order,
                registry,
                broken,
                snapshot,
            }),
        }
    }

    /// The snapshot that the view is made from.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.data.snapshot
    }

    /// The model with this name. It is found also when visible modules only extend it, see
    /// [`ModelRef::declared_by`].
    #[must_use]
    pub fn model(&self, name: &str) -> Lookup<ModelRef<'_>> {
        let registry = &self.data.registry;
        if let Some(model) = self.data.model(name) {
            return Lookup::Found(ModelRef::new(&self.data, model));
        }
        let mut gaps = [&registry.everywhere[..], &registry.unnamed].concat();
        let mentions = self
            .data
            .broken
            .iter()
            .filter(|(names, _)| names.contains(name));
        gaps.extend(mentions.map(|(_, gap)| gap.clone()));
        if name.starts_with("x_") {
            gaps.push(Gap::DatabaseName { name: name.into() });
        }
        if gaps.is_empty() {
            Lookup::Absent
        } else {
            Lookup::Unknown(gaps)
        }
    }

    /// All models by name.
    pub fn models(&self) -> impl Iterator<Item = ModelRef<'_>> {
        let registry = &self.data.registry;
        let models = registry
            .positions
            .values()
            .filter_map(|at| registry.models.get(*at));
        models.map(|model| ModelRef::new(&self.data, model))
    }

    /// The modules of the view in the order of loading.
    pub fn modules(&self) -> impl Iterator<Item = ModuleRef<'_>> {
        self.data
            .modules
            .iter()
            .filter_map(|name| self.data.snapshot.module(name))
    }

    /// Everything that makes some answers of the view "unknown".
    #[must_use]
    pub fn gaps(&self) -> Vec<Gap> {
        let registry = &self.data.registry;
        let mut found: Vec<Gap> = Vec::new();
        let of_models = registry.models.iter().flat_map(|model| &model.gaps);
        let of_files = self.data.broken.iter().map(|(_, gap)| gap);
        for gap in registry
            .everywhere
            .iter()
            .chain(&registry.unnamed)
            .chain(of_files)
            .chain(of_models)
        {
            if !found.contains(gap) {
                found.push(gap.clone());
            }
        }
        found
    }
}

impl ViewData {
    fn model(&self, name: &str) -> Option<&Model> {
        self.registry.model(name)
    }
}

impl Registry {
    fn model(&self, name: &str) -> Option<&Model> {
        self.models.get(*self.positions.get(name)?)
    }

    /// The classes of a model right after one of them is loaded and whether Python accepts the
    /// order. Its parents are complete: Odoo extends them in place.
    fn linearization_after(
        &self,
        model: &Model,
        class: &ClassHandle,
    ) -> Option<(Vec<ClassHandle>, bool)> {
        let step = model.steps.iter().find(|step| step.class == *class)?;
        let itself = model.order.first()?;
        let (order, is_exact) = merge_bases(step.bases.clone(), |parent| {
            let order = &self.models.get(parent)?.order;
            (!order.contains(itself)).then(|| order.clone())
        });
        Some((classes(&order), is_exact))
    }
}

impl Model {
    /// The models it inherits from, nearest first.
    fn ancestors(&self) -> impl Iterator<Item = usize> {
        self.order.iter().skip(1).filter_map(|node| match node {
            Node::Model(position) => Some(*position),
            Node::Class(_) => None,
        })
    }

    /// The definitions of a field, the final one first.
    fn field_definitions<'m>(&'m self, name: &str) -> impl Iterator<Item = &'m FieldFacts> {
        let members = self
            .linearization
            .iter()
            .filter_map(move |class| class.members.get(name));
        members.filter_map(|member| match &member.content {
            MemberContent::Field(field) => Some(field),
            _ => None,
        })
    }

    /// Adds the parents that fields with `delegate=True` give in Odoo 17 and 18.
    fn add_delegating_fields(&mut self) {
        let classes = self.linearization.iter().rev();
        let mut names: Vec<&Name> = Vec::new();
        for member in classes.flat_map(|class| class.members.iter()) {
            if let MemberContent::Field(field) = &member.content
                && field.argument("delegate").is_some()
                && !names.contains(&&member.name)
            {
                names.push(&member.name);
            }
        }
        let mut found = Vec::new();
        for name in names {
            let value = |argument| {
                self.field_definitions(name)
                    .find_map(|field| field.argument(argument))
            };
            if value("delegate").and_then(Value::truth) == Some(true)
                && value("related").is_none()
                && let Some(model) = value("comodel_name").and_then(Value::as_str)
            {
                found.push((model.into(), name.clone()));
            }
        }
        for (model, field) in found {
            set_parent(&mut self.inherits, model, field);
        }
    }
}
