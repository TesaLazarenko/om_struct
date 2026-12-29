// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Decorators of methods and overrides that do not fit what they override.

use om_struct::{
    Binding, Decorator, Lookup, MemberContent, MemberDefinitionRef, MethodFacts, Value,
};

use super::signature::misfit;
use super::{Check, Subject, may_have_more};

impl<'v> Check<'v> {
    pub(super) fn methods(&self, subject: &Subject<'v>) {
        let reached = subject.model.linearization_after(&subject.class);
        let reached = reached.filter(|order| !order.has_conflict);
        for member in subject.class.members() {
            let MemberContent::Method(method) = member.content() else {
                continue;
            };
            for decorator in method.decorators() {
                self.decorator(subject, &member, decorator);
            }
            let classes = reached
                .iter()
                .flat_map(|order| order.classes.iter().skip(1));
            let mut next = classes.map(om_struct::Definition::get);
            if let Some(next) = next.find_map(|class| class.member(member.name()))
                && let MemberContent::Method(next_method) = next.content()
            {
                self.signature(&member, method, &next, next_method);
            }
        }
    }

    fn decorator(
        &self,
        subject: &Subject<'v>,
        member: &MemberDefinitionRef<'v>,
        decorator: &Decorator,
    ) {
        let (is_path, name) = match &*decorator.name {
            "api.depends" | "depends" => (true, "@api.depends"),
            "api.constrains" | "constrains" => (false, "@api.constrains"),
            "api.onchange" | "onchange" => (false, "@api.onchange"),
            _ => return,
        };
        let place = member.location();
        let values = decorator
            .arguments
            .iter()
            .filter_map(|argument| argument.value.as_str());
        for value in values {
            let problem = if !is_path && value.contains('.') {
                Some("Odoo ignores names with a dot here".to_owned())
            } else if may_have_more(&subject.model) {
                None
            } else {
                self.broken_path(subject.model, value)
            };
            if let Some(problem) = problem {
                let value = Value::Str(value.into());
                let text = format!("{} {name}({value}): {problem}", member.name());
                self.report(place.path(), place.line(), text);
            }
        }
    }

    fn signature(
        &self,
        member: &MemberDefinitionRef<'v>,
        method: &MethodFacts,
        next: &MemberDefinitionRef<'_>,
        next_method: &MethodFacts,
    ) {
        let name = member.name();
        let is_plain = |method: &MethodFacts| method.binding() != Binding::Property;
        if name.starts_with("__") || !is_plain(method) || !is_plain(next_method) {
            return;
        }
        if let Some(problem) = misfit(method, next_method) {
            let place = member.location();
            let written = next.extent().map(|extent| self.seen.lines(&extent));
            let text = format!(
                "{name}{}: {problem}; it overrides {name}{} in {}",
                method.signature(),
                next_method.signature(),
                written.unwrap_or_default()
            );
            self.report(place.path(), place.line(), text);
        }
    }

    /// Whether the model surely has no field with this name; other members count as a mistake.
    pub(super) fn missing_field(
        &self,
        model: &om_struct::ModelRef<'v>,
        name: &str,
    ) -> Option<String> {
        matches!(model.field(name), Lookup::Absent)
            .then(|| self.broken_path(*model, name))
            .flatten()
    }
}
