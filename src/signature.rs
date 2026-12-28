// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of methods as they are written.

use std::fmt;

use crate::text::Name;
use crate::value::Value;

/// How an argument reaches a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParameterKind {
    /// Before `/`.
    PositionalOnly,
    /// An ordinary parameter.
    PositionalOrKeyword,
    /// `*args`.
    VarPositional,
    /// After `*`.
    KeywordOnly,
    /// `**kwargs`.
    VarKeyword,
}

/// One parameter of a method.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Parameter {
    /// The name without stars.
    pub name: Name,
    /// How arguments reach it.
    pub kind: ParameterKind,
    /// The default value.
    pub default: Option<Value>,
    /// The text of the annotation.
    pub annotation: Option<Name>,
}

/// The parameters of a method exactly as they are written.
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) returns: Option<Name>,
}

impl Signature {
    /// The parameters in order, `self` included.
    #[must_use]
    pub fn parameters(&self) -> &[Parameter] {
        &self.parameters
    }

    /// The text of the return annotation.
    #[must_use]
    pub fn returns(&self) -> Option<&str> {
        self.returns.as_deref()
    }
}

/// Prints the parameters without annotations: `(self, vals, *, limit=None)`.
impl fmt::Display for Signature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::with_capacity(self.parameters.len());
        let mut previous = None;
        for parameter in &self.parameters {
            let kind = parameter.kind;
            if previous == Some(ParameterKind::PositionalOnly)
                && kind != ParameterKind::PositionalOnly
            {
                parts.push("/".to_owned());
            }
            let follows_star = matches!(
                previous,
                Some(ParameterKind::KeywordOnly | ParameterKind::VarPositional)
            );
            if kind == ParameterKind::KeywordOnly && !follows_star {
                parts.push("*".to_owned());
            }
            parts.push(parameter.to_string());
            previous = Some(kind);
        }
        if previous == Some(ParameterKind::PositionalOnly) {
            parts.push("/".to_owned());
        }
        write!(formatter, "({})", parts.join(", "))
    }
}

impl fmt::Display for Parameter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let stars = match self.kind {
            ParameterKind::VarPositional => "*",
            ParameterKind::VarKeyword => "**",
            _ => "",
        };
        write!(formatter, "{stars}{}", self.name)?;
        match &self.default {
            Some(value) => write!(formatter, "={value}"),
            None => Ok(()),
        }
    }
}
