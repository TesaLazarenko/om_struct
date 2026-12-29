// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which models each gap touches.

use std::collections::BTreeSet;

use super::{Model, Registry};
use crate::gap::Gap;
use crate::project::Unavailability;
use crate::snapshot::{BrokenFile, SnapshotData};
use crate::text::Name;
use rustc_hash::FxHashMap;

/// Adds the gaps of modules and files and passes the gaps of models to their heirs.
pub(super) fn spread(
    data: &SnapshotData,
    modules: &BTreeSet<Name>,
    asked: Option<&Name>,
    registry: &mut Registry,
) -> Vec<(BTreeSet<Name>, Gap)> {
    for name in modules.iter().filter(|name| Some(*name) != asked) {
        if let Some(reason) = data.layout.unavailability(name)
            && !waits_for_another(&reason, modules)
        {
            let gap = Gap::UnavailableModule {
                module: name.clone(),
                reason,
            };
            registry.everywhere.push(gap);
        }
    }
    for (module, path) in data
        .loaded
        .patches
        .iter()
        .filter(|(name, _)| modules.contains(*name))
    {
        registry.everywhere.push(Gap::PatchedRegistry {
            module: module.clone(),
            path: path.to_path_buf(),
        });
    }
    let mut limited: Vec<(BTreeSet<Name>, Gap)> = Vec::new();
    let visible = |file: &&BrokenFile| {
        file.module
            .as_ref()
            .is_none_or(|module| modules.contains(module))
    };
    for file in data.loaded.broken.iter().filter(visible) {
        let gap = Gap::UnreadableFile {
            path: file.path.to_path_buf(),
            line: file.breakage.line,
            message: file.breakage.message.clone(),
        };
        match (&file.module, &file.breakage.mentioned) {
            (Some(_), Some(names)) => {
                let classes = &registry.classes;
                let is_touched = |model: &&mut Model| {
                    let mut classes = model.linearization(classes);
                    names.contains(&model.name) || classes.any(|class| class.path == file.path)
                };
                for model in registry.models.iter_mut().filter(is_touched) {
                    model.gaps.push(gap.clone());
                }
                limited.push((names.clone(), gap));
            }
            _ => registry.everywhere.push(gap),
        }
    }
    add_extended_classes(data, modules, registry);
    add_missing_delegations(registry);
    remove_repeats(registry);
    pass_to_heirs(registry);
    limited
}

/// A module that only waits for a dependency adds nothing to the reason of that dependency.
fn waits_for_another(reason: &Unavailability, modules: &BTreeSet<Name>) -> bool {
    matches!(reason, Unavailability::Dependency(name) if modules.contains(name))
}

/// Models with classes that other files change by assignments.
fn add_extended_classes(data: &SnapshotData, modules: &BTreeSet<Name>, registry: &mut Registry) {
    let visible = data
        .loaded
        .extended_classes
        .iter()
        .filter(|(module, _)| modules.contains(*module));
    let extended: BTreeSet<&Name> = visible.flat_map(|(_, classes)| classes).collect();
    if extended.is_empty() {
        return;
    }
    for model in &mut registry.models {
        let classes = model
            .linearization(&registry.classes)
            .map(|class| &class.qualified_name);
        let gaps: Vec<_> = classes
            .filter(|class| extended.contains(class))
            .map(|class| Gap::RuntimeMembers {
                class: class.clone(),
            })
            .collect();
        model.gaps.extend(gaps);
    }
}

fn add_missing_delegations(registry: &mut Registry) {
    let Registry {
        models, positions, ..
    } = registry;
    for model in models {
        let missing = model
            .inherits
            .iter()
            .filter(|(parent, _)| !positions.contains_key(parent));
        let gaps = missing.map(|(parent, _)| Gap::MissingParent {
            model: model.name.clone(),
            parent: parent.clone(),
        });
        model.gaps.extend(gaps);
    }
}

/// Parts of one model may have the same reason.
fn remove_repeats(registry: &mut Registry) {
    for model in &mut registry.models {
        let mut found: Vec<Gap> = Vec::new();
        for gap in model.gaps.drain(..) {
            if !found.contains(&gap) {
                found.push(gap);
            }
        }
        model.gaps = found;
    }
}

/// Every model gets the gaps of the models it inherits from, directly or not.
fn pass_to_heirs(registry: &mut Registry) {
    let sources: Vec<_> = (0..)
        .zip(&registry.models)
        .filter(|(_, model)| !model.gaps.is_empty())
        .map(|(position, model)| (position, model.gaps.clone()))
        .collect();
    if sources.is_empty() {
        return;
    }
    let mut heirs: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
    for (position, model) in (0..).zip(&registry.models) {
        let delegated = model
            .inherits
            .iter()
            .filter_map(|(parent, _)| registry.positions.get(parent));
        for parent in model.ancestors().chain(delegated.copied()) {
            heirs.entry(parent).or_default().push(position);
        }
    }
    for (source, gaps) in sources {
        for position in reachable(source, &heirs) {
            let Some(model) = registry.models.get_mut(position as usize) else {
                continue;
            };
            for gap in &gaps {
                if !model.gaps.contains(gap) {
                    model.gaps.push(gap.clone());
                }
            }
        }
    }
}

fn reachable(source: u32, heirs: &FxHashMap<u32, Vec<u32>>) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![source];
    while let Some(position) = waiting.pop() {
        if found.insert(position) {
            waiting.extend(heirs.get(&position).into_iter().flatten().copied());
        }
    }
    found
}
