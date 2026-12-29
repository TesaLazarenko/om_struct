// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Builds the models of a view from the definitions, as the registry of Odoo does.

use std::iter::once;

use rustc_hash::{FxHashMap, FxHashSet};

use super::order::bases_after;
use super::{ClassStep, Model, ModelKind, Node, Registry};
use crate::gap::Gap;
use crate::member::{FieldFacts, MemberContent};
use crate::model_name::ModelName;
use crate::snapshot::{Class, ClassHandle, SnapshotData};
use crate::text::Name;
use crate::value::Value;

#[derive(Default)]
struct Assembly<'d> {
    registry: Registry,
    /// Positions of the classes in the registry.
    classes: FxHashMap<&'d ClassHandle, u32>,
    /// The bases of each model after all its classes.
    bases: Vec<Vec<Node<u32>>>,
}

/// Adds the definitions of the modules in the order of loading.
pub(super) fn assemble(data: &SnapshotData, modules: &[Name]) -> Registry {
    let mut assembly = Assembly::default();
    for class in modules.iter().flat_map(|module| data.definitions(module)) {
        assembly.add(class);
    }
    let models = (0..).zip(&assembly.registry.models);
    assembly.bases = models
        .map(|(position, model)| bases_after(&model.steps, position))
        .collect();
    let mut started = FxHashSet::default();
    let mut started_inherits = FxHashSet::default();
    for position in 0..next_position(&assembly.bases) {
        assembly.set_order(position, &mut started);
        assembly.set_inherits(position, &mut started_inherits);
    }
    let mut registry = assembly.registry;
    if data.layout.version.delegates_through_fields() {
        add_delegating_fields(&mut registry);
    }
    let mut names: Vec<_> = registry.positions.iter().collect();
    names.sort_unstable();
    registry.by_name = names.into_iter().map(|(_, position)| *position).collect();
    registry.classes.shrink_to_fit();
    registry.models.shrink_to_fit();
    registry
}

/// The position of an item that is going to be added.
fn next_position<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

impl<'d> Assembly<'d> {
    fn add(&mut self, class: &'d ClassHandle) {
        let dynamic = || Gap::DynamicModel {
            class: class.qualified_name.clone(),
        };
        let ModelName::Literal(name) = &class.model else {
            let gaps = if class.inherit.is_some() {
                &mut self.registry.unnamed
            } else {
                &mut self.registry.everywhere
            };
            gaps.push(dynamic());
            return;
        };
        let written = class.inherit.as_deref().unwrap_or_default();
        let is_known = self.registry.positions.contains_key(name);
        let extends = class.extends_itself().unwrap_or(is_known);
        let mut gaps = class_gaps(class);
        if class.inherit.is_none() || class.inherits.is_none() {
            gaps.push(dynamic());
        }
        if extends && !is_known {
            gaps.push(Gap::MissingParent {
                model: name.clone(),
                parent: name.clone(),
            });
        }
        let position = self.position(name);
        let own = (extends && !written.contains(name)).then_some(name);
        let implicit = (&**name != "base").then_some("base");
        let names = own.into_iter().chain(written).map(|name| &**name);
        let mut parents = Vec::with_capacity(written.len() + 2);
        for parent in names.chain(implicit) {
            if let Some(position) = self.registry.positions.get(parent) {
                parents.retain(|other| other != position);
                parents.push(*position);
            } else {
                gaps.push(Gap::MissingParent {
                    model: name.clone(),
                    parent: parent.into(),
                });
            }
        }
        let step = ClassStep {
            class: self.class(class),
            parents: parents.into(),
        };
        for base in &class.ancestry {
            self.class(base);
        }
        if let Some(model) = self.registry.models.get_mut(position as usize) {
            model.steps.push(step);
            model.gaps.extend(gaps);
        }
    }

    fn position(&mut self, name: &Name) -> u32 {
        let models = &mut self.registry.models;
        let positions = &mut self.registry.positions;
        *positions.entry(name.clone()).or_insert_with(|| {
            let position = next_position(models);
            models.push(Model {
                name: name.clone(),
                kind: ModelKind::Regular,
                order: Vec::new(),
                steps: Vec::new(),
                inherits: Vec::new(),
                gaps: Vec::new(),
            });
            position
        })
    }

    fn class(&mut self, class: &'d ClassHandle) -> u32 {
        let classes = &mut self.registry.classes;
        *self.classes.entry(class).or_insert_with(|| {
            let position = next_position(classes);
            classes.push(class.clone());
            position
        })
    }

    /// Computes the order of a model after the orders of its bases. A base that has none by then
    /// inherits the model itself.
    fn set_order(&mut self, position: u32, started: &mut FxHashSet<u32>) {
        if !started.insert(position) {
            return;
        }
        for parent in self.parents(position) {
            self.set_order(parent, started);
        }
        let has_order = |parent: &Model| !parent.order.is_empty();
        let (above, is_exact) = self.registry.merge_bases(self.bases(position), has_order);
        let above = above.into_iter().filter_map(|node| match node {
            Node::Model(position) => Some(Node::Model(position)),
            Node::Class(class) => self.classes.get(class).copied().map(Node::Class),
        });
        let mut order: Vec<_> = once(Node::Model(position)).chain(above).collect();
        order.shrink_to_fit();
        let Registry {
            classes, models, ..
        } = &mut self.registry;
        if let Some(model) = models.get_mut(position as usize) {
            model.order = order;
            model.kind = kind(model, classes);
            if !is_exact {
                model.gaps.push(Gap::InheritanceConflict {
                    model: model.name.clone(),
                });
            }
        }
    }

    /// Merges `_inherits` of the bases of a model: a later base replaces the field but keeps the
    /// position.
    fn set_inherits(&mut self, position: u32, started: &mut FxHashSet<u32>) {
        if !started.insert(position) {
            return;
        }
        for parent in self.parents(position).into_iter().rev() {
            self.set_inherits(parent, started);
        }
        let registry = &self.registry;
        let mut inherits = Vec::new();
        for base in self.bases(position).iter().rev() {
            let pairs = match base {
                Node::Model(parent) => registry.model_at(*parent).map(|model| &model.inherits),
                Node::Class(class) => registry
                    .classes
                    .get(*class as usize)
                    .and_then(|class| class.inherits.as_ref()),
            };
            for (model, field) in pairs.into_iter().flatten() {
                set_parent(&mut inherits, model.clone(), field.clone());
            }
        }
        if let Some(model) = self.registry.models.get_mut(position as usize) {
            model.inherits = inherits;
        }
    }

    fn bases(&self, position: u32) -> &[Node<u32>] {
        self.bases.get(position as usize).map_or(&[], Vec::as_slice)
    }

    fn parents(&self, position: u32) -> Vec<u32> {
        let parents = self.bases(position).iter().filter_map(|base| match base {
            Node::Model(parent) => Some(*parent),
            Node::Class(_) => None,
        });
        parents.collect()
    }
}

/// Sets the field that leads to a parent model.
fn set_parent(pairs: &mut Vec<(Name, Name)>, model: Name, field: Name) {
    match pairs.iter_mut().find(|(other, _)| *other == model) {
        Some(pair) => pair.1 = field,
        None => pairs.push((model, field)),
    }
}

/// Adds the parents that fields with `delegate=True` give in Odoo 17 and 18.
fn add_delegating_fields(registry: &mut Registry) {
    let Registry {
        classes, models, ..
    } = registry;
    let delegating: FxHashMap<&ClassHandle, Vec<&Name>> = classes
        .iter()
        .map(|class| (class, delegating_fields(class)))
        .filter(|(_, names)| !names.is_empty())
        .collect();
    for model in models {
        let mut names: Vec<&Name> = Vec::new();
        let own = model.linearization(classes).rev();
        for name in own.filter_map(|class| delegating.get(class)).flatten() {
            if !names.contains(name) {
                names.push(name);
            }
        }
        for name in names {
            if let Some(parent) = delegated_model(model, classes, name) {
                set_parent(&mut model.inherits, parent, name.clone());
            }
        }
    }
}

/// The fields of a class that have `delegate` among their arguments.
fn delegating_fields(class: &Class) -> Vec<&Name> {
    let has_delegate = |content: &MemberContent| matches!(content, MemberContent::Field(field) if field.argument("delegate").is_some());
    let members = class.members.iter();
    members
        .filter(|member| has_delegate(&member.content))
        .map(|member| &member.name)
        .collect()
}

/// The model that a field leads to when its definitions together say `delegate=True`.
fn delegated_model(model: &Model, classes: &[ClassHandle], field: &str) -> Option<Name> {
    let members = model
        .linearization(classes)
        .filter_map(|class| class.members.get(field));
    let definitions: Vec<&FieldFacts> = members
        .filter_map(|member| match &member.content {
            MemberContent::Field(field) => Some(field),
            _ => None,
        })
        .collect();
    let value = |argument| {
        definitions
            .iter()
            .find_map(|field| field.argument(argument))
    };
    let delegates = value("delegate").and_then(Value::truth) == Some(true);
    if !delegates || value("related").is_some() {
        return None;
    }
    Some(value("comodel_name")?.as_str()?.into())
}

/// What makes the members of one class incomplete.
fn class_gaps(class: &ClassHandle) -> Vec<Gap> {
    let mut gaps = Vec::new();
    for class in once(class).chain(&class.ancestry) {
        gaps.extend(class.unresolved.iter().map(|base| Gap::UnresolvedBase {
            class: class.qualified_name.clone(),
            base: base.clone(),
        }));
        if class.has_runtime_members {
            gaps.push(Gap::RuntimeMembers {
                class: class.qualified_name.clone(),
            });
        }
    }
    gaps
}

fn kind(model: &Model, classes: &[ClassHandle]) -> ModelKind {
    let truth = |name| {
        let mut classes = model.linearization(classes);
        let value = classes.find_map(|class| class.attributes.get(name));
        value.and_then(Value::truth).unwrap_or(false)
    };
    if truth("_abstract") {
        ModelKind::Abstract
    } else if truth("_transient") {
        ModelKind::Transient
    } else {
        ModelKind::Regular
    }
}
