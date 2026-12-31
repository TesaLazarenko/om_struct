// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The users that `--group` describes.

use std::collections::BTreeSet;

use om_struct::{AccessRef, GroupRef};

use crate::Mistake;
use crate::perspective::Perspective;

/// Every user has one of these.
pub(super) const EVERY_USER: [&str; 3] =
    ["base.group_user", "base.group_portal", "base.group_public"];

/// The groups of `--group`.
pub(super) struct Users<'r> {
    pub(super) names: Vec<&'r str>,
    /// With everything that they imply.
    pub(super) all: BTreeSet<String>,
    /// ` --group GROUP` for the commands in answers.
    pub(super) options: String,
}

impl<'r> Users<'r> {
    /// `None` when the question names no groups.
    pub(super) fn new(
        seen: &Perspective<'_>,
        names: &'r [String],
    ) -> Result<Option<Self>, Mistake> {
        if names.is_empty() {
            return Ok(None);
        }
        let mut groups = Vec::new();
        for name in names {
            let group = seen.group(name);
            groups.push(group.map_err(|answer| Mistake(answer.trim_end().to_owned()))?);
        }
        if let Some(problem) = exclusive(&groups) {
            return Err(Mistake(problem));
        }
        let implied = groups.iter().flat_map(GroupRef::all_implied);
        let all = groups.iter().copied().chain(implied);
        let options = names.iter().map(|name| format!(" --group {name}"));
        Ok(Some(Self {
            names: names.iter().map(String::as_str).collect(),
            all: all.map(|group| group.xmlid().to_owned()).collect(),
            options: options.collect(),
        }))
    }

    /// Whether the record is for them.
    pub(super) fn matches(&self, record: &AccessRef<'_>) -> bool {
        let mut groups = record.groups();
        groups.len() == 0 || groups.any(|group| self.all.contains(group))
    }

    /// Whether they are internal, portal or public users, as every real one is.
    pub(super) fn are_complete(&self) -> bool {
        EVERY_USER.iter().any(|group| self.all.contains(*group))
    }
}

/// Why no user has all these groups.
fn exclusive(groups: &[GroupRef<'_>]) -> Option<String> {
    let mut found = Vec::new();
    for group in groups {
        for kind in std::iter::once(*group).chain(group.all_implied()) {
            if !kind.disjoint().is_empty() {
                found.push((group.xmlid(), kind.xmlid()));
            }
        }
    }
    let (first, second) = found.iter().enumerate().find_map(|(position, first)| {
        let mut others = found.iter().skip(position + 1);
        Some((first, others.find(|second| second.1 != first.1)?))
    })?;
    let implies = |(group, kind): &(&str, &str)| format!("{group} implies {kind}");
    Some(match (first.0 == first.1, second.0 == second.1) {
        (true, true) => {
            let mut names = [first.1, second.1];
            names.sort_unstable();
            format!(
                "{} exclude each other, no user has both",
                names.join(" and ")
            )
        }
        (false, true) => format!(
            "{}, which excludes {}: no user has both",
            implies(first),
            second.1
        ),
        (true, false) => format!(
            "{}, which excludes {}: no user has both",
            implies(second),
            first.1
        ),
        (false, false) => format!(
            "{} and {}, which exclude each other: no user has both",
            implies(first),
            implies(second)
        ),
    })
}
