// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The answer to "does it exist".

use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;

use crate::gap::{Gap, gaps};
use crate::kinds::EnumMember;

/// One of three answers to "does it exist".
#[pyclass(frozen, module = "om_struct")]
pub(crate) struct Lookup {
    #[pyo3(get)]
    status: Py<PyAny>,
    gaps: Vec<om_struct::Gap>,
}

impl Lookup {
    pub(crate) fn new<T>(python: Python<'_>, lookup: om_struct::Lookup<T>) -> PyResult<Self> {
        let status = EnumMember::from(&lookup).into_pyobject(python)?.unbind();
        let gaps = match lookup {
            om_struct::Lookup::Unknown(gaps) => gaps,
            _ => Vec::new(),
        };
        Ok(Self { status, gaps })
    }
}

#[pymethods]
impl Lookup {
    /// Why the answer is unknown; empty for other answers.
    #[getter]
    fn gaps(&self) -> Vec<Gap> {
        gaps(self.gaps.clone())
    }

    /// Three answers do not fit into a truth value.
    #[expect(clippy::unused_self, reason = "a method of Python")]
    fn __bool__(&self) -> PyResult<bool> {
        Err(PyTypeError::new_err(
            "compare `status`: an answer may be unknown",
        ))
    }

    fn __repr__(&self, python: Python<'_>) -> PyResult<String> {
        let name: String = self.status.getattr(python, "name")?.extract(python)?;
        Ok(format!("<Lookup {name}>"))
    }
}
