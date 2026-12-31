// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which modules exist, which of them Odoo can load and in what order.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use super::UnreadableManifest;
use crate::rules::Version;
use crate::syntax::ManifestFacts;
use crate::text::Name;
use rustc_hash::FxHashMap;

/// A module with a readable manifest.
#[derive(Debug, PartialEq)]
pub(crate) struct Module {
    pub(crate) name: Name,
    pub(crate) path: Arc<Path>,
    pub(crate) manifest: ManifestFacts,
    pub(crate) unavailable: Option<Unavailability>,
}

impl Module {
    /// The files that the manifest names in `data`, in the order of loading.
    pub(crate) fn data_files(&self) -> impl Iterator<Item = Arc<Path>> {
        let files = self.manifest.data.iter();
        files.map(|file| self.path.join(&**file).into())
    }
}

/// Why Odoo does not load a module.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unavailability {
    /// No addons directory has it.
    Missing,
    /// Its manifest cannot be read.
    UnreadableManifest,
    /// The manifest says `'installable': False`.
    NotInstallable,
    /// The manifest is written for another version of Odoo.
    ForeignVersion(Name),
    /// It depends on itself through other modules.
    Cycle,
    /// It depends on a module that is not loaded.
    Dependency(Name),
}

impl fmt::Display for Unavailability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("not found in any addons directory"),
            Self::UnreadableManifest => formatter.write_str("its manifest cannot be read"),
            Self::NotInstallable => formatter.write_str("not installable"),
            Self::ForeignVersion(version) => {
                write!(formatter, "version {version} is for another Odoo")
            }
            Self::Cycle => formatter.write_str("depends on itself"),
            Self::Dependency(name) => write!(formatter, "depends on {name}, which is not loaded"),
        }
    }
}

/// Marks the modules that Odoo would not load.
pub(crate) fn mark_unavailable(
    modules: &mut BTreeMap<Name, Module>,
    unreadable: &BTreeMap<Name, UnreadableManifest>,
    version: Version,
) {
    let mut search = Availability {
        modules,
        unreadable,
        version,
        near_cycles: FxHashMap::default(),
        known: FxHashMap::default(),
    };
    let reasons: Vec<_> = modules.keys().map(|name| search.reason(name)).collect();
    for (module, reason) in modules.values_mut().zip(reasons) {
        module.unavailable = reason;
    }
}

struct Availability<'m> {
    modules: &'m BTreeMap<Name, Module>,
    unreadable: &'m BTreeMap<Name, UnreadableManifest>,
    version: Version,
    /// Answers of [`Self::reaches_cycle`].
    near_cycles: FxHashMap<&'m Name, bool>,
    known: FxHashMap<&'m Name, Option<Unavailability>>,
}

impl<'m> Availability<'m> {
    fn reason(&mut self, name: &'m Name) -> Option<Unavailability> {
        if let Some(known) = self.known.get(name) {
            return known.clone();
        }
        let reason = self
            .own_reason(name)
            .or_else(|| self.dependency_reason(name));
        self.known.insert(name, reason.clone());
        reason
    }

    fn own_reason(&mut self, name: &'m Name) -> Option<Unavailability> {
        let Some(module) = self.modules.get(name) else {
            return Some(without_manifest(self.unreadable, name));
        };
        if !module.manifest.installable {
            return Some(Unavailability::NotInstallable);
        }
        if let Some(version) = &module.manifest.version
            && !self.version.accepts_module_version(version)
        {
            return Some(Unavailability::ForeignVersion(version.clone()));
        }
        let is_in_cycle = self.reaches_cycle(name) && self.depends_on_itself(name);
        is_in_cycle.then_some(Unavailability::Cycle)
    }

    /// Whether the module is in a cycle or depends on one. A module that is still being checked
    /// counts as such: whoever meets it again closes a cycle.
    fn reaches_cycle(&mut self, name: &'m Name) -> bool {
        if let Some(known) = self.near_cycles.get(name) {
            return *known;
        }
        let Some(module) = self.modules.get(name) else {
            return false;
        };
        self.near_cycles.insert(name, true);
        let mut depends = module.manifest.depends.iter();
        let found = depends.any(|dependency| self.reaches_cycle(dependency));
        self.near_cycles.insert(name, found);
        found
    }

    fn depends_on_itself(&self, name: &Name) -> bool {
        let mut seen = BTreeSet::new();
        let mut waiting = vec![name];
        while let Some(module) = waiting.pop().and_then(|next| self.modules.get(next)) {
            for dependency in &module.manifest.depends {
                if dependency == name {
                    return true;
                }
                if self.modules.contains_key(dependency) && seen.insert(dependency) {
                    waiting.push(dependency);
                }
            }
        }
        false
    }

    /// Never loops: a module inside a cycle has its own reason.
    fn dependency_reason(&mut self, name: &'m Name) -> Option<Unavailability> {
        let depends = &self.modules.get(name)?.manifest.depends;
        let broken = depends
            .iter()
            .find(|dependency| self.reason(dependency).is_some())?;
        Some(Unavailability::Dependency(broken.clone()))
    }
}

/// The order in which Odoo loads modules when all of them are installed. Dependencies that do
/// not exist and cycles are skipped, so every module has its place.
pub(crate) fn load_order(modules: &BTreeMap<Name, Module>, version: Version) -> Vec<Name> {
    let mut search = LoadOrder {
        modules,
        version,
        keys: FxHashMap::default(),
    };
    let mut order: Vec<_> = modules
        .keys()
        .filter_map(|name| Some((search.key(name)?, name)))
        .collect();
    order.sort_unstable();
    order.into_iter().map(|(_, name)| name.clone()).collect()
}

/// Depth and the name to sort by. `base` is always the first.
type LoadKey = (bool, usize, Name);

struct LoadOrder<'m> {
    modules: &'m BTreeMap<Name, Module>,
    version: Version,
    keys: FxHashMap<&'m Name, LoadKey>,
}

impl<'m> LoadOrder<'m> {
    /// `None` when there is no such module.
    fn key(&mut self, name: &'m Name) -> Option<LoadKey> {
        if let Some(key) = self.keys.get(name) {
            return Some(key.clone());
        }
        let module = self.modules.get(name)?;
        let start = (&**name != "base", 0, name.clone());
        self.keys.insert(name, start.clone());
        let depends = module.manifest.depends.iter();
        let last = depends
            .filter_map(|dependency| self.key(dependency))
            .max_by(|left, right| (left.1, &left.2).cmp(&(right.1, &right.2)));
        let key = match last {
            None => start,
            Some((_, depth, after))
                if self.version.loads_tests_early() && name.starts_with("test_") =>
            {
                (true, depth, format!("{after} {name}").into())
            }
            Some((_, depth, _)) => (true, depth + 1, name.clone()),
        };
        self.keys.insert(name, key.clone());
        Some(key)
    }
}

/// Why a name without a readable manifest is not loaded.
pub(super) fn without_manifest(
    unreadable: &BTreeMap<Name, UnreadableManifest>,
    name: &str,
) -> Unavailability {
    if unreadable.contains_key(name) {
        Unavailability::UnreadableManifest
    } else {
        Unavailability::Missing
    }
}
