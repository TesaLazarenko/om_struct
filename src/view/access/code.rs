// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Code that changes groups and access records: install hooks and functions that run later.

use std::collections::{BTreeSet, VecDeque};

use super::groups::GroupSetting;
use super::memory::Reached;
use super::scope::{Named, Scope, ScopedGap};
use super::{AccessData, EXCLUSIVE, is_added};
use crate::gap::Gap;
use crate::member::MemberContent;
use crate::model_name::ModelName;
use crate::record::{ACCESS_MODELS, models_of_access};
use crate::snapshot::{Class, ClassHandle, Function};
use crate::syntax::{Effect, FunctionFacts, ManifestFacts};
use crate::text::Name;
use crate::view::{ModelRef, ViewData};

/// Names that say nothing about which method is called.
const COMMON_METHODS: [&str; 4] = ["create", "write", "search", "unlink"];
const SETTINGS: &str = "res.config.settings";

/// A function that writes links between groups or `active`.
#[derive(Debug)]
pub(crate) struct SwitchingFunction {
    pub(super) function: Function,
}

impl SwitchingFunction {
    pub(super) fn facts(&self) -> Option<&FunctionFacts> {
        self.function.facts()
    }

    pub(super) fn names(&self, xmlid: &str) -> bool {
        self.facts()
            .is_some_and(|facts| facts.strings.contains(xmlid))
    }

    /// Whether it writes links of the group, which it names itself or gets from its callers.
    pub(super) fn switches(&self, xmlid: &str, is_group: impl Fn(&str) -> bool) -> bool {
        let Some(facts) = self
            .facts()
            .filter(|facts| facts.has_effect(Effect::ChangesGroups))
        else {
            return false;
        };
        let is_named = |name: &Name| is_group(name) && !EXCLUSIVE.contains(&&**name);
        self.names(xmlid)
            || !facts.strings.iter().any(is_named)
                && self
                    .function
                    .callers()
                    .any(|caller| caller.strings.contains(xmlid))
    }
}

impl ViewData {
    /// The functions of all modules of the view that may switch a group or an access record on or
    /// off. The ones that run when a module is removed do not count.
    pub(super) fn switching_functions(&self) -> &[SwitchingFunction] {
        self.switching.get_or_init(|| {
            let data = self.snapshot.data();
            let found = data.all_switching_functions(&self.modules);
            let modules = self.modules.iter().zip(found);
            modules
                .flat_map(|(module, functions)| {
                    let module = data.layout.modules.get(module);
                    let manifest = module.map(|module| &module.manifest);
                    let functions = functions.into_iter();
                    functions.filter(move |function| {
                        let facts = function.facts().zip(manifest);
                        facts.is_some_and(|(facts, manifest)| may_switch(facts, manifest))
                    })
                })
                .map(|function| SwitchingFunction { function })
                .collect()
        })
    }
}

/// Whether the function may switch something later: not when a module is removed, and an install
/// hook only with what is not followed in it.
fn may_switch(facts: &FunctionFacts, manifest: &ManifestFacts) -> bool {
    if manifest.uninstall_hook.as_ref() == Some(&facts.name) {
        return false;
    }
    let mut hooks = manifest.hooks();
    let left = match &facts.followed {
        Some(followed) if hooks.any(|hook| *hook == facts.name) => &followed.rest,
        _ => facts,
    };
    left.may_switch()
}

/// The hooks that change groups or access records. The ones of `base` run before any other module
/// and leave its own records as they are.
pub(super) fn hook_gaps(view: &ViewData, data: &AccessData) -> Vec<ScopedGap> {
    let snapshot = view.snapshot.data();
    let mut found = Vec::new();
    for name in view.modules.iter().filter(|name| &***name != "base") {
        let Some(module) = snapshot.layout.modules.get(name) else {
            continue;
        };
        let package = format!("odoo.addons.{name}");
        for hook in module.manifest.hooks() {
            let hook = snapshot.function(&package, hook);
            let is_near = |class: &Class| class.module.as_ref() == Some(name);
            found.extend(hook.and_then(|hook| hook_gap(view, data, &hook, &is_near)));
        }
    }
    for class in view.registry.classes.iter().filter(|class| is_added(class)) {
        if let Some(hook) = snapshot.method(class, "_register_hook") {
            let is_near =
                |other: &Class| other.module == class.module && other.model == class.model;
            found.extend(hook_gap(view, data, &hook, &is_near));
        }
    }
    found
}

/// The gap of a hook, or nothing when it does not touch groups and access records.
fn hook_gap(
    view: &ViewData,
    data: &AccessData,
    hook: &Function,
    is_near: &dyn Fn(&Class) -> bool,
) -> Option<ScopedGap> {
    let facts = hook.facts()?;
    let gap = Gap::RecordsChangedByCode {
        path: hook.path().to_path_buf(),
        line: facts.place.line,
    };
    let near = near_classes(view, is_near);
    let known = &view.snapshot.data().access;
    let words = known.hook((hook.extent()?, near.clone()), || {
        Reached::by(view, hook.clone(), &near)
    });
    let mut records: BTreeSet<Name> = data
        .xmlids()
        .filter(|xmlid| words.strings.contains(*xmlid))
        .cloned()
        .collect();
    let mut receivers = Vec::new();
    if words.strings.contains(SETTINGS) {
        let settings = words.strings.iter().chain(&words.names);
        let settings = settings.filter(|name| name.starts_with("group_"));
        for setting in settings.filter_map(|name| group_setting(view, name)) {
            records.extend(setting.given);
            receivers.extend(setting.receivers);
        }
    }
    let names_model = models_of_access().any(|model| words.strings.contains(model));
    let is_common = |xmlid: &Name| EXCLUSIVE.contains(&&**xmlid);
    if !(words.changes_groups || names_model || !records.iter().all(is_common)) {
        return None;
    }
    let touched = Named {
        records,
        ..Named::default()
    };
    let mut scope = data.changed_by_code(touched);
    if let Scope::Named(named) = &mut scope {
        named.records.extend(receivers);
    }
    Some(ScopedGap {
        gap,
        scope,
        words: None,
    })
}

impl Reached {
    /// What is followed in an install hook is read as data already, so only the rest of it counts.
    fn by(view: &ViewData, hook: Function, near: &[ClassHandle]) -> Self {
        let is_install = hook.facts().is_some_and(|facts| !facts.is_method);
        let first = hook.extent();
        let mut found = Self::default();
        for function in reached(view, hook, near) {
            let Some(facts) = function.facts() else {
                continue;
            };
            let facts = match &facts.followed {
                Some(followed) if is_install && function.extent() == first => &followed.rest,
                _ => facts,
            };
            found.changes_groups |= facts.has_effect(Effect::ChangesGroups);
            found.strings.extend(facts.strings.iter().cloned());
            found.names.extend(facts.names.iter().cloned());
        }
        found
    }
}

/// The classes whose methods the hook may call: near ones and those that modules add to groups and
/// access records.
fn near_classes(view: &ViewData, is_near: &dyn Fn(&Class) -> bool) -> Vec<ClassHandle> {
    let is_central = |class: &Class| {
        let is_known = |name: &str| ACCESS_MODELS.contains(&name);
        is_added(class) && matches!(&class.model, ModelName::Literal(name) if is_known(name))
    };
    let classes = view.registry.classes.iter();
    let near = classes.filter(|class| is_near(class) || is_central(class));
    near.cloned().collect()
}

fn group_setting(view: &ViewData, field: &str) -> Option<GroupSetting> {
    let settings = ModelRef::new(view, view.model(SETTINGS)?);
    GroupSetting::of(&settings.field(field).found()?)
}

/// The function and the ones that it may call: of the same file, of near classes and the methods
/// that modules add to groups and access records.
fn reached(view: &ViewData, first: Function, near: &[ClassHandle]) -> Vec<Function> {
    let snapshot = view.snapshot.data();
    let mut found: Vec<Function> = Vec::new();
    let mut waiting = VecDeque::from([first]);
    while let Some(function) = waiting.pop_front() {
        let is_known = found
            .iter()
            .any(|known| known.extent() == function.extent());
        let Some(facts) = function.facts().filter(|_| !is_known) else {
            continue;
        };
        let is_called = |name: &str| facts.has_name(name) && !COMMON_METHODS.contains(&name);
        waiting.extend(function.neighbours().filter(|neighbour| {
            neighbour
                .facts()
                .is_some_and(|facts| is_called(&facts.name))
        }));
        for class in near {
            let methods = class.members.iter().filter(|member| {
                matches!(member.content, MemberContent::Method(_)) && is_called(&member.name)
            });
            waiting.extend(methods.filter_map(|member| snapshot.method(class, &member.name)));
        }
        found.push(function);
    }
    found
}
