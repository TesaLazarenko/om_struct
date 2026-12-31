// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Members of the enumerations in `om_struct._kinds`.

use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;

/// A member of an enumeration by both names.
pub(crate) struct EnumMember(&'static str, &'static str);

impl<'py> IntoPyObject<'py> for EnumMember {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, python: Python<'py>) -> PyResult<Self::Output> {
        static KINDS: PyOnceLock<Py<PyModule>> = PyOnceLock::new();
        let import = || python.import("om_struct._kinds").map(Bound::unbind);
        let kinds = KINDS.get_or_try_init(python, import)?.bind(python);
        kinds.getattr(self.0)?.getattr(self.1)
    }
}

impl<T> From<&om_struct::Lookup<T>> for EnumMember {
    fn from(lookup: &om_struct::Lookup<T>) -> Self {
        let name = match lookup {
            om_struct::Lookup::Found(_) => "FOUND",
            om_struct::Lookup::Absent => "ABSENT",
            om_struct::Lookup::Unknown(_) => "UNKNOWN",
        };
        Self("Status", name)
    }
}

impl From<om_struct::ModelKind> for EnumMember {
    fn from(kind: om_struct::ModelKind) -> Self {
        let name = match kind {
            om_struct::ModelKind::Regular => "REGULAR",
            om_struct::ModelKind::Abstract => "ABSTRACT",
            om_struct::ModelKind::Transient => "TRANSIENT",
        };
        Self("ModelKind", name)
    }
}

impl From<om_struct::Operation> for EnumMember {
    fn from(operation: om_struct::Operation) -> Self {
        let name = match operation {
            om_struct::Operation::Read => "READ",
            om_struct::Operation::Write => "WRITE",
            om_struct::Operation::Create => "CREATE",
            om_struct::Operation::Unlink => "UNLINK",
        };
        Self("Operation", name)
    }
}

impl From<om_struct::AccessRole> for EnumMember {
    fn from(role: om_struct::AccessRole) -> Self {
        let name = match role {
            om_struct::AccessRole::Grant => "GRANT",
            om_struct::AccessRole::GroupRule => "GROUP_RULE",
            om_struct::AccessRole::GlobalRule => "GLOBAL_RULE",
        };
        Self("AccessRole", name)
    }
}

impl From<om_struct::Binding> for EnumMember {
    fn from(binding: om_struct::Binding) -> Self {
        let name = match binding {
            om_struct::Binding::Instance => "INSTANCE",
            om_struct::Binding::Class => "CLASS",
            om_struct::Binding::Static => "STATIC",
            om_struct::Binding::Property => "PROPERTY",
        };
        Self("Binding", name)
    }
}

impl From<om_struct::ParameterKind> for EnumMember {
    fn from(kind: om_struct::ParameterKind) -> Self {
        let name = match kind {
            om_struct::ParameterKind::PositionalOnly => "POSITIONAL_ONLY",
            om_struct::ParameterKind::PositionalOrKeyword => "POSITIONAL_OR_KEYWORD",
            om_struct::ParameterKind::VarPositional => "VAR_POSITIONAL",
            om_struct::ParameterKind::KeywordOnly => "KEYWORD_ONLY",
            om_struct::ParameterKind::VarKeyword => "VAR_KEYWORD",
        };
        Self("ParameterKind", name)
    }
}
