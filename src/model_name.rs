// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

use crate::text::Name;

/// The model that a class builds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModelName {
    /// The name is known.
    Literal(Name),
    /// The name is computed by code.
    Dynamic,
    /// The class does not build a model: a plain Python class or a class of the ORM.
    NotAModel,
}
