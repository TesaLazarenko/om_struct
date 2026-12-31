// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records of groups and access rights in files of data.

mod csv;
mod expression;
mod xml;

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

pub(crate) use self::expression::parse_domain;
pub(super) use self::expression::{field_value, records_in_code, values_in_code, write_in_code};
use super::followed::RecordWrite;
use super::{Breakage, LineProblem};
use crate::record::{RecordAction, RecordValue, models_of_access};
use crate::text::{Name, Place, Span};
use crate::value::Value;

/// Fields that link to several records.
const LINKS: [&str; 6] = [
    "implied_ids",
    "implied_by_ids",
    "groups",
    "rule_groups",
    "users",
    "user_ids",
];

/// Fields that refer to groups.
const GROUP_FIELDS: [&str; 4] = ["group_id", "groups", "implied_ids", "implied_by_ids"];

/// What one file of data says about groups and access rights.
#[derive(Debug, Default)]
pub(crate) struct DataFacts {
    pub(crate) records: Vec<RecordFacts>,
    pub(crate) calls: Vec<DataCall>,
    pub(crate) breakage: Option<Breakage>,
}

/// A record as it is written.
#[derive(Debug)]
pub(crate) struct RecordFacts {
    pub(crate) model: Name,
    /// With the name of the module; `None` when the file gives no id.
    pub(crate) xmlid: Option<Name>,
    pub(crate) action: RecordAction,
    pub(crate) when_absent: WhenAbsent,
    pub(crate) fields: Vec<WrittenField>,
    pub(crate) place: Place,
    /// A row of a CSV file that does not match the header.
    pub(crate) problem: Option<LineProblem>,
}

/// What Odoo does when a file names a record of another module that does not exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhenAbsent {
    /// Creates it.
    Create,
    /// Goes on without it.
    Skip,
    /// Stops the installation.
    Refuse,
}

/// A field of a record as it is written.
#[derive(Clone, Debug)]
pub(crate) struct WrittenField {
    pub(crate) name: Name,
    pub(crate) value: RecordValue,
    /// The parsed text of a domain.
    pub(crate) domain: Option<Value>,
    pub(crate) line: u32,
    pub(crate) problem: Option<LineProblem>,
}

/// A tag that does something else with these models than a plain record or `write`: a `<function>`,
/// `<delete>`.
#[derive(Debug)]
pub(crate) struct DataCall {
    pub(crate) line: u32,
    pub(crate) mentioned: BTreeSet<Name>,
}

/// Whether files with this name may hold records that are read.
pub(crate) fn is_data_file(path: &Path) -> bool {
    match extension(path) {
        "xml" => true,
        "csv" => csv_model(path).is_some(),
        _ => false,
    }
}

/// Reads a file of data of a module.
pub(crate) fn parse_data(path: &Path, module: &str, bytes: Vec<u8>) -> DataFacts {
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            let text = String::from_utf8_lossy(error.as_bytes()).into_owned();
            return if mentions_models(&text) || extension(path) == "csv" {
                broken(1, "the file is not UTF-8", &text)
            } else {
                DataFacts::default()
            };
        }
    };
    match csv_model(path) {
        Some(model) => csv::parse(&text, model, module),
        None if mentions_models(&text) => xml::parse(&text, module),
        None => DataFacts::default(),
    }
}

/// The facts of a file that cannot be understood.
fn broken(line: u32, message: &str, text: &str) -> DataFacts {
    DataFacts {
        breakage: Some(Breakage {
            line,
            message: message.into(),
            mentioned: Some(mentioned_records(text)),
        }),
        ..DataFacts::default()
    }
}

/// All words of a text that may be names of models or external ids.
pub(crate) fn mentioned_records(text: &str) -> BTreeSet<Name> {
    let is_part = |character: char| character.is_alphanumeric() || matches!(character, '.' | '_');
    text.split(|character| !is_part(character))
        .filter(|word| !word.is_empty())
        .map(Name::from)
        .collect()
}

fn mentions_models(text: &str) -> bool {
    models_of_access()
        .any(|model| memchr::memmem::find(text.as_bytes(), model.as_bytes()).is_some())
}

/// Whether records of the model are about groups and access rights.
pub(super) fn is_access_model(name: &str) -> bool {
    known_model(name).is_some()
}

fn known_model(name: &str) -> Option<&'static str> {
    models_of_access().find(|model| *model == name)
}

/// The model of the records in a CSV file: `ir.model.access.csv`, `res.groups-extra.csv`.
fn csv_model(path: &Path) -> Option<&'static str> {
    let stem = path.file_name()?.to_str()?.strip_suffix(".csv")?;
    known_model(stem.split('-').next()?)
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
}

pub(super) fn span(range: &Range<usize>) -> Span {
    let offset = |position: usize| u32::try_from(position).unwrap_or(u32::MAX);
    Span {
        start: offset(range.start),
        end: offset(range.end),
    }
}

/// The external id with the name of its module.
pub(super) fn full_id(module: &str, id: &str) -> Name {
    if id.contains('.') {
        id.into()
    } else {
        format!("{module}.{id}").into()
    }
}

/// The record that code writes.
pub(crate) fn record_in_code(write: &RecordWrite, model: &Name) -> RecordFacts {
    let line = write.place.first_line;
    let fields = write.values.iter();
    RecordFacts {
        model: model.clone(),
        xmlid: Some(write.xmlid.clone()),
        action: RecordAction::Write,
        when_absent: WhenAbsent::Refuse,
        fields: fields
            .map(|(name, value)| written_field(model, name, value, line))
            .collect(),
        place: write.place,
        problem: None,
    }
}

fn written_field(model: &str, name: &Name, value: &RecordValue, line: u32) -> WrittenField {
    if let RecordValue::Text(text) = value {
        return text_field(model, name, text.clone(), line);
    }
    WrittenField {
        name: name.clone(),
        value: value.clone(),
        domain: None,
        line,
        problem: None,
    }
}

/// A field with a text, which for a domain is also parsed.
fn text_field(model: &str, name: &str, text: Name, line: u32) -> WrittenField {
    let is_domain = matches!(
        (model, name),
        ("ir.rule", "domain_force") | ("ir.access", "domain")
    );
    if GROUP_FIELDS.contains(&name) && !text.trim().is_empty() {
        // Odoo looks such a group up by its name, which a translation may change.
        return WrittenField {
            name: name.into(),
            value: RecordValue::Computed(text),
            domain: None,
            line,
            problem: None,
        };
    }
    let domain = match is_domain.then(|| parse_domain(&text)) {
        Some(Err(message)) => {
            return WrittenField {
                name: name.into(),
                value: RecordValue::Computed(text),
                domain: None,
                line,
                problem: Some(LineProblem { line, message }),
            };
        }
        Some(Ok(domain)) => Some(domain),
        None => None,
    };
    WrittenField {
        name: name.into(),
        value: RecordValue::Text(text),
        domain,
        line,
        problem: None,
    }
}
