// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values of fields in records of groups and access rights.

use std::fs;
use std::path::Path;

use om_struct::{RecordDefinitionRef, RecordField, RecordValue, Version};

use crate::check::Check;
use crate::check::values::is_id_of_model;

/// The letters of `operation` in the order that Odoo wants.
const LETTERS: &str = "crud";

impl<'v> Check<'v> {
    pub(super) fn report_field(
        &self,
        record: &RecordDefinitionRef<'v>,
        field: RecordField<'v>,
        problem: &str,
    ) {
        let path = record.location().path();
        let text = format!("{}: {problem}", column(path, field.name()));
        self.report(path, field.line(), text);
    }

    pub(super) fn field_of_record(&self, record: &RecordDefinitionRef<'v>, field: RecordField<'v>) {
        // `name@uk` is a translation, Odoo 19 skips it here.
        if field.name().contains('@') && self.seen.view.snapshot().version() >= Version::V19 {
            return;
        }
        let path = record.location().path();
        let report = |problem: &str| self.report_field(record, field, problem);
        if let Some(problem) = field.problem() {
            report(&format!("a syntax error: {}", problem.message));
            return;
        }
        if let Some(model) = self.seen.view.model(record.model()).found()
            && let Some(problem) = self.missing_member(&model, field.name())
        {
            let line = if is_table(path) { 1 } else { field.line() };
            self.report(path, line, problem);
        }
        if let Some(problem) = Self::problem_of_value(record, field) {
            report(&problem);
        }
        match (field.name(), field.value()) {
            ("model_id", RecordValue::Text(model) | RecordValue::ModelSearch(model)) => {
                if let Some(problem) = self.missing_model(model) {
                    let written = column(path, field.name());
                    let is_id = is_table(path) && is_id_of_model(model);
                    report(&if is_id {
                        format!("{model} is an external id, so name the column {written}:id")
                    } else {
                        problem
                    });
                }
            }
            ("operation", RecordValue::Text(letters)) => {
                if let Some(allowed) = allowed_letters(letters) {
                    let written = match letters.trim() {
                        "" => "nothing",
                        letters => letters,
                    };
                    report(&format!("{written} is not allowed; write {allowed}"));
                }
            }
            ("domain" | "domain_force", RecordValue::Text(domain)) => {
                for problem in self.domain_of_record(record, domain) {
                    report(&problem);
                }
            }
            _ => {}
        }
    }

    fn domain_of_record(&self, record: &RecordDefinitionRef<'v>, domain: &str) -> Vec<String> {
        let merged = self.merged().with(record);
        let name = merged.and_then(|merged| merged.model().map(str::to_owned));
        let model = name.and_then(|model| self.seen.view.model(&model).found());
        model.map_or_else(Vec::new, |model| {
            self.problems_of_domain(model, record.location().path(), domain)
        })
    }
}

/// `cru` for `rwc`; `None` when the letters are right.
fn allowed_letters(written: &str) -> Option<String> {
    let has = |letter: char| written.contains(letter) || letter == 'u' && written.contains('w');
    let allowed: String = LETTERS.chars().filter(|letter| has(*letter)).collect();
    if allowed == written && !allowed.is_empty() {
        return None;
    }
    Some(if allowed.is_empty() {
        format!("letters of {LETTERS}")
    } else {
        allowed
    })
}

pub(in crate::check) fn is_table(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "csv")
}

/// The name of a field; in a CSV file as its first line has it: `group_id:id`.
pub(in crate::check) fn column(path: &Path, field: &str) -> String {
    let text = is_table(path).then(|| fs::read_to_string(path).unwrap_or_default());
    let header = text.as_deref().and_then(|text| text.lines().next());
    let written = header.unwrap_or_default().split(',');
    let mut columns = written.map(|column| column.trim_matches(['"', ' ', '\u{feff}']));
    let found = columns.find(|column| column.split([':', '/']).next() == Some(field));
    found.unwrap_or(field).to_owned()
}
