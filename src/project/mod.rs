//! Directories, manifests and the version of Odoo.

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
use crate::snapshot::{FactsCache, Snapshot};
use crate::syntax::{SyntaxProblem, parse_manifest, parse_series};
use crate::text::Name;

/// Sources of Odoo together with directories of modules.
///
/// Opening reads only manifests. Files with models are read by [`Project::snapshot`].
#[derive(Clone, Debug)]
pub struct Project {
    addons: Vec<PathBuf>,
    layout: Arc<Layout>,
    cache: Arc<FactsCache>,
}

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
        let addons: Vec<_> = addons
            .into_iter()
            .map(|path| path.as_ref().to_owned())
            .collect();
        let layout = Layout::read(odoo.as_ref(), &addons)?;
        Ok(Self {
            addons,
            layout: Arc::new(layout),
            cache: Arc::default(),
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
        Snapshot::read(&self.layout, &self.cache)
    }

    /// Reads the manifests again, so that the next snapshot sees new and removed modules.
    ///
    /// # Errors
    ///
    /// The same as for [`Project::open`]; the project stays as it was.
    pub fn refresh(&mut self) -> Result<(), Error> {
        self.layout = Arc::new(Layout::read(&self.layout.odoo, &self.addons)?);
        Ok(())
    }
}

impl Layout {
    fn read(odoo: &Path, addons: &[PathBuf]) -> Result<Self, Error> {
        let version = read_version(odoo)?;
        let mut scan = Scan {
            version,
            ..Scan::default()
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

pub(crate) fn real_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

#[derive(Debug)]
struct Scan {
    version: Version,
    modules: BTreeMap<Name, Module>,
    unreadable: BTreeMap<Name, UnreadableManifest>,
    problems: Vec<Problem>,
}

impl Default for Scan {
    fn default() -> Self {
        Self {
            version: Version::V20,
            modules: BTreeMap::new(),
            unreadable: BTreeMap::new(),
            problems: Vec::new(),
        }
    }
}

impl Scan {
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
        names.sort();
        for name in names {
            self.module(root, name.into());
        }
        Ok(())
    }

    fn module(&mut self, root: &Path, name: Name) {
        let path = root.join(&*name);
        let manifest = path.join("__manifest__.py");
        if !manifest.is_file() {
            return;
        }
        if let Some(used) = self.used_path(&name) {
            self.problems.push(Problem::DuplicateModule {
                name,
                used,
                ignored: path,
            });
            return;
        }
        match read_manifest(&manifest) {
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

fn read_manifest(path: &Path) -> Result<crate::syntax::ManifestFacts, SyntaxProblem> {
    let bytes = fs::read(path).map_err(|error| SyntaxProblem {
        line: 1,
        message: error.to_string().into(),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| SyntaxProblem {
        line: 1,
        message: "the file is not UTF-8".into(),
    })?;
    parse_manifest(&text)
}
