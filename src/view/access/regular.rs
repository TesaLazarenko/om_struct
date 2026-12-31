// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The links to `base.group_user_regular` that Odoo 20 writes itself.

use rustc_hash::{FxHashMap, FxHashSet};

use super::merge::Merger;
use super::merged::Link;
use crate::record::RecordValue;
use crate::text::Name;
use crate::value::Value;

const REGULAR: &str = "base.group_user_regular";
const DEFAULT: &str = "base.default_user_group";

/// What decides whether a group gets the link.
struct Candidate {
    position: usize,
    xmlid: Name,
    privilege: Option<Name>,
    implied: Vec<Name>,
    sequence: i64,
}

/// Replaces the links to `base.group_user_regular`: every regular group gives it, except the ones
/// that take it from a lower group of the same privilege.
pub(super) fn add_regular_links(merger: &mut Merger, light: &FxHashSet<Name>) {
    if !merger.is_group(REGULAR) {
        return;
    }
    for record in &mut merger.records {
        if &*record.model == "res.groups" {
            record.links.retain(|link| &*link.group != REGULAR);
        }
    }
    let candidates = candidates(merger);
    let is_regular =
        |xmlid: &Name| !light.contains(xmlid) && !matches!(&**xmlid, REGULAR | DEFAULT);
    let regular: FxHashSet<&Name> = candidates
        .iter()
        .map(|group| &group.xmlid)
        .filter(|xmlid| is_regular(xmlid))
        .collect();
    let ranks = ranks(&candidates);
    let mut ordered: Vec<_> = candidates
        .iter()
        .zip(ranks)
        .filter(|(group, _)| regular.contains(&group.xmlid))
        .collect();
    ordered.sort_by_key(|(group, rank)| (*rank, group.sequence, group.position));
    let mut served: FxHashSet<&Name> = FxHashSet::default();
    let mut given = Vec::new();
    for (group, _) in ordered {
        let is_first = match &group.privilege {
            None => true,
            Some(_) if !group.implied.iter().any(|id| regular.contains(id)) => true,
            Some(privilege) => served.insert(privilege),
        };
        if is_first {
            given.push(group.position);
        }
    }
    for position in given {
        if let Some(record) = merger.records.get_mut(position) {
            record.links.push(Link {
                group: REGULAR.into(),
                place: None,
            });
        }
    }
}

fn candidates(merger: &Merger) -> Vec<Candidate> {
    let records = merger.records.iter().enumerate();
    let groups = records.filter(|(_, record)| &*record.model == "res.groups");
    let candidates = groups.filter_map(|(position, record)| {
        Some(Candidate {
            position,
            xmlid: record.xmlid.clone()?,
            privilege: record.reference("privilege_id"),
            implied: record.links.iter().map(|link| link.group.clone()).collect(),
            sequence: match record.value("sequence") {
                Some(RecordValue::Value(Value::Int(number))) => *number,
                Some(RecordValue::Text(text)) => text.trim().parse().unwrap_or(0),
                _ => 0,
            },
        })
    });
    candidates.collect()
}

/// How many groups of its privilege each group implies, itself included.
fn ranks(groups: &[Candidate]) -> Vec<usize> {
    let by_id: FxHashMap<&Name, &Candidate> =
        groups.iter().map(|group| (&group.xmlid, group)).collect();
    let rank = |group: &Candidate| {
        let Some(privilege) = &group.privilege else {
            return 0;
        };
        let mut passed = FxHashSet::default();
        let mut waiting = vec![&group.xmlid];
        let mut count = 0;
        while let Some(xmlid) = waiting.pop() {
            let Some(implied) = by_id.get(xmlid).filter(|_| passed.insert(xmlid)) else {
                continue;
            };
            count += usize::from(implied.privilege.as_ref() == Some(privilege));
            waiting.extend(&implied.implied);
        }
        count
    };
    groups.iter().map(rank).collect()
}
