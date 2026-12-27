// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which modules exist, which of them Odoo can load and in what order.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::rules::Version;
use crate::syntax::ManifestFacts;
use crate::text::Name;
use rustc_hash::FxHashMap;

/// A module with a readable manifest.
#[derive(Debug)]
pub(crate) struct Module {
    pub(crate) name: Name,
    pub(crate) path: Arc<Path>,
    /// The path without symbolic links.
    pub(crate) real_path: PathBuf,
    pub(crate) manifest: ManifestFacts,
    pub(crate) unavailable: Option<Unavailability>,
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
    unreadable: &BTreeSet<Name>,
    version: Version,
) {
    let mut search = Availability {
        modules,
        unreadable,
        version,
        known: FxHashMap::default(),
    };
    let names: Vec<_> = search.modules.keys().cloned().collect();
    for name in &names {
        search.reason(name);
    }
    let known = search.known;
    for (name, module) in modules {
        module.unavailable = known.get(name).cloned().flatten();
    }
}

struct Availability<'m> {
    modules: &'m BTreeMap<Name, Module>,
    unreadable: &'m BTreeSet<Name>,
    version: Version,
    known: FxHashMap<Name, Option<Unavailability>>,
}

impl Availability<'_> {
    fn reason(&mut self, name: &Name) -> Option<Unavailability> {
        if let Some(known) = self.known.get(name) {
            return known.clone();
        }
        let reason = self
            .own_reason(name)
            .or_else(|| self.dependency_reason(name));
        self.known.insert(name.clone(), reason.clone());
        reason
    }

    fn own_reason(&self, name: &Name) -> Option<Unavailability> {
        let Some(module) = self.modules.get(name) else {
            let is_unreadable = self.unreadable.contains(name);
            return Some(if is_unreadable {
                Unavailability::UnreadableManifest
            } else {
                Unavailability::Missing
            });
        };
        if !module.manifest.installable {
            return Some(Unavailability::NotInstallable);
        }
        if let Some(version) = &module.manifest.version
            && !self.version.accepts_module_version(version)
        {
            return Some(Unavailability::ForeignVersion(version.clone()));
        }
        self.depends_on_itself(name)
            .then_some(Unavailability::Cycle)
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
    fn dependency_reason(&mut self, name: &Name) -> Option<Unavailability> {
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
        .map(|name| (search.key(name), name.clone()))
        .collect();
    order.sort();
    order.into_iter().map(|(_, name)| name).collect()
}

/// Depth and the name to sort by. `base` is always the first.
type LoadKey = (bool, usize, String);

struct LoadOrder<'m> {
    modules: &'m BTreeMap<Name, Module>,
    version: Version,
    keys: FxHashMap<Name, LoadKey>,
}

impl LoadOrder<'_> {
    fn key(&mut self, name: &Name) -> LoadKey {
        if let Some(key) = self.keys.get(name) {
            return key.clone();
        }
        let start = (&**name != "base", 0, name.to_string());
        self.keys.insert(name.clone(), start.clone());
        let modules = self.modules;
        let depends = modules
            .get(name)
            .map_or(&[][..], |module| &module.manifest.depends);
        let known = depends
            .iter()
            .filter(|dependency| modules.contains_key(*dependency));
        let last = known
            .map(|dependency| self.key(dependency))
            .max_by(|left, right| (left.1, &left.2).cmp(&(right.1, &right.2)));
        let key = match last {
            None => start,
            Some((_, depth, after))
                if self.version.loads_tests_early() && name.starts_with("test_") =>
            {
                (true, depth, format!("{after} {name}"))
            }
            Some((_, depth, _)) => (true, depth + 1, name.to_string()),
        };
        self.keys.insert(name.clone(), key.clone());
        key
    }
}
