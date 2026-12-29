// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! One name in a class body: a field, a method or another attribute.

use std::sync::Arc;

use crate::signature::Signature;
use crate::snapshot::ClassHandle;
use crate::text::{Name, Place};
use crate::value::{Argument, Value};

/// A name in a class.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) name: Name,
    pub(crate) place: Place,
    pub(crate) is_implicit: bool,
    /// Whether an attribute gets its value from code, so it may be a field or a method.
    pub(crate) is_computed: bool,
    pub(crate) content: MemberContent,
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
pub(crate) struct Method {
    pub(crate) binding: Binding,
    pub(crate) signature: Signature,
    pub(crate) decorators: Vec<Decorator>,
}

impl MethodFacts {
    pub(crate) fn new(binding: Binding, signature: Signature, decorators: Vec<Decorator>) -> Self {
        Self(Arc::new(Method {
            binding,
            signature,
            decorators,
        }))
    }

    pub(crate) fn parts(&self) -> &Method {
        &self.0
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
pub struct FieldFacts(Arc<Field>);

#[derive(Debug)]
pub(crate) struct Field {
    pub(crate) class: ClassHandle,
    pub(crate) kind: Name,
    pub(crate) arguments: Arc<[Argument]>,
    pub(crate) has_unpack: bool,
}

impl FieldFacts {
    pub(crate) fn new(
        class: ClassHandle,
        kind: Name,
        arguments: Arc<[Argument]>,
        has_unpack: bool,
    ) -> Self {
        Self(Arc::new(Field {
            class,
            kind,
            arguments,
            has_unpack,
        }))
    }

    pub(crate) fn parts(&self) -> &Field {
        &self.0
    }

    /// The class of the field.
    pub(crate) fn class(&self) -> &ClassHandle {
        &self.0.class
    }

    /// The type of the field as Odoo names it: `char`, `many2one`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.0.kind
    }

    /// The arguments of this definition only, positional ones under the names of their parameters.
    #[must_use]
    pub fn arguments(&self) -> &[Argument] {
        &self.0.arguments
    }

    /// Whether the call has `*args` or `**kwargs` or the class of the field sets arguments itself,
    /// so `arguments` may be incomplete.
    #[must_use]
    pub fn has_unpack(&self) -> bool {
        self.0.has_unpack
    }

    pub(crate) fn argument(&self, name: &str) -> Option<&Value> {
        self.0
            .arguments
            .iter()
            .find(|argument| argument.name.as_deref() == Some(name))
            .map(|argument| &argument.value)
    }
}
