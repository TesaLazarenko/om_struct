// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in scripts and in templates of components.

use super::text::{Ranges, arguments_of, names_outside_calls, offset};
use super::{GroupName, GroupUseKind, QUESTIONS, STRING};
use crate::syntax::data::span;
use crate::text::LineIndex;

/// Names of groups in a script or in a template of a component.
pub(crate) fn parse_script(text: &str) -> Vec<GroupName> {
    let methods = QUESTIONS.into_iter().chain(["hasGroup"]);
    let asked =
        methods.flat_map(|method| arguments_of(text, method).map(move |name| (name, method)));
    let written = names_outside_calls(text)
        .into_iter()
        .map(|name| (name, STRING));
    let mut found: Vec<_> = asked.chain(written).collect();
    if found.is_empty() {
        return Vec::new();
    }
    let comments = Ranges::of_comments(text);
    found.retain(|(name, _)| !comments.has(offset(text, name)));
    let lines = LineIndex::new(text);
    let names = found.into_iter().map(|(name, used_by)| {
        let start = offset(text, name);
        let place = span(&(start..start + name.len()));
        GroupName {
            group: name.into(),
            kind: GroupUseKind::Script,
            model: None,
            owner: None,
            used_by: used_by.into(),
            is_excluded: false,
            is_removed: false,
            part: None,
            is_certain: used_by != STRING,
            place: lines.place(place, place),
        }
    });
    names.collect()
}
