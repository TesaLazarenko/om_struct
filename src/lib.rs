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

/// For the program `om-struct`, not a part of the interface.
#[doc(hidden)]
pub mod threads;

mod c3;
mod digest;
mod error;
mod field_parameters;
mod file_cache;
mod gap;
mod lookup;
mod member;
mod member_table;
mod model_name;
mod problem;
mod project;
mod python_files;
mod record;
mod rules;
mod signature;
mod snapshot;
mod syntax;
mod text;
mod value;
mod view;

pub use crate::error::Error;
pub use crate::gap::Gap;
pub use crate::lookup::Lookup;
pub use crate::member::{Binding, Decorator, FieldFacts, MemberContent, MethodFacts};
pub use crate::model_name::ModelName;
pub use crate::problem::Problem;
pub use crate::project::{Project, Unavailability};
pub use crate::record::{ACCESS_MODELS, LinkCommand, RecordAction, RecordValue};
pub use crate::rules::Version;
pub use crate::signature::{Parameter, ParameterKind, Signature};
pub use crate::snapshot::{
    Definition, DefinitionRef, Extent, GroupUse, MemberDefinitionRef, ModuleRef, RecordDefinition,
    RecordDefinitionRef, RecordField, Snapshot,
};
pub use crate::syntax::{AutoInstall, GroupUseKind, LineProblem};
pub use crate::text::{Location, Name, Span};
pub use crate::value::{Argument, Value};
pub use crate::view::{
    AccessCondition, AccessRecord, AccessRef, AccessRole, AttributeRef, Decision, Delegation,
    Denial, FieldRef, GroupField, GroupLink, GroupRef, GroupSwitch, Linearization, MemberRef,
    MethodRef, ModelKind, ModelRef, Operation, Outcome, ParentDecision, RecordFilter, RecordName,
    View, Visibility,
};

/// Compiles the examples of the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
#[doc = include_str!("../README.en.md")]
struct Readme;
