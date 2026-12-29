// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Turns the facts of a class into a class with resolved bases, fields and model.

use std::sync::{Arc, OnceLock};

use super::class::{Class, ClassHandle};
use super::loader::{FileContext, Loader};
use crate::c3::merge_or_list;
use crate::member::Member;
use crate::member::{FieldFacts, MemberContent};
use crate::member_table::MemberTable;
use crate::model_name::ModelName;
use crate::rules::{ImplicitField, WrittenModel};
use crate::signature::ParameterKind;
use crate::syntax::{CallFacts, ClassFacts, WrittenMembers};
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
pub(super) struct FieldClass {
    class: ClassHandle,
    kind: Name,
    positional: Vec<Name>,
    /// Whether its own `__init__` may set parameters that nobody passes.
    has_own_defaults: bool,
}

/// What a call in the body of a model gives.
enum Callee {
    Field(Arc<FieldClass>),
    /// An object of another class.
    Class,
    Unknown,
}

impl FieldClass {
    fn new(class: ClassHandle) -> Self {
        let constructor = std::iter::once(&class)
            .chain(&class.ancestry)
            .find(|class| class.members.get("__init__").is_some());
        Self {
            positional: constructor.map_or_else(Vec::new, positional_parameters),
            has_own_defaults: constructor.is_some_and(|class| class.module.is_some()),
            kind: kind(&class),
            class,
        }
    }
}

impl Loader<'_> {
    pub(super) fn build_class(&mut self, file: &FileContext, facts: &ClassFacts) -> ClassHandle {
        let bases = self.bases(file, facts);
        let qualified_name: Name = format!("{}.{}", file.dotted, facts.name).into();
        let version = self.layout.version;
        let inherit =
            addon_attribute(facts, &bases, "_inherit").map_or(Some(Vec::new()), Value::names);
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
            attributes: facts.attributes.clone(),
            model: ModelName::NotAModel,
            inherit,
            inherits,
            members: Arc::default(),
            qualified_name,
            digest: OnceLock::new(),
            field_classes: OnceLock::new(),
            field_digest: OnceLock::new(),
        };
        let names_model = ["_name", "_inherit"]
            .iter()
            .any(|name| facts.attributes.get(name).is_some());
        let is_model =
            class.is_or_inherits(version.base_model()) || (class.may_be_model && names_model);
        class.members = self.members(file, &facts.members, is_model);
        if &*class.qualified_name == version.base_model() {
            add_service_attributes(&mut class, version.service_attributes());
        }
        let is_registered = facts.attributes.get("_register") != Some(&Value::Bool(false));
        if file.module.is_none() || !is_model || !is_registered {
            return ClassHandle::new(class);
        }
        self.describe_model(&mut class);
        let handle = ClassHandle::new(class);
        if let Some(segment) = self.segment() {
            segment.definitions.push(handle.clone());
        }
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

    /// The members of the class. Only in a model it matters which calls make fields.
    fn members(
        &mut self,
        file: &FileContext,
        written: &WrittenMembers,
        is_model: bool,
    ) -> Arc<MemberTable> {
        let mut members = Arc::clone(&written.all);
        if !is_model || written.calls.is_empty() {
            return members;
        }
        let mut callees: FxHashMap<&Name, Callee> = FxHashMap::default();
        let resolved = Arc::make_mut(&mut members);
        for (position, call) in &written.calls {
            let callee = callees
                .entry(&call.callee)
                .or_insert_with(|| self.callee(file, &call.callee));
            let content = match callee {
                Callee::Field(field) => {
                    let known = self.constants(file, &call.outer);
                    MemberContent::Field(written_field(field, call, &known))
                }
                Callee::Class => continue,
                Callee::Unknown => MemberContent::Attribute,
            };
            if let Some(member) = written.all.at(*position) {
                let member = Member {
                    name: Arc::clone(&member.name),
                    is_computed: matches!(content, MemberContent::Attribute),
                    content,
                    ..*member
                };
                resolved.replace(*position, member);
            }
        }
        members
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
        let known = self.field_classes.get(&class).cloned();
        Callee::Field(known.unwrap_or_else(|| {
            let found = Arc::new(FieldClass::new(class.clone()));
            self.field_classes.insert(class, Arc::clone(&found));
            found
        }))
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
        let place = class.place;
        let members = Arc::make_mut(&mut class.members);
        for (field, facts) in self.implicit_fields().iter() {
            let is_added = has_log_access || !field.is_log;
            if is_added && (field.replaces || members.get(&field.name).is_none()) {
                members.set(Member {
                    name: field.name.clone(),
                    place,
                    is_implicit: true,
                    is_computed: false,
                    content: MemberContent::Field(facts.clone()),
                });
            }
        }
    }

    /// The fields that Odoo adds to models; models share them until a module replaces a class of
    /// fields.
    fn implicit_fields(&mut self) -> Arc<[(ImplicitField, FieldFacts)]> {
        if let Some(known) = &self.implicit {
            return Arc::clone(known);
        }
        let fields = self.layout.version.implicit_fields().into_iter();
        let found = fields.filter_map(|field| {
            let class = self.core_class("odoo.fields", field.class)?;
            let kind = kind(&class);
            let facts = FieldFacts::new(class, kind, Arc::clone(&field.arguments), false);
            Some((field, facts))
        });
        let found: Arc<[_]> = found.collect();
        self.implicit = Some(Arc::clone(&found));
        found
    }
}

/// The type of a field as its class names it.
fn kind(class: &ClassHandle) -> Name {
    match class.attribute("type") {
        Some(Value::Str(kind)) => kind.clone(),
        _ => Name::default(),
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
    let are_named = call
        .arguments
        .iter()
        .all(|argument| argument.name.is_some());
    let arguments = if are_named && known.is_empty() {
        Arc::clone(&call.arguments)
    } else {
        completed(&call.arguments, &field_class.positional, known)
    };
    FieldFacts::new(
        field_class.class.clone(),
        field_class.kind.clone(),
        arguments,
        call.has_unpack || field_class.has_own_defaults,
    )
}

/// The arguments with the names of positional ones and the values of constants from other files.
fn completed(
    written: &[Argument],
    positional: &[Name],
    known: &[(Name, Arc<Value>)],
) -> Arc<[Argument]> {
    let mut positional = positional.iter();
    let mut budget = MAX_WEIGHT;
    let arguments = written.iter().map(|argument| {
        let mut value = argument.value.clone();
        value.fill(known, &mut budget);
        Argument {
            name: argument.name.clone().or_else(|| positional.next().cloned()),
            value,
        }
    });
    arguments.collect()
}

fn add_service_attributes(class: &mut Class, names: impl Iterator<Item = &'static str>) {
    for name in names {
        if class.members.get(name).is_none() {
            Arc::make_mut(&mut class.members).set(Member {
                name: name.into(),
                place: class.place,
                is_implicit: true,
                is_computed: false,
                content: MemberContent::Attribute,
            });
        }
    }
}
