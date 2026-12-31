// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Methods of models that decide about access in place of the data.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::{Operation, is_added};
use crate::gap::Gap;
use crate::member::{MemberContent, MethodFacts};
use crate::model_name::ModelName;
use crate::rules::Version;
use crate::snapshot::{Class, ClassHandle, Function, SnapshotData};
use crate::syntax::{Effect, FunctionFacts};
use crate::text::Name;
use crate::threads;
use crate::view::{Model, ViewData};

/// What a method decides about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Subject {
    Records,
    Fields,
}

/// An overridden method.
#[derive(Clone, Debug)]
pub(super) struct Override {
    pub(super) class: ClassHandle,
    pub(super) method: Name,
    /// The operations that it decides about.
    pub(super) operations: &'static [Operation],
}

impl Override {
    fn of_all(class: &ClassHandle, method: &str) -> Self {
        Self {
            class: class.clone(),
            method: method.into(),
            operations: if method == "_search" {
                &[Operation::Read]
            } else {
                &Operation::ALL
            },
        }
    }

    pub(super) fn gap(&self) -> Gap {
        Gap::AccessInCode {
            class: self.class.qualified_name.clone(),
            method: self.method.clone(),
        }
    }
}

impl Version {
    fn access_methods(self, subject: Subject) -> &'static [&'static str] {
        match (subject, self) {
            (Subject::Records, Self::V17) => &[
                "check_access_rule",
                "check_access_rights",
                "_filter_access_rules",
                "_filter_access_rules_python",
                "_search",
            ],
            (Subject::Records, Self::V18 | Self::V19) => &[
                "check_access",
                "has_access",
                "_filtered_access",
                "_check_access",
                "_search",
            ],
            (Subject::Records, Self::V20) => &["_access_domain", "_search"],
            (Subject::Fields, Self::V17) => &[
                "check_field_access_rights",
                "_read_group_check_field_access_rights",
            ],
            (Subject::Fields, Self::V18) => &["check_field_access_rights"],
            (Subject::Fields, Self::V19) => &["_has_field_access", "_check_field_access"],
            (Subject::Fields, Self::V20) => &["_has_field_access"],
        }
    }
}

/// Methods of the models that hold access rights: they decide about all other models.
const CENTRAL: [(&str, &[&str]); 3] = [
    ("ir.rule", &["_compute_domain", "_get_rules"]),
    ("ir.model.access", &["check", "_get_allowed_models"]),
    ("ir.access", &["_get_all_access"]),
];
/// They tell which groups a user has, so they decide about fields with `groups` too.
const OF_USERS: (&str, &[&str]) = ("res.users", &["has_group", "has_groups", "_get_group_ids"]);

/// Words of a body that asks about access itself.
const CHECKS: [&str; 9] = [
    "check_access",
    "has_access",
    "_filtered_access",
    "_check_access",
    "_filter_access_rules",
    "_filter_access_rules_python",
    "check_access_rights",
    "check_access_rule",
    "AccessError",
];
/// Words of a search that lets the superuser find more.
const SEARCH_CHECKS: [&str; 2] = ["is_superuser", "su"];
const FIELD_CHECKS: [&str; 3] = ["has_group", "_is_portal", "sudo"];

/// The methods with which a model decides itself.
pub(super) fn own_overrides(view: &ViewData, model: &Model, subject: Subject) -> Arc<[Override]> {
    let classes: Vec<_> = model
        .linearization(&view.registry.classes)
        .cloned()
        .collect();
    let key = (model.name.clone(), subject, classes);
    let known = &view.snapshot.data().access;
    known.overrides(key, || find_overrides(view, model, subject))
}

fn find_overrides(view: &ViewData, model: &Model, subject: Subject) -> Vec<Override> {
    let version = view.snapshot.version();
    let mut found = Vec::new();
    let mut methods = version.access_methods(subject).to_vec();
    let is_attachment = &*model.name == "ir.attachment" && version <= Version::V18;
    if is_attachment && subject == Subject::Records {
        methods.push("check");
    }
    for class in model.linearization(&view.registry.classes) {
        let is_common = matches!(&class.model, ModelName::Literal(name) if &**name == "base");
        if class.module.is_none() || is_common {
            continue;
        }
        let own = methods.iter().filter(|method| decides(view, class, method));
        found.extend(own.map(|method| Override::of_all(class, method)));
        if subject == Subject::Records {
            found.extend(refusals(view, model, class));
        }
    }
    found
}

/// The methods that run in an operation and refuse some users, themselves or in a method of the
/// model that they call.
fn refusals(view: &ViewData, model: &Model, class: &ClassHandle) -> Vec<Override> {
    let memory = &view.snapshot.data().access;
    let candidates = memory.refusers(class, || refusers(view.snapshot.data(), class));
    let refusing = candidates.iter().filter(|candidate| {
        let mut helpers = candidate.helpers.iter();
        candidate.refuses_itself || helpers.any(|name| refuses(view, model, name))
    });
    refusing
        .map(|candidate| Override {
            class: class.clone(),
            method: candidate.method.clone(),
            operations: candidate.operations,
        })
        .collect()
}

/// A method that runs in an operation, as far as its class alone tells.
#[derive(Debug)]
pub(super) struct Refuser {
    method: Name,
    operations: &'static [Operation],
    refuses_itself: bool,
    /// The names in its body that may be methods which refuse.
    helpers: Box<[Name]>,
}

fn refusers(snapshot: &SnapshotData, class: &ClassHandle) -> Vec<Refuser> {
    let candidates = class.members.iter().filter_map(|member| {
        let MemberContent::Method(facts) = &member.content else {
            return None;
        };
        let operations = refused_operations(&member.name, facts);
        if operations.is_empty() {
            return None;
        }
        let function = snapshot.method(class, &member.name)?;
        let facts = function.facts()?;
        let refuses_itself = facts.has_effect(Effect::RefusesAccess);
        let names = facts.names.iter().filter(|_| !refuses_itself);
        let helpers = names.filter(|name| **name != facts.name && !is_operation(name));
        Some(Refuser {
            method: member.name.clone(),
            operations,
            refuses_itself,
            helpers: helpers.cloned().collect(),
        })
    });
    candidates.collect()
}

/// Whether some class of the model has a method with this name that refuses.
fn refuses(view: &ViewData, model: &Model, name: &Name) -> bool {
    let snapshot = view.snapshot.data();
    let mut classes = model
        .linearization(&view.registry.classes)
        .filter(|class| is_method(class, name));
    classes.any(|class| {
        let find = || refusing_methods(snapshot, class);
        snapshot.access.refusing(class, find).contains(name)
    })
}

fn is_method(class: &Class, name: &str) -> bool {
    let member = class.members.get(name);
    member.is_some_and(|member| matches!(member.content, MemberContent::Method(_)))
}

/// The methods of the class that refuse themselves.
fn refusing_methods(snapshot: &SnapshotData, class: &ClassHandle) -> Vec<Name> {
    let names = class.members.iter().map(|member| &member.name);
    let refusing = names.filter(|name| {
        let function = is_method(class, name).then(|| snapshot.method(class, name));
        let function = function.flatten();
        let facts = function.as_ref().and_then(Function::facts);
        facts.is_some_and(|facts| facts.has_effect(Effect::RefusesAccess))
    });
    refusing.cloned().collect()
}

fn is_operation(name: &str) -> bool {
    matches!(name, "read" | "write" | "create" | "unlink")
}

/// The operations in which Odoo calls the method.
fn refused_operations(name: &str, facts: &MethodFacts) -> &'static [Operation] {
    match name {
        "read" => return &[Operation::Read],
        "write" => return &[Operation::Write],
        "create" => return &[Operation::Create],
        "unlink" => return &[Operation::Unlink],
        _ => {}
    }
    let mut decorators = facts.decorators().iter();
    let found = decorators.find_map(|decorator| match &*decorator.name {
        "api.ondelete" => Some(&[Operation::Unlink][..]),
        "api.constrains" => Some(&[Operation::Write, Operation::Create][..]),
        _ => None,
    });
    found.unwrap_or_default()
}

fn decides(view: &ViewData, class: &Class, method: &str) -> bool {
    if class.members.get(method).is_none() {
        return false;
    }
    let words: &[&[&str]] = match method {
        "_search" => &[&CHECKS, &SEARCH_CHECKS],
        "check_field_access_rights" => &[&CHECKS, &FIELD_CHECKS],
        _ => return true,
    };
    let function = view.snapshot.data().method(class, method);
    let facts = function.as_ref().and_then(|function| function.facts());
    let has_word = |facts: &FunctionFacts| {
        let mut words = words.iter().copied().flatten();
        words.any(|word| facts.has_name(word))
    };
    facts.is_some_and(has_word)
}

/// The methods of central models that decide about `model`, or about any model without a name.
pub(super) fn central_overrides(view: &ViewData, model: Option<&str>) -> Vec<Override> {
    let central = CENTRAL.into_iter().chain([OF_USERS]);
    let mut found: Vec<_> = central
        .flat_map(|(owner, methods)| added_overrides(view, owner, methods))
        .collect();
    if let Some(model) = model {
        found.retain(|method| {
            let named = named_models(view, method);
            named.is_empty() || named.contains(model)
        });
    }
    found
}

/// The methods that tell which groups a user has.
pub(super) fn overrides_of_users(view: &ViewData) -> Vec<Override> {
    let (owner, methods) = OF_USERS;
    added_overrides(view, owner, methods)
}

fn added_overrides(view: &ViewData, owner: &str, methods: &[&'static str]) -> Vec<Override> {
    let mut found = Vec::new();
    let Some(owner) = view.model(owner) else {
        return found;
    };
    let classes = owner.linearization(&view.registry.classes);
    for class in classes.filter(|class| is_added(class)) {
        let own = methods.iter().copied();
        let own = own.filter(|method| class.members.get(method).is_some());
        found.extend(own.map(|method| Override::of_all(class, method)));
    }
    found
}

/// The models that the body names: then it decides only about them.
pub(super) fn named_models(view: &ViewData, method: &Override) -> BTreeSet<Name> {
    let function = view.snapshot.data().method(&method.class, &method.method);
    let facts = function.as_ref().and_then(|function| function.facts());
    let strings = facts.into_iter().flat_map(|facts| &facts.strings);
    let models = strings.filter(|text| text.contains('.') && view.model(text).is_some());
    models.cloned().collect()
}

/// The gaps of all models.
pub(super) fn all_gaps(view: &ViewData) -> Vec<Gap> {
    /// Most models need no reading, so a thread takes several at once.
    const PART: usize = 16;
    let parts: Vec<_> = view.registry.models.chunks(PART).collect();
    let own = threads::map(&parts, |models| {
        let subjects = [Subject::Records, Subject::Fields];
        let asked = models
            .iter()
            .flat_map(|model| subjects.map(|subject| (model, subject)));
        let found = asked.map(|(model, subject)| own_overrides(view, model, subject));
        found.collect::<Vec<_>>()
    });
    let own = own.iter().flatten().flat_map(|found| found.iter());
    let central = central_overrides(view, None);
    central.iter().chain(own).map(Override::gap).collect()
}
