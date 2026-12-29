// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A fingerprint of the structure that a view shows.

use std::mem;

use rustc_hash::FxHashSet;

use super::{Model, View};
use crate::digest::Digest;
use crate::field_parameters::FLAGS;
use crate::gap::Gap;
use crate::member::{Field, FieldFacts, Member, MemberContent, Method, MethodFacts};
use crate::snapshot::{Class, ClassHandle};
use crate::value::{Argument, Value};

impl View {
    /// A value that changes only when the structure does: modules, models, members or their
    /// arguments. Comments, bodies of methods and shifts of lines do not change it, so places in
    /// files may differ while the fingerprint is the same.
    ///
    /// It may be stored and compared with the one of another process that uses the same version
    /// of the library.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        let mut digest = Digest::new();
        for module in self.modules() {
            digest.add(module.name());
            digest.add(module.depends().collect::<Vec<_>>());
            digest.add(module.auto_install());
        }
        for gap in self.gaps() {
            add_gap(&mut digest, &gap);
        }
        for (names, _) in &self.data.broken {
            digest.add(names);
        }
        let registry = &self.data.registry;
        let mut classes: FxHashSet<&ClassHandle> = FxHashSet::default();
        let mut field_classes = classes.clone();
        for model in registry.models_by_name() {
            add_model(&mut digest, model, &registry.classes);
            for class in model
                .linearization(&registry.classes)
                .filter(|class| classes.insert(class))
            {
                digest.add(*class.digest.get_or_init(|| class_digest(class)));
                let used = class
                    .field_classes
                    .get_or_init(|| used_field_classes(class));
                for class in used.iter().filter(|class| field_classes.insert(class)) {
                    digest.add(*class.field_digest.get_or_init(|| field_class_digest(class)));
                }
            }
        }
        digest.finish()
    }
}

/// The line of a broken file is left out: it moves with other lines.
fn add_gap(digest: &mut Digest, gap: &Gap) {
    digest.add(gap.kind());
    if let Gap::UnreadableFile { path, message, .. } = gap {
        digest.add((path, message));
    } else {
        digest.add(gap.to_string());
    }
}

fn add_model(digest: &mut Digest, model: &Model, classes: &[ClassHandle]) {
    digest.add((&model.name, model.kind, &model.inherits));
    digest.add(model.linearization(classes).count());
    for class in model.linearization(classes) {
        digest.add(&class.qualified_name);
    }
    for gap in &model.gaps {
        add_gap(digest, gap);
    }
}

fn used_field_classes(class: &Class) -> Box<[ClassHandle]> {
    let mut found = FxHashSet::default();
    let used = class.members.iter().filter_map(class_of_field);
    used.filter(|class| found.insert(*class)).cloned().collect()
}

fn class_digest(class: &Class) -> u64 {
    let mut digest = Digest::new();
    digest.add((&class.model, &class.inherit, &class.inherits));
    for member in class.members.iter() {
        digest.add((&member.name, member.is_implicit, member.is_computed));
        match &member.content {
            MemberContent::Field(field) => add_field(&mut digest, field),
            MemberContent::Method(method) => add_method(&mut digest, method),
            MemberContent::Attribute => digest.add("attribute"),
        }
    }
    digest.finish()
}

fn class_of_field(member: &Member) -> Option<&ClassHandle> {
    match &member.content {
        MemberContent::Field(field) => Some(field.class()),
        _ => None,
    }
}

/// What the parameters of fields take from their class: its bases, the names in them and the
/// values of flags.
fn field_class_digest(class: &ClassHandle) -> u64 {
    let mut digest = Digest::new();
    for class in std::iter::once(class).chain(&class.ancestry) {
        digest.add((&class.qualified_name, class.members.iter().len()));
        for member in class.members.iter() {
            digest.add(&member.name);
        }
    }
    for flag in FLAGS {
        add_optional(&mut digest, class.attribute(flag));
    }
    digest.finish()
}

fn add_field(digest: &mut Digest, field: &FieldFacts) {
    let Field {
        class,
        kind,
        arguments,
        has_unpack,
    } = field.parts();
    digest.add(("field", &class.qualified_name, &**kind));
    digest.add(has_unpack);
    add_arguments(digest, arguments);
}

fn add_method(digest: &mut Digest, method: &MethodFacts) {
    let Method {
        binding,
        signature,
        decorators,
    } = method.parts();
    digest.add(("method", binding, signature.returns()));
    digest.add(signature.parameters().len());
    for parameter in signature.parameters() {
        digest.add((&parameter.name, parameter.kind, &parameter.annotation));
        add_optional(digest, parameter.default.as_ref());
    }
    digest.add(decorators.len());
    for decorator in decorators {
        digest.add((&decorator.name, decorator.has_unpack));
        add_arguments(digest, &decorator.arguments);
    }
}

fn add_arguments(digest: &mut Digest, arguments: &[Argument]) {
    digest.add(arguments.len());
    for argument in arguments {
        digest.add(&argument.name);
        add_value(digest, &argument.value);
    }
}

fn add_optional(digest: &mut Digest, value: Option<&Value>) {
    digest.add(value.is_some());
    if let Some(value) = value {
        add_value(digest, value);
    }
}

fn add_value(digest: &mut Digest, value: &Value) {
    digest.add(mem::discriminant(value));
    match value {
        Value::None => {}
        Value::Bool(flag) => digest.add(flag),
        Value::Int(number) => digest.add(number),
        Value::Float(number) => digest.add(number.to_bits()),
        Value::Str(text) | Value::Computed(text) => digest.add(text),
        Value::List(items) | Value::Tuple(items) => {
            digest.add(items.len());
            for item in items {
                add_value(digest, item);
            }
        }
        Value::Dict(items) => {
            digest.add(items.len());
            for (key, value) in items {
                add_value(digest, key);
                add_value(digest, value);
            }
        }
    }
}
