// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct check`: names that do not exist and overrides that do not fit.

mod body;
mod doubts;
mod fields;
mod methods;
mod signature;
mod unloaded;

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use om_struct::{
    DefinitionRef, Gap, Lookup, MemberContent, ModelKind, ModelName, ModelRef, ModuleRef, Snapshot,
};

use self::doubts::{Doubt, Doubts};
use crate::Mistake;
use crate::arguments::Request;
use crate::path::{Walk, walk};
use crate::perspective::{Perspective, Sources, is_only_extended};

const NEVER_CHECKED: &str =
    "never checked: tests, names of arguments in overrides, views and data files\n";

/// One problem.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Finding {
    path: PathBuf,
    line: u32,
    text: String,
}

/// The module under check with what is found so far.
struct Check<'v> {
    seen: &'v Perspective<'v>,
    findings: RefCell<Vec<Finding>>,
    doubts: RefCell<Vec<Doubt>>,
}

/// A class of the module with its model.
#[derive(Clone, Copy)]
struct Subject<'v> {
    class: DefinitionRef<'v>,
    model: ModelRef<'v>,
}

pub(crate) fn answer(
    snapshot: &Snapshot,
    request: &Request,
    current: &Path,
) -> Result<(String, u8), Mistake> {
    let sources = Rc::new(Sources::new(snapshot, current));
    let modules: Vec<_> = if request.names.is_empty() {
        modules_at(snapshot, current)?
    } else {
        let names = request.names.iter();
        names
            .map(|name| sources.module(name))
            .collect::<Result<_, _>>()?
    };
    let mut text = String::new();
    let mut code = 0;
    for module in modules {
        let seen = Perspective::of(Rc::clone(&sources), Some(module.name()))?;
        let report = report(&seen, module, request.with_unchecked);
        if !report.is_clean {
            code = 1;
        }
        text += &report.text;
    }
    Ok((text + NEVER_CHECKED, code))
}

/// The module of the directory or all modules under it.
fn modules_at<'s>(snapshot: &'s Snapshot, current: &Path) -> Result<Vec<ModuleRef<'s>>, Mistake> {
    if let Some(module) = snapshot.module_of(current) {
        return Ok(vec![module]);
    }
    let under = snapshot
        .modules()
        .filter(|module| module.path().starts_with(current));
    let under: Vec<_> = under.collect();
    if under.is_empty() {
        return Err(Mistake(
            "no modules under the current directory: om-struct check MODULE".to_owned(),
        ));
    }
    Ok(under)
}

struct Report {
    text: String,
    is_clean: bool,
}

fn report(seen: &Perspective<'_>, module: ModuleRef<'_>, with_unchecked: bool) -> Report {
    let check = Check {
        seen,
        findings: RefCell::default(),
        doubts: RefCell::default(),
    };
    let mut members = 0;
    for class in module.definitions() {
        let written = class.members().filter(|member| {
            !member.is_implicit() && !matches!(member.content(), MemberContent::Attribute)
        });
        members += written.count();
        if let Some(subject) = check.subject(class) {
            check.parents(&subject);
            check.fields(&subject);
            check.methods(&subject);
        }
    }
    check.bodies(module);
    let mut findings = check.findings.into_inner();
    findings.sort_unstable();
    findings.dedup();
    let doubts = Doubts::new(seen, check.doubts.into_inner());
    let by_hand = doubts.summary();
    let unchecked = unchecked(seen, module);
    let problems = match findings.len() {
        1 => "1 problem".to_owned(),
        count => format!("{count} problems"),
    };
    let mut text = if unchecked.is_empty() {
        format!(
            "{}: {problems} in {members} fields and methods{by_hand}\n",
            module.name()
        )
    } else {
        format!(
            "{}: not fully checked, {problems} in the rest{by_hand}\n",
            module.name()
        )
    };
    for reason in &unchecked {
        let _ = writeln!(text, "  {reason}");
    }
    for finding in &findings {
        let Finding {
            path,
            line,
            text: what,
        } = finding;
        let _ = writeln!(text, "{}:{line}  {what}", seen.path(path));
    }
    text += &doubts.text(seen, module.name(), with_unchecked);
    Report {
        text,
        is_clean: unchecked.is_empty() && findings.is_empty(),
    }
}

/// What stands in the way of a full check.
fn unchecked(seen: &Perspective<'_>, module: ModuleRef<'_>) -> Vec<String> {
    let own = module.unavailability();
    let mut found: Vec<_> = own
        .map(|reason| format!("Odoo does not load {}: {reason}", module.name()))
        .into_iter()
        .collect();
    let gaps = seen.view.gaps();
    let hiding = gaps.iter().filter(|gap| match gap {
        Gap::UnavailableModule {
            module: missing, ..
        } => **missing != *module.name(),
        Gap::UnreadableFile { path, .. } => path.starts_with(module.path()),
        _ => false,
    });
    found.extend(hiding.map(ToString::to_string));
    let files = unloaded::files_with_models(module);
    found.extend(files.iter().map(|path| {
        format!(
            "{}: has models, but nothing imports the file",
            seen.path(path)
        )
    }));
    found
}

impl<'v> Check<'v> {
    fn subject(&self, class: DefinitionRef<'v>) -> Option<Subject<'v>> {
        let ModelName::Literal(name) = class.model() else {
            return None;
        };
        let model = self.seen.view.model(name).found()?;
        Some(Subject { class, model })
    }

    fn report(&self, path: &Path, line: u32, text: String) {
        self.findings.borrow_mut().push(Finding {
            path: path.to_owned(),
            line,
            text,
        });
    }

    /// Parents of the class that no visible module has.
    fn parents(&self, subject: &Subject<'v>) {
        let Subject { class, model } = subject;
        let gaps = model.gaps();
        if gaps
            .iter()
            .any(|gap| matches!(gap, Gap::UnavailableModule { .. }))
        {
            return;
        }
        let place = class.location();
        let inherits = class.inherits().unwrap_or_default().into_iter();
        let inherits = inherits.map(|(parent, _)| ("_inherits", parent));
        let inherit = class.inherit().unwrap_or_default().into_iter();
        for (attribute, parent) in inherit.map(|parent| ("_inherit", parent)).chain(inherits) {
            let is_missing = gaps.iter().any(|gap| {
                matches!(gap, Gap::MissingParent { parent: missing, .. } if **missing == *parent)
            });
            if is_missing {
                let text = format!("{attribute}: {}", self.no_model(parent));
                self.report(place.path(), place.line(), text);
            }
        }
    }

    fn no_model(&self, name: &str) -> String {
        format!("no model {name}{}", self.seen.hint_for_model(name).tail())
    }

    /// What to say when the model surely does not exist.
    fn missing_model(&self, name: &str) -> Option<String> {
        let is_absent = match self.seen.view.model(name) {
            Lookup::Found(model) => is_only_extended(&model),
            Lookup::Absent => true,
            Lookup::Unknown(_) => false,
        };
        is_absent.then(|| self.no_model(name))
    }

    /// What to say when the model surely has nothing with this name.
    fn missing_member(&self, model: &ModelRef<'v>, name: &str) -> Option<String> {
        let is_absent = matches!(model.member(name), Lookup::Absent);
        is_absent.then(|| self.no_member(model, name))
    }

    fn no_member(&self, model: &ModelRef<'_>, name: &str) -> String {
        let hint = self.seen.hint_for_member(model, name).tail();
        format!("{} has no {name}{hint}", model.name())
    }

    /// What to say when a path of fields surely breaks. Domains may ask for a part of a date.
    fn broken_path(&self, model: ModelRef<'v>, path: &str) -> Option<String> {
        match walk(&self.seen.view, model, path) {
            Walk::Field(_) | Walk::Unknown => None,
            Walk::Missing { model, name } => {
                if model.member(&name).found().is_some() {
                    return Some(format!("{name} of {} is not a field", model.name()));
                }
                Some(self.no_member(&model, &name))
            }
            Walk::NotRelational { field, rest } => {
                let is_plain = matches!(
                    field.kind(),
                    "boolean"
                        | "char"
                        | "float"
                        | "html"
                        | "integer"
                        | "monetary"
                        | "selection"
                        | "text"
                );
                is_plain.then(|| {
                    let (model, name) = (field.model().name(), field.name());
                    format!(
                        "{model}.{name} is {}, so .{rest} cannot follow it",
                        field.kind()
                    )
                })
            }
        }
    }
}

/// An abstract model may use names that only its heirs have.
fn may_have_more(model: &ModelRef<'_>) -> bool {
    model.kind() == ModelKind::Abstract
}
