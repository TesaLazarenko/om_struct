// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records of groups and access rights in the files of data.

mod fields;
mod grants;
mod merged;
mod references;

use std::collections::{BTreeMap, BTreeSet};

use om_struct::{
    Gap, ModuleRef, Name, RecordAction, RecordDefinitionRef, RecordField, RecordValue, Version,
};

pub(super) use self::fields::{column, is_table};
pub(super) use self::merged::MergedRecords;
use self::references::references;
use super::Check;

const GROUP: &str = "res.groups";
const RULE: &str = "ir.rule";
/// What Odoo itself creates before any file of data.
const GIVEN: &str = "base.group_user";

/// The records of the module in the order of loading.
struct Written<'v> {
    module: ModuleRef<'v>,
    records: Vec<RecordDefinitionRef<'v>>,
    /// Where the module creates each record with an id of its own.
    created: BTreeMap<&'v str, usize>,
    /// Records of other modules that do not exist, so Odoo refuses to change them.
    refused: BTreeSet<Name>,
    /// External ids of all models in sight.
    model_ids: BTreeSet<Name>,
}

impl<'v> Check<'v> {
    fn merged(&self) -> &MergedRecords<'v> {
        let view = &self.seen.view;
        self.merged.get_or_init(|| MergedRecords::of(view))
    }

    /// Checks the records and tells how many different ones the module writes.
    pub(super) fn records(&self, module: ModuleRef<'v>) -> usize {
        let records = module.records();
        let mut created = BTreeMap::new();
        for (position, record) in records.iter().enumerate() {
            if let (Some(xmlid), RecordAction::Record) = (record.xmlid(), record.action())
                && owner(xmlid) == module.name()
                && xmlid != GIVEN
                // Categories come from manifests too.
                && record.model() != "ir.module.category"
            {
                created.entry(xmlid).or_insert(position);
            }
        }
        let models = self.seen.view.models();
        let written = Written {
            refused: self.refused(module, &records),
            module,
            records,
            created,
            model_ids: models.flat_map(|model| model.external_ids()).collect(),
        };
        let mut counted = BTreeSet::new();
        for (position, record) in written.records.iter().enumerate() {
            if !matches!(
                record.model(),
                "res.groups.privilege" | "ir.module.category"
            ) {
                let anonymous = record.xmlid().is_none().then_some(position);
                counted.insert((record.xmlid(), anonymous));
            }
            if self.has_model_of_record(record) {
                self.record(&written, position, record);
            }
        }
        self.models_without_grants(module);
        counted.len()
    }

    fn refused(
        &self,
        module: ModuleRef<'v>,
        records: &[RecordDefinitionRef<'v>],
    ) -> BTreeSet<Name> {
        if !records.iter().any(changes_other_module) {
            return BTreeSet::new();
        }
        let gaps = self.seen.view.access_gaps().into_iter();
        let missing = gaps.filter_map(|gap| match gap {
            Gap::ChangeOfMissingRecord {
                module: changing,
                missing,
                ..
            } if *changing == *module.name() => Some(missing),
            _ => None,
        });
        missing.collect()
    }

    /// Odoo 20 has one model in the place of two.
    fn has_model_of_record(&self, record: &RecordDefinitionRef<'v>) -> bool {
        let version = self.seen.view.snapshot().version();
        let is_joint = version.has_joint_access_model();
        let instead = match record.model() {
            "ir.model.access" | RULE if is_joint => "ir.access",
            "ir.access" if !is_joint => "ir.model.access",
            "res.groups.privilege" if version < Version::V19 => "ir.module.category",
            _ => return true,
        };
        let place = record.location();
        let is_table = is_table(place.path());
        let advice = if is_table {
            format!("move the lines to security/{instead}.csv")
        } else {
            format!("write a record of {instead}")
        };
        let line = if is_table { 1 } else { place.line() };
        let model = record.model();
        let text = format!("Odoo {version} has no model {model}: {advice}");
        self.report(place.path(), line, text);
        false
    }

    fn record(&self, written: &Written<'v>, position: usize, record: &RecordDefinitionRef<'v>) {
        if let Some(problem) = record.problem() {
            let path = record.location().path();
            self.report(path, problem.line, problem.message.to_string());
            return;
        }
        let fields = record.fields();
        if let Some(xmlid) = record.xmlid().filter(|id| written.refused.contains(*id))
            && changes_other_module(record)
        {
            let place = record.location();
            self.report(
                place.path(),
                place.line(),
                self.missing_record(record, xmlid),
            );
        }
        let created = record.xmlid().and_then(|id| written.created.get(id));
        if created == Some(&position) || record.xmlid().is_none() {
            self.missing_fields(record, &fields);
        } else if let Some(first) = created.and_then(|first| written.records.get(*first)) {
            self.repeated(first, record);
        }
        for &field in &fields {
            self.field_of_record(record, field);
            for id in references(field.value()) {
                self.reference(written, position, field, id);
            }
        }
        match record.model() {
            GROUP => self.exclusive_groups(record),
            RULE => {
                self.global_rule(record, &fields);
                self.rule_without_operations(record);
            }
            "ir.model.access" => self.grant_to_everyone(record),
            _ => {}
        }
    }

    /// Odoo changes records of other modules, but does not create them.
    fn missing_record(&self, record: &RecordDefinitionRef<'v>, xmlid: &str) -> String {
        let of_group = (record.model() == GROUP).then(|| self.missing_group(xmlid));
        of_group.flatten().unwrap_or_else(|| {
            let hint = self.seen.hint_for_record(xmlid).tail();
            format!("no record {xmlid} to change{hint}")
        })
    }

    /// The second record of a file with the same id silently replaces values of the first one.
    fn repeated(&self, first: &RecordDefinitionRef<'v>, record: &RecordDefinitionRef<'v>) {
        let given: BTreeSet<_> = first.fields().iter().map(RecordField::name).collect();
        let is_again = record.fields().iter().any(|field| {
            !matches!(field.value(), RecordValue::Commands(_)) && given.contains(field.name())
        });
        let (first, place) = (first.location(), record.location());
        let is_near = first.path() == place.path();
        if record.action() == RecordAction::Record && is_near && is_again {
            let id = record.xmlid().unwrap_or_default();
            let line = first.line();
            let text = format!("{id} is already on line {line}, this record replaces its values");
            self.report(place.path(), place.line(), text);
        }
    }
}

/// Whether a file writes the record with an id of another module.
fn changes_other_module(record: &RecordDefinitionRef<'_>) -> bool {
    let is_foreign = |xmlid| owner(xmlid) != record.module().name();
    record.action() == RecordAction::Record && record.xmlid().is_some_and(is_foreign)
}

/// The module in an external id.
fn owner(xmlid: &str) -> &str {
    xmlid.split_once('.').map_or(xmlid, |(module, _)| module)
}
