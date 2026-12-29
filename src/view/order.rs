// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The order of the classes of a model.

use std::iter::once;

use rustc_hash::FxHashSet;

use super::{ClassStep, Model, Node, Registry};
use crate::c3::merge_or_list;
use crate::snapshot::ClassHandle;

impl Registry {
    /// The classes of a model right after one of them is loaded and whether Python accepts the
    /// order. Its parents are complete: Odoo extends them in place.
    pub(super) fn linearization_after(
        &self,
        model: &Model,
        class: &ClassHandle,
    ) -> Option<(Vec<&ClassHandle>, bool)> {
        let itself = *self.positions.get(&model.name)?;
        let last = model
            .steps
            .iter()
            .position(|step| self.classes.get(step.class as usize) == Some(class))?;
        let bases = bases_after(model.steps.get(..=last)?, itself);
        let (order, is_exact) = self.merge_bases(&bases, |parent| {
            !parent.order.contains(&Node::Model(itself))
        });
        let classes = order.into_iter().filter_map(|node| match node {
            Node::Class(class) => Some(class),
            Node::Model(_) => None,
        });
        Some((classes.collect(), is_exact))
    }

    /// The order of everything above a model with these bases and whether Python would accept it.
    /// A parent that is not `usable` inherits the model itself.
    pub(super) fn merge_bases(
        &self,
        bases: &[Node<u32>],
        usable: impl Fn(&Model) -> bool,
    ) -> (Vec<Node<&ClassHandle>>, bool) {
        let class_at = |position: u32| self.classes.get(position as usize);
        let order_of = |parent| {
            let parent = self.model_at(parent).filter(|parent| usable(parent))?;
            Some(&parent.order[..])
        };
        let own = bases.iter().filter_map(|base| match base {
            Node::Model(parent) => Some((None, order_of(*parent)?)),
            Node::Class(class) => Some((class_at(*class), &[][..])),
        });
        let sequences = own.chain(once((None, bases))).map(|(class, order)| {
            let ancestry = class.map_or(&[][..], |class| &class.ancestry);
            let classes = class.into_iter().chain(ancestry);
            let nodes = order.iter().filter_map(|node| match node {
                Node::Model(position) => Some(Node::Model(*position)),
                Node::Class(position) => class_at(*position).map(Node::Class),
            });
            classes.map(Node::Class).chain(nodes)
        });
        let (order, has_order) = merge_or_list(sequences);
        let is_exact = bases.iter().all(|base| match base {
            Node::Model(parent) => order_of(*parent).is_some(),
            Node::Class(class) => class_at(*class).is_some_and(|class| !class.has_conflict),
        });
        (order, has_order && is_exact)
    }
}

/// The bases of a model after these steps. A repeated base stands in its last place.
pub(super) fn bases_after(steps: &[ClassStep], itself: u32) -> Vec<Node<u32>> {
    let mut bases = Vec::with_capacity(2 * steps.len());
    let mut last = Vec::with_capacity(steps.len());
    for step in steps.iter().rev() {
        bases.push(Node::Class(step.class));
        let mut parents = step.parents.split(|parent| *parent == itself);
        let before = parents.next().unwrap_or_default();
        bases.extend(before.iter().copied().map(Node::Model));
        let Some(after) = parents.next() else {
            break;
        };
        last.push(after);
    }
    bases.extend(last.into_iter().rev().flatten().copied().map(Node::Model));
    let mut seen = FxHashSet::default();
    bases.reverse();
    bases.retain(|base| seen.insert(*base));
    bases.reverse();
    bases
}
