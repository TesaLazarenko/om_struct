// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The words of the command line.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use crate::Mistake;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Help,
    Version,
    Licenses,
    Model,
    Field,
    Method,
    Access,
    Group,
    Module,
    Find,
    Check,
}

/// What is asked.
#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) command: Command,
    /// The words after the command: models, members, modules or a text.
    pub(crate) names: Vec<String>,
    /// `-m`: whose point of view.
    pub(crate) module: Option<String>,
    /// `--from`: whose code.
    pub(crate) from: Option<String>,
    /// `--group`: what users with these groups may do.
    pub(crate) groups: Vec<String>,
    pub(crate) with_code: bool,
    /// `--unchecked`: list also what `check` could not check.
    pub(crate) with_unchecked: bool,
    pub(crate) odoo: Option<PathBuf>,
    pub(crate) addons: Vec<PathBuf>,
    pub(crate) threads: Option<NonZeroUsize>,
}

impl Command {
    fn of(word: &str) -> Result<Self, Mistake> {
        Ok(match word {
            "help" => Self::Help,
            "model" => Self::Model,
            "field" => Self::Field,
            "method" => Self::Method,
            "access" => Self::Access,
            "group" => Self::Group,
            "module" => Self::Module,
            "find" => Self::Find,
            "check" => Self::Check,
            _ => {
                return Err(Mistake(format!(
                    "no command {word}; there are model, field, method, access, group, module, find, check and help"
                )));
            }
        })
    }

    pub(crate) fn usage(self) -> &'static str {
        match self {
            Self::Help | Self::Version | Self::Licenses => "om-struct help",
            Self::Model => "om-struct model MODEL [-m MODULE] [--from MODULE]",
            Self::Field => "om-struct field MODEL [FIELD...] [-m MODULE] [--from MODULE] [--code]",
            Self::Method => {
                "om-struct method MODEL [METHOD...] [-m MODULE] [--from MODULE] [--code]"
            }
            Self::Access => {
                "om-struct access MODEL [FIELD...] [-m MODULE] [--from MODULE] [--group GROUP...]"
            }
            Self::Group => "om-struct group [GROUP] [-m MODULE] [--from MODULE]",
            Self::Module => "om-struct module [MODULE]",
            Self::Find => "om-struct find TEXT [-m MODULE] [--from MODULE]",
            Self::Check => "om-struct check [MODULE...] [--unchecked]",
        }
    }
}

impl Request {
    /// Puts names of modules in place of paths to them.
    pub(crate) fn name_modules(&mut self, name_of: impl Fn(&str) -> Option<String>) {
        let names = match self.command {
            Command::Check | Command::Module => &mut self.names[..],
            _ => &mut [],
        };
        let options = self.module.iter_mut().chain(&mut self.from);
        for word in names.iter_mut().chain(options) {
            if let Some(name) = name_of(word) {
                *word = name;
            }
        }
    }

    pub(crate) fn parse(words: &[String]) -> Result<Self, Mistake> {
        let mut request = Self {
            command: Command::Help,
            names: Vec::new(),
            module: None,
            from: None,
            groups: Vec::new(),
            with_code: false,
            with_unchecked: false,
            odoo: None,
            addons: Vec::new(),
            threads: None,
        };
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if word.is_empty() {
                return Err(Mistake("an empty word; see om-struct help".to_owned()));
            }
            if !word.starts_with('-') {
                request.names.push(word.clone());
                continue;
            }
            let (flag, attached) = match word.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_owned())),
                None => (word.as_str(), None),
            };
            if !takes_value(flag) && attached.is_some() {
                return Err(Mistake(format!("{flag} takes no value")));
            }
            let mut value = || {
                let value = attached.clone().or_else(|| words.next().cloned());
                value
                    .filter(|value| !value.is_empty() && !value.starts_with('-'))
                    .ok_or_else(|| Mistake(format!("{flag} needs a value")))
            };
            match flag {
                "-h" | "--help" => return Ok(request.only(Command::Help)),
                "-V" | "--version" => return Ok(request.only(Command::Version)),
                "--licenses" => return Ok(request.only(Command::Licenses)),
                "-m" | "--module" => request.module = Some(value()?),
                "--from" => request.from = Some(value()?),
                "--group" => {
                    let group = value()?;
                    if !request.groups.contains(&group) {
                        request.groups.push(group);
                    }
                }
                "--odoo" => request.odoo = Some(value()?.into()),
                "--addons" => request.addons.push(value()?.into()),
                "--threads" => request.threads = Some(threads(&value()?)?),
                "--code" => request.with_code = true,
                "--unchecked" => request.with_unchecked = true,
                _ => {
                    return Err(Mistake(format!(
                        "no option {flag}; there are -m, --from, --group, --code, --unchecked, --odoo, --addons, --threads, --help, --version and --licenses"
                    )));
                }
            }
        }
        if !request.names.is_empty() {
            request.command = Command::of(&request.names.remove(0))?;
        } else if request.has_options() {
            return Err(Mistake("no command; see om-struct help".to_owned()));
        }
        request.checked()
    }

    fn only(mut self, command: Command) -> Self {
        self.command = command;
        self
    }

    fn has_options(&self) -> bool {
        self.module.is_some()
            || self.from.is_some()
            || !self.groups.is_empty()
            || self.with_code
            || self.with_unchecked
            || self.odoo.is_some()
            || !self.addons.is_empty()
            || self.threads.is_some()
    }

    fn checked(self) -> Result<Self, Mistake> {
        let usage = self.command.usage();
        let wrong = |problem: &str| Err(Mistake(format!("{problem}: {usage}")));
        let is_about_members = matches!(self.command, Command::Field | Command::Method);
        let is_about_models = is_about_members
            || matches!(
                self.command,
                Command::Model | Command::Access | Command::Group | Command::Find
            );
        if self.module.is_some() && !is_about_models {
            return wrong("the module is written without -m");
        }
        if self.from.is_some() && !is_about_models {
            return wrong("--from is only for model, field, method, access, group and find");
        }
        if self.with_code && !is_about_members {
            return wrong("--code is only for field and method");
        }
        if self.with_unchecked && self.command != Command::Check {
            return wrong("--unchecked is only for check");
        }
        if let Some(problem) = self.wrong_access() {
            return wrong(problem);
        }
        let may_be_about_a_module = is_about_members || self.command == Command::Access;
        if may_be_about_a_module && self.names.is_empty() && self.from.is_none() {
            return wrong("name a model or --from MODULE");
        }
        let (least, most) = match self.command {
            Command::Model | Command::Find => (1, 1),
            Command::Module | Command::Group => (0, 1),
            Command::Help | Command::Version | Command::Licenses => (0, 0),
            Command::Field | Command::Method | Command::Access | Command::Check => (0, usize::MAX),
        };
        if self.names.len() < least {
            return wrong("a word is missing");
        }
        match self.names.get(most) {
            Some(extra) => wrong(&format!("one word too many, {extra}")),
            None => Ok(self),
        }
    }

    /// What does not fit together in a question about groups and access.
    fn wrong_access(&self) -> Option<&'static str> {
        let has_groups = !self.groups.is_empty();
        match self.command {
            Command::Access if has_groups && self.from.is_some() => Some(
                "--from tells what is written, --group what follows from all of it, use one of them",
            ),
            Command::Access if has_groups && self.names.is_empty() => Some("name a model"),
            Command::Access if self.from.is_some() && self.names.len() > 1 => Some(NAMED_FIELD),
            Command::Group if self.from.is_some() && !self.names.is_empty() => {
                Some("--from is only for the list of groups")
            }
            Command::Access => None,
            _ => has_groups.then_some("--group is only for access"),
        }
    }
}

/// `--from` with a field that is named.
pub(crate) const NAMED_FIELD: &str = "--from is not for a named field";

fn threads(word: &str) -> Result<NonZeroUsize, Mistake> {
    let count = word.parse().ok();
    count.ok_or_else(|| Mistake(format!("--threads {word}: {NO_COUNT}")))
}

/// What a number of threads must be.
pub(crate) const NO_COUNT: &str = "threads must be a whole number, 1 or more";

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "-m" | "--module" | "--from" | "--group" | "--odoo" | "--addons" | "--threads"
    )
}
