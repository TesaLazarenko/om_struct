// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What users may do.

use om_struct::{Denial, Name, Operation, Outcome};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::access::{AccessRecord, access_records};
use crate::errors::{lost, to_exception};
use crate::gap::{Gap, gaps};
use crate::group::Group;
use crate::kinds::EnumMember;
use crate::view::Model;

/// The answer about one operation with everything that it is made of.
///
/// It keeps the question and asks it again, which is cheap.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Decision {
    model: Model,
    operation: Operation,
    groups: Vec<String>,
    outcome: Outcome,
    /// The way from the asked model to a parent of `_inherits`: positions in `parents`.
    path: Vec<usize>,
}

impl Decision {
    pub(crate) fn new(model: &Model, operation: &str, groups: Vec<String>) -> PyResult<Self> {
        let unknown = || PyValueError::new_err(format!("unknown operation: {operation}"));
        let mut decision = Self {
            model: model.clone(),
            operation: Operation::from_name(operation).ok_or_else(unknown)?,
            groups,
            outcome: Outcome::Unknown,
            path: Vec::new(),
        };
        decision.outcome = decision.read(|found| found.outcome().clone())?;
        Ok(decision)
    }

    fn read<T>(&self, answer: impl FnOnce(&om_struct::Decision<'_>) -> T) -> PyResult<T> {
        let groups: Vec<_> = self.groups.iter().map(String::as_str).collect();
        let decision = self.model.get()?.decision(self.operation, &groups);
        let decision = decision.map_err(|error| to_exception(&error))?;
        let mut current = &decision;
        for position in &self.path {
            let parent = current.parents().get(*position);
            current = parent.ok_or_else(|| lost("a parent"))?.decision();
        }
        Ok(answer(current))
    }

    fn records(
        &self,
        list: impl FnOnce(&om_struct::Decision<'_>) -> Vec<om_struct::AccessRecord>,
    ) -> PyResult<Vec<AccessRecord>> {
        let records = self.read(list)?.into_iter();
        Ok(records
            .map(|record| AccessRecord::new(&self.model.view, record))
            .collect())
    }
}

fn detached(records: &[om_struct::AccessRef<'_>]) -> Vec<om_struct::AccessRecord> {
    records.iter().map(om_struct::AccessRef::detach).collect()
}

#[pymethods]
impl Decision {
    /// Whether the operation is allowed for some records; `None` when code decides that.
    #[getter]
    fn allowed(&self) -> Option<bool> {
        match self.outcome {
            Outcome::Allowed(_) => Some(true),
            Outcome::Denied(_) => Some(false),
            _ => None,
        }
    }

    /// Which records pass; `None` when the operation is not allowed or not known.
    #[getter]
    fn filter(&self) -> Option<RecordFilter> {
        match &self.outcome {
            Outcome::Allowed(filter) => Some(RecordFilter::new(&self.model.view, filter.clone())),
            _ => None,
        }
    }

    /// What is missing.
    #[getter]
    fn denial(&self) -> Option<&'static str> {
        match &self.outcome {
            Outcome::Denied(Denial::Parent(_)) => Some("parent"),
            Outcome::Denied(Denial::Creation(_)) => Some("creation"),
            Outcome::Denied(_) => Some("no_grant"),
            _ => None,
        }
    }

    /// The parent model that is closed.
    #[getter]
    fn denied_by(&self) -> Option<&str> {
        match &self.outcome {
            Outcome::Denied(Denial::Parent(model) | Denial::Creation(model)) => Some(model),
            _ => None,
        }
    }

    #[getter]
    fn operation(&self) -> EnumMember {
        self.operation.into()
    }

    /// The access records that allow the operation to these groups.
    #[getter]
    fn grants(&self) -> PyResult<Vec<AccessRecord>> {
        self.records(|decision| detached(decision.grants()))
    }

    /// The rules of these groups.
    #[getter]
    fn group_rules(&self) -> PyResult<Vec<AccessRecord>> {
        self.records(|decision| detached(decision.group_rules()))
    }

    /// The rules without a group.
    #[getter]
    fn restrictions(&self) -> PyResult<Vec<AccessRecord>> {
        self.records(|decision| detached(decision.restrictions()))
    }

    /// The parents of `_inherits` whose access or rules take part.
    #[getter]
    fn parents(&self) -> PyResult<Vec<ParentDecision>> {
        self.read(|decision| {
            let parents = decision.parents().iter().enumerate();
            let parents = parents.map(|(position, parent)| {
                let mut path = self.path.clone();
                path.push(position);
                ParentDecision {
                    field: parent.field().into(),
                    model: parent.model().into(),
                    decision: Self {
                        outcome: parent.decision().outcome().clone(),
                        path,
                        ..self.clone()
                    },
                }
            });
            parents.collect()
        })
    }

    /// The parents that are created together with the record as the same user.
    #[getter]
    fn creates_parents(&self) -> PyResult<Vec<String>> {
        self.read(|decision| {
            let parents = decision.creates_parents().iter();
            parents.map(ToString::to_string).collect()
        })
    }

    /// The groups that open the operation.
    fn granted_to(&self, python: Python<'_>) -> PyResult<Vec<Group>> {
        let view = &self.model.view;
        python.detach(|| self.read(|decision| Group::all(view, decision.granted_to())))
    }

    /// The models that need a group each when no single group opens the operation.
    fn needs(&self, python: Python<'_>) -> PyResult<Vec<(String, Vec<Group>)>> {
        let view = &self.model.view;
        python.detach(|| {
            self.read(|decision| {
                let needs = decision.needs().into_iter();
                let needs = needs
                    .map(|(model, groups)| (model.name().to_owned(), Group::all(view, groups)));
                needs.collect()
            })
        })
    }

    /// The groups for which code computes the answer.
    fn possibly_granted_to(&self, python: Python<'_>) -> PyResult<Vec<Group>> {
        let view = &self.model.view;
        python.detach(|| self.read(|decision| Group::all(view, decision.possibly_granted_to())))
    }

    /// The access records of these groups that some function switches on.
    fn switched(&self, python: Python<'_>) -> PyResult<Vec<AccessRecord>> {
        let view = &self.model.view;
        python.detach(|| self.read(|decision| access_records(view, decision.switched())))
    }

    /// Why the answer may be another one.
    #[getter]
    fn gaps(&self) -> PyResult<Vec<Gap>> {
        self.read(|decision| gaps(decision.gaps().to_vec()))
    }

    fn __repr__(&self) -> String {
        let answer = match self.allowed() {
            Some(true) => "allowed",
            Some(false) => "denied",
            None => "unknown",
        };
        format!("<Decision {}: {answer}>", self.operation)
    }
}

/// The answer about a parent model of `_inherits`.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct ParentDecision {
    field: Name,
    model: Name,
    decision: Decision,
}

#[pymethods]
impl ParentDecision {
    /// The field that leads to the parent.
    #[getter]
    fn field(&self) -> &str {
        &self.field
    }

    /// The parent model.
    #[getter]
    fn model(&self) -> &str {
        &self.model
    }

    #[getter]
    fn decision(&self) -> Decision {
        self.decision.clone()
    }

    fn __repr__(&self) -> String {
        format!("<ParentDecision {}>", self.model)
    }
}

/// Which records pass.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct RecordFilter {
    view: om_struct::View,
    filter: om_struct::RecordFilter,
}

impl RecordFilter {
    pub(crate) fn new(view: &om_struct::View, filter: om_struct::RecordFilter) -> Self {
        Self {
            view: view.clone(),
            filter,
        }
    }
}

#[pymethods]
impl RecordFilter {
    #[getter]
    fn kind(&self) -> &'static str {
        match self.filter {
            om_struct::RecordFilter::All => "all",
            om_struct::RecordFilter::Domain(_) => "domain",
            om_struct::RecordFilter::And(_) => "and",
            om_struct::RecordFilter::Or(_) => "or",
            om_struct::RecordFilter::Parent { .. } => "parent",
            _ => "nothing",
        }
    }

    /// The access record whose domain the records are in.
    #[getter]
    fn record(&self) -> Option<AccessRecord> {
        match self.filter {
            om_struct::RecordFilter::Domain(record) => Some(AccessRecord::new(&self.view, record)),
            _ => None,
        }
    }

    /// The filters that `and` and `or` join.
    #[getter]
    fn parts(&self) -> Vec<Self> {
        match &self.filter {
            om_struct::RecordFilter::And(parts) | om_struct::RecordFilter::Or(parts) => {
                let parts = parts.iter().cloned();
                let parts = parts.map(|filter| Self::new(&self.view, filter));
                parts.collect()
            }
            _ => Vec::new(),
        }
    }

    /// The field that leads to the parent.
    #[getter]
    fn field(&self) -> Option<&str> {
        match &self.filter {
            om_struct::RecordFilter::Parent { field, .. } => Some(field),
            _ => None,
        }
    }

    /// The parent model.
    #[getter]
    fn model(&self) -> Option<&str> {
        match &self.filter {
            om_struct::RecordFilter::Parent { model, .. } => Some(model),
            _ => None,
        }
    }

    /// The filter of the parent.
    #[getter]
    fn filter(&self) -> Option<Self> {
        match &self.filter {
            om_struct::RecordFilter::Parent { filter, .. } => {
                Some(Self::new(&self.view, (**filter).clone()))
            }
            _ => None,
        }
    }

    fn __repr__(&self) -> String {
        format!("<RecordFilter {}>", self.kind())
    }
}
