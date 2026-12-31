// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups and access records made from merged records.

use rustc_hash::FxHashSet;

use super::access_record::access_record;
use super::gaps::scoped_gaps;
use super::merge::Merger;
use super::merged::Merged;
use super::regular::add_regular_links;
use super::{AccessData, Group, Implied};
use crate::text::Name;
use crate::value::Value;
use crate::view::ViewData;

pub(super) fn build(view: &ViewData) -> AccessData {
    let mut merger = Merger::read(view.snapshot.data(), &view.modules);
    if view.snapshot.version().has_regular_groups() {
        add_regular_links(&mut merger, &light_groups(view));
    }
    let mut data = AccessData::default();
    let model_ids = view.model_ids();
    for record in &merger.records {
        match &*record.model {
            "res.groups" => add_group(&mut data, record),
            "res.groups.privilege" | "ir.module.category" => {
                if let Some(xmlid) = &record.xmlid {
                    data.names.insert(xmlid.clone(), record.text("name"));
                }
            }
            _ => data.add_record(access_record(view, record, &merger, &model_ids)),
        }
    }
    link_groups(view, &mut data, &merger);
    data.gaps = scoped_gaps(view, &data, merger);
    data
}

/// The groups that methods `_get_light_group_xmlids` return.
fn light_groups(view: &ViewData) -> FxHashSet<Name> {
    let Some(model) = view.model("res.groups") else {
        return FxHashSet::default();
    };
    let classes = model.linearization(&view.registry.classes);
    let lists = classes.filter_map(|class| class.attributes.get("_get_light_group_xmlids"));
    let names = lists.flat_map(|value| match value {
        Value::List(items) => &items[..],
        _ => &[],
    });
    names
        .filter_map(|name| name.as_str().map(Name::from))
        .collect()
}

fn add_group(data: &mut AccessData, record: &Merged) {
    let Some(xmlid) = &record.xmlid else {
        return;
    };
    let position = u32::try_from(data.groups.len()).unwrap_or(u32::MAX);
    data.group_positions.insert(xmlid.clone(), position);
    data.groups.push(Group {
        xmlid: xmlid.clone(),
        name: record.text("name"),
        privilege: record.reference("privilege_id"),
        category: record.reference("category_id"),
        implied: Vec::new(),
        implied_by: Vec::new(),
        places: record.places.clone(),
        gaps: record.computed_gaps(&["implied_ids", "implied_by_ids", "rule_groups"]),
    });
}

/// Turns links into positions; links to groups that do not exist become gaps.
fn link_groups(view: &ViewData, data: &mut AccessData, merger: &Merger) {
    let positions = std::mem::take(&mut data.group_positions);
    let records = merger.records.iter();
    let groups = records.filter(|record| &*record.model == "res.groups" && record.xmlid.is_some());
    let mut inverse: Vec<(u32, u32)> = Vec::new();
    for ((position, record), group) in (0..).zip(groups).zip(&mut data.groups) {
        for link in &record.links {
            if let Some(implied) = positions.get(&link.group) {
                inverse.push((*implied, position));
                group.implied.push(Implied {
                    group: *implied,
                    place: link.place.clone(),
                });
            } else {
                group
                    .gaps
                    .extend(record.missing(view, &link.group, "implied_ids"));
            }
        }
    }
    for (implied, by) in inverse {
        if let Some(group) = data.groups.get_mut(implied as usize) {
            group.implied_by.push(by);
        }
    }
    data.group_positions = positions;
}
