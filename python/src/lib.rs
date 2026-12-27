// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Python bindings of `om_struct`.
//!
//! An object of Python cannot borrow, so it owns a cheap copy of a view or a snapshot together
//! with the names that find the same thing again.

mod definition;
mod errors;
mod kinds;
mod model;
mod project;
mod value;

/// The compiled part of the package `om_struct`.
#[pyo3::pymodule]
mod _native {
    #[pymodule_export]
    #[expect(non_upper_case_globals, reason = "a name of Python")]
    const __version__: &str = env!("CARGO_PKG_VERSION");

    #[pymodule_export]
    use crate::definition::{Definition, FieldFacts, MemberDefinition, MethodFacts, Module};
    #[pymodule_export]
    use crate::errors::{
        ChangedFileError, NotOdooError, OmStructError, UnknownModuleError,
        UnreadableDirectoryError, UnreadableFileError, UnreadableManifestError,
        UnsupportedVersionError,
    };
    #[pymodule_export]
    use crate::model::{Attribute, Delegation, Field, Linearization, Lookup, Method, Model, View};
    #[pymodule_export]
    use crate::project::{Project, Snapshot};
    #[pymodule_export]
    use crate::value::{
        Argument, Computed, Decorator, Extent, Gap, Location, Parameter, Problem, Signature,
    };
}
