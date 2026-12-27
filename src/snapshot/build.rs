// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Turns the facts of a class into a class with resolved bases, fields and model.

use std::sync::Arc;

use super::class::{Class, ClassHandle, Member, Members, ModelName};
use super::loader::{FileContext, Loader};
use crate::linearize::merge_or_list;
use crate::member::{FieldFacts, MemberContent, ParameterKind};
use crate::rules::{ImplicitField, WrittenModel, names};
use crate::syntax::{CallFacts, ClassFacts, WrittenContent};
use crate::text::Name;
use crate::value::{Argument, MAX_WEIGHT, Value};
use rustc_hash::FxHashMap;

/// Bases that add nothing to a model.
const BASES_WITHOUT_MEMBERS: [&str; 5] = [
    "object",
    "Generic",
    "typing.Generic",
    "Protocol",
    "typing.Protocol",
];

/// Resolved bases of a class.
#[derive(Default)]
struct Bases {
    parents: Vec<ClassHandle>,
    ancestry: Vec<ClassHandle>,
    unresolved: Vec<Name>,
    may_be_model: bool,
    has_conflict: bool,
}

/// A class of fields that a call uses.
struct FieldClass {
    class: ClassHandle,
    kind: Name,
    positional: Vec<Name>,
    /// Whether its own `__init__` may set parameters that nobody passes.
    has_own_defaults: bool,
}

/// What a call in the body of a model gives.
enum Callee {
    Field(FieldClass),
    /// An object of another class.
    Class,
    Unknown,
}

impl Loader<'_> {
    pub(super) fn build_class(&mut self, file: &FileContext, facts: &ClassFacts) -> ClassHandle {
        let bases = self.bases(file, facts);
        let qualified_name: Name = format!("{}.{}", file.dotted, facts.name).into();
        let version = self.layout.version;
        let inherit = addon_attribute(facts, &bases, "_inherit").map_or(Some(Vec::new()), names);
        let inherits =
            addon_attribute(facts, &bases, "_inherits").map_or(Some(Vec::new()), delegation_pairs);
        let mut class = Class {
            name: facts.name.clone(),
            module: file.module.clone(),
            path: file.path.clone(),
            stamp: file.stamp,
            place: facts.place,
            ancestry: bases.ancestry,
            unresolved: bases.unresolved,
            may_be_model: bases.may_be_model,
            has_conflict: bases.has_conflict,
            has_runtime_members: file.module.is_some() && facts.has_runtime_members,
            attributes: Arc::clone(&facts.attributes),
            model: ModelName::NotAModel,
            inherit,
            inherits,
            members: Members::default(),
            qualified_name,
        };
        let names_model = ["_name", "_inherit"]
            .iter()
            .any(|name| facts.attributes.contains_key(*name));
        let is_model =
            class.is_or_inherits(version.base_model()) || (class.may_be_model && names_model);
        self.add_members(file, facts, &mut class, is_model);
        if &*class.qualified_name == version.base_model() {
            add_service_attributes(&mut class, version.service_attributes());
        }
        let is_registered = facts.attributes.get("_register") != Some(&Value::Bool(false));
        let Some(module) = file.module.clone().filter(|_| is_model && is_registered) else {
            return ClassHandle::new(class);
        };
        self.describe_model(&mut class);
        let handle = ClassHandle::new(class);
        self.loaded
            .definitions
            .entry(module)
            .or_default()
            .push(handle.clone());
        handle
    }

    fn bases(&mut self, file: &FileContext, facts: &ClassFacts) -> Bases {
        let mut bases = Bases::default();
        for text in &facts.bases {
            match self.class_named(&file.dotted, text) {
                Some(class) => bases.parents.push(class),
                None if BASES_WITHOUT_MEMBERS.contains(&&**text) => {}
                None => {
                    bases.may_be_model |= !self.is_outside(&file.dotted, text);
                    bases.unresolved.push(text.clone());
                }
            }
        }
        bases.may_be_model |= bases.parents.iter().any(|parent| parent.may_be_model);
        let mut sequences: Vec<_> = bases
            .parents
            .iter()
            .map(|parent| [&[parent.clone()][..], &parent.ancestry].concat())
            .collect();
        sequences.push(bases.parents.clone());
        let (ancestry, is_ordered) = merge_or_list(sequences);
        bases.has_conflict = !is_ordered || bases.parents.iter().any(|parent| parent.has_conflict);
        bases.ancestry = ancestry;
        bases
    }

    fn add_members(
        &mut self,
        file: &FileContext,
        facts: &ClassFacts,
        class: &mut Class,
        is_model: bool,
    ) {
        let mut known: FxHashMap<&Name, Callee> = FxHashMap::default();
        for written in &facts.members {
            let mut is_computed = false;
            let content = match &written.content {
                WrittenContent::Method(method) => MemberContent::Method(method.clone()),
                WrittenContent::Call(call) if is_model => {
                    let callee = known
                        .entry(&call.callee)
                        .or_insert_with(|| self.callee(file, &call.callee));
                    match callee {
                        Callee::Field(field) => {
                            let known = self.constants(file, &call.outer);
                            MemberContent::Field(written_field(field, call, &known))
                        }
                        Callee::Class => MemberContent::Attribute,
                        Callee::Unknown => {
                            is_computed = true;
                            MemberContent::Attribute
                        }
                    }
                }
                WrittenContent::Computed => {
                    is_computed = true;
                    MemberContent::Attribute
                }
                _ => MemberContent::Attribute,
            };
            class.members.set(Member {
                name: written.name.clone(),
                place: written.place,
                is_implicit: false,
                is_computed,
                content,
            });
        }
    }

    fn callee(&mut self, file: &FileContext, callee: &str) -> Callee {
        let Some(class) = self.class_named(&file.dotted, callee) else {
            return Callee::Unknown;
        };
        if !class.is_or_inherits(self.layout.version.base_field()) {
            return if class.may_be_model {
                Callee::Unknown
            } else {
                Callee::Class
            };
        }
        let kind = class
            .attribute("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into();
        let constructor = std::iter::once(&class)
            .chain(&class.ancestry)
            .find(|class| class.members.get("__init__").is_some());
        Callee::Field(FieldClass {
            positional: constructor.map_or_else(Vec::new, positional_parameters),
            has_own_defaults: constructor.is_some_and(|class| class.module.is_some()),
            kind,
            class,
        })
    }

    /// Decides which model the class builds and adds the fields that Odoo adds itself.
    fn describe_model(&mut self, class: &mut Class) {
        let version = self.layout.version;
        class.model = version.model_name(&WrittenModel {
            class_name: &class.name,
            name: class.attributes.get("_name"),
            inherit: class.attributes.get("_inherit"),
        });
        let truth = |name| class.attribute(name).and_then(Value::truth);
        if class.extends_itself() != Some(false) || truth("_abstract") == Some(true) {
            return;
        }
        let own_access = class.attributes.get("_log_access").and_then(Value::truth);
        let has_log_access = own_access.or_else(|| truth("_auto")).unwrap_or(true);
        for field in version.implicit_fields(has_log_access) {
            self.add_implicit_field(class, field);
        }
    }

    fn add_implicit_field(&mut self, class: &mut Class, field: ImplicitField) {
        if !field.replaces && class.members.get(field.name).is_some() {
            return;
        }
        let Some(field_class) = self.core_class("odoo.fields", field.class) else {
            return;
        };
        let kind = field_class
            .attribute("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let arguments = field.arguments.into_iter().map(|(name, value)| Argument {
            name: Some(name.into()),
            value,
        });
        let facts = FieldFacts {
            kind: kind.into(),
            arguments: arguments.collect(),
            has_unpack: false,
            class: field_class,
        };
        class.members.set(Member {
            name: field.name.into(),
            place: class.place,
            is_implicit: true,
            is_computed: false,
            content: MemberContent::Field(facts),
        });
    }
}

/// The value that the class or its nearest base from addons gives to an attribute.
fn addon_attribute<'c>(facts: &'c ClassFacts, bases: &'c Bases, name: &str) -> Option<&'c Value> {
    let mut from_addons = bases.ancestry.iter().filter(|base| base.module.is_some());
    let own = facts.attributes.get(name);
    own.or_else(|| from_addons.find_map(|base| base.attributes.get(name)))
}

/// `{'res.partner': 'partner_id'}` as pairs; `None` when a part of it is computed.
fn delegation_pairs(value: &Value) -> Option<Vec<(Name, Name)>> {
    match value {
        Value::Dict(items) => items
            .iter()
            .map(|(model, field)| Some((model.as_str()?.into(), field.as_str()?.into())))
            .collect(),
        Value::Computed(_) => None,
        _ => Some(Vec::new()),
    }
}

/// The parameters of `__init__` that positional arguments of a field fill.
fn positional_parameters(class: &ClassHandle) -> Vec<Name> {
    let constructor = class.members.get("__init__");
    let Some(MemberContent::Method(method)) = constructor.map(|member| &member.content) else {
        return Vec::new();
    };
    let is_positional = |kind| {
        matches!(
            kind,
            ParameterKind::PositionalOnly | ParameterKind::PositionalOrKeyword
        )
    };
    let parameters = method.signature().parameters().iter().skip(1);
    parameters
        .filter(|parameter| is_positional(parameter.kind))
        .map(|parameter| parameter.name.clone())
        .collect()
}

/// The field that a call creates; `known` are the values of constants from other files.
fn written_field(
    field_class: &FieldClass,
    call: &CallFacts,
    known: &[(Name, Arc<Value>)],
) -> FieldFacts {
    let mut positional = field_class.positional.iter();
    let mut budget = MAX_WEIGHT;
    let arguments = call.arguments.iter().map(|argument| {
        let mut value = argument.value.clone();
        value.fill(known, &mut budget);
        Argument {
            name: argument.name.clone().or_else(|| positional.next().cloned()),
            value,
        }
    });
    FieldFacts {
        class: field_class.class.clone(),
        kind: field_class.kind.clone(),
        arguments: arguments.collect(),
        has_unpack: call.has_unpack || field_class.has_own_defaults,
    }
}

fn add_service_attributes(class: &mut Class, names: impl Iterator<Item = &'static str>) {
    for name in names {
        if class.members.get(name).is_none() {
            class.members.set(Member {
                name: name.into(),
                place: class.place,
                is_implicit: true,
                is_computed: false,
                content: MemberContent::Attribute,
            });
        }
    }
}
