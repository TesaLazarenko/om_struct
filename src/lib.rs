// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Static structure of Odoo models.
//!
//! The library reads the sources of Odoo and of addons without running them and answers what a
//! model consists of from the point of view of one module: which fields and methods it has, with
//! which arguments, who adds or overrides them and where that is written.
//!
//! Start with [`Project::open`], take a [`Snapshot`] of all files and ask it for a [`View`] of a
//! module.

mod error;
mod files;
mod fingerprint;
mod gap;
mod linearize;
mod member;
mod problem;
mod project;
mod rules;
mod snapshot;
mod syntax;
mod text;
mod value;
mod view;

pub use crate::error::Error;
pub use crate::gap::{Gap, Lookup};
pub use crate::member::{
    Binding, Decorator, FieldFacts, MemberContent, MethodFacts, Parameter, ParameterKind, Signature,
};
pub use crate::problem::Problem;
pub use crate::project::{Project, Unavailability};
pub use crate::rules::Version;
pub use crate::snapshot::{
    Definition, DefinitionRef, Extent, MemberDefinitionRef, ModelName, ModuleRef, Snapshot,
};
pub use crate::syntax::AutoInstall;
pub use crate::text::{Location, Name, Span};
pub use crate::value::{Argument, Value};
pub use crate::view::{
    AttributeRef, Delegation, FieldRef, Linearization, MemberRef, MethodRef, ModelKind, ModelRef,
    View,
};

/// Compiles the examples of the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
#[doc = include_str!("../README.en.md")]
struct Readme;
