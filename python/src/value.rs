// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Plain data: values, places, signatures and reasons.

use std::ffi::OsString;

use om_struct::{Name, Value};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

use crate::errors;
use crate::kinds::Kind;

/// A value that needs running code: the text of the expression.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Computed {
    text: Name,
}

#[pymethods]
impl Computed {
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    fn __str__(&self) -> &str {
        &self.text
    }

    fn __repr__(&self) -> String {
        format!("Computed({})", Value::Str(self.text.clone()))
    }
}

/// The value as an object of Python; its computed parts are [`Computed`].
pub(crate) fn to_python<'py>(python: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    let items = |items: &[Value]| -> PyResult<Vec<Bound<'py, PyAny>>> {
        items.iter().map(|item| to_python(python, item)).collect()
    };
    match value {
        Value::None => Ok(python.None().into_bound(python)),
        Value::Bool(flag) => flag.into_bound_py_any(python),
        Value::Int(number) => number.into_bound_py_any(python),
        Value::Float(number) => number.into_bound_py_any(python),
        Value::Str(text) => text.into_bound_py_any(python),
        Value::List(parts) => Ok(PyList::new(python, items(parts)?)?.into_any()),
        Value::Tuple(parts) => Ok(PyTuple::new(python, items(parts)?)?.into_any()),
        Value::Dict(pairs) => {
            let dict = PyDict::new(python);
            let mut is_whole = true;
            for (key, value) in pairs {
                let entry = (to_python(python, key)?, to_python(python, value)?);
                is_whole &= dict.set_item(entry.0, entry.1).is_ok();
            }
            // Keys that cannot be hashed and equal texts of computed keys do not fit into a dict.
            let has_all =
                dict.len() == pairs.len() || pairs.iter().all(|(key, _)| key.is_literal());
            if is_whole && has_all {
                Ok(dict.into_any())
            } else {
                let text = value.to_string().into();
                Computed { text }.into_bound_py_any(python)
            }
        }
        Value::Computed(text) => Computed { text: text.clone() }.into_bound_py_any(python),
    }
}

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
        text.map_err(|error| errors::to_python(&error))
    }

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<Extent {}>", self.0)
    }
}

/// One argument of a call.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Argument(om_struct::Argument);

pub(crate) fn arguments(arguments: &[om_struct::Argument]) -> Vec<Argument> {
    arguments.iter().cloned().map(Argument).collect()
}

#[pymethods]
impl Argument {
    #[getter]
    fn name(&self) -> Option<&str> {
        self.0.name.as_deref()
    }

    #[getter]
    fn value<'py>(&self, python: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        to_python(python, &self.0.value)
    }

    fn __repr__(&self) -> String {
        let name = self
            .name()
            .map_or_else(String::new, |name| format!("{name}="));
        format!("<Argument {name}{}>", self.0.value)
    }
}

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
    fn kind(&self) -> Kind {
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

/// A decorator of a method.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct Decorator(om_struct::Decorator);

pub(crate) fn decorators(decorators: &[om_struct::Decorator]) -> Vec<Decorator> {
    decorators.iter().cloned().map(Decorator).collect()
}

#[pymethods]
impl Decorator {
    #[getter]
    fn name(&self) -> &str {
        &self.0.name
    }

    #[getter]
    fn arguments(&self) -> Vec<Argument> {
        arguments(&self.0.arguments)
    }

    /// Whether the call has `*args` or `**kwargs`.
    #[getter]
    fn has_unpack(&self) -> bool {
        self.0.has_unpack
    }

    fn __repr__(&self) -> String {
        format!("<Decorator {}>", self.0.name)
    }
}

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

    fn __str__(&self) -> String {
        self.0.to_string()
    }

    fn __repr__(&self) -> String {
        format!("<{}: {}>", self.0.kind(), self.0)
    }
}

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
