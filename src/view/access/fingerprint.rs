// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A fingerprint of groups and access.

use std::collections::BTreeSet;

use super::overrides::{Subject, central_overrides, named_models, own_overrides};
use super::{Group, Record};
use crate::digest::Digest;
use crate::gap::Gap;
use crate::syntax::{Effect, FunctionFacts};
use crate::text::Name;
use crate::view::{ModelRef, View};

impl View {
    /// A value that changes only when the groups, the access records, the groups of fields or what
    /// code decides about them do. Shifts of lines do not change it. Fields and overridden methods
    /// come from Python files, so an answer about access depends on [`Self::fingerprint`] too.
    #[must_use]
    pub fn access_fingerprint(&self) -> u64 {
        let mut digest = Digest::new();
        let data = self.data.access();
        for group in self.groups() {
            if let Some(group) = data.groups.get(group.position as usize) {
                self.add_group(&mut digest, group);
            }
        }
        for name in data.by_name() {
            digest.add(name);
        }
        for record in &data.records {
            add_record(&mut digest, record);
        }
        for model in self.data.registry.models_by_name() {
            let model = ModelRef::new(&self.data, model);
            digest.add((model.name(), model.checks_inherits_access()));
            for parent in model.inherits() {
                digest.add((parent.model, model.creates_by_superuser(parent.model)));
            }
            for subject in [Subject::Records, Subject::Fields] {
                for method in own_overrides(&self.data, model.model, subject).iter() {
                    digest.add((&method.class.qualified_name, &method.method));
                }
            }
        }
        for method in central_overrides(&self.data, None) {
            digest.add((&method.class.qualified_name, &method.method));
            digest.add(named_models(&self.data, &method));
        }
        for gap in &data.gaps {
            add_gap(&mut digest, &gap.gap);
            digest.add((&gap.scope, &gap.words));
        }
        self.add_settings(&mut digest);
        self.add_switches(&mut digest);
        for field in self.data.fields_with_groups() {
            digest.add((field.model().name(), field.name(), field.visibility()));
        }
        for gap in self.access_gaps() {
            add_gap(&mut digest, &gap);
        }
        digest.finish()
    }

    fn add_group(&self, digest: &mut Digest, group: &Group) {
        let data = self.data.access();
        digest.add((&group.xmlid, &group.name, &group.privilege, &group.category));
        for link in &group.implied {
            let implied = data.groups.get(link.group as usize);
            digest.add((implied.map(|group| &group.xmlid), link.place.is_none()));
        }
    }

    /// The functions that switch groups and records on, with what they and their callers name.
    fn add_switches(&self, digest: &mut Digest) {
        let known: BTreeSet<&Name> = self.data.access().xmlids().collect();
        let named = |facts: &FunctionFacts| -> BTreeSet<Name> {
            let names = facts.strings.iter();
            names.filter(|name| known.contains(name)).cloned().collect()
        };
        for switching in self.data.switching_functions() {
            let Some(facts) = switching.facts() else {
                continue;
            };
            let effects = [Effect::ChangesGroups, Effect::WritesActive];
            let callers: Vec<_> = switching.function.callers().map(named).collect();
            digest.add((switching.function.path().file_name(), &facts.name));
            digest.add((effects.map(|effect| facts.has_effect(effect)), named(facts)));
            digest.add(callers);
        }
    }

    fn add_settings(&self, digest: &mut Digest) {
        let settings = self.model("res.config.settings").found();
        for field in settings.into_iter().flat_map(|model| model.fields()) {
            if let Some(implied) = field.argument("implied_group") {
                let groups = field.argument("group").map(|groups| groups.to_string());
                digest.add((field.name(), implied.to_string(), groups));
            }
        }
    }
}

fn add_record(digest: &mut Digest, record: &Record) {
    digest.add((&record.xmlid, record.role, &record.model, &record.groups));
    digest.add((&record.operations, &record.possible, record.is_active));
    digest.add((
        &record.name,
        &record.domain.text,
        record.has_computed_groups,
    ));
}

/// Lines are left out: they move with other lines.
fn add_gap(digest: &mut Digest, gap: &Gap) {
    digest.add((gap.kind(), gap.path()));
    digest.add((gap.record(), gap.field(), gap.missing()));
    digest.add((gap.class(), gap.method(), gap.module()));
    if gap.path().is_none() {
        digest.add(gap.to_string());
    }
}
