// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Modules, classes and what is written in them.

use std::ffi::OsString;

use om_struct::{
    AutoInstall, DefinitionRef, MemberContent, MemberDefinitionRef, ModelName, ModuleRef, Name,
};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;

use crate::errors::lost;
use crate::group::GroupUse;
use crate::kinds::EnumMember;
use crate::place::{Extent, Location};
use crate::record::{RecordDefinition, record_definitions};
use crate::signature::Signature;
use crate::value::{Argument, arguments};
use crate::view::Delegation;

/// A module of addons.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Module {
    snapshot: om_struct::Snapshot,
    name: Name,
}

impl Module {
    pub(crate) fn new(snapshot: &om_struct::Snapshot, name: &str) -> Self {
        Self {
            snapshot: snapshot.clone(),
            name: name.into(),
        }
    }

    fn get(&self) -> PyResult<ModuleRef<'_>> {
        let module = self.snapshot.module(&self.name);
        module.ok_or_else(|| lost(&self.name))
    }
}

#[pymethods]
impl Module {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The directory.
    #[getter]
    fn path(&self) -> PyResult<OsString> {
        Ok(self.get()?.path().into())
    }

    /// The direct dependencies from the manifest.
    #[getter]
    fn depends(&self) -> PyResult<Vec<&str>> {
        Ok(self.get()?.depends().collect())
    }

    /// The modules after which Odoo installs this one by itself; `None` when it never does.
    #[getter]
    fn auto_install(&self) -> PyResult<Option<Vec<&str>>> {
        Ok(match self.get()?.auto_install() {
            AutoInstall::No => None,
            AutoInstall::When(modules) => Some(modules.iter().map(|name| &**name).collect()),
        })
    }

    /// Why Odoo would not load the module; `None` when it would.
    #[getter]
    fn unavailability(&self) -> PyResult<Option<String>> {
        Ok(self.get()?.unavailability().map(ToString::to_string))
    }

    /// The classes that build or extend models, in the order in which Odoo registers them.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<Definition>> {
        Ok(self.get()?.definitions().map(Definition::from).collect())
    }

    /// The files that the manifest names in `data`, in the order of loading.
    #[getter]
    fn data(&self) -> PyResult<Vec<&str>> {
        Ok(self.get()?.data().collect())
    }

    /// Where the module names groups outside of access records and fields.
    fn group_uses(&self, python: Python<'_>) -> PyResult<Vec<GroupUse>> {
        python.detach(|| Ok(self.get()?.group_uses().into_iter().map(GroupUse).collect()))
    }

    /// The groups and access rights that files of the module create or change.
    #[getter]
    fn records(&self, python: Python<'_>) -> PyResult<Vec<RecordDefinition>> {
        python.detach(|| Ok(record_definitions(&self.get()?.records())))
    }

    fn __repr__(&self) -> String {
        format!("<Module {}>", self.name)
    }
}

/// One `class` statement.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Definition(pub(crate) om_struct::Definition);

impl From<DefinitionRef<'_>> for Definition {
    fn from(definition: DefinitionRef<'_>) -> Self {
        Self(definition.detach())
    }
}

#[pymethods]
impl Definition {
    #[getter]
    fn class_name(&self) -> &str {
        self.0.get().class_name()
    }

    /// The dotted name: `odoo.addons.sale.models.sale_order.SaleOrder`.
    #[getter]
    fn qualified_name(&self) -> &str {
        self.0.get().qualified_name()
    }

    /// The module of the class; `None` for classes of Odoo itself.
    #[getter]
    fn module(&self) -> Option<Module> {
        let module = self.0.get().module()?;
        Some(Module::new(self.0.snapshot(), module.name()))
    }

    /// The model that the class builds or extends; `None` when there is none or its name is
    /// computed.
    #[getter]
    fn model(&self) -> Option<&str> {
        match self.0.get().model() {
            ModelName::Literal(name) => Some(name),
            _ => None,
        }
    }

    /// Whether code computes the name of the model.
    #[getter]
    fn has_computed_model(&self) -> bool {
        *self.0.get().model() == ModelName::Dynamic
    }

    /// `_inherit` of the class; `None` when it is computed.
    #[getter]
    fn inherit(&self) -> Option<Vec<&str>> {
        self.0.get().inherit()
    }

    /// `_inherits` of the class; `None` when it is computed.
    #[getter]
    fn inherits(&self) -> Option<Vec<Delegation>> {
        let pairs = self.0.get().inherits()?;
        let delegations = pairs
            .into_iter()
            .map(|(model, field)| Delegation::new(field, model));
        Some(delegations.collect())
    }

    #[getter]
    fn location(&self) -> Location {
        self.0.get().location().into()
    }

    /// The lines of the class, with its decorators.
    #[getter]
    fn extent(&self) -> Extent {
        Extent(self.0.get().extent())
    }

    /// The members in source order and those that Odoo adds to the class.
    #[getter]
    fn members(&self) -> Vec<MemberDefinition> {
        self.0.get().members().map(MemberDefinition::from).collect()
    }

    /// The member written in this class under this name.
    fn member(&self, name: &str) -> Option<MemberDefinition> {
        self.0.get().member(name).map(MemberDefinition::from)
    }

    fn __repr__(&self) -> String {
        format!("<Definition {}>", self.qualified_name())
    }
}

/// One definition of a field, a method or an attribute.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct MemberDefinition {
    owner: om_struct::Definition,
    name: Name,
}

impl From<MemberDefinitionRef<'_>> for MemberDefinition {
    fn from(member: MemberDefinitionRef<'_>) -> Self {
        Self {
            owner: member.owner().detach(),
            name: member.name().into(),
        }
    }
}

impl MemberDefinition {
    fn get(&self) -> PyResult<MemberDefinitionRef<'_>> {
        let member = self.owner.get().member(&self.name);
        member.ok_or_else(|| lost(&self.name))
    }
}

#[pymethods]
impl MemberDefinition {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The class that holds the definition.
    #[getter]
    fn owner(&self) -> Definition {
        Definition(self.owner.clone())
    }

    /// Where the name is written; for an implicit member this is the name of the class.
    #[getter]
    fn location(&self) -> PyResult<Location> {
        Ok(self.get()?.location().into())
    }

    /// The lines of the statement, with decorators; `None` when Odoo adds the member itself.
    #[getter]
    fn extent(&self) -> PyResult<Option<Extent>> {
        Ok(self.get()?.extent().map(Extent))
    }

    /// Whether Odoo adds the member itself, so the file does not have it.
    #[getter]
    fn is_implicit(&self) -> PyResult<bool> {
        Ok(self.get()?.is_implicit())
    }

    /// Whether an attribute gets its value from code, so it may be a field or a method.
    #[getter]
    fn is_computed(&self) -> PyResult<bool> {
        Ok(self.get()?.is_computed())
    }

    /// `FieldFacts`, `MethodFacts` or `None` for any other attribute.
    #[getter]
    fn content(&self, python: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        Ok(match self.get()?.content() {
            MemberContent::Field(facts) => Some(FieldFacts(facts.clone()).into_py_any(python)?),
            MemberContent::Method(facts) => Some(MethodFacts(facts.clone()).into_py_any(python)?),
            MemberContent::Attribute => None,
        })
    }

    fn __repr__(&self) -> String {
        let owner = self.owner.get().qualified_name().to_owned();
        format!("<MemberDefinition {owner}.{}>", self.name)
    }
}

/// One field as it is written in a class.
#[pyclass(frozen, eq, module = "om_struct")]
pub(crate) struct FieldFacts(om_struct::FieldFacts);

impl PartialEq for FieldFacts {
    fn eq(&self, other: &Self) -> bool {
        self.0.kind() == other.0.kind()
            && self.0.arguments() == other.0.arguments()
            && self.0.has_unpack() == other.0.has_unpack()
    }
}

#[pymethods]
impl FieldFacts {
    /// The type as Odoo names it: `many2one`.
    #[getter]
    fn kind(&self) -> &str {
        self.0.kind()
    }

    /// The arguments of this definition only.
    #[getter]
    fn arguments(&self) -> Vec<Argument> {
        arguments(self.0.arguments())
    }

    /// Whether the call has `*args` or `**kwargs`, so `arguments` may be incomplete.
    #[getter]
    fn has_unpack(&self) -> bool {
        self.0.has_unpack()
    }

    fn __repr__(&self) -> String {
        format!("<FieldFacts {}>", self.0.kind())
    }
}

/// One method as it is written in a class.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq)]
pub(crate) struct MethodFacts(om_struct::MethodFacts);

#[pymethods]
impl MethodFacts {
    #[getter]
    fn binding(&self) -> EnumMember {
        self.0.binding().into()
    }

    #[getter]
    fn signature(&self) -> Signature {
        self.0.signature().into()
    }

    /// The decorators, the outermost first.
    #[getter]
    fn decorators(&self) -> Vec<Decorator> {
        decorators(self.0.decorators())
    }

    fn __repr__(&self) -> String {
        format!("<MethodFacts {}>", self.0.signature())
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
