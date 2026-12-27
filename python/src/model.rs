// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Models and their members as one module sees them.

use om_struct::{FieldRef, MemberDefinitionRef, MemberRef, MethodRef, ModelRef, Name, Value};
use pyo3::IntoPyObjectExt;
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::definition::{Definition, MemberDefinition, Module};
use crate::errors::lost;
use crate::kinds::Kind;
use crate::project::Snapshot;
use crate::value::{Gap, Signature, gaps, to_python};

/// One of three answers to "does it exist".
#[pyclass(frozen, module = "om_struct")]
pub(crate) struct Lookup {
    #[pyo3(get)]
    status: Py<PyAny>,
    gaps: Vec<om_struct::Gap>,
}

impl Lookup {
    fn new<T>(python: Python<'_>, lookup: om_struct::Lookup<T>) -> PyResult<Self> {
        let status = Kind::from(&lookup).into_pyobject(python)?.unbind();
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

/// The classes of a model in the order of attribute lookup.
#[pyclass(frozen, eq, module = "om_struct")]
#[derive(PartialEq, Eq)]
pub(crate) struct Linearization(om_struct::Linearization);

#[pymethods]
impl Linearization {
    #[getter]
    fn classes(&self) -> Vec<Definition> {
        self.0.classes.iter().cloned().map(Definition).collect()
    }

    #[getter]
    fn has_conflict(&self) -> bool {
        self.0.has_conflict
    }

    fn __repr__(&self) -> String {
        format!("<Linearization of {} classes>", self.0.classes.len())
    }
}

/// The parent model that gives fields through `_inherits`.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Delegation {
    field: Name,
    model: Name,
}

impl Delegation {
    pub(crate) fn new(field: &str, model: &str) -> Self {
        Self {
            field: field.into(),
            model: model.into(),
        }
    }
}

impl From<om_struct::Delegation<'_>> for Delegation {
    fn from(delegation: om_struct::Delegation<'_>) -> Self {
        Self::new(delegation.field, delegation.model)
    }
}

#[pymethods]
impl Delegation {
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

    fn __repr__(&self) -> String {
        format!("<Delegation {} to {}>", self.field, self.model)
    }
}

/// The models that a module sees.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct View(pub(crate) om_struct::View);

#[pymethods]
impl View {
    /// The snapshot that the view is made from.
    #[getter]
    fn snapshot(&self) -> Snapshot {
        Snapshot(self.0.snapshot().clone())
    }

    /// The model, or `None` when it is not found.
    fn model(&self, name: &str) -> Option<Model> {
        let model = self.0.model(name).found()?;
        Some(Model::new(&self.0, model))
    }

    /// Whether the model exists.
    fn lookup(&self, python: Python<'_>, name: &str) -> PyResult<Lookup> {
        Lookup::new(python, self.0.model(name))
    }

    /// All models by name.
    #[getter]
    fn models(&self) -> Vec<Model> {
        let models = self.0.models();
        models.map(|model| Model::new(&self.0, model)).collect()
    }

    /// The modules of the view in the order of loading.
    #[getter]
    fn modules(&self) -> Vec<Module> {
        let modules = self.0.modules();
        modules
            .map(|module| Module::new(self.0.snapshot(), module.name()))
            .collect()
    }

    /// Everything that makes some answers unknown.
    #[getter]
    fn gaps(&self) -> Vec<Gap> {
        gaps(self.0.gaps())
    }

    /// Changes only when the structure does.
    fn fingerprint(&self, python: Python<'_>) -> u64 {
        python.detach(|| self.0.fingerprint())
    }

    fn __repr__(&self) -> String {
        format!("<View of {} modules>", self.0.modules().count())
    }
}

/// A model as a view sees it.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Model {
    view: om_struct::View,
    name: Name,
}

impl Model {
    fn new(view: &om_struct::View, model: ModelRef<'_>) -> Self {
        Self {
            view: view.clone(),
            name: model.name().into(),
        }
    }

    fn get(&self) -> PyResult<ModelRef<'_>> {
        let model = self.view.model(&self.name).found();
        model.ok_or_else(|| lost(&self.name))
    }
}

#[pymethods]
impl Model {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    #[getter]
    fn kind(&self) -> PyResult<Kind> {
        Ok(self.get()?.kind().into())
    }

    /// The modules that declare the model rather than extend it.
    #[getter]
    fn declared_by(&self) -> PyResult<Vec<Module>> {
        let modules = self.get()?.declared_by();
        Ok(modules
            .map(|module| Module::new(self.view.snapshot(), module.name()))
            .collect())
    }

    /// The classes of the model in the order of attribute lookup.
    #[getter]
    fn linearization(&self) -> PyResult<Vec<Definition>> {
        Ok(self.get()?.linearization().map(Definition::from).collect())
    }

    /// The classes that `super()` reaches from one class of the model, that class first.
    fn linearization_after(&self, definition: &Definition) -> PyResult<Option<Linearization>> {
        let found = self.get()?.linearization_after(&definition.0.get());
        Ok(found.map(Linearization))
    }

    /// The parent models of `_inherits`.
    #[getter]
    fn inherits(&self) -> PyResult<Vec<Delegation>> {
        Ok(self.get()?.inherits().map(Delegation::from).collect())
    }

    /// Whatever stands under this name: `Field`, `Method` or `Attribute`; `None` when nothing is
    /// found.
    fn member(&self, python: Python<'_>, name: &str) -> PyResult<Option<Py<PyAny>>> {
        let Some(member) = self.get()?.member(name).found() else {
            return Ok(None);
        };
        let member = match member {
            MemberRef::Field(field) => Field::new(&self.view, field).into_py_any(python),
            MemberRef::Method(method) => Method::new(&self.view, method).into_py_any(python),
            MemberRef::Attribute(_) => Attribute {
                model: Self::new(&self.view, self.get()?),
                name: name.into(),
            }
            .into_py_any(python),
        };
        member.map(Some)
    }

    /// The field, own or delegated; `None` when it is not found.
    fn field(&self, name: &str) -> PyResult<Option<Field>> {
        let field = self.get()?.field(name).found();
        Ok(field.map(|field| Field::new(&self.view, field)))
    }

    /// The method, also when an assignment above hides it; `None` when it is not found.
    fn method(&self, name: &str) -> PyResult<Option<Method>> {
        let method = self.get()?.method(name).found();
        Ok(method.map(|method| Method::new(&self.view, method)))
    }

    /// Whether anything stands under this name.
    fn lookup(&self, python: Python<'_>, name: &str) -> PyResult<Lookup> {
        Lookup::new(python, self.get()?.member(name))
    }

    /// All fields by name, delegated ones included.
    #[getter]
    fn fields(&self) -> PyResult<Vec<Field>> {
        let fields = self.get()?.fields();
        Ok(fields.map(|field| Field::new(&self.view, field)).collect())
    }

    /// All methods by name.
    #[getter]
    fn methods(&self) -> PyResult<Vec<Method>> {
        let methods = self.get()?.methods();
        Ok(methods
            .map(|method| Method::new(&self.view, method))
            .collect())
    }

    /// Why the model may have more members than the view shows.
    #[getter]
    fn gaps(&self) -> PyResult<Vec<Gap>> {
        Ok(gaps(self.get()?.gaps()))
    }

    fn __repr__(&self) -> String {
        format!("<Model {}>", self.name)
    }
}

/// A field of a model.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Field {
    model: Model,
    name: Name,
}

impl Field {
    fn new(view: &om_struct::View, field: FieldRef<'_>) -> Self {
        Self {
            model: Model::new(view, field.model()),
            name: field.name().into(),
        }
    }

    fn get(&self) -> PyResult<FieldRef<'_>> {
        let field = self.model.get()?.field(&self.name).found();
        field.ok_or_else(|| lost(&self.name))
    }
}

#[pymethods]
impl Field {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The model that has the field, also when the field is delegated.
    #[getter]
    fn model(&self) -> PyResult<Model> {
        Ok(Model::new(&self.model.view, self.model.get()?))
    }

    /// The type as Odoo names it: `many2one`.
    #[getter]
    fn kind(&self) -> PyResult<&str> {
        Ok(self.get()?.kind())
    }

    /// All definitions, the one that wins first.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<MemberDefinition>> {
        Ok(steps(self.get()?.definitions()))
    }

    /// The parent model of `_inherits` that gives the field; `None` for own fields.
    #[getter]
    fn delegation(&self) -> PyResult<Option<Delegation>> {
        Ok(self.get()?.delegation().map(Delegation::from))
    }

    /// The parameter after all definitions are merged, or `default` when nobody passes it.
    #[pyo3(signature = (name, default=None))]
    fn argument<'py>(
        &self,
        python: Python<'py>,
        name: &str,
        default: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        match self.get()?.argument(name) {
            Some(value) => to_python(python, &value).map(Some),
            None => Ok(default),
        }
    }

    /// All parameters that have a value after merging.
    #[getter]
    fn arguments<'py>(&self, python: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let arguments = PyDict::new(python);
        for (name, value) in self.get()?.arguments() {
            arguments.set_item(&*name, to_python(python, &value)?)?;
        }
        Ok(arguments)
    }

    /// The model that a relational field leads to: a name, `Computed` or `None`.
    #[getter]
    fn comodel<'py>(&self, python: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let comodel = self.get()?.comodel();
        let comodel = comodel.filter(|value| matches!(value, Value::Str(_) | Value::Computed(_)));
        comodel.map(|value| to_python(python, &value)).transpose()
    }

    /// The field at the end of the path in `related` or the field of the parent model.
    #[getter]
    fn related_field(&self) -> PyResult<Option<Self>> {
        let field = self.get()?.related_field();
        Ok(field.map(|field| Self::new(&self.model.view, field)))
    }

    /// Whether some definition passes `*args` or `**kwargs`.
    #[getter]
    fn has_unpack(&self) -> PyResult<bool> {
        Ok(self.get()?.has_unpack())
    }

    fn __repr__(&self) -> String {
        format!("<Field {}.{}>", self.model.name, self.name)
    }
}

/// A method of a model.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Method {
    model: Model,
    name: Name,
}

impl Method {
    fn new(view: &om_struct::View, method: MethodRef<'_>) -> Self {
        Self {
            model: Model::new(view, method.model()),
            name: method.name().into(),
        }
    }

    fn get(&self) -> PyResult<MethodRef<'_>> {
        let method = self.model.get()?.method(&self.name).found();
        method.ok_or_else(|| lost(&self.name))
    }
}

#[pymethods]
impl Method {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The model that has the method.
    #[getter]
    fn model(&self) -> PyResult<Model> {
        Ok(Model::new(&self.model.view, self.model.get()?))
    }

    #[getter]
    fn binding(&self) -> PyResult<Kind> {
        Ok(self.get()?.binding().into())
    }

    /// The parameters of the definition that is called first.
    #[getter]
    fn signature(&self) -> PyResult<Signature> {
        Ok(self.get()?.signature().into())
    }

    /// All definitions in the order of `super()`.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<MemberDefinition>> {
        Ok(steps(self.get()?.definitions()))
    }

    fn __repr__(&self) -> String {
        format!("<Method {}.{}>", self.model.name, self.name)
    }
}

/// An attribute of a model that is neither a field nor a method.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Attribute {
    model: Model,
    name: Name,
}

#[pymethods]
impl Attribute {
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The model that has the attribute.
    #[getter]
    fn model(&self) -> PyResult<Model> {
        Ok(Model::new(&self.model.view, self.model.get()?))
    }

    /// All definitions, the one that wins first.
    #[getter]
    fn definitions(&self) -> PyResult<Vec<MemberDefinition>> {
        let member = self.model.get()?.member(&self.name).found();
        let member = member.ok_or_else(|| lost(&self.name))?;
        Ok(steps(member.definitions()))
    }

    fn __repr__(&self) -> String {
        format!("<Attribute {}.{}>", self.model.name, self.name)
    }
}

fn steps<'v>(definitions: impl Iterator<Item = MemberDefinitionRef<'v>>) -> Vec<MemberDefinition> {
    definitions.map(MemberDefinition::from).collect()
}
