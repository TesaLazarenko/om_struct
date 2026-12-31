// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records in files of data.

use om_struct::{Name, RecordAction, RecordDefinitionRef};
use pyo3::prelude::*;

use crate::definition::Module;
use crate::errors::lost;
use crate::place::{Extent, Location};
use crate::value::to_python;

/// One place in a file of data that creates or changes a group or an access right.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct RecordDefinition(om_struct::RecordDefinition);

pub(crate) fn record_definitions(records: &[RecordDefinitionRef<'_>]) -> Vec<RecordDefinition> {
    records.iter().map(RecordDefinition::from).collect()
}

impl From<&RecordDefinitionRef<'_>> for RecordDefinition {
    fn from(record: &RecordDefinitionRef<'_>) -> Self {
        Self(record.detach())
    }
}

impl RecordDefinition {
    fn get(&self) -> PyResult<RecordDefinitionRef<'_>> {
        self.0.get().ok_or_else(|| lost("a record"))
    }
}

#[pymethods]
impl RecordDefinition {
    /// The model of the record.
    #[getter]
    fn model(&self) -> PyResult<&str> {
        Ok(self.get()?.model())
    }

    /// The external id with its module.
    #[getter]
    fn xmlid(&self) -> PyResult<Option<&str>> {
        Ok(self.get()?.xmlid())
    }

    /// Whether the file calls `write` of an existing record.
    #[getter]
    fn is_write_call(&self) -> PyResult<bool> {
        Ok(self.get()?.action() == RecordAction::Write)
    }

    #[getter]
    fn module(&self) -> PyResult<Module> {
        let module = self.get()?.module();
        Ok(Module::new(self.0.snapshot(), module.name()))
    }

    #[getter]
    fn location(&self) -> PyResult<Location> {
        Ok(self.get()?.location().into())
    }

    #[getter]
    fn extent(&self) -> PyResult<Extent> {
        Ok(Extent(self.get()?.extent()))
    }

    /// A row of a CSV file with more or fewer cells than its header.
    #[getter]
    fn problem(&self) -> PyResult<Option<String>> {
        let problem = self.get()?.problem();
        Ok(problem.map(|problem| problem.message.to_string()))
    }

    /// The fields in source order.
    #[getter]
    fn fields(&self) -> PyResult<Vec<RecordField>> {
        let fields = self.get()?.fields();
        let fields = fields.iter().map(|field| RecordField {
            name: field.name().into(),
            value: field.value().clone(),
            line: field.line(),
            problem: field.problem().map(|problem| problem.message.clone()),
        });
        Ok(fields.collect())
    }

    fn __repr__(&self) -> PyResult<String> {
        let record = self.get()?;
        let xmlid = record.xmlid().unwrap_or("without an id");
        Ok(format!("<RecordDefinition {} {xmlid}>", record.model()))
    }
}

/// A field of a record as it is written.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct RecordField {
    name: Name,
    value: om_struct::RecordValue,
    line: u32,
    problem: Option<Name>,
}

#[pymethods]
impl RecordField {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    #[getter]
    fn value(&self) -> RecordValue {
        RecordValue(self.value.clone())
    }

    #[getter]
    fn line(&self) -> u32 {
        self.line
    }

    /// A syntax error in the expression or the domain.
    #[getter]
    fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn __repr__(&self) -> String {
        format!("<RecordField {}>", self.name)
    }
}

/// What a file of data gives to a field.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct RecordValue(om_struct::RecordValue);

#[pymethods]
impl RecordValue {
    #[getter]
    fn kind(&self) -> &'static str {
        match &self.0 {
            om_struct::RecordValue::Text(_) => "text",
            om_struct::RecordValue::Ref(_) => "ref",
            om_struct::RecordValue::Value(_) => "value",
            om_struct::RecordValue::Commands(_) => "commands",
            om_struct::RecordValue::ModelSearch(_) => "model_search",
            _ => "computed",
        }
    }

    /// The text, the external id, the name of the model or the expression.
    #[getter]
    fn text(&self) -> Option<&str> {
        match &self.0 {
            om_struct::RecordValue::Text(text)
            | om_struct::RecordValue::Ref(text)
            | om_struct::RecordValue::ModelSearch(text)
            | om_struct::RecordValue::Computed(text) => Some(text),
            _ => None,
        }
    }

    #[getter]
    fn value<'py>(&self, python: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        match &self.0 {
            om_struct::RecordValue::Value(value) => to_python(python, value).map(Some),
            _ => Ok(None),
        }
    }

    #[getter]
    fn commands(&self) -> Vec<LinkCommand> {
        match &self.0 {
            om_struct::RecordValue::Commands(commands) => {
                commands.iter().cloned().map(LinkCommand).collect()
            }
            _ => Vec::new(),
        }
    }

    fn __repr__(&self) -> String {
        match self.text() {
            Some(text) => format!("<RecordValue {} {text}>", self.kind()),
            None => format!("<RecordValue {}>", self.kind()),
        }
    }
}

/// One change of links with other records.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct LinkCommand(om_struct::LinkCommand);

#[pymethods]
impl LinkCommand {
    #[getter]
    fn kind(&self) -> &'static str {
        match self.0 {
            om_struct::LinkCommand::Link(_) => "link",
            om_struct::LinkCommand::Unlink(_) => "unlink",
            om_struct::LinkCommand::Clear => "clear",
            om_struct::LinkCommand::Set(_) => "set",
        }
    }

    #[getter]
    fn xmlids(&self) -> Vec<&str> {
        match &self.0 {
            om_struct::LinkCommand::Link(id) | om_struct::LinkCommand::Unlink(id) => vec![id],
            om_struct::LinkCommand::Clear => Vec::new(),
            om_struct::LinkCommand::Set(ids) => ids.iter().map(|id| &**id).collect(),
        }
    }

    fn __repr__(&self) -> String {
        format!("<LinkCommand {} {}>", self.kind(), self.xmlids().join(" "))
    }
}
