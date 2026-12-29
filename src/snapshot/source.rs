// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the import of a dotted name finds on the disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::file_cache::Stamp;
use crate::text::Name;
use crate::threads;

/// Where a Python module is, at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// A package: the path of its `__init__.py`.
    Package(Arc<Path>, Stamp),
    /// A file.
    File(Arc<Path>, Stamp),
    /// A directory without `__init__.py`.
    Folder(Arc<Path>),
    /// Nothing at this path.
    Missing(Arc<Path>),
}

/// A file of Python with its state at one moment.
#[derive(Clone, Debug)]
pub(super) struct SourceFile {
    pub(super) path: Arc<Path>,
    pub(super) stamp: Stamp,
    /// Whether it is the `__init__.py` of a package.
    pub(super) is_package: bool,
}

/// Dotted names with what was found for them.
pub(super) type Sources = FxHashMap<Name, Source>;

impl Source {
    /// Looks for a module as Python does; `path` has no extension.
    pub(super) fn at(path: PathBuf) -> Self {
        let package = path.join("__init__.py");
        if let Some(stamp) = Stamp::of(&package) {
            return Self::Package(package.into(), stamp);
        }
        let mut file = path.clone().into_os_string();
        file.push(".py");
        let file = PathBuf::from(file);
        if let Some(stamp) = Stamp::of(&file) {
            return Self::File(file.into(), stamp);
        }
        if path.is_dir() {
            Self::Folder(path.into())
        } else {
            Self::Missing(path.into())
        }
    }

    /// The file to run; `None` for a folder and for what is missing.
    pub(super) fn file(&self) -> Option<SourceFile> {
        let (path, stamp, is_package) = match self {
            Self::Package(path, stamp) => (path, *stamp, true),
            Self::File(path, stamp) => (path, *stamp, false),
            Self::Folder(_) | Self::Missing(_) => return None,
        };
        Some(SourceFile {
            path: Arc::clone(path),
            stamp,
            is_package,
        })
    }

    /// Whether both are one file, whatever it holds.
    pub(super) fn is_same_file(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Package(path, _), Self::Package(other, _))
            | (Self::File(path, _), Self::File(other, _)) => path == other,
            _ => false,
        }
    }

    /// What is in the same place now, when it is not the same.
    fn changed(&self) -> Option<Self> {
        let place = match self {
            Self::Package(path, stamp) if Stamp::of(path) == Some(*stamp) => return None,
            Self::Package(path, _) => path.parent().unwrap_or(path).to_path_buf(),
            Self::File(path, _) => path.with_extension(""),
            Self::Folder(path) | Self::Missing(path) => path.to_path_buf(),
        };
        Some(Self::at(place)).filter(|now| now != self)
    }
}

/// The sources that are different now.
pub(super) fn changed(sources: &Sources) -> Vec<(Name, Source)> {
    const PART: usize = 64;
    let sources: Vec<_> = sources.iter().collect();
    let parts: Vec<_> = sources.chunks(PART).collect();
    let found = threads::map(&parts, |part| {
        let changed = part
            .iter()
            .filter_map(|(name, source)| Some(((*name).clone(), source.changed()?)));
        changed.collect::<Vec<_>>()
    });
    found.into_iter().flatten().collect()
}
