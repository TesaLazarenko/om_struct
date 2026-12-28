// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of methods.

use om_struct::Value;
use pyo3::prelude::*;

use crate::kinds::EnumMember;
use crate::value::to_python;

/// One parameter of a method.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Parameter(om_struct::Parameter);

#[pymethods]
impl Parameter {
    #[getter]
    fn name(&self) -> &str {
        &self.0.name
    }

    #[getter]
    fn kind(&self) -> EnumMember {
        self.0.kind.into()
    }

    #[getter]
    fn has_default(&self) -> bool {
        self.0.default.is_some()
    }

    #[getter]
    fn default<'py>(&self, python: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_python(python, self.0.default.as_ref().unwrap_or(&Value::None))
    }

    #[getter]
    fn annotation(&self) -> Option<&str> {
        self.0.annotation.as_deref()
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<Parameter {}>", self.0)
    }
}

/// The parameters of a method as they are written.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Signature(om_struct::Signature);

impl From<&om_struct::Signature> for Signature {
    fn from(signature: &om_struct::Signature) -> Self {
        Self(signature.clone())
    }
}

#[pymethods]
impl Signature {
    #[getter]
    fn parameters(&self) -> Vec<Parameter> {
        let parameters = self.0.parameters().iter();
        parameters.cloned().map(Parameter).collect()
    }

    #[getter]
    fn returns(&self) -> Option<&str> {
        self.0.returns()
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<Signature {}>", self.0)
    }
}
