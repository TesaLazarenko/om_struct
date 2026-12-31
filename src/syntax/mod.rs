// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The only place that knows the parser: turns a text into facts.

mod class_body;
mod code_facts;
mod data;
mod evaluate;
mod facts;
mod followed;
mod group_names;
mod known_values;
mod manifest;
mod module_body;
mod name_changes;
mod shared;
mod source_text;
mod statements;

use std::collections::BTreeSet;
use std::sync::Arc;

use ruff_python_ast::{ModModule, PySourceType, PythonVersion};
use ruff_python_parser::{ParseOptions, Parsed, parse_unchecked};
use ruff_text_size::Ranged;

pub(crate) use self::code_facts::{
    CodeFacts, Effect, FunctionFacts, Unpacked, may_switch, parse_code, unpacked_values,
};
pub(crate) use self::data::{
    DataCall, DataFacts, RecordFacts, WhenAbsent, WrittenField, is_data_file, parse_data,
    record_in_code,
};
pub use self::facts::AutoInstall;
pub use self::facts::LineProblem;
pub(crate) use self::facts::{
    Breakage, CallFacts, ClassFacts, Condition, FileFacts, ManifestFacts, Statement, Step,
    WrittenMembers,
};
pub use self::group_names::GroupUseKind;
pub(crate) use self::group_names::{
    GroupName, ViewPart, parse_questions, parse_script, parse_views,
};
pub(crate) use self::manifest::{parse_manifest, parse_series};
use self::name_changes::NameChanges;
pub(crate) use self::shared::Shared;
use self::source_text::SourceText;
use crate::rules::dotted_class_name;
use crate::text::Name;

/// Reads a Python file. A broken file still gives the part that the parser understood.
pub(crate) fn parse_file(text: &str, shared: &Shared) -> FileFacts {
    let module = parsed(text);
    let source = SourceText::new(text, shared);
    let changes = NameChanges::of(module.suite());
    FileFacts {
        steps: module_body::steps(&source, module.suite(), &changes),
        unclear: Arc::new(changes.unclear()),
        has_many_stars: changes.stars > 1,
        breakage: first_error(&module, &source).map(|problem| Breakage {
            line: problem.line,
            message: problem.message,
            mentioned: mentioned_models(text),
        }),
    }
}

/// Parses with the newest grammar, so that no version of Odoo looks unsupported.
fn parsed(text: &str) -> Parsed<ModModule> {
    let options = ParseOptions::from(PySourceType::Python)
        .with_target_version(PythonVersion::latest_preview());
    parse_unchecked(text, options)
        .try_into_module()
        .unwrap_or_else(|| ruff_python_parser::parse_unchecked_source("", PySourceType::Python))
}

fn first_error(module: &Parsed<ModModule>, source: &SourceText<'_>) -> Option<LineProblem> {
    module.errors().first().map(|error| LineProblem {
        line: source.line(error.range()),
        message: error.error.to_string().into(),
    })
}

/// Names that a broken file may give to models: quoted strings and names of classes. `None` when
/// the text is not in an encoding that shows them.
pub(crate) fn mentioned_models(text: &str) -> Option<BTreeSet<Name>> {
    if text.contains('\0') {
        return None;
    }
    let mut found = BTreeSet::new();
    for line in text.lines() {
        let quoted = line.split(['\'', '"']).skip(1);
        found.extend(quoted.filter(|part| is_model_name(part)).map(Name::from));
        if let Some(rest) = line.trim_start().strip_prefix("class ") {
            let name = rest.split(['(', ':']).next().unwrap_or(rest).trim();
            found.extend([name.into(), dotted_class_name(name)]);
        }
    }
    Some(found)
}

fn is_model_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '.' | '_' | '-'))
}
