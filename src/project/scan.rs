// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The search for modules in the directories of addons.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{ManifestCache, Module, UnreadableManifest, real_path};
use crate::error::Error;
use crate::file_cache::Stamp;
use crate::problem::Problem;
use crate::rules::Version;
use crate::syntax::{ManifestFacts, SyntaxProblem, parse_manifest};
use crate::text::Name;
use crate::threads;

pub(crate) const MANIFEST: &str = "__manifest__.py";

/// The modules of all directories. Of those with the same name the first one is taken.
#[derive(Debug, Default)]
pub(super) struct Scan {
    pub(super) modules: BTreeMap<Name, Module>,
    /// Paths of the modules without symbolic links.
    pub(super) real_paths: BTreeMap<Name, PathBuf>,
    pub(super) unreadable: BTreeMap<Name, UnreadableManifest>,
    pub(super) problems: Vec<Problem>,
}

/// A directory of modules.
struct Root {
    path: PathBuf,
    real_path: PathBuf,
}

/// Something in a directory of modules; it is a module when it holds a manifest.
struct Candidate {
    name: Name,
    path: PathBuf,
    is_link: bool,
}

type ReadManifest = Result<ManifestFacts, SyntaxProblem>;

impl Scan {
    pub(super) fn read(
        odoo: &Path,
        addons: &[PathBuf],
        version: Version,
        cache: &ManifestCache,
    ) -> Result<Self, Error> {
        let roots = roots(odoo, addons);
        let listed: Result<Vec<_>, _> = threads::map(&roots, candidates).into_iter().collect();
        let listed = listed?;
        let all: Vec<_> = listed.iter().flatten().collect();
        let mut manifests = threads::map(&all, |found| read_manifest(found, cache)).into_iter();
        let mut scan = Self::default();
        for (root, candidates) in roots.iter().zip(&listed) {
            let mut has_modules = false;
            for (found, manifest) in candidates.iter().zip(manifests.by_ref()) {
                if let Some(manifest) = manifest {
                    has_modules = true;
                    scan.add(root, found, manifest, version);
                }
            }
            if !has_modules {
                scan.problems.push(Problem::NoModules {
                    path: root.path.clone(),
                });
            }
        }
        Ok(scan)
    }

    fn add(&mut self, root: &Root, found: &Candidate, manifest: ReadManifest, version: Version) {
        let name = found.name.clone();
        if let Some(used) = self.used_path(&name) {
            self.problems.push(Problem::DuplicateModule {
                name,
                used: used.to_owned(),
                ignored: found.path.clone(),
            });
            return;
        }
        match manifest {
            Ok(manifest) => {
                self.real_paths.insert(name.clone(), found.real_path(root));
                self.modules.insert(name, module(found, manifest, version));
            }
            Err(problem) => {
                let path = found.path.join(MANIFEST);
                self.problems.push(Problem::UnreadableManifest {
                    module: name.clone(),
                    path: path.clone(),
                    line: problem.line,
                    message: problem.message.clone(),
                });
                self.unreadable
                    .insert(name, UnreadableManifest { path, problem });
            }
        }
    }

    fn used_path(&self, name: &str) -> Option<&Path> {
        let readable = self.modules.get(name).map(|module| &*module.path);
        readable.or_else(|| self.unreadable.get(name)?.path.parent())
    }
}

impl Candidate {
    fn real_path(&self, root: &Root) -> PathBuf {
        if self.is_link {
            real_path(&self.path)
        } else {
            root.real_path.join(&*self.name)
        }
    }
}

fn module(found: &Candidate, mut manifest: ManifestFacts, version: Version) -> Module {
    let is_base = &*found.name == "base";
    if manifest.depends.is_empty() && !is_base && version.empty_depends_means_base() {
        manifest.depends.push("base".into());
    }
    Module {
        name: found.name.clone(),
        path: found.path.as_path().into(),
        manifest,
        unavailable: None,
    }
}

/// The directories of modules in the order in which Odoo searches them.
fn roots(odoo: &Path, addons: &[PathBuf]) -> Vec<Root> {
    let mut paths = vec![odoo.join("odoo/addons")];
    paths.extend(addons.iter().cloned());
    let community = odoo.join("addons");
    if community.is_dir() {
        paths.push(community);
    }
    let real_paths = threads::map(&paths, |path| real_path(path));
    let roots = paths.into_iter().zip(real_paths);
    let mut seen = BTreeSet::new();
    roots
        .map(|(path, real_path)| Root { path, real_path })
        .filter(|root| seen.insert(root.real_path.clone()))
        .collect()
}

/// What may be a module in a directory, sorted by name.
fn candidates(root: &Root) -> Result<Vec<Candidate>, Error> {
    let unreadable = |error: io::Error| Error::UnreadableDirectory {
        path: root.path.clone(),
        message: error.to_string(),
    };
    let mut found = Vec::new();
    for entry in fs::read_dir(&root.path).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        // Python cannot import a package with a dot in its name.
        if let Ok(name) = entry.file_name().into_string()
            && !name.contains('.')
        {
            found.push(Candidate {
                path: root.path.join(&name),
                name: name.into(),
                is_link: entry.file_type().is_ok_and(|kind| kind.is_symlink()),
            });
        }
    }
    found.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(found)
}

/// The manifest of a module; `None` when this is not a module.
fn read_manifest(found: &Candidate, cache: &ManifestCache) -> Option<ReadManifest> {
    let path: Arc<Path> = found.path.join(MANIFEST).into();
    let stamp = Stamp::of(&path)?;
    Some(match cache.read(&path, stamp, parse) {
        Ok(manifest) => (*manifest).clone(),
        Err(error) => Err(SyntaxProblem {
            line: 1,
            message: error.to_string().into(),
        }),
    })
}

fn parse(bytes: Vec<u8>) -> ReadManifest {
    let text = String::from_utf8(bytes).map_err(|_| SyntaxProblem {
        line: 1,
        message: "the file is not UTF-8".into(),
    })?;
    parse_manifest(&text)
}
