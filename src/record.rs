// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values that files of data write into fields of records.

use crate::text::Name;
use crate::value::Value;

/// Models whose records decide who has access.
pub const ACCESS_MODELS: [&str; 4] = ["res.groups", "ir.model.access", "ir.rule", "ir.access"];
/// Models whose records only give names to groups.
const NAMING_MODELS: [&str; 2] = ["res.groups.privilege", "ir.module.category"];

/// All models whose records are read.
pub(crate) fn models_of_access() -> impl Iterator<Item = &'static str> {
    ACCESS_MODELS.into_iter().chain(NAMING_MODELS)
}

/// What a file of data gives to one field of a record.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RecordValue {
    /// A text, also a cell of a CSV file.
    Text(Name),
    /// Another record by its external id.
    Ref(Name),
    /// A literal, `None` for an empty reference in a CSV file.
    Value(Value),
    /// Changes of links with other records.
    Commands(Vec<LinkCommand>),
    /// The model that `search="[('model', '=', '…')]"` finds.
    ModelSearch(Name),
    /// Anything that needs running code: the text of the expression.
    Computed(Name),
}

/// One change of links with other records, which are given by external ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkCommand {
    /// Adds a link: `(4, id)`.
    Link(Name),
    /// Removes a link: `(3, id)`.
    Unlink(Name),
    /// Removes all links: `(5,)`.
    Clear,
    /// Replaces all links: `(6, 0, ids)`.
    Set(Vec<Name>),
}

/// How a file of data writes a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordAction {
    /// Creates the record or updates the one with the same external id.
    Record,
    /// Calls `write` of an existing record.
    Write,
}
