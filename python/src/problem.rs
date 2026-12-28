// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Findings about the sources themselves.

use std::ffi::OsString;

use pyo3::prelude::*;

/// Something wrong with modules or files.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Problem(om_struct::Problem);

pub(crate) fn problems(problems: Vec<om_struct::Problem>) -> Vec<Problem> {
    problems.into_iter().map(Problem).collect()
}

#[pymethods]
impl Problem {
    #[getter]
    fn kind(&self) -> &'static str {
        self.0.kind()
    }

    #[getter]
    fn module(&self) -> Option<&str> {
        self.0.module()
    }

    #[getter]
    fn path(&self) -> OsString {
        self.0.path().into()
    }

    #[getter]
    fn line(&self) -> Option<u32> {
        self.0.line()
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<{}: {}>", self.0.kind(), self.0)
    }
}
