// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Errors that leave nothing to answer with.

use std::fmt;
use std::path::PathBuf;

use crate::rules::Version;
use crate::text::Name;

/// Why a project or a view cannot be opened or a text cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The directory does not hold the `odoo` package with `release.py` and the module `base`.
    NotOdoo {
        /// The directory that was given.
        path: PathBuf,
    },
    /// The version of Odoo is not supported.
    UnsupportedVersion {
        /// The `release.py` that names the version.
        path: PathBuf,
        /// The version in it.
        version: Name,
    },
    /// A directory cannot be listed.
    UnreadableDirectory {
        /// The directory.
        path: PathBuf,
        /// The reason given by the system.
        message: String,
    },
    /// No directory of modules has a module with this name.
    UnknownModule {
        /// The name that was asked for.
        name: Name,
    },
    /// The manifest of the module cannot be read, so its dependencies are not known.
    UnreadableManifest {
        /// The manifest.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
    /// The file was changed or removed after the snapshot read it.
    ChangedFile {
        /// The file.
        path: PathBuf,
    },
    /// The file is the same but cannot be read any more.
    UnreadableFile {
        /// The file.
        path: PathBuf,
        /// The reason given by the system.
        message: String,
    },
    /// No visible module has a group with this external id.
    UnknownGroup {
        /// The external id that was asked for.
        group: Name,
    },
    /// Both groups are named or implied, but a user can have only one of them.
    ExclusiveGroups {
        /// One of the groups.
        first: Name,
        /// The other one.
        second: Name,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOdoo { path } => {
                write!(
                    formatter,
                    "{} does not hold Odoo: expected odoo/release.py and odoo/addons/base",
                    path.display()
                )
            }
            Self::UnsupportedVersion { path, version } => {
                let [first, .., last] = Version::ALL;
                write!(
                    formatter,
                    "{}: Odoo {version} is not supported, only {first} to {last}",
                    path.display()
                )
            }
            Self::UnreadableDirectory { path, message }
            | Self::UnreadableFile { path, message } => {
                write!(formatter, "{}: {message}", path.display())
            }
            Self::UnknownModule { name } => {
                write!(
                    formatter,
                    "module {name} is not found in any addons directory"
                )
            }
            Self::UnreadableManifest {
                path,
                line,
                message,
            } => {
                write!(formatter, "{}:{line}: {message}", path.display())
            }
            Self::ChangedFile { path } => {
                write!(
                    formatter,
                    "{} was changed or removed after it was read, take a new snapshot",
                    path.display()
                )
            }
            Self::UnknownGroup { group } => {
                write!(
                    formatter,
                    "group {group} is not found in the modules of the view"
                )
            }
            Self::ExclusiveGroups { first, second } => {
                write!(
                    formatter,
                    "{first} and {second} exclude each other, no user has both"
                )
            }
        }
    }
}

impl std::error::Error for Error {}
