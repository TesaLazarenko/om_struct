//! Which models each gap touches.

use std::collections::BTreeSet;

use super::Registry;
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
    let mut limited = Vec::new();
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
            (Some(_), Some(names)) => limited.push((names.clone(), gap)),
            _ => registry.everywhere.push(gap),
        }
    }
    for (names, gap) in &limited {
        for name in names {
            let position = registry.positions.get(name);
            if let Some(model) = position.and_then(|at| registry.models.get_mut(*at)) {
                model.gaps.push(gap.clone());
            }
        }
    }
    add_missing_delegations(registry);
    pass_to_heirs(registry);
    limited
}

/// A module that only waits for a dependency adds nothing to the reason of that dependency.
fn waits_for_another(reason: &Unavailability, modules: &BTreeSet<Name>) -> bool {
    matches!(reason, Unavailability::Dependency(name) if modules.contains(name))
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

/// Every model gets the gaps of the models it inherits from, directly or not.
fn pass_to_heirs(registry: &mut Registry) {
    let mut heirs: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
    for (position, model) in registry.models.iter().enumerate() {
        let delegated = model
            .inherits
            .iter()
            .filter_map(|(parent, _)| registry.positions.get(parent));
        for parent in model.ancestors.iter().chain(delegated) {
            heirs.entry(*parent).or_default().push(position);
        }
    }
    let sources: Vec<_> = registry
        .models
        .iter()
        .enumerate()
        .filter(|(_, model)| !model.gaps.is_empty())
        .map(|(position, model)| (position, model.gaps.clone()))
        .collect();
    for (source, gaps) in sources {
        for position in reachable(source, &heirs) {
            let Some(model) = registry.models.get_mut(position) else {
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

fn reachable(source: usize, heirs: &FxHashMap<usize, Vec<usize>>) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![source];
    while let Some(position) = waiting.pop() {
        if found.insert(position) {
            waiting.extend(heirs.get(&position).into_iter().flatten().copied());
        }
    }
    found
}
