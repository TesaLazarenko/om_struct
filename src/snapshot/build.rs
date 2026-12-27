//! Turns the facts of a class into a class with resolved bases, fields and model.

use std::sync::Arc;

use super::class::{Class, ClassHandle, Member, Members, ModelName};
use super::loader::{FileContext, Loader};
use crate::linearize::merge_or_list;
use crate::member::{FieldFacts, MemberContent, ParameterKind};
use crate::rules::{ImplicitField, WrittenModel};
use crate::syntax::{CallFacts, ClassFacts, WrittenContent};
use crate::text::Name;
use crate::value::{Argument, Value};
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
    has_conflict: bool,
}

/// A class of fields that a call uses.
#[derive(Clone)]
struct FieldClass {
    class: ClassHandle,
    kind: Name,
    positional: Vec<Name>,
}

impl Loader<'_> {
    pub(super) fn build_class(&mut self, file: &FileContext, facts: &ClassFacts) -> ClassHandle {
        let bases = self.bases(file, facts);
        let qualified_name: Name = format!("{}.{}", file.dotted, facts.name).into();
        let version = self.layout.version;
        let mut class = Class {
            name: facts.name.clone(),
            module: file.module.clone(),
            path: file.path.clone(),
            place: facts.place,
            ancestry: bases.ancestry,
            unresolved: bases.unresolved,
            has_conflict: bases.has_conflict,
            has_runtime_members: file.module.is_some() && facts.has_runtime_members,
            attributes: Arc::clone(&facts.attributes),
            model: ModelName::NotAModel,
            inherit: Some(Vec::new()),
            inherits: Some(Vec::new()),
            members: Members::default(),
            qualified_name,
        };
        let is_model = class.is_or_inherits(version.base_model());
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
                None => bases.unresolved.push(text.clone()),
            }
        }
        let mut sequences: Vec<_> = bases
            .parents
            .iter()
            .map(|parent| [&[parent.clone()][..], &parent.ancestry].concat())
            .collect();
        sequences.push(bases.parents.clone());
        let (ancestry, is_ordered) = merge_or_list(sequences);
        bases.has_conflict = !is_ordered || bases.parents.iter().any(|parent| parent.has_conflict);
        for parent in &bases.parents {
            bases.unresolved.extend(parent.unresolved.iter().cloned());
        }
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
        let mut known: FxHashMap<&Name, Option<FieldClass>> = FxHashMap::default();
        for written in &facts.members {
            let content = match &written.content {
                WrittenContent::Method(method) => MemberContent::Method(Arc::clone(method)),
                WrittenContent::Call(call) if is_model => {
                    let field_class = known
                        .entry(&call.callee)
                        .or_insert_with(|| self.field_class(file, &call.callee));
                    match field_class {
                        Some(field_class) => MemberContent::Field(written_field(field_class, call)),
                        None => MemberContent::Attribute,
                    }
                }
                _ => MemberContent::Attribute,
            };
            class.members.set(Member {
                name: written.name.clone(),
                place: written.place,
                is_implicit: false,
                content,
            });
        }
    }

    fn field_class(&mut self, file: &FileContext, callee: &str) -> Option<FieldClass> {
        let class = self.class_named(&file.dotted, callee)?;
        if !class.is_or_inherits(self.layout.version.base_field()) {
            return None;
        }
        let kind = class
            .attribute("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into();
        Some(FieldClass {
            positional: positional_parameters(&class),
            kind,
            class,
        })
    }

    /// Decides which model the class builds and adds the fields that Odoo adds itself.
    fn describe_model(&mut self, class: &mut Class) {
        let version = self.layout.version;
        let (model, inherit) = version.model_name(&WrittenModel {
            class_name: &class.name,
            name: class.attributes.get("_name"),
            inherit: class.attributes.get("_inherit"),
        });
        class.inherit = if class.attributes.contains_key("_inherit") {
            inherit
        } else {
            inherited(class, "_inherit", |parent| &parent.inherit)
        };
        class.inherits = match class.attributes.get("_inherits") {
            Some(value) => delegation_pairs(value),
            None => inherited(class, "_inherits", |parent| &parent.inherits),
        };
        class.model = model;
        let truth = |name| class.attribute(name).and_then(Value::truth);
        let declares_model = match (&class.model, &class.inherit) {
            (ModelName::Literal(name), Some(inherit)) => !inherit.contains(name),
            _ => false,
        };
        if !declares_model || truth("_abstract") == Some(true) {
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
            content: MemberContent::Field(facts),
        });
    }
}

/// The value that the nearest Python base class with this attribute has.
fn inherited<T: Clone>(
    class: &Class,
    attribute: &str,
    value: impl Fn(&Class) -> &Option<Vec<T>>,
) -> Option<Vec<T>> {
    let owner = class
        .ancestry
        .iter()
        .find(|parent| parent.module.is_some() && parent.attributes.contains_key(attribute));
    owner.map_or_else(|| Some(Vec::new()), |parent| value(parent).clone())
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
    let mut classes = std::iter::once(class).chain(&class.ancestry);
    let constructor = classes.find_map(|class| class.members.get("__init__"));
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

fn written_field(field_class: &FieldClass, call: &CallFacts) -> FieldFacts {
    let mut positional = field_class.positional.iter();
    let arguments = call.arguments.iter().map(|argument| Argument {
        name: argument.name.clone().or_else(|| positional.next().cloned()),
        value: argument.value.clone(),
    });
    FieldFacts {
        class: field_class.class.clone(),
        kind: field_class.kind.clone(),
        arguments: arguments.collect(),
        has_unpack: call.has_unpack,
    }
}

fn add_service_attributes(class: &mut Class, names: impl Iterator<Item = &'static str>) {
    for name in names {
        if class.members.get(name).is_none() {
            class.members.set(Member {
                name: name.into(),
                place: class.place,
                is_implicit: true,
                content: MemberContent::Attribute,
            });
        }
    }
}
