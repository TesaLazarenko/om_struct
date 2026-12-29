// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Reasons why an answer may be incomplete.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::project::Unavailability;
use crate::text::Name;

/// Something that the sources do not tell.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Gap {
    /// A dependency is not loaded, so everything it defines is missing.
    UnavailableModule {
        /// The dependency.
        module: Name,
        /// Why it is not loaded.
        reason: Unavailability,
    },
    /// A file is broken or imports modules that cannot be followed.
    UnreadableFile {
        /// The file.
        path: PathBuf,
        /// The line of the problem.
        line: u32,
        /// What is wrong.
        message: Name,
    },
    /// `_name`, `_inherit` or `_inherits` of a class is computed.
    DynamicModel {
        /// The dotted name of the class.
        class: Name,
    },
    /// A Python base class is not found.
    UnresolvedBase {
        /// The dotted name of the class.
        class: Name,
        /// The base as it is written.
        base: Name,
    },
    /// Code adds members to a class, also from another file.
    RuntimeMembers {
        /// The dotted name of the class.
        class: Name,
    },
    /// The name is an attribute that gets its value from code: a field or a method perhaps.
    ComputedMember {
        /// The dotted name of the class.
        class: Name,
        /// The name.
        name: Name,
    },
    /// A module replaces the functions of Odoo that build models.
    PatchedRegistry {
        /// The module.
        module: Name,
        /// The file that does it.
        path: PathBuf,
    },
    /// `_inherit` or `_inherits` names a model that no visible module declares.
    MissingParent {
        /// The model that inherits.
        model: Name,
        /// The model that is not found.
        parent: Name,
    },
    /// The model inherits from itself or its bases have no common order.
    InheritanceConflict {
        /// The model.
        model: Name,
    },
    /// The field is added to regular models but not to this abstract one.
    AbstractModelField {
        /// The field.
        field: Name,
    },
    /// The name belongs to fields and models created in the database.
    DatabaseName {
        /// The name.
        name: Name,
    },
}

impl fmt::Display for Gap {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnavailableModule { module, reason } => {
                write!(formatter, "module {module} is not loaded: {reason}")
            }
            Self::UnreadableFile {
                path,
                line,
                message,
            } => {
                write!(formatter, "{}:{line}: {message}", path.display())
            }
            Self::DynamicModel { class } => {
                write!(
                    formatter,
                    "{class} computes the name of its model or its parents"
                )
            }
            Self::UnresolvedBase { class, base } => {
                write!(formatter, "the base {base} of {class} is not found")
            }
            Self::RuntimeMembers { class } => {
                write!(formatter, "code adds members to {class} at run time")
            }
            Self::ComputedMember { class, name } => {
                write!(formatter, "code computes what {name} of {class} is")
            }
            Self::PatchedRegistry { module, path } => {
                write!(
                    formatter,
                    "{}: {module} changes how models are built",
                    path.display()
                )
            }
            Self::MissingParent { model, parent } => {
                write!(
                    formatter,
                    "{model} inherits from {parent}, which no visible module has"
                )
            }
            Self::InheritanceConflict { model } => {
                write!(formatter, "the bases of {model} have no consistent order")
            }
            Self::AbstractModelField { field } => {
                write!(formatter, "{field} exists only in models with a table")
            }
            Self::DatabaseName { name } => {
                write!(formatter, "{name} may be created in the database")
            }
        }
    }
}

impl Gap {
    /// The name of the kind: `MissingParent`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::UnavailableModule { .. } => "UnavailableModule",
            Self::UnreadableFile { .. } => "UnreadableFile",
            Self::DynamicModel { .. } => "DynamicModel",
            Self::UnresolvedBase { .. } => "UnresolvedBase",
            Self::RuntimeMembers { .. } => "RuntimeMembers",
            Self::ComputedMember { .. } => "ComputedMember",
            Self::PatchedRegistry { .. } => "PatchedRegistry",
            Self::MissingParent { .. } => "MissingParent",
            Self::InheritanceConflict { .. } => "InheritanceConflict",
            Self::AbstractModelField { .. } => "AbstractModelField",
            Self::DatabaseName { .. } => "DatabaseName",
        }
    }

    /// The module at fault.
    #[must_use]
    pub fn module(&self) -> Option<&str> {
        match self {
            Self::UnavailableModule { module, .. } | Self::PatchedRegistry { module, .. } => {
                Some(module)
            }
            Self::UnreadableFile { .. }
            | Self::DynamicModel { .. }
            | Self::UnresolvedBase { .. }
            | Self::RuntimeMembers { .. }
            | Self::ComputedMember { .. }
            | Self::MissingParent { .. }
            | Self::InheritanceConflict { .. }
            | Self::AbstractModelField { .. }
            | Self::DatabaseName { .. } => None,
        }
    }

    /// The file at fault.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::UnreadableFile { path, .. } | Self::PatchedRegistry { path, .. } => Some(path),
            Self::UnavailableModule { .. }
            | Self::DynamicModel { .. }
            | Self::UnresolvedBase { .. }
            | Self::RuntimeMembers { .. }
            | Self::ComputedMember { .. }
            | Self::MissingParent { .. }
            | Self::InheritanceConflict { .. }
            | Self::AbstractModelField { .. }
            | Self::DatabaseName { .. } => None,
        }
    }

    /// The line at fault, counted from 1.
    #[must_use]
    pub fn line(&self) -> Option<u32> {
        match self {
            Self::UnreadableFile { line, .. } => Some(*line),
            Self::UnavailableModule { .. }
            | Self::PatchedRegistry { .. }
            | Self::DynamicModel { .. }
            | Self::UnresolvedBase { .. }
            | Self::RuntimeMembers { .. }
            | Self::ComputedMember { .. }
            | Self::MissingParent { .. }
            | Self::InheritanceConflict { .. }
            | Self::AbstractModelField { .. }
            | Self::DatabaseName { .. } => None,
        }
    }
}
