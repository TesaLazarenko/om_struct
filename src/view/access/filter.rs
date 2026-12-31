// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which records pass, and how filters are joined.

use super::AccessRecord;
use crate::text::Name;
use crate::view::Delegation;

/// Which records pass.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordFilter {
    /// All of them.
    All,
    /// None.
    Nothing,
    /// Those in the domain of an access record.
    Domain(AccessRecord),
    /// Those that pass every filter.
    And(Vec<Self>),
    /// Those that pass one of the filters.
    Or(Vec<Self>),
    /// Those whose parent of `_inherits` passes.
    Parent {
        /// The field that leads to the parent.
        field: Name,
        /// The parent model.
        model: Name,
        /// The filter of the parent.
        filter: Box<Self>,
    },
}

impl RecordFilter {
    /// The filter of a parent as its heir sees it.
    pub(super) fn of_parent(delegation: Delegation<'_>, filter: &Self) -> Self {
        match filter {
            Self::All => Self::All,
            Self::Nothing => Self::Nothing,
            filter => Self::Parent {
                field: delegation.field.into(),
                model: delegation.model.into(),
                filter: Box::new(filter.clone()),
            },
        }
    }

    /// Those that pass every filter.
    pub(super) fn all(mut filters: Vec<Self>) -> Self {
        if filters.contains(&Self::Nothing) {
            return Self::Nothing;
        }
        filters.retain(|filter| *filter != Self::All);
        joined(filters, Self::And).unwrap_or(Self::All)
    }

    /// Those that pass one of the filters.
    pub(super) fn any(mut filters: Vec<Self>) -> Self {
        if filters.contains(&Self::All) {
            return Self::All;
        }
        filters.retain(|filter| *filter != Self::Nothing);
        joined(filters, Self::Or).unwrap_or(Self::Nothing)
    }
}

fn joined(
    mut filters: Vec<RecordFilter>,
    join: impl Fn(Vec<RecordFilter>) -> RecordFilter,
) -> Option<RecordFilter> {
    if filters.len() > 1 {
        Some(join(filters))
    } else {
        filters.pop()
    }
}
