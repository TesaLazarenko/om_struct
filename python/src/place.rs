// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Where something is written.

use std::ffi::OsString;

use pyo3::prelude::*;

use crate::errors;

/// Where something is written.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Location {
    #[pyo3(get)]
    path: OsString,
    #[pyo3(get)]
    line: u32,
    #[pyo3(get)]
    column: u32,
    span: om_struct::Span,
}

impl From<om_struct::Location<'_>> for Location {
    fn from(location: om_struct::Location<'_>) -> Self {
        Self {
            path: location.path().into(),
            line: location.line(),
            column: location.column(),
            span: location.span(),
        }
    }
}

#[pymethods]
impl Location {
    #[getter]
    fn span(&self) -> (u32, u32) {
        (self.span.start, self.span.end)
    }

    fn __str__(&self) -> String {
        format!("{}:{}", self.path.display(), self.line)
    }

    fn __repr__(&self) -> String {
        format!("<Location {}>", self.__str__())
    }
}

/// The lines of a definition.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Extent(pub(crate) om_struct::Extent);

#[pymethods]
impl Extent {
    #[getter]
    fn path(&self) -> OsString {
        self.0.path().into()
    }

    /// The first line, counted from 1.
    #[getter]
    fn start_line(&self) -> u32 {
        self.0.start_line()
    }

    /// The last line, which belongs to the definition too.
    #[getter]
    fn end_line(&self) -> u32 {
        self.0.end_line()
    }

    /// Reads these lines from the file.
    fn text(&self, python: Python<'_>) -> PyResult<String> {
        let text = python.detach(|| self.0.text());
        text.map_err(|error| errors::to_exception(&error))
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<Extent {}>", self.0)
    }
}
