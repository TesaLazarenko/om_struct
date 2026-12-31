// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a module writes about access: `om-struct access --from MODULE`.

use om_struct::{ModelRef, RecordDefinitionRef};

use super::by_role;
use super::lines::{Columns, part, who, writes_groups};
use crate::listing::{is_from, is_of, lines_of, written_for};
use crate::perspective::Perspective;

/// The access records and the groups of fields that a module writes, in one model or in all.
pub(super) fn written_in(
    seen: &Perspective<'_>,
    from: &str,
    model: Option<&ModelRef<'_>>,
) -> String {
    let title = match model {
        Some(model) => format!("{}  access from {from}", model.name()),
        None => format!("access written in {from}"),
    };
    let mut records = match model {
        Some(model) => model.access(),
        None => seen.view.access_records().collect(),
    };
    records.retain(|record| are_from(&record.definitions(), from));
    records.sort_by_key(|record| record.model().map(str::to_owned));
    let columns = Columns {
        has_model: model.is_none(),
        has_groups: true,
    };
    let found = by_role(seen, &records, columns, true)
        + &part(
            "fields for some users only:",
            &fields_from(seen, from, model),
        );
    let found = if found.is_empty() { "none\n" } else { &found };
    let has_groups = model.is_none()
        && seen
            .view
            .groups()
            .iter()
            .any(|group| are_from(&group.definitions(), from));
    let links = if has_groups {
        format!(
            "groups and what they imply: om-struct group --from {from}{}\n",
            seen.option
        )
    } else {
        String::new()
    };
    format!("{title}, {}\n{links}{found}", seen.title())
}

fn fields_from(seen: &Perspective<'_>, from: &str, model: Option<&ModelRef<'_>>) -> Vec<String> {
    let mut lines = Vec::new();
    for owner in seen.view.models() {
        if model.is_some_and(|model| model.name() != owner.name()) {
            continue;
        }
        for name in written_for(seen, &owner, Some(from)) {
            let Some(field) = owner.field(name).found() else {
                continue;
            };
            let mut steps = field.definitions().filter(|step| {
                let class = step.owner();
                is_from(&class, from) && is_of(&class, owner.name())
            });
            if let Some(step) = steps.find(writes_groups) {
                let prefix = model.map_or_else(|| format!("{}.", owner.name()), |_| String::new());
                let who = who(&field.visibility());
                lines.push(format!("{prefix}{name}  {who}  {}", lines_of(seen, &step)));
            }
        }
    }
    lines
}

/// Whether a module writes access records or groups of fields.
pub(crate) fn is_written_in(seen: &Perspective<'_>, from: &str) -> bool {
    !fields_from(seen, from, None).is_empty()
        || seen
            .view
            .access_records()
            .any(|record| are_from(&record.definitions(), from))
}

/// Whether the module writes one of the definitions.
fn are_from(definitions: &[RecordDefinitionRef<'_>], from: &str) -> bool {
    definitions.iter().any(|step| step.module().name() == from)
}
