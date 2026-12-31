// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Reasons of uncertainty with what each of them may change.

use std::collections::BTreeSet;

use super::code::hook_gaps;
use super::merge::{Call, Merger};
use super::scope::{Named, Scope, ScopedGap};
use super::{AccessData, EXCLUSIVE, Group};
use crate::gap::Gap;
use crate::text::Name;
use crate::view::ViewData;

impl Gap {
    /// Whether it says that code computes the field.
    fn is_computed(&self, field: &str) -> bool {
        matches!(self, Self::ComputedRecord { field: computed, .. } if &**computed == field)
    }
}

impl Group {
    /// The gaps that say that code computes the field.
    pub(super) fn computed(&self, field: &'static str) -> impl Iterator<Item = &Gap> {
        self.gaps.iter().filter(move |gap| gap.is_computed(field))
    }
}

/// All reasons that touch more than the record in which they are.
pub(super) fn scoped_gaps(view: &ViewData, data: &AccessData, merger: Merger) -> Vec<ScopedGap> {
    let mut found = merger.gaps;
    let calls = merger.calls.into_iter();
    found.extend(calls.map(|call| of_call(view, data, call)));
    let everywhere = view.registry.everywhere.iter();
    let unavailable = everywhere.filter(|gap| matches!(gap, Gap::UnavailableModule { .. }));
    found.extend(unavailable.cloned().map(ScopedGap::everywhere));
    found.extend(hook_gaps(view, data));
    found.extend(of_unknown_models(data));
    found.extend(of_reverse_links(data));
    found
}

/// The gap of a call or of an unreadable file, which touches what its words name.
fn of_call(view: &ViewData, data: &AccessData, call: Call) -> ScopedGap {
    let Call { gap, words } = call;
    let records = data.xmlids().filter(|id| words.has_record(id));
    let models = view.registry.models.iter().map(|model| &model.name);
    let named = Named {
        records: records.cloned().collect(),
        models: models
            .filter(|name| words.has_model(name))
            .cloned()
            .collect(),
    };
    if words.is_call {
        ScopedGap {
            gap,
            scope: data.changed_by_code(named),
            words: None,
        }
    } else {
        ScopedGap {
            gap,
            scope: Scope::Named(named),
            words: Some(words),
        }
    }
}

/// A record whose model code computes may be about any model.
fn of_unknown_models(data: &AccessData) -> Vec<ScopedGap> {
    data.records
        .iter()
        .filter(|record| record.model.is_none() && record.is_active != Some(false))
        .flat_map(|record| &record.gaps)
        .filter(|gap| gap.is_computed("model_id"))
        .cloned()
        .map(ScopedGap::any_model)
        .collect()
}

/// The groups that imply this one and the rules that name it are written in the group itself, so
/// computed ones may change the access of any other group.
fn of_reverse_links(data: &AccessData) -> Vec<ScopedGap> {
    let mut found = Vec::new();
    for group in &data.groups {
        for gap in &group.gaps {
            if gap.is_computed("rule_groups") {
                found.push(ScopedGap::any_model(gap.clone()));
            } else if gap.is_computed("implied_by_ids") {
                let named = Named {
                    records: BTreeSet::from([group.xmlid.clone()]),
                    ..Named::default()
                };
                found.push(ScopedGap {
                    gap: gap.clone(),
                    scope: data.changed_by_code(named),
                    words: None,
                });
            }
        }
    }
    found
}

impl AccessData {
    /// External ids of groups and access records.
    pub(super) fn xmlids(&self) -> impl Iterator<Item = &Name> {
        let records = self
            .records
            .iter()
            .filter_map(|record| record.xmlid.as_ref());
        self.groups.iter().map(|group| &group.xmlid).chain(records)
    }

    /// What code changes when it names these records: the models of the records and the models
    /// whose records name the groups or the ones that those imply. Nothing named is everything.
    pub(super) fn changed_by_code(&self, mut named: Named) -> Scope {
        if named.records.is_empty() {
            return Scope::Everything;
        }
        let groups = named.records.iter().filter_map(|id| self.position(id));
        let closure = self.closure(groups.filter(|group| self.is_special(*group)));
        let touched: BTreeSet<&Name> = closure
            .iter()
            .filter(|group| self.is_special(**group))
            .filter_map(|group| Some(&self.groups.get(*group as usize)?.xmlid))
            .collect();
        for record in &self.records {
            let is_named = record
                .xmlid
                .as_ref()
                .is_some_and(|id| named.records.contains(id));
            if is_named || record.groups.iter().any(|group| touched.contains(group)) {
                named.models.extend(record.model.clone());
            }
        }
        Scope::Named(named)
    }

    /// Whether not every user has the group or one like it.
    fn is_special(&self, position: u32) -> bool {
        let group = self.groups.get(position as usize);
        group.is_some_and(|group| !EXCLUSIVE.contains(&&*group.xmlid))
    }
}
