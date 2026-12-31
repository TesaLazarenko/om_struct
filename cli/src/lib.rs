// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the program `om-struct` answers, without printing.

mod access;
mod arguments;
mod check;
mod field;
mod files;
mod find;
mod group;
mod listing;
mod member_commands;
mod members;
mod method;
mod model;
mod module;
mod path;
mod perspective;
mod plain;
mod settings;
mod similar;

use std::path::Path;

use om_struct::{FieldRef, MethodRef};

use self::arguments::{Command, Request};
use self::perspective::{Perspective, module_at};
use self::settings::Settings;

const HELP: &str = include_str!("help.txt");
const LICENSES: &str = concat!(
    include_str!("../../NOTICE"),
    "\n",
    include_str!("../../LICENSE"),
    "\n",
    include_str!("../LICENSE-THIRD-PARTY")
);
/// Terminals of agents may cut longer answers, so these start with their size.
const LONG_ANSWER: usize = 10_000;

/// The exit code when there is no answer.
pub const WRONG_USAGE: u8 = 2;

/// The answer of the program.
#[derive(Debug)]
pub struct Output {
    /// What to print.
    pub text: String,
    /// The exit code: 0 answered, 1 `check` found something, 2 wrong usage.
    pub code: u8,
}

/// Why there is no answer: wrong usage or settings.
#[derive(Debug)]
struct Mistake(String);

impl From<om_struct::Error> for Mistake {
    fn from(error: om_struct::Error) -> Self {
        Self(error.to_string())
    }
}

/// Answers the words of the command line. `current` is the current directory.
#[must_use]
pub fn run(words: &[String], current: &Path, home: Option<&Path>) -> Output {
    match answer(words, current, home) {
        Ok(output) => output,
        Err(Mistake(message)) => Output {
            text: format!("error: {message}\n"),
            code: WRONG_USAGE,
        },
    }
}

fn answer(words: &[String], current: &Path, home: Option<&Path>) -> Result<Output, Mistake> {
    let mut request = Request::parse(words)?;
    let answered = |text| Ok(Output { text, code: 0 });
    match request.command {
        Command::Help => return answered(HELP.to_owned()),
        Command::Licenses => return answered(LICENSES.to_owned()),
        Command::Version => {
            return answered(format!("om-struct {}\n", env!("CARGO_PKG_VERSION")));
        }
        _ => {}
    }
    let settings = Settings::find(&request, current, home)?;
    let snapshot = settings.open()?.snapshot();
    request.name_modules(|word| module_at(&snapshot, current, word));
    if request.command == Command::Check {
        let (text, code) = check::answer(&snapshot, &request, current)?;
        return Ok(Output {
            text: with_size(text),
            code,
        });
    }
    let seen = Perspective::new(&snapshot, &request, current)?;
    let text = match request.command {
        Command::Model => model::answer(&seen, &request),
        Command::Field => member_commands::answer::<FieldRef<'_>>(&seen, &request)?,
        Command::Method => member_commands::answer::<MethodRef<'_>>(&seen, &request)?,
        Command::Access => access::answer(&seen, &request)?,
        Command::Group => group::answer(&seen, &request),
        Command::Find => find::answer(&seen, &request),
        _ => module::answer(&seen)?,
    };
    answered(with_size(text))
}

fn with_size(text: String) -> String {
    if text.chars().count() <= LONG_ANSWER {
        return text;
    }
    format!("{} lines follow\n{text}", text.lines().count())
}
