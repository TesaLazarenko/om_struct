// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Python bindings of `om_struct`.
//!
//! An object of Python cannot borrow, so it owns a cheap copy of a view or a snapshot together
//! with the names that find the same thing again.

mod access;
mod decision;
mod definition;
mod errors;
mod gap;
mod group;
mod kinds;
mod lookup;
mod place;
mod problem;
mod project;
mod record;
mod signature;
mod value;
mod view;

/// The compiled part of the package `om_struct`.
#[pyo3::pymodule]
mod _native {
    #[pymodule_export]
    #[expect(non_upper_case_globals, reason = "a name of Python")]
    const __version__: &str = env!("CARGO_PKG_VERSION");

    #[pymodule_export]
    use crate::access::{AccessCondition, AccessRecord, Visibility};
    #[pymodule_export]
    use crate::decision::{Decision, ParentDecision, RecordFilter};
    #[pymodule_export]
    use crate::definition::{
        Decorator, Definition, FieldFacts, MemberDefinition, MethodFacts, Module,
    };
    #[pymodule_export]
    use crate::errors::{
        ChangedFileError, ExclusiveGroupsError, NotOdooError, OmStructError, UnknownGroupError,
        UnknownModuleError, UnreadableDirectoryError, UnreadableFileError, UnreadableManifestError,
        UnsupportedVersionError,
    };
    #[pymodule_export]
    use crate::gap::Gap;
    #[pymodule_export]
    use crate::group::{Group, GroupField, GroupLink, GroupSwitch, GroupUse, RecordName};
    #[pymodule_export]
    use crate::lookup::Lookup;
    #[pymodule_export]
    use crate::place::{Extent, Location};
    #[pymodule_export]
    use crate::problem::Problem;
    #[pymodule_export]
    use crate::project::{Project, Snapshot};
    #[pymodule_export]
    use crate::record::{LinkCommand, RecordDefinition, RecordField, RecordValue};
    #[pymodule_export]
    use crate::signature::{Parameter, Signature};
    #[pymodule_export]
    use crate::value::{Argument, Computed};
    #[pymodule_export]
    use crate::view::{Attribute, Delegation, Field, Linearization, Method, Model, View};
}
