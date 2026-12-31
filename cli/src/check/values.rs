// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values that Odoo cannot put into the fields of access records.

use std::collections::BTreeSet;
use std::path::Path;

use om_struct::{RecordDefinitionRef, RecordField, RecordValue, Value};

use super::Check;
use super::body::unknown_names_of_eval;
use super::records::{column, is_table};

/// Whether the text is like `sale.model_sale_order`.
pub(super) fn is_id_of_model(text: &str) -> bool {
    let name = text.rsplit('.').next().unwrap_or(text);
    name.starts_with("model_")
}

const FLAGS: [&str; 9] = [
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

impl<'v> Check<'v> {
    /// Why Odoo refuses the value of the field.
    pub(super) fn problem_of_value(
        record: &RecordDefinitionRef<'v>,
        field: RecordField<'v>,
    ) -> Option<String> {
        let is_table = is_table(record.location().path());
        match (field.name(), field.value()) {
            (name, RecordValue::Text(text)) if FLAGS.contains(&name) => {
                let is_known = is_flag(text, is_table);
                (!is_known).then(|| format!("{} is not true or false; write 1 or 0", text.trim()))
            }
            ("group_id" | "groups" | "implied_ids", RecordValue::Computed(text)) if is_table => {
                let written = column(record.location().path(), field.name());
                let is_id = text.contains('.') && !text.contains(' ');
                (is_id && !written.contains([':', '/']))
                    .then(|| format!("{text} is an external id, so name the column {written}:id"))
            }
            ("groups" | "implied_ids" | "implied_by_ids", RecordValue::Ref(id)) if !is_table => {
                Some(format!(
                    "a list of groups takes eval=\"[(4, ref('{id}'))]\", not ref"
                ))
            }
            (_, RecordValue::Computed(text)) if !is_table => {
                let unknown = unknown_names_of_eval(text);
                let names: Vec<_> = unknown.iter().map(String::as_str).collect();
                (!names.is_empty()).then(|| format!("eval knows no name {}", names.join(", ")))
            }
            _ => None,
        }
    }

    /// Fields without which Odoo does not create the record.
    pub(super) fn missing_fields(
        &self,
        record: &RecordDefinitionRef<'v>,
        fields: &[RecordField<'v>],
    ) {
        let needed: &[&str] = match record.model() {
            "ir.model.access" => &["name", "model_id"],
            "ir.rule" => &["model_id"],
            "ir.access" => &["name", "model_id", "operation"],
            "res.groups" => &["name"],
            _ => &[],
        };
        let given: BTreeSet<_> = fields
            .iter()
            .filter(|field| !is_empty(field.value()))
            .map(RecordField::name)
            .collect();
        let missing: Vec<_> = needed
            .iter()
            .copied()
            .filter(|name| !given.contains(name))
            // Odoo makes `operation` of the flags.
            .filter(|name| *name != "operation" || !given.iter().any(|name| name.starts_with("for_")))
            .collect();
        if !missing.is_empty() {
            let place = record.location();
            let text = format!("no value for {}, which Odoo requires", missing.join(", "));
            self.report(place.path(), place.line(), text);
        }
    }
}

fn is_empty(value: &RecordValue) -> bool {
    match value {
        RecordValue::Text(text) => text.trim().is_empty(),
        RecordValue::Value(value) => matches!(value, Value::None | Value::Bool(false)),
        _ => false,
    }
}

/// Tables and XML files take different words.
fn is_flag(text: &str, is_table: bool) -> bool {
    let text = text.trim().to_lowercase();
    match &*text {
        "" | "0" | "1" | "true" | "false" | "yes" | "no" => true,
        "y" | "n" | "t" | "f" | "on" | "off" => !is_table,
        _ => false,
    }
}

/// The model of the records in a table, which Odoo takes from the name of the file.
pub(super) fn model_of_table(file: &Path) -> Option<&str> {
    let stem = file.file_name()?.to_str()?.strip_suffix(".csv")?;
    stem.split('-').next()
}
