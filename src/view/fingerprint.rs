// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A fingerprint of the structure that a view shows.

use rustc_hash::FxHashSet;

use super::{Model, View};
use crate::fingerprint::Digest;
use crate::gap::Gap;
use crate::member::{FieldFacts, MemberContent, MethodFacts};
use crate::rules::FLAGS;
use crate::snapshot::{Class, ClassHandle, Member};
use crate::value::Argument;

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
        for model in registry
            .positions
            .values()
            .filter_map(|at| registry.models.get(*at))
        {
            add_model(&mut digest, model);
            for class in model
                .linearization
                .iter()
                .filter(|class| classes.insert(class))
            {
                add_class(&mut digest, class);
                let used = class.members.iter().filter_map(class_of_field);
                used.filter(|class| field_classes.insert(class))
                    .for_each(|class| add_field_class(&mut digest, class));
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
        digest.add_text(gap);
    }
}

fn add_model(digest: &mut Digest, model: &Model) {
    digest.add((&model.name, model.kind, &model.inherits));
    digest.add(model.linearization.len());
    for class in &model.linearization {
        digest.add(&class.qualified_name);
    }
    for gap in &model.gaps {
        add_gap(digest, gap);
    }
}

fn add_class(digest: &mut Digest, class: &Class) {
    digest.add((&class.model, &class.inherit, &class.inherits));
    for member in class.members.iter() {
        digest.add((&member.name, member.is_implicit, member.is_computed));
        match &member.content {
            MemberContent::Field(field) => add_field(digest, field),
            MemberContent::Method(method) => add_method(digest, method),
            MemberContent::Attribute => digest.add("attribute"),
        }
    }
}

fn class_of_field(member: &Member) -> Option<&ClassHandle> {
    match &member.content {
        MemberContent::Field(field) => Some(&field.class),
        _ => None,
    }
}

/// What the parameters of fields take from their class: its bases, the names in them and the
/// values of flags.
fn add_field_class(digest: &mut Digest, class: &ClassHandle) {
    for class in std::iter::once(class).chain(&class.ancestry) {
        let names: Vec<_> = class.members.iter().map(|member| &member.name).collect();
        digest.add((&class.qualified_name, names));
    }
    for flag in FLAGS {
        digest.add(class.attribute(flag).map(ToString::to_string));
    }
}

fn add_field(digest: &mut Digest, field: &FieldFacts) {
    digest.add(("field", &field.class.qualified_name, &field.kind));
    digest.add(field.has_unpack);
    add_arguments(digest, &field.arguments);
}

fn add_method(digest: &mut Digest, method: &MethodFacts) {
    digest.add(("method", method.binding(), method.signature().returns()));
    digest.add_text(method.signature());
    for parameter in method.signature().parameters() {
        digest.add(&parameter.annotation);
    }
    for decorator in method.decorators() {
        digest.add((&decorator.name, decorator.has_unpack));
        add_arguments(digest, &decorator.arguments);
    }
}

fn add_arguments(digest: &mut Digest, arguments: &[Argument]) {
    digest.add(arguments.len());
    for argument in arguments {
        digest.add(&argument.name);
        digest.add_text(&argument.value);
    }
}
