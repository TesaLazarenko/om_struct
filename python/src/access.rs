// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Access records and who sees a field.

use om_struct::{AccessRef, Name};
use pyo3::prelude::*;

use crate::decision::RecordFilter;
use crate::errors::lost;
use crate::gap::{Gap, gaps};
use crate::kinds::EnumMember;
use crate::place::Extent;
use crate::record::{RecordDefinition, record_definitions};
use crate::value::{texts, to_python};

/// A record of `ir.model.access`, `ir.rule` or `ir.access` after all its changes.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct AccessRecord {
    view: om_struct::View,
    record: om_struct::AccessRecord,
}

pub(crate) fn access_records<'v>(
    view: &om_struct::View,
    records: impl IntoIterator<Item = AccessRef<'v>>,
) -> Vec<AccessRecord> {
    let records = records.into_iter();
    records
        .map(|record| AccessRecord::new(view, record.detach()))
        .collect()
}

impl AccessRecord {
    pub(crate) fn new(view: &om_struct::View, record: om_struct::AccessRecord) -> Self {
        Self {
            view: view.clone(),
            record,
        }
    }

    fn get(&self) -> PyResult<AccessRef<'_>> {
        let record = self.record.get(&self.view);
        record.ok_or_else(|| lost("an access record"))
    }
}

#[pymethods]
impl AccessRecord {
    /// The external id.
    #[getter]
    fn xmlid(&self) -> PyResult<Option<&str>> {
        Ok(self.get()?.xmlid())
    }

    #[getter]
    fn name(&self) -> PyResult<&str> {
        Ok(self.get()?.name())
    }

    #[getter]
    fn role(&self) -> PyResult<EnumMember> {
        Ok(self.get()?.role().into())
    }

    /// The model; `None` when it is computed or not found.
    #[getter]
    fn model(&self) -> PyResult<Option<&str>> {
        Ok(self.get()?.model())
    }

    /// External ids of its groups.
    #[getter]
    fn groups(&self) -> PyResult<Vec<&str>> {
        Ok(self.get()?.groups().collect())
    }

    #[getter]
    fn operations(&self) -> PyResult<Vec<EnumMember>> {
        let operations = self.get()?.operations().iter();
        Ok(operations.copied().map(EnumMember::from).collect())
    }

    /// The operations whose flags code computes.
    #[getter]
    fn computed_operations(&self) -> PyResult<Vec<EnumMember>> {
        let operations = self.get()?.computed_operations().iter();
        Ok(operations.copied().map(EnumMember::from).collect())
    }

    /// The domain as it is written.
    #[getter]
    fn domain(&self) -> PyResult<Option<&str>> {
        Ok(self.get()?.domain())
    }

    /// The parsed domain.
    #[getter]
    fn conditions<'py>(&self, python: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let conditions = self.get()?.conditions();
        conditions.map(|value| to_python(python, value)).transpose()
    }

    /// Which records the domain lets through.
    #[getter]
    fn filter(&self) -> PyResult<RecordFilter> {
        Ok(RecordFilter::new(&self.view, self.get()?.filter()))
    }

    /// The conditions on access to other records.
    #[getter]
    fn asks(&self) -> PyResult<Vec<AccessCondition>> {
        let asks = self.get()?.asks().into_iter();
        let asks = asks.map(|condition| AccessCondition {
            field: condition.field().into(),
            model: condition.model().map(Name::from),
            operation: condition.operation(),
        });
        Ok(asks.collect())
    }

    /// Whether it is switched on; `None` when code decides that.
    #[getter]
    fn is_active(&self) -> PyResult<Option<bool>> {
        Ok(self.get()?.is_active())
    }

    /// The functions that name the record and write `active`.
    fn switches(&self, python: Python<'_>) -> PyResult<Vec<Extent>> {
        python.detach(|| Ok(self.get()?.switches().into_iter().map(Extent).collect()))
    }

    /// The places in files of data, the last change first.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<RecordDefinition>> {
        Ok(record_definitions(&self.get()?.definitions()))
    }

    /// Why the record may differ from the files.
    #[getter]
    fn gaps(&self) -> PyResult<Vec<Gap>> {
        Ok(gaps(self.get()?.gaps()))
    }

    fn __repr__(&self) -> PyResult<String> {
        let xmlid = self.xmlid()?.unwrap_or("without an id");
        Ok(format!("<AccessRecord {xmlid}>"))
    }
}

/// A condition on access to another record.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct AccessCondition {
    field: Name,
    model: Option<Name>,
    operation: om_struct::Operation,
}

#[pymethods]
impl AccessCondition {
    /// The field that leads to the other record.
    #[getter]
    fn field(&self) -> &str {
        &self.field
    }

    #[getter]
    fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    #[getter]
    fn operation(&self) -> EnumMember {
        self.operation.into()
    }

    fn __repr__(&self) -> String {
        format!("<AccessCondition {} {}>", self.operation, self.field)
    }
}

/// Which users see a field.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct Visibility(pub(crate) om_struct::Visibility);

#[pymethods]
impl Visibility {
    #[getter]
    fn kind(&self) -> &'static str {
        match self.0 {
            om_struct::Visibility::Everyone => "everyone",
            om_struct::Visibility::Nobody => "nobody",
            om_struct::Visibility::Groups { .. } => "groups",
            _ => "unknown",
        }
    }

    /// The user needs one of these; when there is none, everyone is let in.
    #[getter]
    fn any_of(&self) -> Vec<&str> {
        match &self.0 {
            om_struct::Visibility::Groups { any_of, .. } => texts(any_of),
            _ => Vec::new(),
        }
    }

    /// A user with one of these does not see the field.
    #[getter]
    fn none_of(&self) -> Vec<&str> {
        match &self.0 {
            om_struct::Visibility::Groups { none_of, .. } => texts(none_of),
            _ => Vec::new(),
        }
    }

    fn __repr__(&self) -> String {
        format!("<Visibility {}>", self.kind())
    }
}
