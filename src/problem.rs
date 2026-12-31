// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Findings about the sources themselves.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::project::Unavailability;
use crate::text::Name;

/// Something wrong with modules or files that does not stop the reading.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Problem {
    /// Two addons directories have a module with one name; Odoo uses the first.
    DuplicateModule {
        /// The name.
        name: Name,
        /// The module that is used.
        used: PathBuf,
        /// The module that is not.
        ignored: PathBuf,
    },
    /// An addons directory without a single module: perhaps the path of a module itself or of the
    /// directory above was given.
    NoModules {
        /// The directory.
        path: PathBuf,
    },
    /// A manifest cannot be read, so the module has no view.
    UnreadableManifest {
        /// The module.
        module: Name,
        /// The manifest.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
    /// Odoo would not load the module.
    UnavailableModule {
        /// The module.
        module: Name,
        /// Its directory.
        path: PathBuf,
        /// Why.
        reason: Unavailability,
    },
    /// A Python file is broken or imports modules that cannot be followed; the rest is still used.
    UnreadableFile {
        /// The file.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
    /// A manifest names a file of data that does not exist, so Odoo cannot install the module.
    MissingDataFile {
        /// The module.
        module: Name,
        /// The file.
        path: PathBuf,
    },
}

impl Problem {
    /// The name of the kind: `DuplicateModule`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::DuplicateModule { .. } => "DuplicateModule",
            Self::NoModules { .. } => "NoModules",
            Self::UnreadableManifest { .. } => "UnreadableManifest",
            Self::UnavailableModule { .. } => "UnavailableModule",
            Self::UnreadableFile { .. } => "UnreadableFile",
            Self::MissingDataFile { .. } => "MissingDataFile",
        }
    }

    /// The module that the problem is about.
    #[must_use]
    pub fn module(&self) -> Option<&str> {
        match self {
            Self::DuplicateModule { name, .. } => Some(name),
            Self::UnreadableManifest { module, .. }
            | Self::UnavailableModule { module, .. }
            | Self::MissingDataFile { module, .. } => Some(module),
            Self::NoModules { .. } | Self::UnreadableFile { .. } => None,
        }
    }

    /// The file or the directory to look at.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::DuplicateModule { ignored, .. } => ignored,
            Self::NoModules { path }
            | Self::UnreadableManifest { path, .. }
            | Self::UnavailableModule { path, .. }
            | Self::UnreadableFile { path, .. }
            | Self::MissingDataFile { path, .. } => path,
        }
    }

    /// The line, counted from 1.
    #[must_use]
    pub fn line(&self) -> Option<u32> {
        match self {
            Self::UnreadableManifest { line, .. } | Self::UnreadableFile { line, .. } => {
                Some(*line)
            }
            Self::DuplicateModule { .. }
            | Self::NoModules { .. }
            | Self::UnavailableModule { .. }
            | Self::MissingDataFile { .. } => None,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateModule {
                name,
                used,
                ignored,
            } => write!(
                formatter,
                "{}: module {name} is already used from {}",
                ignored.display(),
                used.display()
            ),
            Self::NoModules { path } => write!(
                formatter,
                "{}: no directory in it has a __manifest__.py, so it gives no modules",
                path.display()
            ),
            Self::UnreadableManifest {
                path,
                line,
                message,
                ..
            }
            | Self::UnreadableFile {
                path,
                line,
                message,
            } => {
                write!(formatter, "{}:{line}: {message}", path.display())
            }
            Self::MissingDataFile { module, path } => write!(
                formatter,
                "{}: the manifest of {module} names this file, but it does not exist",
                path.display()
            ),
            Self::UnavailableModule {
                module,
                path,
                reason,
            } => {
                write!(
                    formatter,
                    "{}: module {module} is not loaded: {reason}",
                    path.display()
                )
            }
        }
    }
}
