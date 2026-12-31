// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups and what names them.

use om_struct::{GroupRef, GroupUseKind, Name};
use pyo3::prelude::*;

use crate::access::{AccessRecord, access_records};
use crate::errors::lost;
use crate::gap::{Gap, gaps};
use crate::place::Extent;
use crate::record::{RecordDefinition, record_definitions};
use crate::value::texts;
use crate::view::Field;

/// A group as a view sees it.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Group {
    view: om_struct::View,
    xmlid: Name,
}

impl Group {
    pub(crate) fn new(view: &om_struct::View, group: GroupRef<'_>) -> Self {
        Self {
            view: view.clone(),
            xmlid: group.xmlid().into(),
        }
    }

    pub(crate) fn all(view: &om_struct::View, groups: Vec<GroupRef<'_>>) -> Vec<Self> {
        let new = |group| Self::new(view, group);
        groups.into_iter().map(new).collect()
    }

    fn get(&self) -> PyResult<GroupRef<'_>> {
        let group = self.view.group(&self.xmlid).found();
        group.ok_or_else(|| lost(&self.xmlid))
    }

    fn links(&self, links: Vec<om_struct::GroupLink<'_>>) -> Vec<GroupLink> {
        let links = links.into_iter().map(|link| GroupLink {
            group: Self::new(&self.view, link.group()),
            definition: link.definition().map(|definition| definition.detach()),
        });
        links.collect()
    }
}

#[pymethods]
impl Group {
    #[getter]
    fn xmlid(&self) -> &str {
        &self.xmlid
    }

    /// The name that users see.
    #[getter]
    fn name(&self) -> PyResult<&str> {
        Ok(self.get()?.name())
    }

    /// The name with the one of its privilege or category.
    #[getter]
    fn full_name(&self) -> PyResult<String> {
        Ok(self.get()?.full_name())
    }

    /// The privilege, since Odoo 19.
    #[getter]
    fn privilege(&self) -> PyResult<Option<RecordName>> {
        Ok(self.get()?.privilege().map(RecordName::from))
    }

    /// The category, before Odoo 19.
    #[getter]
    fn category(&self) -> PyResult<Option<RecordName>> {
        Ok(self.get()?.category().map(RecordName::from))
    }

    /// The groups that it gives directly.
    #[getter]
    fn implied(&self) -> PyResult<Vec<GroupLink>> {
        Ok(self.links(self.get()?.implied()))
    }

    /// The groups that give it directly.
    #[getter]
    fn implied_by(&self) -> PyResult<Vec<GroupLink>> {
        Ok(self.links(self.get()?.implied_by()))
    }

    /// Everything that it gives, directly or not.
    #[getter]
    fn all_implied(&self) -> PyResult<Vec<Self>> {
        Ok(Self::all(&self.view, self.get()?.all_implied()))
    }

    /// Everything that gives it, directly or not.
    #[getter]
    fn all_implied_by(&self) -> PyResult<Vec<Self>> {
        Ok(Self::all(&self.view, self.get()?.all_implied_by()))
    }

    /// `disjoint_ids` of Odoo.
    #[getter]
    fn disjoint(&self) -> PyResult<Vec<Self>> {
        Ok(Self::all(&self.view, self.get()?.disjoint()))
    }

    /// The settings and the functions that give the group to users or take it away.
    fn switches(&self, python: Python<'_>) -> PyResult<Vec<GroupSwitch>> {
        python.detach(|| {
            let switches = self.get()?.switches().into_iter();
            let switches = switches.map(|switch| match switch {
                om_struct::GroupSwitch::Setting { field, groups } => GroupSwitch {
                    field: Some(Field::new(&self.view, field)),
                    groups,
                    function: None,
                    extent: None,
                },
                om_struct::GroupSwitch::Code {
                    function,
                    groups,
                    extent,
                } => GroupSwitch {
                    field: None,
                    groups,
                    function: Some(function),
                    extent: Some(extent),
                },
                _ => GroupSwitch::default(),
            });
            Ok(switches.collect())
        })
    }

    /// The access records that name the group.
    #[getter]
    fn access(&self) -> PyResult<Vec<AccessRecord>> {
        Ok(access_records(&self.view, self.get()?.access()))
    }

    /// The fields that name the group in `groups`.
    #[getter]
    fn fields(&self, python: Python<'_>) -> PyResult<Vec<GroupField>> {
        python.detach(|| {
            let fields = self.get()?.fields().into_iter();
            let fields = fields.map(|field| GroupField {
                field: Field::new(&self.view, field.field()),
                is_excluded: field.is_excluded(),
            });
            Ok(fields.collect())
        })
    }

    /// The places in files of data, the last change first.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<RecordDefinition>> {
        Ok(record_definitions(&self.get()?.definitions()))
    }

    /// The places outside of access records and fields that name the group.
    fn uses(&self, python: Python<'_>) -> PyResult<Vec<GroupUse>> {
        python.detach(|| Ok(self.get()?.uses().into_iter().map(GroupUse).collect()))
    }

    /// Why the group or its access records may differ from the files.
    #[getter]
    fn gaps(&self) -> PyResult<Vec<Gap>> {
        Ok(gaps(self.get()?.gaps()))
    }

    fn __repr__(&self) -> String {
        format!("<Group {}>", self.xmlid)
    }
}

/// A direct link between two groups.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct GroupLink {
    group: Group,
    definition: Option<om_struct::RecordDefinition>,
}

#[pymethods]
impl GroupLink {
    /// The other group.
    #[getter]
    fn group(&self) -> Group {
        self.group.clone()
    }

    /// The record that adds the link; `None` when Odoo adds it itself.
    #[getter]
    fn definition(&self) -> Option<RecordDefinition> {
        let definition = self.definition.as_ref()?.get()?;
        Some(RecordDefinition::from(&definition))
    }

    fn __repr__(&self) -> String {
        format!("<GroupLink {}>", self.group.xmlid)
    }
}

/// What gives a group to users while Odoo runs.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(Default, PartialEq, Eq)]
pub(crate) struct GroupSwitch {
    field: Option<Field>,
    groups: Vec<Name>,
    function: Option<Name>,
    extent: Option<om_struct::Extent>,
}

#[pymethods]
impl GroupSwitch {
    #[getter]
    fn kind(&self) -> &'static str {
        if self.field.is_some() {
            "setting"
        } else {
            "code"
        }
    }

    /// The field of `res.config.settings`.
    #[getter]
    fn field(&self) -> Option<Field> {
        self.field.clone()
    }

    /// The groups that get the group from the setting, or the others that the function names.
    #[getter]
    fn groups(&self) -> Vec<&str> {
        texts(&self.groups)
    }

    /// The name of the function that switches the group.
    #[getter]
    fn function(&self) -> Option<&str> {
        self.function.as_deref()
    }

    /// Where the function is.
    #[getter]
    fn extent(&self) -> Option<Extent> {
        self.extent.clone().map(Extent)
    }

    fn __repr__(&self) -> String {
        format!("<GroupSwitch {}>", self.kind())
    }
}

/// A place that names a group outside of access records and `groups` of fields.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct GroupUse(pub(crate) om_struct::GroupUse);

#[pymethods]
impl GroupUse {
    #[getter]
    fn group(&self) -> &str {
        self.0.group()
    }

    #[getter]
    fn module(&self) -> &str {
        self.0.module()
    }

    #[getter]
    fn is_excluded(&self) -> bool {
        self.0.is_excluded()
    }

    #[getter]
    fn is_removed(&self) -> bool {
        self.0.is_removed()
    }

    #[getter]
    fn element(&self) -> Option<&str> {
        self.0.element()
    }

    #[getter]
    fn model(&self) -> Option<&str> {
        self.0.model()
    }

    #[getter]
    fn owner(&self) -> Option<&str> {
        self.0.owner()
    }

    #[getter]
    fn used_by(&self) -> &str {
        self.0.used_by()
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.0.kind() {
            GroupUseKind::Record => "record",
            GroupUseKind::ViewPart => "view_part",
            GroupUseKind::Code => "code",
            GroupUseKind::Script => "script",
            _ => "unknown",
        }
    }

    #[getter]
    fn extent(&self) -> Extent {
        Extent(self.0.extent().clone())
    }

    fn __repr__(&self) -> String {
        format!("<GroupUse {} {}>", self.kind(), self.0.group())
    }
}

/// A field that names a group in `groups`.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct GroupField {
    field: Field,
    is_excluded: bool,
}

#[pymethods]
impl GroupField {
    #[getter]
    fn field(&self) -> Field {
        self.field.clone()
    }

    /// Whether the group is named with `!`.
    #[getter]
    fn is_excluded(&self) -> bool {
        self.is_excluded
    }

    fn __repr__(&self) -> String {
        format!("<GroupField {}>", self.field.full_name())
    }
}

/// A privilege or a category of a group.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct RecordName {
    xmlid: Name,
    name: Name,
}

impl From<om_struct::RecordName<'_>> for RecordName {
    fn from(record: om_struct::RecordName<'_>) -> Self {
        Self {
            xmlid: record.xmlid().into(),
            name: record.name().into(),
        }
    }
}

#[pymethods]
impl RecordName {
    #[getter]
    fn xmlid(&self) -> &str {
        &self.xmlid
    }

    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    fn __repr__(&self) -> String {
        format!("<RecordName {}>", self.xmlid)
    }
}
