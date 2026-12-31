// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Exceptions.

use pyo3::exceptions::{PyException, PyRuntimeError};
use pyo3::{PyErr, create_exception};

create_exception!(
    om_struct,
    OmStructError,
    PyException,
    "Nothing can be answered."
);
create_exception!(
    om_struct,
    NotOdooError,
    OmStructError,
    "The directory does not hold Odoo."
);
create_exception!(
    om_struct,
    UnsupportedVersionError,
    OmStructError,
    "The version of Odoo is not supported."
);
create_exception!(
    om_struct,
    UnreadableDirectoryError,
    OmStructError,
    "A directory of modules cannot be listed."
);
create_exception!(
    om_struct,
    UnknownModuleError,
    OmStructError,
    "No directory has this module."
);
create_exception!(
    om_struct,
    UnreadableManifestError,
    OmStructError,
    "The manifest of the module cannot be read."
);

create_exception!(
    om_struct,
    ChangedFileError,
    OmStructError,
    "The file was changed or removed after the snapshot read it."
);

create_exception!(
    om_struct,
    UnreadableFileError,
    OmStructError,
    "The file cannot be read any more."
);

create_exception!(
    om_struct,
    UnknownGroupError,
    OmStructError,
    "No visible module has this group."
);

create_exception!(
    om_struct,
    ExclusiveGroupsError,
    OmStructError,
    "No user has these groups together."
);

pub(crate) fn to_exception(error: &om_struct::Error) -> PyErr {
    let message = error.to_string();
    match error {
        om_struct::Error::NotOdoo { .. } => NotOdooError::new_err(message),
        om_struct::Error::UnsupportedVersion { .. } => UnsupportedVersionError::new_err(message),
        om_struct::Error::UnreadableDirectory { .. } => UnreadableDirectoryError::new_err(message),
        om_struct::Error::UnknownModule { .. } => UnknownModuleError::new_err(message),
        om_struct::Error::UnreadableManifest { .. } => UnreadableManifestError::new_err(message),
        om_struct::Error::ChangedFile { .. } => ChangedFileError::new_err(message),
        om_struct::Error::UnreadableFile { .. } => UnreadableFileError::new_err(message),
        om_struct::Error::UnknownGroup { .. } => UnknownGroupError::new_err(message),
        om_struct::Error::ExclusiveGroups { .. } => ExclusiveGroupsError::new_err(message),
        _ => OmStructError::new_err(message),
    }
}

/// A view does not change, so what was found in it is found again.
pub(crate) fn lost(name: &str) -> PyErr {
    PyRuntimeError::new_err(format!("{name} disappeared from its view"))
}
