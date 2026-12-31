// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the records give all together: groups that exclude each other, rights that are too wide
//! and models without rights.

use std::collections::BTreeSet;

use om_struct::{
    AccessRole, Gap, GroupRef, Lookup, ModelKind, ModelName, ModelRef, ModuleRef,
    RecordDefinitionRef, RecordField, RecordValue, Value,
};

use super::references::references;
use crate::check::Check;

impl<'v> Check<'v> {
    pub(super) fn exclusive_groups(&self, record: &RecordDefinitionRef<'v>) {
        let group = record.xmlid().map(|xmlid| self.seen.view.group(xmlid));
        let Some(group) = group.and_then(Lookup::found) else {
            return;
        };
        let mut kinds = exclusive(&group);
        let is_inherited = group
            .implied()
            .iter()
            .any(|link| exclusive(&link.group()).len() > 1);
        if kinds.len() < 2 || is_inherited {
            return;
        }
        let xmlid = group.xmlid();
        let text = if kinds.remove(xmlid) {
            let others = joined(&kinds);
            format!("{xmlid} implies {others}, but they exclude each other")
        } else {
            let kinds = joined(&kinds);
            format!("{xmlid} implies {kinds}, which exclude each other")
        };
        let place = record.location();
        self.report(place.path(), place.line(), text);
    }

    pub(super) fn global_rule(&self, record: &RecordDefinitionRef<'v>, fields: &[RecordField<'v>]) {
        let Some(global) = fields.iter().find(|field| field.name() == "global") else {
            return;
        };
        let has_groups = fields
            .iter()
            .any(|field| field.name() == "groups" && references(field.value()).next().is_some());
        let is_on = match global.value() {
            RecordValue::Value(Value::Bool(is_on)) => *is_on,
            RecordValue::Value(Value::Int(number)) => *number != 0,
            RecordValue::Value(Value::None) => false,
            RecordValue::Text(text) => !matches!(text.trim(), "" | "0" | "False" | "false"),
            RecordValue::Computed(_) => return,
            _ => {
                let problem = "not true or false; for groups there is the field groups";
                self.report_field(record, *global, problem);
                return;
            }
        };
        if is_on && has_groups {
            let problem = "the rule has groups, so it is not global; remove global or groups";
            self.report_field(record, *global, problem);
        }
    }

    pub(super) fn rule_without_operations(&self, record: &RecordDefinitionRef<'v>) {
        let rule = self.merged().ending_with(record);
        let is_about_nothing = rule.is_some_and(|rule| {
            rule.operations().is_empty() && rule.computed_operations().is_empty()
        });
        if is_about_nothing {
            let place = record.location();
            let text = "all of perm_read, perm_write, perm_create and perm_unlink are off, which Odoo refuses";
            self.report(place.path(), place.line(), text.to_owned());
        }
    }

    pub(super) fn grant_to_everyone(&self, record: &RecordDefinitionRef<'v>) {
        let Some(merged) = self.merged().ending_with(record) else {
            return;
        };
        let is_open = merged.role() == AccessRole::Grant
            && merged.groups().len() == 0
            && merged.gaps().is_empty()
            && merged.is_active() == Some(true)
            && !merged.operations().is_empty();
        if let Some(model) = merged.model().filter(|_| is_open) {
            let operations = merged.operations().iter().map(ToString::to_string);
            let granted = operations.collect::<Vec<_>>().join(" ");
            let place = record.location();
            let text = format!(
                "{model}: grants {granted} to everyone, visitors of the website too; name a group"
            );
            self.report(place.path(), place.line(), text);
        }
    }

    /// New models that no module of the sources gives access to. The rights of all modules are
    /// slow to read, so only a model without grants in the view of this module asks for them.
    pub(super) fn models_without_grants(&self, module: ModuleRef<'v>) {
        for class in module.definitions() {
            let ModelName::Literal(name) = class.model() else {
                continue;
            };
            let extends = class.inherit().unwrap_or_default().contains(&&**name);
            let own = self.seen.view.model(name).found();
            if extends || own.is_some_and(|model| has_grant(&model)) {
                continue;
            }
            let Some(model) = self.seen.everything().model(name).found() else {
                continue;
            };
            if model.kind() == ModelKind::Abstract {
                continue;
            }
            let is_unclear = model.access_gaps().iter().any(|gap| {
                !matches!(
                    gap,
                    Gap::AccessInCode { .. } | Gap::UnavailableModule { .. }
                )
            });
            if is_unclear || has_grant(&model) {
                continue;
            }
            let version = self.seen.view.snapshot().version();
            let file = if version.has_joint_access_model() {
                "ir.access"
            } else {
                "ir.model.access"
            };
            let place = class.location();
            let text = format!(
                "{name}: no grants, only the superuser can use it; add them to security/{file}.csv"
            );
            self.report(place.path(), place.line(), text);
        }
    }
}

fn has_grant(model: &ModelRef<'_>) -> bool {
    let access = model.access();
    access
        .iter()
        .any(|record| record.role() == AccessRole::Grant)
}

/// The groups that exclude others among the group and all that it implies.
fn exclusive<'v>(group: &GroupRef<'v>) -> BTreeSet<&'v str> {
    let all = std::iter::once(*group).chain(group.all_implied());
    let kinds = all.filter(|group| !group.disjoint().is_empty());
    kinds.map(|group| group.xmlid()).collect()
}

fn joined(names: &BTreeSet<&str>) -> String {
    let names: Vec<_> = names.iter().copied().collect();
    names.join(" and ")
}
