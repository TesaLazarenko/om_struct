// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Directories, manifests and the version of Odoo.

mod fingerprint;
mod modules;
mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

pub(crate) use self::modules::Module;
pub use self::modules::Unavailability;
use self::modules::{load_order, mark_unavailable};
pub(crate) use self::scan::MANIFEST;
use self::scan::Scan;
use crate::error::Error;
use crate::file_cache::FileCache;
use crate::problem::Problem;
use crate::rules::Version;
use crate::snapshot::{Memory, Snapshot};
use crate::syntax::{LineProblem, ManifestFacts, parse_series};
use crate::text::Name;
use rustc_hash::FxHashMap;

/// Sources of Odoo together with directories of modules.
///
/// Opening reads only manifests. Files with models are read by [`Project::snapshot`].
#[derive(Clone, Debug)]
pub struct Project {
    addons: Vec<PathBuf>,
    /// The version that the caller names; otherwise `release.py` tells it.
    version: Option<Version>,
    layout: Arc<Layout>,
    caches: Arc<Caches>,
}

#[derive(Debug, Default)]
struct Caches {
    manifests: ManifestCache,
    memory: Memory,
}

/// Manifests of modules, or why they are not readable.
type ManifestCache = FileCache<Result<ManifestFacts, LineProblem>>;

/// What the manifests say.
#[derive(Debug, PartialEq)]
pub(crate) struct Layout {
    /// The directory that holds the package `odoo`.
    pub(crate) odoo: PathBuf,
    pub(crate) version: Version,
    pub(crate) modules: BTreeMap<Name, Module>,
    /// Names of the modules by their paths without symbolic links.
    owners: FxHashMap<PathBuf, Name>,
    /// Names of all readable modules in the order of loading.
    pub(crate) order: Vec<Name>,
    pub(crate) unreadable: BTreeMap<Name, UnreadableManifest>,
    pub(crate) problems: Vec<Problem>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnreadableManifest {
    pub(crate) path: PathBuf,
    pub(crate) problem: LineProblem,
}

impl Project {
    /// Opens the sources of Odoo and the directories that hold the modules of the project.
    ///
    /// `odoo` is the directory with the package `odoo`: a clone of the repository or
    /// `site-packages` of an installed Odoo. Its own `addons` are added automatically.
    ///
    /// # Errors
    ///
    /// When `odoo` does not hold a supported Odoo or a directory cannot be listed. A broken
    /// module is not an error: see [`Snapshot::problems`].
    pub fn open<Addons>(odoo: impl AsRef<Path>, addons: Addons) -> Result<Self, Error>
    where
        Addons: IntoIterator,
        Addons::Item: AsRef<Path>,
    {
        Self::read(odoo.as_ref(), addons, None)
    }

    /// The same for sources whose `release.py` names no supported version, such as those of an
    /// intermediate one: they are read by the rules of `version`.
    ///
    /// # Errors
    ///
    /// The same as for [`Self::open`], but the version is not checked.
    pub fn open_as<Addons>(
        odoo: impl AsRef<Path>,
        addons: Addons,
        version: Version,
    ) -> Result<Self, Error>
    where
        Addons: IntoIterator,
        Addons::Item: AsRef<Path>,
    {
        Self::read(odoo.as_ref(), addons, Some(version))
    }

    fn read<Addons>(odoo: &Path, addons: Addons, version: Option<Version>) -> Result<Self, Error>
    where
        Addons: IntoIterator,
        Addons::Item: AsRef<Path>,
    {
        let addons: Vec<_> = addons
            .into_iter()
            .map(|path| absolute(path.as_ref()))
            .collect();
        let caches = Caches::default();
        let layout = Layout::read(&absolute(odoo), &addons, version, &caches.manifests)?;
        Ok(Self {
            addons,
            version,
            layout: Arc::new(layout),
            caches: Arc::new(caches),
        })
    }

    /// The version of Odoo.
    #[must_use]
    pub fn version(&self) -> Version {
        self.layout.version
    }

    /// Reads the files of all modules. Files that did not change since the previous snapshot of
    /// this project are not parsed again.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot::read(&self.layout, &self.caches.memory)
    }

    /// A value that changes when a Python file of the module, of its dependencies or of Odoo
    /// itself changes, appears or disappears. Only names, sizes and times of files are looked at,
    /// so it is much cheaper than a snapshot.
    ///
    /// Manifests count as they were when the project was opened or refreshed. The value may be
    /// stored and compared with the one of another process. Another version of the library gives
    /// another value. Every call lists the files of all dependencies again.
    ///
    /// # Errors
    ///
    /// The same as for [`Snapshot::view`].
    pub fn fingerprint(&self, module: &str) -> Result<u64, Error> {
        let module = self.layout.readable(module)?;
        Ok(self
            .layout
            .files_fingerprint(&self.layout.closure(&module.name)))
    }

    /// The same for the files that manifests name in `data`: together with [`Self::fingerprint`]
    /// it changes whenever groups or access rights may change.
    ///
    /// # Errors
    ///
    /// The same as for [`Snapshot::view`].
    pub fn data_fingerprint(&self, module: &str) -> Result<u64, Error> {
        let module = self.layout.readable(module)?;
        Ok(self
            .layout
            .data_fingerprint(&self.layout.closure(&module.name)))
    }

    /// Reads the manifests again, so that the next snapshot sees new and removed modules.
    ///
    /// # Errors
    ///
    /// The same as for [`Project::open`]; the project stays as it was.
    pub fn refresh(&mut self) -> Result<(), Error> {
        let layout = Layout::read(
            &self.layout.odoo,
            &self.addons,
            self.version,
            &self.caches.manifests,
        )?;
        if layout != *self.layout {
            self.layout = Arc::new(layout);
        }
        Ok(())
    }
}

impl Layout {
    /// Whether the same Python files are loaded in the same order. What the manifests say about
    /// files of data does not matter.
    pub(crate) fn gives_same_python(&self, other: &Self) -> bool {
        let module = |(this, other): (&Module, &Module)| {
            this.name == other.name
                && this.path == other.path
                && this.unavailable == other.unavailable
                && this.manifest.gives_same_python(&other.manifest)
        };
        ptr::eq(self, other)
            || (self.odoo == other.odoo
                && self.version == other.version
                && self.order == other.order
                && self.unreadable == other.unreadable
                && self
                    .modules
                    .values()
                    .zip(other.modules.values())
                    .all(module))
    }

    fn read(
        odoo: &Path,
        addons: &[PathBuf],
        version: Option<Version>,
        cache: &ManifestCache,
    ) -> Result<Self, Error> {
        let version = version.map_or_else(|| read_version(odoo), Ok)?;
        let mut scan = Scan::read(odoo, addons, version, cache)?;
        if !scan.modules.contains_key("base") {
            return Err(Error::NotOdoo {
                path: odoo.to_owned(),
            });
        }
        mark_unavailable(&mut scan.modules, &scan.unreadable, version);
        scan.problems.extend(unavailable_modules(&scan.modules));
        let real_paths = scan.real_paths.into_iter();
        Ok(Self {
            odoo: odoo.to_owned(),
            version,
            order: load_order(&scan.modules, version),
            modules: scan.modules,
            owners: real_paths.map(|(name, path)| (path, name)).collect(),
            unreadable: scan.unreadable,
            problems: scan.problems,
        })
    }

    /// The innermost module that holds a path without symbolic links.
    pub(crate) fn owner(&self, path: &Path) -> Option<&Name> {
        path.ancestors().find_map(|folder| self.owners.get(folder))
    }

    /// The module with this name.
    pub(crate) fn readable(&self, name: &str) -> Result<&Module, Error> {
        if let Some(broken) = self.unreadable.get(name) {
            return Err(Error::UnreadableManifest {
                path: broken.path.clone(),
                line: broken.problem.line,
                message: broken.problem.message.clone(),
            });
        }
        let unknown = || Error::UnknownModule { name: name.into() };
        self.modules.get(name).ok_or_else(unknown)
    }

    /// Why a module is not loaded; `None` when it is.
    pub(crate) fn unavailability(&self, name: &str) -> Option<Unavailability> {
        match self.modules.get(name) {
            Some(module) => module.unavailable.clone(),
            None => Some(modules::without_manifest(&self.unreadable, name)),
        }
    }

    /// The module and everything it depends on, with `base`. Names without a readable manifest
    /// are included too.
    pub(crate) fn closure(&self, name: &Name) -> BTreeSet<Name> {
        let base = "base".into();
        let mut found = BTreeSet::new();
        let mut waiting = vec![name, &base];
        while let Some(next) = waiting.pop() {
            if found.insert(next.clone())
                && let Some(module) = self.modules.get(next)
            {
                waiting.extend(&module.manifest.depends);
            }
        }
        found
    }
}

fn unavailable_modules(modules: &BTreeMap<Name, Module>) -> impl Iterator<Item = Problem> {
    modules.values().filter_map(|module| {
        Some(Problem::UnavailableModule {
            module: module.name.clone(),
            path: module.path.to_path_buf(),
            reason: module.unavailable.clone()?,
        })
    })
}

fn read_version(odoo: &Path) -> Result<Version, Error> {
    let path = odoo.join("odoo/release.py");
    let text = fs::read_to_string(&path).map_err(|_| Error::NotOdoo {
        path: odoo.to_owned(),
    })?;
    let series = parse_series(&text).ok_or_else(|| Error::NotOdoo {
        path: odoo.to_owned(),
    })?;
    Version::from_series(&series).ok_or(Error::UnsupportedVersion {
        path,
        version: series,
    })
}

/// The path from the root, so that a change of the current directory does not matter.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

pub(crate) fn real_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real_path(parent).join(name),
        _ => path.to_owned(),
    })
}
