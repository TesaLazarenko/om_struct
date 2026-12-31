// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Users with some groups.

use rustc_hash::FxHashSet;

use super::{AccessData, AccessRef, EXCLUSIVE, GroupRef};
use crate::error::Error;
use crate::gap::Gap;
use crate::lookup::Lookup;
use crate::text::Name;
use crate::view::ViewData;

/// Groups with everything that they imply.
#[derive(Clone, Debug, Default)]
pub(super) struct Users {
    groups: FxHashSet<u32>,
    /// Why some of the groups are not known.
    pub(super) gaps: Vec<Gap>,
}

impl Users {
    pub(super) fn with(view: &ViewData, groups: &[&str]) -> Result<Self, Error> {
        let data = view.access();
        let mut named = Vec::new();
        let mut gaps = Vec::new();
        for xmlid in groups {
            match view.group(xmlid) {
                Lookup::Found(position) => named.push(position),
                Lookup::Absent => {
                    return Err(Error::UnknownGroup {
                        group: (*xmlid).into(),
                    });
                }
                Lookup::Unknown(reasons) => gaps.extend(reasons),
            }
        }
        let users = Self {
            groups: data.closure(named),
            gaps,
        };
        let mut exclusive = users.exclusive(data);
        if let (Some(first), Some(second)) = (exclusive.next(), exclusive.next()) {
            return Err(Error::ExclusiveGroups {
                first: first.into(),
                second: second.into(),
            });
        }
        drop(exclusive);
        Ok(users)
    }

    pub(super) fn of_group(group: &GroupRef<'_>) -> Self {
        Self {
            groups: group.view.access().closure([group.position]),
            gaps: Vec::new(),
        }
    }

    /// These users with one more group, unless one of their groups excludes it.
    pub(super) fn joined(&self, group: &GroupRef<'_>) -> Option<Self> {
        let mut joined = self.clone();
        joined.groups.extend(Self::of_group(group).groups);
        let count = joined.exclusive(group.view.access()).count();
        (count < 2).then_some(joined)
    }

    /// Leaves out the groups that these users cannot have, unless there are no others.
    pub(super) fn keep_possible(&self, groups: &mut Vec<GroupRef<'_>>) {
        let is_possible = |group: &GroupRef<'_>| self.joined(group).is_some();
        if groups.iter().any(is_possible) {
            groups.retain(is_possible);
        }
    }

    pub(super) fn has(&self, data: &AccessData, xmlid: &str) -> bool {
        data.position(xmlid)
            .is_some_and(|position| self.groups.contains(&position))
    }

    /// Those of their groups that exclude each other.
    fn exclusive(&self, data: &AccessData) -> impl Iterator<Item = &'static str> {
        EXCLUSIVE.into_iter().filter(|xmlid| self.has(data, xmlid))
    }

    pub(super) fn may_use(&self, access: &AccessRef<'_>) -> bool {
        let data = access.view.access();
        let mut groups = access.groups();
        groups.len() == 0 || groups.any(|xmlid| self.has(data, xmlid))
    }

    /// Why these users may have more groups than the files say.
    pub(super) fn computed_groups(&self, data: &AccessData) -> Vec<Gap> {
        self.groups
            .iter()
            .filter_map(|position| data.groups.get(*position as usize))
            .flat_map(|group| group.computed("implied_ids"))
            .cloned()
            .collect()
    }

    /// Why code may give one of the groups to these users.
    pub(super) fn gains(&self, data: &AccessData, names: &[Name]) -> Vec<Gap> {
        if names.is_empty() {
            return Vec::new();
        }
        let is_named = |position: &u32| {
            let group = data.groups.get(*position as usize);
            group.is_some_and(|group| names.contains(&group.xmlid))
        };
        let mut gaps = self.computed_groups(data);
        for (position, group) in (0..).zip(&data.groups) {
            let mut computed = group.computed("implied_by_ids").peekable();
            if computed.peek().is_some()
                && !self.groups.contains(&position)
                && data.closure([position]).iter().any(is_named)
            {
                gaps.extend(computed.cloned());
            }
        }
        gaps
    }
}
