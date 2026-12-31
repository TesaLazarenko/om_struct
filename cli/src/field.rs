// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct field`: the fields of a model and everything about one of them.

use std::fmt::Write as _;

use om_struct::{FieldRef, Lookup, MemberContent, MemberDefinitionRef, MemberRef, ModelRef, Value};

use crate::Mistake;
use crate::arguments::Request;
use crate::listing::{
    Group, field_line, group_of, is_common, is_from, is_of, kind, lines_of, origin, written_for,
};
use crate::model::incomplete;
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

pub(crate) fn answer(seen: &Perspective<'_>, request: &Request) -> Result<String, Mistake> {
    let from = request.from.as_deref();
    let Some(first) = request.names.first() else {
        without_code(request)?;
        return Ok(of_module(seen, from.unwrap_or_default()));
    };
    let (model, attached) = split_model(seen, first);
    let model = match seen.model(model) {
        Ok(model) => model,
        Err(answer) => return Ok(answer),
    };
    let paths: Vec<_> = attached
        .into_iter()
        .chain(request.names.iter().skip(1).map(String::as_str))
        .collect();
    if paths.is_empty() {
        without_code(request)?;
        return Ok(list(seen, &model, from));
    }
    let answers = paths.iter().map(|path| one(seen, model, path, request));
    Ok(answers.collect::<Result<Vec<_>, _>>()?.join("\n"))
}

/// Splits `sale.order.partner_id` after the longest name of a model.
pub(crate) fn split_model<'n>(
    seen: &Perspective<'_>,
    words: &'n str,
) -> (&'n str, Option<&'n str>) {
    let mut end = words.len();
    loop {
        let (model, rest) = words.split_at(end);
        if seen.is_model(model) {
            return (model, rest.strip_prefix('.'));
        }
        match model.rfind('.') {
            Some(dot) => end = dot,
            None => return (words, None),
        }
    }
}

/// `--code` is for named members: whole classes are in the files that `model` names.
pub(crate) fn without_code(request: &Request) -> Result<(), Mistake> {
    if request.with_code {
        let message = "--code needs the name of a field or a method; the files of a model are named by om-struct model";
        return Err(Mistake(message.to_owned()));
    }
    Ok(())
}

fn list(seen: &Perspective<'_>, model: &ModelRef<'_>, from: Option<&str>) -> String {
    let name = model.name();
    let written = from.map_or_else(String::new, |from| format!(" from {from}"));
    let mut text = format!("{name} fields{written}, {}\n", seen.title());
    text += &incomplete(model);
    let mut lines: Vec<(Group, String)> = Vec::new();
    let mut has_common = false;
    for field in model.fields() {
        if is_common(seen, model, field.definitions()) {
            has_common = true;
            continue;
        }
        let is_shown = from.is_none_or(|from| {
            field.delegation().is_none()
                && field.definitions().any(|step| is_from(&step.owner(), from))
        });
        if is_shown {
            let group = match field.delegation() {
                Some(_) => Group::Delegated,
                None => group_of(name, field.definitions()),
            };
            lines.push((group, field_line(seen, &field, from)));
        }
    }
    lines.sort_by_key(|(group, _)| *group);
    if lines.is_empty() {
        text += "none\n";
    }
    for (_, line) in lines {
        text += &line;
        text.push('\n');
    }
    if has_common && from.is_none() {
        text += "common to all models: om-struct field base\n";
    }
    text
}

/// Every field that a module writes.
fn of_module(seen: &Perspective<'_>, from: &str) -> String {
    let mut text = format!("fields written in {from}, {}\n", seen.title());
    let mut lines = Vec::new();
    for model in seen.view.models() {
        for field in written_for(seen, &model, Some(from)) {
            if let Some(field) = model.field(field).found()
                && field.definitions().any(|step| is_from(&step.owner(), from))
            {
                let line = field_line(seen, &field, Some(from));
                lines.push(format!("{}.{line}\n", model.name()));
            }
        }
    }
    text += &if lines.is_empty() {
        "none\n".to_owned()
    } else {
        lines.concat()
    };
    text
}

fn one(
    seen: &Perspective<'_>,
    model: ModelRef<'_>,
    path: &str,
    request: &Request,
) -> Result<String, Mistake> {
    let heading = |model: &ModelRef<'_>, field: &FieldRef<'_>| {
        format!("{}.{}  {}\n", model.name(), field.name(), kind(field))
    };
    let model = seen.view.model(model.name()).found().unwrap_or(model);
    match follow(seen, model, path, heading) {
        Ok(end) => Ok(end.passed + &describe(seen, &end.field, request)?),
        Err(answer) => Ok(answer),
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

/// The definitions of a member with their files, and with their code when it is asked for. `asked`
/// is the model and the full name of the member.
pub(crate) fn definitions<'v>(
    seen: &Perspective<'_>,
    asked: (&str, &str),
    steps: impl Iterator<Item = MemberDefinitionRef<'v>>,
    request: &Request,
    title: &str,
) -> Result<String, Mistake> {
    let (model, full_name) = asked;
    let from = request.from.as_deref();
    let (shown, others): (Vec<_>, Vec<_>) =
        steps.partition(|step| from.is_none_or(|from| is_from(&step.owner(), from)));
    let mut elsewhere: Vec<_> = others.iter().map(|step| written_in(step, model)).collect();
    elsewhere.dedup();
    let elsewhere = elsewhere.join(", ");
    if let (Some(from), true) = (from, shown.is_empty()) {
        return Ok(format!(
            "{from} does not define {full_name}; defined in: {elsewhere}\n"
        ));
    }
    let mut text = match from {
        Some(from) if elsewhere.is_empty() => format!("only from {from}\n"),
        Some(from) => format!("only from {from}; also defined in: {elsewhere}\n"),
        None => format!("{title}:\n"),
    };
    for step in shown {
        let detail = match step.content() {
            MemberContent::Method(method) => method
                .decorators()
                .iter()
                .map(|decorator| format!("  {}", decorator_text(decorator)))
                .collect::<Vec<_>>()
                .concat(),
            MemberContent::Attribute => "  an attribute hides the rest".to_owned(),
            MemberContent::Field(_) => String::new(),
        };
        let _ = writeln!(
            text,
            "  {}  {}{detail}",
            written_in(&step, model),
            lines_of(seen, &step)
        );
        if request.with_code
            && let Some(extent) = step.extent()
        {
            text += &extent.text()?;
            text += "\n";
        }
    }
    Ok(text)
}

/// The module, after the model when the name is inherited from another one.
fn written_in(step: &MemberDefinitionRef<'_>, model: &str) -> String {
    let class = step.owner();
    let origin = origin(&class, model);
    match class.module() {
        Some(module) if origin != module.name() || !is_of(&class, model) => {
            format!("{origin}  {}", module.name())
        }
        _ => origin,
    }
}

fn decorator_text(decorator: &om_struct::Decorator) -> String {
    let mut arguments: Vec<_> = decorator
        .arguments
        .iter()
        .map(|argument| match &argument.name {
            Some(name) => format!("{name}={}", argument.value),
            None => argument.value.to_string(),
        })
        .collect();
    if decorator.has_unpack {
        arguments.push("*...".to_owned());
    }
    if arguments.is_empty() {
        format!("@{}", decorator.name)
    } else {
        format!("@{}({})", decorator.name, arguments.join(", "))
    }
}
