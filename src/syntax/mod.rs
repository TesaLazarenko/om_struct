//! The only place that knows the parser: turns a text into facts.

mod class;
mod evaluate;
mod facts;
mod manifest;
mod module;

use std::collections::BTreeSet;

use ruff_python_ast::{ModModule, PySourceType, PythonVersion};
use ruff_python_parser::{ParseOptions, Parsed, parse_unchecked};
use ruff_text_size::Ranged;

use self::evaluate::Source;
pub use self::facts::AutoInstall;
pub(crate) use self::facts::{
    Breakage, CallFacts, ClassFacts, FileFacts, ManifestFacts, Statement, SyntaxProblem,
    WrittenContent,
};
pub(crate) use self::manifest::{parse_manifest, parse_series};
use crate::text::Name;

/// Reads a Python file. A broken file still gives the part that the parser understood.
pub(crate) fn parse_file(text: &str) -> FileFacts {
    let module = parsed(text);
    let source = Source::new(text);
    FileFacts {
        statements: module::statements(&source, module.suite()),
        breakage: first_error(&module, &source).map(|problem| Breakage {
            line: problem.line,
            message: problem.message,
            mentioned: Some(mentioned_models(text)),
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
        line: source.place(error.range()).line,
        message: error.error.to_string().into(),
    })
}

/// Quoted strings that look like names of models. `base` counts only where a class names it,
/// because every model inherits from it.
pub(crate) fn mentioned_models(text: &str) -> BTreeSet<Name> {
    let mut found = BTreeSet::new();
    for line in text.lines() {
        let names_model = line.contains("_inherit") || line.contains("_name");
        let quoted = line.split(['\'', '"']).skip(1);
        found.extend(
            quoted
                .filter(|part| is_model_name(part) && (*part != "base" || names_model))
                .map(Name::from),
        );
    }
    found
}

fn is_model_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '.' | '_' | '-'))
}
