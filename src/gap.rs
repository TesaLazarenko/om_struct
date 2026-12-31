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
    /// Code gives a field of a group or an access record its value, or a field of a model its
    /// `groups`.
    ComputedRecord {
        /// The external id, or `model.field`.
        record: Name,
        /// The field of the record.
        field: Name,
        /// The file.
        path: PathBuf,
        /// The line.
        line: u32,
    },
    /// A model overrides a method that decides about access.
    AccessInCode {
        /// The dotted name of the class.
        class: Name,
        /// The method.
        method: Name,
    },
    /// An install hook or a file of data runs code that changes groups or access records, or a file
    /// deletes them.
    RecordsChangedByCode {
        /// The file.
        path: PathBuf,
        /// The line of the function or the tag.
        line: u32,
    },
    /// A file of data names a record that the view does not have.
    MissingRecord {
        /// The external id of the record that names it.
        record: Name,
        /// The external id that is not found.
        missing: Name,
        /// The file.
        path: PathBuf,
        /// The line.
        line: u32,
    },
    /// A file of data changes a record of another module that the view does not have.
    ChangeOfMissingRecord {
        /// The module that changes it.
        module: Name,
        /// The external id that is not found.
        missing: Name,
        /// The file.
        path: PathBuf,
        /// The line.
        line: u32,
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
            Self::ComputedRecord {
                record,
                field,
                path,
                line,
            } => {
                let path = path.display();
                write!(
                    formatter,
                    "{path}:{line}: code computes {field} of {record}"
                )
            }
            Self::AccessInCode { class, method } => {
                write!(formatter, "{class}.{method} decides access in code")
            }
            Self::RecordsChangedByCode { path, line } => {
                write!(
                    formatter,
                    "{}:{line}: code changes groups or access records",
                    path.display()
                )
            }
            Self::MissingRecord {
                record,
                missing,
                path,
                line,
            } => {
                write!(
                    formatter,
                    "{}:{line}: {record} refers to {missing}, which no visible module has",
                    path.display()
                )
            }
            Self::ChangeOfMissingRecord {
                module,
                missing,
                path,
                line,
            } => {
                write!(
                    formatter,
                    "{}:{line}: {module} changes {missing}, which no visible module has",
                    path.display()
                )
            }
        }
    }
}

/// What each kind of gap knows.
#[derive(Default)]
struct Parts<'g> {
    kind: &'static str,
    module: Option<&'g str>,
    path: Option<&'g Path>,
    line: Option<u32>,
    record: Option<&'g str>,
    field: Option<&'g str>,
    missing: Option<&'g str>,
    class: Option<&'g str>,
    method: Option<&'g str>,
}

impl Parts<'_> {
    fn of(kind: &'static str) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }
}

impl Gap {
    fn parts(&self) -> Parts<'_> {
        match self {
            Self::UnavailableModule { module, .. } => Parts {
                module: Some(module),
                ..Parts::of("UnavailableModule")
            },
            Self::UnreadableFile { path, line, .. } => Parts {
                path: Some(path),
                line: Some(*line),
                ..Parts::of("UnreadableFile")
            },
            Self::DynamicModel { class } => Parts {
                class: Some(class),
                ..Parts::of("DynamicModel")
            },
            Self::UnresolvedBase { class, .. } => Parts {
                class: Some(class),
                ..Parts::of("UnresolvedBase")
            },
            Self::RuntimeMembers { class } => Parts {
                class: Some(class),
                ..Parts::of("RuntimeMembers")
            },
            Self::ComputedMember { class, .. } => Parts {
                class: Some(class),
                ..Parts::of("ComputedMember")
            },
            Self::PatchedRegistry { module, path } => Parts {
                module: Some(module),
                path: Some(path),
                ..Parts::of("PatchedRegistry")
            },
            Self::MissingParent { .. } => Parts::of("MissingParent"),
            Self::InheritanceConflict { .. } => Parts::of("InheritanceConflict"),
            Self::AbstractModelField { field } => Parts {
                field: Some(field),
                ..Parts::of("AbstractModelField")
            },
            Self::DatabaseName { .. } => Parts::of("DatabaseName"),
            Self::ComputedRecord {
                record,
                field,
                path,
                line,
            } => Parts {
                record: Some(record),
                field: Some(field),
                path: Some(path),
                line: Some(*line),
                ..Parts::of("ComputedRecord")
            },
            Self::AccessInCode { class, method } => Parts {
                class: Some(class),
                method: Some(method),
                ..Parts::of("AccessInCode")
            },
            Self::RecordsChangedByCode { path, line } => Parts {
                path: Some(path),
                line: Some(*line),
                ..Parts::of("RecordsChangedByCode")
            },
            Self::MissingRecord {
                record,
                missing,
                path,
                line,
            } => Parts {
                record: Some(record),
                missing: Some(missing),
                path: Some(path),
                line: Some(*line),
                ..Parts::of("MissingRecord")
            },
            Self::ChangeOfMissingRecord {
                module,
                missing,
                path,
                line,
            } => Parts {
                module: Some(module),
                missing: Some(missing),
                path: Some(path),
                line: Some(*line),
                ..Parts::of("ChangeOfMissingRecord")
            },
        }
    }

    /// The name of the kind: `MissingParent`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.parts().kind
    }

    /// The module at fault.
    #[must_use]
    pub fn module(&self) -> Option<&str> {
        self.parts().module
    }

    /// The file at fault.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.parts().path
    }

    /// The line at fault, counted from 1.
    #[must_use]
    pub fn line(&self) -> Option<u32> {
        self.parts().line
    }

    /// The group or the access record at fault by its external id.
    #[must_use]
    pub fn record(&self) -> Option<&str> {
        self.parts().record
    }

    /// The field that code computes.
    #[must_use]
    pub fn field(&self) -> Option<&str> {
        self.parts().field
    }

    /// The external id that is not found.
    #[must_use]
    pub fn missing(&self) -> Option<&str> {
        self.parts().missing
    }

    /// The dotted name of the class at fault.
    #[must_use]
    pub fn class(&self) -> Option<&str> {
        self.parts().class
    }

    /// The method that decides about access.
    #[must_use]
    pub fn method(&self) -> Option<&str> {
        self.parts().method
    }
}
