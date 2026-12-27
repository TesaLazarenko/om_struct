//! A fingerprint of the structure that a view shows.

use rustc_hash::FxHashSet;

use super::{Model, View};
use crate::fingerprint::Digest;
use crate::gap::Gap;
use crate::member::{Decorator, FieldFacts, MemberContent, MethodFacts};
use crate::rules::FLAGS;
use crate::snapshot::{Class, ClassHandle};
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
        let mut seen: FxHashSet<&ClassHandle> = FxHashSet::default();
        for model in registry
            .positions
            .values()
            .filter_map(|at| registry.models.get(*at))
        {
            add_model(&mut digest, model);
            for class in &model.linearization {
                if seen.insert(class) {
                    add_class(&mut digest, class);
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

fn add_field(digest: &mut Digest, field: &FieldFacts) {
    digest.add(("field", &field.class.qualified_name, &field.kind));
    digest.add(field.has_unpack);
    for flag in FLAGS {
        digest.add(field.class.attribute(flag).map(ToString::to_string));
    }
    add_arguments(digest, &field.arguments);
}

fn add_method(digest: &mut Digest, method: &MethodFacts) {
    digest.add(("method", method.binding(), method.signature().returns()));
    digest.add_text(method.signature());
    for parameter in method.signature().parameters() {
        digest.add(&parameter.annotation);
    }
    for Decorator { name, arguments } in method.decorators() {
        digest.add(name);
        add_arguments(digest, arguments);
    }
}

fn add_arguments(digest: &mut Digest, arguments: &[Argument]) {
    digest.add(arguments.len());
    for argument in arguments {
        digest.add(&argument.name);
        digest.add_text(&argument.value);
    }
}
