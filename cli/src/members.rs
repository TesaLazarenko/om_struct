// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The names that classes of all modules write, indexed once for all points of view.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use om_struct::Snapshot;

use crate::similar::{MOST, near};

pub(crate) struct Members {
    /// The modules that write each name.
    writers: BTreeMap<String, BTreeSet<String>>,
    numbers: BTreeMap<String, usize>,
    /// The same as `writers`, by numbers of modules.
    numbered: Vec<Vec<usize>>,
    /// What is near each mistaken name; a lock for each, so that searches do not wait for others.
    near: Mutex<BTreeMap<String, Arc<Mutex<Near>>>>,
}

/// The names near a mistaken one among those that were compared with it so far.
struct Near {
    /// The modules whose names were compared.
    compared: Chosen,
    /// By the difference.
    found: BTreeSet<(usize, String)>,
}

/// Some of the modules, by their numbers.
#[derive(Clone)]
struct Chosen(Vec<bool>);

impl Members {
    pub(crate) fn of(snapshot: &Snapshot) -> Self {
        let mut writers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for module in snapshot.modules() {
            let members = module.definitions().flat_map(|class| class.members());
            for name in members.map(|member| member.name()) {
                let writers = writers.entry(name.to_owned()).or_default();
                writers.insert(module.name().to_owned());
            }
        }
        let modules = snapshot.modules().map(|module| module.name().to_owned());
        Self::new(writers, modules)
    }

    fn new(
        writers: BTreeMap<String, BTreeSet<String>>,
        modules: impl Iterator<Item = String>,
    ) -> Self {
        let numbers: BTreeMap<_, _> = modules.zip(0..).collect();
        let number = |module: &String| numbers.get(module).copied();
        let numbered = writers.values();
        let numbered = numbered.map(|modules| modules.iter().filter_map(number).collect());
        Self {
            numbered: numbered.collect(),
            writers,
            numbers,
            near: Mutex::default(),
        }
    }

    pub(crate) fn writers(&self, name: &str) -> Option<&BTreeSet<String>> {
        self.writers.get(name)
    }

    /// Whether a class of one of the modules writes the name.
    pub(crate) fn are_written(&self, modules: &BTreeSet<String>, name: &str) -> bool {
        let writers = self.writers.get(name);
        writers.is_some_and(|writers| writers.iter().any(|module| modules.contains(module)))
    }

    /// The nearest names that the modules write. A name is compared with the mistaken one once,
    /// whoever asks.
    pub(crate) fn similar(&self, wrong: &str, modules: &BTreeSet<String>) -> Vec<String> {
        let near = self.near_to(wrong);
        let mut near = near.lock().unwrap_or_else(PoisonError::into_inner);
        self.compare(&mut near, wrong, &self.chosen(modules));
        let names = near.found.iter().map(|(_, name)| name);
        let names = names.filter(|name| self.are_written(modules, name));
        names.take(MOST).cloned().collect()
    }

    fn near_to(&self, wrong: &str) -> Arc<Mutex<Near>> {
        let mut known = self.near.lock().unwrap_or_else(PoisonError::into_inner);
        let near = known.entry(wrong.to_owned()).or_insert_with(|| {
            Arc::new(Mutex::new(Near {
                compared: Chosen(vec![false; self.numbers.len()]),
                found: BTreeSet::new(),
            }))
        });
        Arc::clone(near)
    }

    fn compare(&self, known: &mut Near, wrong: &str, asked: &Chosen) {
        let compared = &mut known.compared;
        if compared.covers(asked) {
            return;
        }
        let names = self.writers.keys().zip(&self.numbered);
        let new = names.filter(|(_, modules)| asked.has_any(modules) && !compared.has_any(modules));
        let found = near(wrong, new.map(|(name, _)| name.as_str()));
        known
            .found
            .extend(found.map(|(difference, name)| (difference, name.to_owned())));
        compared.add(asked);
    }

    fn chosen(&self, modules: &BTreeSet<String>) -> Chosen {
        let mut chosen = vec![false; self.numbers.len()];
        for (module, number) in &self.numbers {
            if let Some(is_chosen) = chosen.get_mut(*number) {
                *is_chosen = modules.contains(module);
            }
        }
        Chosen(chosen)
    }
}

impl Chosen {
    fn has_any(&self, modules: &[usize]) -> bool {
        let mut modules = modules.iter();
        modules.any(|number| self.0.get(*number) == Some(&true))
    }

    fn covers(&self, other: &Self) -> bool {
        let mut pairs = self.0.iter().zip(&other.0);
        pairs.all(|(own, other)| *own || !other)
    }

    fn add(&mut self, other: &Self) {
        for (own, other) in self.0.iter_mut().zip(&other.0) {
            *own |= other;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::similar::similar;

    fn members(written: &[(&str, &[&str])]) -> Members {
        let mut writers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (module, names) in written {
            for name in *names {
                let writers = writers.entry((*name).to_owned()).or_default();
                writers.insert((*module).to_owned());
            }
        }
        let modules = written.iter().map(|(module, _)| (*module).to_owned());
        Members::new(writers, modules)
    }

    #[test]
    fn similar_names_are_the_ones_in_sight() {
        let written: [(&str, &[&str]); 3] = [
            ("sale", &["action_confirm", "partner_id", "action_conform"]),
            (
                "stock",
                &["_action_confirm", "action_confirm", "partner_ids"],
            ),
            ("mrp", &["action_confirms", "acton_confirm", "partnr_id"]),
        ];
        let members = members(&written);
        // Later questions find what earlier ones compared.
        for seen in [&["sale"][..], &["stock"], &["sale", "mrp"], &["sale"], &[]] {
            let modules = seen.iter().map(|module| (*module).to_owned()).collect();
            let names = written.iter().filter(|(module, _)| seen.contains(module));
            let names: BTreeSet<_> = names.flat_map(|(_, names)| names.iter().copied()).collect();
            for wrong in ["acton_confirm", "partner_idd"] {
                let expected = similar(wrong, names.iter().copied());
                assert_eq!(members.similar(wrong, &modules), expected, "{seen:?}");
            }
        }
    }
}
