// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a class body holds: fields, methods and other attributes.

use std::fmt;
use std::sync::Arc;

use crate::snapshot::ClassHandle;
use crate::text::Name;
use crate::value::{Argument, Value};

/// How a method is bound to its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    /// An ordinary method: the first parameter is the recordset.
    Instance,
    /// `@classmethod`.
    Class,
    /// `@staticmethod`.
    Static,
    /// `@property` and its cached variants: read without a call.
    Property,
}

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

/// A decorator of a method.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Decorator {
    /// The dotted name, for example `api.depends`.
    pub name: Name,
    /// The arguments; empty when the decorator is not called.
    pub arguments: Vec<Argument>,
    /// Whether the call has `*args` or `**kwargs`, so `arguments` may be incomplete.
    pub has_unpack: bool,
}

/// A `def` in a class body. Cloning is cheap.
#[derive(Clone, Debug, PartialEq)]
pub struct MethodFacts(Arc<Method>);

#[derive(Debug, PartialEq)]
struct Method {
    binding: Binding,
    signature: Signature,
    decorators: Vec<Decorator>,
}

impl MethodFacts {
    pub(crate) fn new(binding: Binding, signature: Signature, decorators: Vec<Decorator>) -> Self {
        Self(Arc::new(Method {
            binding,
            signature,
            decorators,
        }))
    }

    /// How the method is bound.
    #[must_use]
    pub fn binding(&self) -> Binding {
        self.0.binding
    }

    /// The parameters as written. A decorator may change what callers really pass.
    #[must_use]
    pub fn signature(&self) -> &Signature {
        &self.0.signature
    }

    /// The decorators, the outermost first.
    #[must_use]
    pub fn decorators(&self) -> &[Decorator] {
        &self.0.decorators
    }
}

/// One field written in a class: `name = fields.Char(...)`. Cloning is cheap.
#[derive(Clone, Debug)]
pub struct FieldFacts {
    pub(crate) class: ClassHandle,
    pub(crate) kind: Name,
    pub(crate) arguments: Arc<[Argument]>,
    pub(crate) has_unpack: bool,
}

impl FieldFacts {
    /// The type of the field as Odoo names it: `char`, `many2one`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The arguments of this definition only, positional ones under the names of their parameters.
    #[must_use]
    pub fn arguments(&self) -> &[Argument] {
        &self.arguments
    }

    /// Whether the call has `*args` or `**kwargs` or the class of the field sets arguments itself,
    /// so `arguments` may be incomplete.
    #[must_use]
    pub fn has_unpack(&self) -> bool {
        self.has_unpack
    }

    pub(crate) fn argument(&self, name: &str) -> Option<&Value> {
        self.arguments
            .iter()
            .find(|argument| argument.name.as_deref() == Some(name))
            .map(|argument| &argument.value)
    }
}

/// What a name in a class body stands for.
#[derive(Clone, Debug)]
pub enum MemberContent {
    /// A field of a model.
    Field(FieldFacts),
    /// A `def`.
    Method(MethodFacts),
    /// Any other assignment, also of a function: `_other = _method`.
    Attribute,
}
