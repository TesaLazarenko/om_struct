// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The words of the command line.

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
    pub(crate) with_code: bool,
    /// `--unchecked`: list also what `check` could not check.
    pub(crate) with_unchecked: bool,
    pub(crate) odoo: Option<PathBuf>,
    pub(crate) addons: Vec<PathBuf>,
}

impl Command {
    fn of(word: &str) -> Result<Self, Mistake> {
        Ok(match word {
            "help" => Self::Help,
            "model" => Self::Model,
            "field" => Self::Field,
            "method" => Self::Method,
            "module" => Self::Module,
            "find" => Self::Find,
            "check" => Self::Check,
            _ => {
                return Err(Mistake(format!(
                    "no command {word}; there are model, field, method, module, find, check and help"
                )));
            }
        })
    }

    fn usage(self) -> &'static str {
        match self {
            Self::Help | Self::Version | Self::Licenses => "om-struct help",
            Self::Model => "om-struct model MODEL [-m MODULE] [--from MODULE]",
            Self::Field => "om-struct field MODEL [FIELD...] [-m MODULE] [--from MODULE] [--code]",
            Self::Method => {
                "om-struct method MODEL [METHOD...] [-m MODULE] [--from MODULE] [--code]"
            }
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
            with_code: false,
            with_unchecked: false,
            odoo: None,
            addons: Vec::new(),
        };
        let mut words = words.iter();
        while let Some(word) = words.next() {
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
                "--odoo" => request.odoo = Some(value()?.into()),
                "--addons" => request.addons.push(value()?.into()),
                "--code" => request.with_code = true,
                "--unchecked" => request.with_unchecked = true,
                _ => {
                    return Err(Mistake(format!(
                        "no option {flag}; there are -m, --from, --code, --unchecked, --odoo, --addons, --help, --version and --licenses"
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
            || self.with_code
            || self.with_unchecked
            || self.odoo.is_some()
            || !self.addons.is_empty()
    }

    fn checked(self) -> Result<Self, Mistake> {
        let usage = self.command.usage();
        let wrong = |problem: &str| Err(Mistake(format!("{problem}: {usage}")));
        let is_about_members = matches!(self.command, Command::Field | Command::Method);
        let is_about_models =
            is_about_members || matches!(self.command, Command::Model | Command::Find);
        if self.module.is_some() && !is_about_models {
            return wrong("the module is written without -m");
        }
        if self.from.is_some() && !is_about_models {
            return wrong("--from is only for model, field, method and find");
        }
        if self.with_code && !is_about_members {
            return wrong("--code is only for field and method");
        }
        if self.with_unchecked && self.command != Command::Check {
            return wrong("--unchecked is only for check");
        }
        if is_about_members && self.names.is_empty() && self.from.is_none() {
            return wrong("name a model or --from MODULE");
        }
        let (least, most) = match self.command {
            Command::Model | Command::Find => (1, 1),
            Command::Module => (0, 1),
            Command::Help | Command::Version | Command::Licenses => (0, 0),
            Command::Field | Command::Method | Command::Check => (0, usize::MAX),
        };
        if self.names.len() < least {
            return wrong("a word is missing");
        }
        match self.names.get(most) {
            Some(extra) => wrong(&format!("one word too many, {extra}")),
            None => Ok(self),
        }
    }
}

fn takes_value(flag: &str) -> bool {
    matches!(flag, "-m" | "--module" | "--from" | "--odoo" | "--addons")
}
