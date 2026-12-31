// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Sources and snapshots.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use om_struct::Version;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::definition::{Definition, Module};
use crate::errors::to_exception;
use crate::problem::{Problem, problems};
use crate::view::View;

/// Sources of Odoo together with directories of modules.
#[pyclass(frozen, module = "om_struct")]
pub(crate) struct Project(Mutex<om_struct::Project>);

impl Project {
    fn lock(&self) -> MutexGuard<'_, om_struct::Project> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[pymethods]
impl Project {
    #[new]
    #[pyo3(signature = (odoo, addons=Vec::new(), *, version=None), text_signature = "(odoo, addons=(), *, version=None)")]
    fn new(
        python: Python<'_>,
        odoo: PathBuf,
        addons: Vec<PathBuf>,
        version: Option<&str>,
    ) -> PyResult<Self> {
        let known = |series| {
            let unknown = || PyValueError::new_err(format!("unknown version of Odoo: {series}"));
            Version::from_series(series).ok_or_else(unknown)
        };
        let version = version.map(known).transpose()?;
        let project = python.detach(|| match version {
            Some(version) => om_struct::Project::open_as(odoo, addons, version),
            None => om_struct::Project::open(odoo, addons),
        });
        let project = project.map_err(|error| to_exception(&error))?;
        Ok(Self(Mutex::new(project)))
    }

    /// The version of Odoo: `18.0`.
    #[getter]
    fn version(&self, python: Python<'_>) -> &'static str {
        python.detach(|| self.lock().version().series())
    }

    /// Reads the files of all modules; unchanged ones are not parsed again.
    fn snapshot(&self, python: Python<'_>) -> Snapshot {
        Snapshot(python.detach(|| {
            let project = self.lock().clone();
            project.snapshot()
        }))
    }

    /// Reads the manifests again, so that the next snapshot sees new and removed modules.
    fn refresh(&self, python: Python<'_>) -> PyResult<()> {
        let result = python.detach(|| self.lock().refresh());
        result.map_err(|error| to_exception(&error))
    }

    /// Changes when a file of the module, of its dependencies or of Odoo itself does.
    fn fingerprint(&self, python: Python<'_>, module: &str) -> PyResult<u64> {
        let result = python.detach(|| {
            let project = self.lock().clone();
            project.fingerprint(module)
        });
        result.map_err(|error| to_exception(&error))
    }

    /// Changes when a file of data of the module or of its dependencies does.
    fn data_fingerprint(&self, python: Python<'_>, module: &str) -> PyResult<u64> {
        let result = python.detach(|| {
            let project = self.lock().clone();
            project.data_fingerprint(module)
        });
        result.map_err(|error| to_exception(&error))
    }

    fn __repr__(&self, python: Python<'_>) -> String {
        format!("<Project of Odoo {}>", self.version(python))
    }
}

/// The definitions of all modules at one moment.
#[pyclass(frozen, eq, hash, module = "om_struct")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Snapshot(pub(crate) om_struct::Snapshot);

#[pymethods]
impl Snapshot {
    /// The version of Odoo: `18.0`.
    #[getter]
    fn version(&self) -> &'static str {
        self.0.version().series()
    }

    /// The models as one module sees them.
    fn view(&self, python: Python<'_>, module: &str) -> PyResult<View> {
        let result = python.detach(|| self.0.view(module));
        result.map(View).map_err(|error| to_exception(&error))
    }

    /// The models with every module that Odoo can load.
    fn view_all(&self, python: Python<'_>) -> View {
        View(python.detach(|| self.0.view_all()))
    }

    /// Whether a file that the snapshot read, or looked for in vain, is another one now.
    fn has_changed_files(&self, python: Python<'_>) -> bool {
        python.detach(|| self.0.has_changed_files())
    }

    /// The modules with a readable manifest in the order of loading.
    #[getter]
    fn modules(&self) -> Vec<Module> {
        let modules = self.0.modules();
        modules
            .map(|module| Module::new(&self.0, module.name()))
            .collect()
    }

    /// The module with this name.
    fn module(&self, name: &str) -> Option<Module> {
        let module = self.0.module(name)?;
        Some(Module::new(&self.0, module.name()))
    }

    /// The module that a file or a directory belongs to.
    fn module_of(&self, path: PathBuf) -> Option<Module> {
        let module = self.0.module_of(path)?;
        Some(Module::new(&self.0, module.name()))
    }

    /// The class with this dotted name.
    fn definition_of(&self, qualified_name: &str) -> Option<Definition> {
        self.0.definition_of(qualified_name).map(Definition::from)
    }

    /// What is wrong with the modules and the files.
    #[getter]
    fn problems(&self) -> Vec<Problem> {
        problems(self.0.problems())
    }

    /// What is wrong with the files of data.
    fn data_problems(&self, python: Python<'_>) -> Vec<Problem> {
        problems(python.detach(|| self.0.data_problems()))
    }

    fn __repr__(&self) -> String {
        format!("<Snapshot of Odoo {}>", self.version())
    }
}
