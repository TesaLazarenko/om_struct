// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in views, menus, actions, code and scripts.

mod python;
mod script;
mod text;
mod view_part;
mod views;

use std::sync::Arc;

pub(crate) use self::python::parse_questions;
pub(crate) use self::script::parse_script;
pub(crate) use self::view_part::ViewPart;
pub(crate) use self::views::parse_views;
use crate::text::{Name, Place};

/// Methods that ask whether a user has a group.
const QUESTIONS: [&str; 5] = [
    "has_group",
    "has_groups",
    "user_has_groups",
    "_has_group",
    "_is_feature_enabled",
];
/// What takes a name that is just written in a text.
const STRING: &str = "string";

/// Where the name of a group is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum GroupUseKind {
    /// A field of a record, also of a menu or a view.
    Record,
    /// A part of a view or a template.
    ViewPart,
    /// A string in Python.
    Code,
    /// A string in JavaScript or in a template of a component.
    Script,
}

/// A name of a group in a file.
#[derive(Debug)]
pub(crate) struct GroupName {
    pub(crate) group: Name,
    pub(crate) kind: GroupUseKind,
    /// The model of the record.
    pub(crate) model: Option<Name>,
    /// The external id of the record or the name of the function.
    pub(crate) owner: Option<Name>,
    /// The field, the attribute or the method that takes the name.
    pub(crate) used_by: Name,
    /// Whether the name follows `!`, so the users of the group are left out.
    pub(crate) is_excluded: bool,
    /// Whether the record or the view takes the group away.
    pub(crate) is_removed: bool,
    pub(crate) part: Option<Arc<ViewPart>>,
    /// Whether it cannot be the name of anything but a group.
    pub(crate) is_certain: bool,
    pub(crate) place: Place,
}
