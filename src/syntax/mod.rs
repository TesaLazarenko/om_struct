// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The only place that knows the parser: turns a text into facts.

mod bindings;
mod class;
mod evaluate;
mod facts;
mod manifest;
mod module;
mod names;

use std::collections::BTreeSet;
use std::sync::Arc;

use ruff_python_ast::{ModModule, PySourceType, PythonVersion};
use ruff_python_parser::{ParseOptions, Parsed, parse_unchecked};
use ruff_text_size::Ranged;

use self::bindings::Bindings;
use self::evaluate::Source;
pub use self::facts::AutoInstall;
pub(crate) use self::facts::{
    Breakage, CallFacts, ClassFacts, Condition, FileFacts, ManifestFacts, Statement, Step,
    SyntaxProblem, WrittenContent,
};
pub(crate) use self::manifest::{parse_manifest, parse_series};
use crate::rules::dotted_class_name;
use crate::text::Name;

/// Reads a Python file. A broken file still gives the part that the parser understood.
pub(crate) fn parse_file(text: &str) -> FileFacts {
    let module = parsed(text);
    let source = Source::new(text);
    let bindings = Bindings::of(module.suite());
    FileFacts {
        steps: module::steps(&source, module.suite(), &bindings),
        unclear: Arc::new(bindings.unclear()),
        has_many_stars: bindings.stars > 1,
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

fn first_error(module: &Parsed<ModModule>, source: &Source<'_>) -> Option<SyntaxProblem> {
    module.errors().first().map(|error| SyntaxProblem {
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
