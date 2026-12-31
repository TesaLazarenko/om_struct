// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values and arguments as objects of Python.

use om_struct::{Name, Value};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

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

pub(crate) fn texts(names: &[Name]) -> Vec<&str> {
    names.iter().map(|name| &**name).collect()
}
