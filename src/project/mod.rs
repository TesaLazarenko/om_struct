// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Directories, manifests and the version of Odoo.

mod fingerprint;
mod modules;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use self::modules::Module;
pub use self::modules::Unavailability;
use self::modules::{load_order, mark_unavailable};
use crate::error::Error;
use crate::problem::Problem;
use crate::rules::Version;
use crate::snapshot::{FileCache, Snapshot, Stamp};
use crate::syntax::{FileFacts, ManifestFacts, SyntaxProblem, parse_manifest, parse_series};
use crate::text::Name;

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
    files: FileCache<FileFacts>,
}

/// Manifests of modules, or why they are not readable.
type ManifestCache = FileCache<Result<ManifestFacts, SyntaxProblem>>;

/// What the manifests say.
#[derive(Debug)]
pub(crate) struct Layout {
    /// The directory that holds the package `odoo`.
    pub(crate) odoo: PathBuf,
    pub(crate) version: Version,
    pub(crate) modules: BTreeMap<Name, Module>,
    /// Names of all readable modules in the order of loading.
    pub(crate) order: Vec<Name>,
    pub(crate) unreadable: BTreeMap<Name, UnreadableManifest>,
    pub(crate) problems: Vec<Problem>,
}

#[derive(Clone, Debug)]
pub(crate) struct UnreadableManifest {
    pub(crate) path: PathBuf,
    pub(crate) problem: SyntaxProblem,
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
        Snapshot::read(&self.layout, &self.caches.files)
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
        self.layout = Arc::new(layout);
        Ok(())
    }
}

impl Layout {
    fn read(
        odoo: &Path,
        addons: &[PathBuf],
        version: Option<Version>,
        cache: &ManifestCache,
    ) -> Result<Self, Error> {
        let version = version.map_or_else(|| read_version(odoo), Ok)?;
        let mut scan = Scan {
            version,
            cache,
            modules: BTreeMap::new(),
            unreadable: BTreeMap::new(),
            problems: Vec::new(),
        };
        for root in roots(odoo, addons) {
            scan.root(&root)?;
        }
        if !scan.modules.contains_key("base") {
            return Err(Error::NotOdoo {
                path: odoo.to_owned(),
            });
        }
        let unreadable: BTreeSet<_> = scan.unreadable.keys().cloned().collect();
        mark_unavailable(&mut scan.modules, &unreadable, version);
        scan.report_unavailable();
        Ok(Self {
            odoo: odoo.to_owned(),
            version,
            order: load_order(&scan.modules, version),
            modules: scan.modules,
            unreadable: scan.unreadable,
            problems: scan.problems,
        })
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
            None if self.unreadable.contains_key(name) => Some(Unavailability::UnreadableManifest),
            None => Some(Unavailability::Missing),
        }
    }

    /// The module and everything it depends on, with `base`. Names without a readable manifest
    /// are included too.
    pub(crate) fn closure(&self, name: &Name) -> BTreeSet<Name> {
        let mut found = BTreeSet::new();
        let mut waiting = vec![name.clone(), "base".into()];
        while let Some(next) = waiting.pop() {
            if let Some(module) = self.modules.get(&next)
                && !found.contains(&next)
            {
                waiting.extend(module.manifest.depends.iter().cloned());
            }
            found.insert(next);
        }
        found
    }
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

/// The directories of modules in the order in which Odoo searches them.
fn roots(odoo: &Path, addons: &[PathBuf]) -> Vec<PathBuf> {
    let mut candidates = vec![odoo.join("odoo/addons")];
    candidates.extend(addons.iter().cloned());
    let community = odoo.join("addons");
    if community.is_dir() {
        candidates.push(community);
    }
    let mut seen = BTreeSet::new();
    candidates.retain(|path| seen.insert(real_path(path)));
    candidates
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

#[derive(Debug)]
struct Scan<'c> {
    version: Version,
    cache: &'c ManifestCache,
    modules: BTreeMap<Name, Module>,
    unreadable: BTreeMap<Name, UnreadableManifest>,
    problems: Vec<Problem>,
}

impl Scan<'_> {
    fn root(&mut self, root: &Path) -> Result<(), Error> {
        let unreadable = |error: io::Error| Error::UnreadableDirectory {
            path: root.to_owned(),
            message: error.to_string(),
        };
        let entries = fs::read_dir(root).map_err(unreadable)?;
        let mut names = Vec::new();
        for entry in entries {
            names.extend(entry.map_err(unreadable)?.file_name().into_string());
        }
        // Python cannot import a package with a dot in its name.
        names.retain(|name| !name.contains('.'));
        names.sort();
        let mut has_modules = false;
        for name in names {
            has_modules |= self.module(root, name.into());
        }
        if !has_modules {
            self.problems.push(Problem::NoModules {
                path: root.to_owned(),
            });
        }
        Ok(())
    }

    /// Reads one directory; `false` when it is not a module.
    fn module(&mut self, root: &Path, name: Name) -> bool {
        let path = root.join(&*name);
        let manifest = path.join("__manifest__.py");
        let Some(stamp) = Stamp::of(&manifest) else {
            return false;
        };
        if let Some(used) = self.used_path(&name) {
            self.problems.push(Problem::DuplicateModule {
                name,
                used,
                ignored: path,
            });
            return true;
        }
        match self.manifest(&manifest, stamp) {
            Ok(mut facts) => {
                if facts.depends.is_empty()
                    && &*name != "base"
                    && self.version.empty_depends_means_base()
                {
                    facts.depends.push("base".into());
                }
                let module = Module {
                    name: name.clone(),
                    real_path: real_path(&path),
                    path: path.into(),
                    manifest: facts,
                    unavailable: None,
                };
                self.modules.insert(name, module);
            }
            Err(problem) => {
                self.problems.push(Problem::UnreadableManifest {
                    module: name.clone(),
                    path: manifest.clone(),
                    line: problem.line,
                    message: problem.message.clone(),
                });
                self.unreadable.insert(
                    name,
                    UnreadableManifest {
                        path: manifest,
                        problem,
                    },
                );
            }
        }
        true
    }

    fn manifest(&self, path: &Path, stamp: Stamp) -> Result<ManifestFacts, SyntaxProblem> {
        let read = self.cache.read(path, stamp, read_manifest);
        let manifest = read.map_err(|error| SyntaxProblem {
            line: 1,
            message: error.to_string().into(),
        })?;
        (*manifest).clone()
    }

    fn used_path(&self, name: &str) -> Option<PathBuf> {
        let readable = self
            .modules
            .get(name)
            .map(|module| module.path.to_path_buf());
        readable.or_else(|| {
            let broken = self.unreadable.get(name)?;
            broken.path.parent().map(Path::to_owned)
        })
    }

    fn report_unavailable(&mut self) {
        for module in self.modules.values() {
            if let Some(reason) = &module.unavailable {
                self.problems.push(Problem::UnavailableModule {
                    module: module.name.clone(),
                    path: module.path.to_path_buf(),
                    reason: reason.clone(),
                });
            }
        }
    }
}

fn read_manifest(bytes: Vec<u8>) -> Result<ManifestFacts, SyntaxProblem> {
    let text = String::from_utf8(bytes).map_err(|_| SyntaxProblem {
        line: 1,
        message: "the file is not UTF-8".into(),
    })?;
    parse_manifest(&text)
}
