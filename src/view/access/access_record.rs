// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! An access record made from a merged one.

use std::path::Path;

use rustc_hash::FxHashMap;

use super::merge::Merger;
use super::merged::{Merged, Written};
use super::{AccessRole, Domain, Operation, Record};
use crate::gap::Gap;
use crate::record::RecordValue;
use crate::text::Name;
use crate::value::Value;
use crate::view::ViewData;

/// Fields that tell what a record does, besides the groups and the domain.
const DECIDING: [&str; 11] = [
    "model_id",
    "operation",
    "for_read",
    "for_write",
    "for_create",
    "for_unlink",
    "perm_read",
    "perm_write",
    "perm_create",
    "perm_unlink",
    "active",
];

/// `model_ids` are the external ids of models.
pub(super) fn access_record(
    view: &ViewData,
    record: &Merged,
    merger: &Merger,
    model_ids: &FxHashMap<Name, Name>,
) -> Record {
    let (group_field, domain_field) = match &*record.model {
        "ir.rule" => ("groups", Some("domain_force")),
        "ir.access" => ("group_id", Some("domain")),
        _ => ("group_id", None),
    };
    let groups: Vec<Name> = if group_field == "groups" {
        record.links.iter().map(|link| link.group.clone()).collect()
    } else {
        record.reference(group_field).into_iter().collect()
    };
    let has_computed_groups = record.is_computed(group_field);
    let mut gaps = record.computed_gaps(&DECIDING);
    gaps.extend(record.computed_gaps(&[group_field]));
    gaps.extend(domain_field.map_or_else(Vec::new, |field| record.computed_gaps(&[field])));
    let model = found_model(view, record, model_ids, &mut gaps);
    for group in groups.iter().filter(|group| !merger.is_group(group)) {
        gaps.extend(record.missing(view, group, group_field));
    }
    let (operations, possible) = operations(record);
    Record {
        xmlid: record.xmlid.clone(),
        name: record.text("name"),
        role: role(&record.model, !groups.is_empty() || has_computed_groups),
        model,
        groups,
        has_computed_groups,
        operations,
        possible,
        domain: domain_field.map_or_else(Domain::default, |field| domain(record, field)),
        is_active: record.fields.get("active").map_or(Some(true), flag),
        places: record.places.clone(),
        gaps,
    }
}

fn role(model: &str, has_groups: bool) -> AccessRole {
    match (model, has_groups) {
        ("ir.model.access", _) | ("ir.access", true) => AccessRole::Grant,
        ("ir.rule", true) => AccessRole::GroupRule,
        _ => AccessRole::GlobalRule,
    }
}

/// The value of a flag as Odoo converts it; `None` when code computes it.
fn flag(written: &Written) -> Option<bool> {
    match &written.field.value {
        RecordValue::Text(text) => Some(is_true(text, &written.path)),
        RecordValue::Value(value) => value.truth(),
        RecordValue::Commands(_) | RecordValue::Ref(_) | RecordValue::ModelSearch(_) => Some(true),
        RecordValue::Computed(_) => None,
    }
}

/// Odoo knows the words of a table by their meaning, and in XML takes all but three for true.
fn is_true(text: &str, path: &Path) -> bool {
    let text = text.to_lowercase();
    if path.extension().is_some_and(|extension| extension == "csv") {
        !matches!(text.trim(), "" | "0" | "false" | "no")
    } else {
        !matches!(&*text, "0" | "false" | "off")
    }
}

/// The operations that a record is about and those that code decides.
fn operations(record: &Merged) -> (Vec<Operation>, Vec<Operation>) {
    let is_known = |operation: &Operation| -> Option<bool> {
        if &*record.model == "ir.access" {
            return match record.value("operation") {
                Some(RecordValue::Text(text)) => Some(text.contains(operation.letter())),
                Some(RecordValue::Computed(_)) => None,
                _ => {
                    let written = record.fields.get(&*format!("for_{operation}"));
                    written.map_or(Some(false), flag)
                }
            };
        }
        let name = format!("perm_{operation}");
        match record.fields.get(&*name) {
            Some(written) => flag(written),
            None => Some(&*record.model == "ir.rule"),
        }
    };
    let having = |answer: Option<bool>| {
        let all = Operation::ALL.into_iter();
        all.filter(|operation| is_known(operation) == answer)
            .collect()
    };
    (having(Some(true)), having(None))
}

fn domain(record: &Merged, field: &str) -> Domain {
    let Some(written) = record.fields.get(field) else {
        return Domain::default();
    };
    let (text, conditions): (Name, Option<Value>) = match &written.field.value {
        RecordValue::Text(text) => (text.trim().into(), written.field.domain.clone()),
        RecordValue::Value(Value::None | Value::Bool(false)) => return Domain::default(),
        RecordValue::Value(value) => (value.to_string().into(), Some(value.clone())),
        RecordValue::Computed(text) => {
            return Domain {
                text: Some(text.clone()),
                conditions: None,
                is_computed: true,
            };
        }
        _ => return Domain::default(),
    };
    Domain {
        is_computed: false,
        text: Some(text).filter(|text| !text.is_empty()),
        conditions,
    }
}

/// The model of an access record. An id of a model exists only in the modules with its classes.
fn found_model(
    view: &ViewData,
    record: &Merged,
    ids: &FxHashMap<Name, Name>,
    gaps: &mut Vec<Gap>,
) -> Option<Name> {
    let written = record.fields.get("model_id")?;
    let (found, missing) = match &written.field.value {
        RecordValue::Ref(id) => (ids.get(id).cloned(), id.clone()),
        RecordValue::ModelSearch(name) | RecordValue::Text(name) => {
            let name: Name = name.trim().into();
            let model = view.model(&name).map(|model| model.name.clone());
            (model, name)
        }
        _ => return None,
    };
    if found.is_some() || missing.is_empty() {
        return found;
    }
    let unknown = view.unknown_model_gaps(&missing);
    if unknown.is_empty() {
        gaps.push(Gap::MissingRecord {
            record: record.title(),
            missing,
            path: written.path.to_path_buf(),
            line: written.line,
        });
    } else {
        gaps.extend(unknown);
    }
    None
}
