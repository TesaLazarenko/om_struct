// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Models as one set of modules sees them.

mod arguments;
mod assemble;
mod fingerprint;
mod refs;
mod selection;
mod spread_gaps;

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::iter::once;
use std::sync::Arc;

use self::assemble::assemble;
pub use self::refs::{
    AttributeRef, Delegation, FieldRef, Linearization, MemberRef, MethodRef, ModelRef,
};
use crate::c3::merge_or_list;
use crate::gap::Gap;
use crate::lookup::Lookup;
use crate::snapshot::{ClassHandle, ModuleRef, Snapshot};
use crate::text::Name;
use rustc_hash::{FxHashMap, FxHashSet};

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

#[derive(Debug, Default)]
struct Registry {
    /// All classes of the models. Models keep only their positions.
    classes: Vec<ClassHandle>,
    /// The models in the order of appearance.
    models: Vec<Model>,
    positions: FxHashMap<Name, u32>,
    /// Positions of the models in the order of names.
    by_name: Vec<u32>,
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

/// A base of a model: another model by its position or a class, also by its position when stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Node<Class> {
    Model(u32),
    Class(Class),
}

/// What one of the classes of a model adds to its bases.
#[derive(Debug)]
struct ClassStep {
    class: u32,
    /// Positions of the models that it inherits from, each one once. The model itself stands for
    /// the bases that it had before.
    parents: Box<[u32]>,
}

#[derive(Debug)]
struct Model {
    name: Name,
    kind: ModelKind,
    /// The model itself, its classes and the models it inherits from as Python orders them.
    order: Vec<Node<u32>>,
    /// One step for each class, in the order of loading.
    steps: Vec<ClassStep>,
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
        let broken = spread_gaps::spread(data, modules, asked, &mut registry);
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
        let models = self.data.registry.models_by_name();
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
        self.model_at(*self.positions.get(name)?)
    }

    fn model_at(&self, position: u32) -> Option<&Model> {
        self.models.get(position as usize)
    }

    fn models_by_name(&self) -> impl Iterator<Item = &Model> {
        self.by_name
            .iter()
            .filter_map(|position| self.model_at(*position))
    }

    /// The classes of a model right after one of them is loaded and whether Python accepts the
    /// order. Its parents are complete: Odoo extends them in place.
    fn linearization_after(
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
    fn merge_bases(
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
fn bases_after(steps: &[ClassStep], itself: u32) -> Vec<Node<u32>> {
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

impl Model {
    /// The classes in the order of attribute lookup; `classes` are those of the registry.
    fn linearization<'r>(
        &'r self,
        classes: &'r [ClassHandle],
    ) -> impl DoubleEndedIterator<Item = &'r ClassHandle> {
        self.order.iter().filter_map(|node| match node {
            Node::Class(position) => classes.get(*position as usize),
            Node::Model(_) => None,
        })
    }

    /// The models it inherits from, nearest first.
    fn ancestors(&self) -> impl Iterator<Item = u32> {
        self.order.iter().skip(1).filter_map(|node| match node {
            Node::Model(position) => Some(*position),
            Node::Class(_) => None,
        })
    }
}
