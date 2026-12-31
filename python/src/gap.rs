// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Reasons why an answer may be incomplete.

use std::ffi::OsString;

use pyo3::prelude::*;

/// A reason why an answer may be incomplete.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Gap(om_struct::Gap);

pub(crate) fn gaps(gaps: Vec<om_struct::Gap>) -> Vec<Gap> {
    gaps.into_iter().map(Gap).collect()
}

#[pymethods]
impl Gap {
    #[getter]
    fn kind(&self) -> &'static str {
        self.0.kind()
    }

    #[getter]
    fn module(&self) -> Option<&str> {
        self.0.module()
    }

    #[getter]
    fn path(&self) -> Option<OsString> {
        self.0.path().map(Into::into)
    }

    #[getter]
    fn line(&self) -> Option<u32> {
        self.0.line()
    }

    /// The record of `ComputedRecord` and `MissingRecord`.
    #[getter]
    fn record(&self) -> Option<&str> {
        self.0.record()
    }

    #[getter]
    fn field(&self) -> Option<&str> {
        self.0.field()
    }

    #[getter]
    fn missing(&self) -> Option<&str> {
        self.0.missing()
    }

    #[getter]
    fn class_name(&self) -> Option<&str> {
        self.0.class()
    }

    #[getter]
    fn method(&self) -> Option<&str> {
        self.0.method()
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<{}: {}>", self.0.kind(), self.0)
    }
}
