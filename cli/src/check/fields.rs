// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names in the arguments of fields.

use om_struct::{FieldFacts, Lookup, MemberContent, MemberDefinitionRef, Value};

use super::{Check, Subject, may_have_more};

/// Parameters that name a method of the model.
const METHODS: [&str; 4] = ["compute", "inverse", "search", "group_expand"];

impl<'v> Check<'v> {
    pub(super) fn fields(&self, subject: &Subject<'v>) {
        for member in subject
            .class
            .members()
            .filter(|member| !member.is_implicit())
        {
            if let MemberContent::Field(facts) = member.content() {
                self.field(subject, &member, facts);
            }
        }
    }

    fn field(&self, subject: &Subject<'v>, member: &MemberDefinitionRef<'v>, facts: &FieldFacts) {
        let place = member.location();
        let report = |parameter: &str, problem: Option<String>| {
            if let Some(problem) = problem {
                let text = format!("{} {parameter}: {problem}", member.name());
                self.report(place.path(), place.line(), text);
            }
        };
        let argument = |name: &str| {
            let arguments = facts.arguments().iter();
            let mut named = arguments.filter(|argument| argument.name.as_deref() == Some(name));
            named.next().map(|argument| &argument.value)
        };
        if let Some(Value::Str(comodel)) = argument("comodel_name") {
            report("comodel_name", self.missing_model(comodel));
        }
        if let Some(Value::Str(inverse)) = argument("inverse_name") {
            report(
                "inverse_name",
                self.missing_inverse(subject, member.name(), inverse),
            );
        }
        if may_have_more(&subject.model) {
            return;
        }
        if let Some(path) = argument("related").and_then(Value::as_str) {
            report("related", self.broken_path(subject.model, path));
        }
        for parameter in METHODS {
            if let Some(method) = argument(parameter).and_then(Value::as_str) {
                report(parameter, self.missing_member(&subject.model, method));
            }
        }
    }

    fn missing_inverse(&self, subject: &Subject<'v>, field: &str, inverse: &str) -> Option<String> {
        let field = subject.model.field(field).found()?;
        let comodel = crate::path::comodel(&self.seen.view, &field)?;
        matches!(comodel.field(inverse), Lookup::Absent).then(|| self.no_member(&comodel, inverse))
    }
}
