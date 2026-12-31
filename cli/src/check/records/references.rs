// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! References from records to groups, models and other records.

use om_struct::{LinkCommand, Lookup, RecordField, RecordValue};

use super::Written;
use crate::check::Check;
use crate::perspective::Hint;
use crate::similar::similar;

/// Fields whose values are groups.
const GROUP_FIELDS: [&str; 4] = ["group_id", "groups", "implied_ids", "implied_by_ids"];

impl<'v> Check<'v> {
    /// A reference to a group, a model or a record that the module creates only later.
    pub(super) fn reference(
        &self,
        written: &Written<'v>,
        position: usize,
        field: RecordField<'v>,
        id: &'v str,
    ) {
        let Some(record) = written.records.get(position) else {
            return;
        };
        let report = |problem: &str| self.report_field(record, field, problem);
        let created = written.created.get(id).copied();
        if let Some(later) = created.filter(|created| *created > position) {
            let problem = written.records.get(later).map(|other| {
                let (here, there) = (record.location(), other.location());
                if here.path() == there.path() {
                    let line = there.line();
                    format!("{id} is created later, on line {line}: put it above")
                } else {
                    let root = written.module.path();
                    let file = there.path().strip_prefix(root).unwrap_or(there.path());
                    format!(
                        "{id} is created later, in {}: put that file earlier in data",
                        file.display()
                    )
                }
            });
            report(&problem.unwrap_or_default());
        } else if field.name() == "model_id" {
            if let Some(problem) = self.missing_model_id(written, id) {
                report(&problem);
            }
        } else if GROUP_FIELDS.contains(&field.name())
            && let Some(problem) = self.missing_group(id)
        {
            report(&problem);
        }
    }

    /// What to say when the group surely does not exist.
    pub(in crate::check) fn missing_group(&self, xmlid: &str) -> Option<String> {
        let is_absent = matches!(self.seen.view.group(xmlid), Lookup::Absent);
        if is_absent && !xmlid.contains('.') {
            let everything = self.seen.everything();
            let groups = everything.groups().into_iter().map(|group| group.xmlid());
            let meant = groups.filter(|id| id.split('.').nth(1) == Some(xmlid));
            let hint = Hint::similar(&meant.collect::<Vec<_>>()).tail();
            return Some(format!(
                "{xmlid} needs the name of its module before it{hint}"
            ));
        }
        is_absent.then(|| {
            let hint = self.seen.hint_for_group(xmlid).tail();
            format!("no group {xmlid}{hint}")
        })
    }

    /// `sale.model_sale_order` exists only when `sale` has a class of `sale.order`.
    fn missing_model_id(&self, written: &Written<'v>, id: &str) -> Option<String> {
        let (module, name) = id.split_once('.')?;
        if written.model_ids.contains(id) {
            return None;
        }
        let Some(name) = name.strip_prefix("model_") else {
            // Without `model_` a name of a model looks like an id with the name of a module.
            let written_as = |name: &str| name.replace('.', "_");
            let meant = [name, id].map(|name| format!("model_{}", written_as(name)));
            let whole = written_as(id);
            let known = written.model_ids.iter().filter(|id| {
                id.split_once('.')
                    .is_some_and(|(_, name)| name == whole || meant.iter().any(|one| one == name))
            });
            let hint = Hint::similar(&known.map(|id| &**id).collect::<Vec<_>>());
            return Some(format!(
                "{id} is not the id of a model, which is model_ and the name with _ for every dot{}",
                hint.tail()
            ));
        };
        let is_named = |model: &str| model.replace('.', "_") == name;
        let view = &self.seen.view;
        if let Some(model) = view.models().find(|model| is_named(model.name())) {
            let (model_name, ids) = (model.name(), model.external_ids());
            let first = ids.first()?;
            return Some(format!(
                "{module} has no class of {model_name}, so there is no {id}; write {first}"
            ));
        }
        if matches!(view.model(&name.replace('_', ".")), Lookup::Unknown(_)) {
            return None;
        }
        let own = format!("{}.", written.module.name());
        let short = |id: &'_ str| id.strip_prefix(&own).unwrap_or(id).to_owned();
        let everything = self.seen.everything();
        let elsewhere = everything.models().find(|model| is_named(model.name()));
        let hint = if let Some(model) = elsewhere {
            self.seen.hint_for_model(model.name())
        } else {
            let known: Vec<_> = written.model_ids.iter().map(|id| short(id)).collect();
            Hint::similar(&similar(&short(id), known.iter().map(String::as_str)))
        };
        Some(format!("no model has the id {}{}", short(id), hint.tail()))
    }
}

/// The external ids that a value names.
pub(super) fn references(value: &RecordValue) -> impl Iterator<Item = &str> {
    let (one, commands) = match value {
        RecordValue::Ref(id) => (Some(id), &[][..]),
        RecordValue::Commands(commands) => (None, &commands[..]),
        _ => (None, &[][..]),
    };
    let named = commands.iter().flat_map(|command| match command {
        LinkCommand::Link(id) | LinkCommand::Unlink(id) => std::slice::from_ref(id),
        LinkCommand::Set(ids) => ids,
        LinkCommand::Clear => &[],
    });
    one.into_iter().chain(named).map(|id| &**id)
}
