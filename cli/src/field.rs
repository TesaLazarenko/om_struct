// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct field`: the fields of a model and everything about one of them.

use std::fmt::Write as _;

use om_struct::{FieldRef, Lookup, MemberContent, MemberDefinitionRef, MemberRef, ModelRef, Value};

use crate::Mistake;
use crate::arguments::Request;
use crate::listing::{field_line, kind, lines_of};
use crate::member_commands::{Member, definitions};
use crate::path::{Walk, comodel, is_relational, walk};
use crate::perspective::Perspective;

/// Flags that a field has when nobody sets them.
const USUAL: [(&str, bool); 5] = [
    ("company_dependent", false),
    ("copy", true),
    ("readonly", false),
    ("required", false),
    ("store", true),
];

impl<'v> Member<'v> for FieldRef<'v> {
    const COMMAND: &'static str = "field";

    fn all(model: &ModelRef<'v>) -> impl Iterator<Item = Self> {
        model.fields()
    }

    fn find(model: &ModelRef<'v>, name: &str) -> Option<Self> {
        model.field(name).found()
    }

    fn definitions(&self) -> impl Iterator<Item = MemberDefinitionRef<'v>> {
        self.definitions()
    }

    fn is_delegated(&self) -> bool {
        self.delegation().is_some()
    }

    fn line(&self, seen: &Perspective<'_>, from: Option<&str>) -> String {
        field_line(seen, self, from)
    }

    fn describe(
        seen: &'v Perspective<'_>,
        model: ModelRef<'v>,
        path: &str,
        request: &Request,
    ) -> Result<String, Mistake> {
        let heading = |model: &ModelRef<'_>, field: &FieldRef<'_>| {
            format!("{}.{}  {}\n", model.name(), field.name(), kind(field))
        };
        match follow(seen, model, path, heading) {
            Ok(end) => Ok(end.passed + &describe(seen, &end.field, request)?),
            Err(answer) => Ok(answer),
        }
    }
}

/// The end of a path over relations.
pub(crate) struct End<'v> {
    /// A line for every step before the last one.
    pub(crate) passed: String,
    /// The model of the last step.
    pub(crate) model: ModelRef<'v>,
    pub(crate) field: FieldRef<'v>,
}

/// Follows a path such as `partner_id.email`, or answers which step is wrong.
pub(crate) fn follow<'v>(
    seen: &'v Perspective<'_>,
    mut model: ModelRef<'v>,
    path: &str,
    heading: impl Fn(&ModelRef<'_>, &FieldRef<'_>) -> String,
) -> Result<End<'v>, String> {
    let mut passed = String::new();
    let mut names: Vec<&str> = path.split('.').collect();
    let last = names.pop().unwrap_or_default();
    for name in names {
        let field = match walk(&seen.view, model, name) {
            Walk::Field(steps) => steps.into_iter().next(),
            _ => None,
        };
        let Some(field) = field else {
            return Err(passed + &absent(seen, &model, name));
        };
        passed += &heading(&model, &field);
        model = match (comodel(&seen.view, &field), field.comodel()) {
            (Some(next), _) => next,
            (None, Some(Value::Str(next))) if is_relational(field.kind()) => {
                return Err(passed + &seen.model(&next).err().unwrap_or_default());
            }
            _ => {
                return Err(format!(
                    "{passed}{name} leads to no model that the sources name\n"
                ));
            }
        };
    }
    match model.field(last) {
        Lookup::Found(field) => Ok(End {
            passed,
            model,
            field,
        }),
        _ => Err(passed + &absent(seen, &model, last)),
    }
}

fn absent(seen: &Perspective<'_>, model: &ModelRef<'_>, name: &str) -> String {
    let model_name = model.name();
    match model.member(name) {
        Lookup::Found(MemberRef::Method(_)) => format!(
            "{name} is a method: om-struct method {model_name} {name}{}\n",
            seen.option
        ),
        Lookup::Found(member) => {
            let place = member.definitions().next();
            let place = place.map_or_else(String::new, |step| lines_of(seen, &step));
            format!("{model_name}.{name} is an attribute, not a field  {place}\n")
        }
        Lookup::Unknown(_) | Lookup::Absent => seen.missing_member(model, name),
    }
}

fn describe(
    seen: &Perspective<'_>,
    field: &FieldRef<'_>,
    request: &Request,
) -> Result<String, Mistake> {
    let model = field.model();
    let full = format!("{}.{}", model.name(), field.name());
    let written_model = field
        .delegation()
        .map_or(model.name(), |parent| parent.model);
    let mut text = format!("{full}  {}, {}\n", kind(field), seen.title());
    if let Some(parent) = field.delegation() {
        let _ = writeln!(text, "from {} via {}", parent.model, parent.field);
    }
    let _ = writeln!(text, "parameters: {}", parameters(field));
    if field.has_unpack() {
        text += "code passes more parameters, which are not shown\n";
    }
    text += &definitions(
        seen,
        (written_model, &full),
        field.definitions(),
        request,
        "defined in",
    )?;
    Ok(text)
}

fn parameters(field: &FieldRef<'_>) -> String {
    let is_written = |name: &str| {
        field.definitions().any(|step| match step.content() {
            MemberContent::Field(facts) => facts
                .arguments()
                .iter()
                .any(|argument| argument.name.as_deref() == Some(name)),
            _ => false,
        })
    };
    let arguments = field.arguments().into_iter().filter(|(name, value)| {
        let is_usual = USUAL
            .iter()
            .any(|(flag, usual)| **name == **flag && *value == Value::Bool(*usual));
        **name != *"comodel_name" && (!is_usual || is_written(name))
    });
    let shown: Vec<_> = arguments
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    if shown.is_empty() {
        "none".to_owned()
    } else {
        shown.join(", ")
    }
}
