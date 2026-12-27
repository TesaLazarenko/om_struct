// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Builds the models of a view from the definitions, as the registry of Odoo does.

use std::collections::{BTreeMap, BTreeSet};

use super::{Model, ModelKind, Node, Registry, Step};
use crate::gap::Gap;
use crate::linearize::merge_or_list;
use crate::snapshot::{ClassHandle, ModelName, SnapshotData};
use crate::text::Name;
use crate::value::Value;

/// A model while its definitions are being added.
#[derive(Default)]
struct Draft {
    name: Name,
    steps: Vec<Step>,
    gaps: Vec<Gap>,
}

impl Draft {
    fn bases(&self) -> &[Node] {
        self.steps.last().map_or(&[], |step| &step.bases)
    }
}

#[derive(Default)]
struct Assembly {
    drafts: Vec<Draft>,
    positions: BTreeMap<Name, usize>,
    unnamed: Vec<Gap>,
    everywhere: Vec<Gap>,
    /// Orders of bases, the model itself first. `None` while the order is being computed.
    orders: Vec<Option<Vec<Node>>>,
}

/// Adds the definitions of the modules in the order of loading.
pub(super) fn assemble(data: &SnapshotData, modules: &[Name]) -> Registry {
    let mut assembly = Assembly::default();
    for class in modules.iter().flat_map(|module| data.definitions(module)) {
        assembly.add(class);
    }
    assembly.finish(data.layout.version.delegates_through_fields())
}

impl Assembly {
    fn add(&mut self, class: &ClassHandle) {
        let dynamic = || Gap::DynamicModel {
            class: class.qualified_name.clone(),
        };
        let ModelName::Literal(name) = &class.model else {
            let gaps = if class.inherit.is_some() {
                &mut self.unnamed
            } else {
                &mut self.everywhere
            };
            gaps.push(dynamic());
            return;
        };
        let parents = class.inherit.as_deref().unwrap_or_default();
        let is_known = self.positions.contains_key(name);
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
        let mut bases = vec![Node::Class(class.clone())];
        let implicit = (&**name != "base").then(|| Name::from("base"));
        let own = (extends && !parents.contains(name)).then(|| name.clone());
        for parent in own.iter().chain(parents).chain(&implicit) {
            if parent == name {
                let current = self.drafts.get(position).map_or(&[][..], Draft::bases);
                for base in current {
                    add_last(&mut bases, base.clone());
                }
            } else if let Some(position) = self.positions.get(parent) {
                add_last(&mut bases, Node::Model(*position));
            } else {
                gaps.push(Gap::MissingParent {
                    model: name.clone(),
                    parent: parent.clone(),
                });
            }
        }
        if let Some(draft) = self.drafts.get_mut(position) {
            draft.steps.push(Step {
                class: class.clone(),
                bases,
            });
            draft.gaps.extend(gaps);
        }
    }

    fn position(&mut self, name: &Name) -> usize {
        *self.positions.entry(name.clone()).or_insert_with(|| {
            self.drafts.push(Draft {
                name: name.clone(),
                ..Draft::default()
            });
            self.drafts.len() - 1
        })
    }

    fn finish(mut self, delegates_through_fields: bool) -> Registry {
        self.orders = vec![None; self.drafts.len()];
        let mut waiting = BTreeSet::new();
        for position in 0..self.drafts.len() {
            self.order(position, &mut waiting);
        }
        let inherits = self.delegations();
        let orders = std::mem::take(&mut self.orders);
        let parts = self.drafts.into_iter().zip(orders).zip(inherits);
        let models = parts.map(|((draft, order), inherits)| {
            let order = order.unwrap_or_default();
            let mut model = Model {
                name: draft.name,
                kind: ModelKind::Regular,
                linearization: classes(&order),
                order,
                steps: draft.steps,
                inherits,
                gaps: draft.gaps,
            };
            model.kind = kind(&model.linearization);
            if delegates_through_fields {
                model.add_delegating_fields();
            }
            model
        });
        Registry {
            models: models.collect(),
            positions: self.positions,
            unnamed: self.unnamed,
            everywhere: self.everywhere,
        }
    }

    /// The order of classes of a model, computed after the orders of its bases.
    fn order(&mut self, position: usize, waiting: &mut BTreeSet<usize>) -> Vec<Node> {
        if let Some(Some(order)) = self.orders.get(position) {
            return order.clone();
        }
        let Some(draft) = self.drafts.get(position) else {
            return Vec::new();
        };
        let bases = draft.bases().to_vec();
        waiting.insert(position);
        let (rest, is_exact) = merge_bases(bases, |parent| {
            (!waiting.contains(&parent)).then(|| self.order(parent, waiting))
        });
        waiting.remove(&position);
        let order: Vec<_> = std::iter::once(Node::Model(position)).chain(rest).collect();
        if let Some(draft) = self.drafts.get_mut(position)
            && !is_exact
        {
            draft.gaps.push(Gap::InheritanceConflict {
                model: draft.name.clone(),
            });
        }
        if let Some(slot) = self.orders.get_mut(position) {
            *slot = Some(order.clone());
        }
        order
    }

    /// `_inherits` of every model: a later base replaces the field but keeps the position.
    fn delegations(&self) -> Vec<Vec<(Name, Name)>> {
        let mut known = vec![None; self.drafts.len()];
        for position in 0..self.drafts.len() {
            self.delegation(position, &mut known, &mut Vec::new());
        }
        known.into_iter().map(Option::unwrap_or_default).collect()
    }

    fn delegation(
        &self,
        position: usize,
        known: &mut Vec<Option<Vec<(Name, Name)>>>,
        waiting: &mut Vec<usize>,
    ) -> Vec<(Name, Name)> {
        if let Some(Some(pairs)) = known.get(position) {
            return pairs.clone();
        }
        if waiting.contains(&position) {
            return Vec::new();
        }
        waiting.push(position);
        let mut result = Vec::new();
        let bases = self.drafts.get(position).map_or(&[][..], Draft::bases);
        for base in bases.iter().rev() {
            let pairs = match base {
                Node::Model(parent) => self.delegation(*parent, known, waiting),
                Node::Class(class) => class.inherits.clone().unwrap_or_default(),
            };
            for (model, field) in pairs {
                set_parent(&mut result, model, field);
            }
        }
        waiting.pop();
        if let Some(slot) = known.get_mut(position) {
            *slot = Some(result.clone());
        }
        result
    }
}

/// The order of everything above a model with these bases and whether Python would accept it.
/// `order_of` gives nothing for a parent that inherits the model itself.
pub(super) fn merge_bases(
    bases: Vec<Node>,
    mut order_of: impl FnMut(usize) -> Option<Vec<Node>>,
) -> (Vec<Node>, bool) {
    let mut is_exact = true;
    let mut sequences = Vec::with_capacity(bases.len() + 1);
    for base in &bases {
        match base {
            Node::Model(parent) => match order_of(*parent) {
                Some(order) => sequences.push(order),
                None => is_exact = false,
            },
            Node::Class(class) => {
                is_exact &= !class.has_conflict;
                let ancestry = class.ancestry.iter().cloned().map(Node::Class);
                sequences.push(std::iter::once(base.clone()).chain(ancestry).collect());
            }
        }
    }
    sequences.push(bases);
    let (order, has_order) = merge_or_list(sequences);
    (order, is_exact && has_order)
}

/// The classes of an order without the models between them.
pub(super) fn classes(order: &[Node]) -> Vec<ClassHandle> {
    let classes = order.iter().filter_map(|node| match node {
        Node::Class(class) => Some(class.clone()),
        Node::Model(_) => None,
    });
    classes.collect()
}

/// Adds a base at the end; a repeated base moves there.
fn add_last(bases: &mut Vec<Node>, base: Node) {
    bases.retain(|other| *other != base);
    bases.push(base);
}

/// Sets the field that leads to a parent model.
pub(super) fn set_parent(pairs: &mut Vec<(Name, Name)>, model: Name, field: Name) {
    match pairs.iter_mut().find(|(other, _)| *other == model) {
        Some(pair) => pair.1 = field,
        None => pairs.push((model, field)),
    }
}

/// What makes the members of one class incomplete.
fn class_gaps(class: &ClassHandle) -> Vec<Gap> {
    let mut gaps = Vec::new();
    for class in std::iter::once(class).chain(&class.ancestry) {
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

fn kind(linearization: &[ClassHandle]) -> ModelKind {
    let truth = |name| {
        let value = linearization
            .iter()
            .find_map(|class| class.attributes.get(name));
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
