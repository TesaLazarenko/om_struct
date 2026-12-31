// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the commands `field` and `method` have in common.

use std::fmt::Write as _;

use om_struct::{Decorator, MemberContent, MemberDefinitionRef, ModelRef};

use crate::Mistake;
use crate::arguments::Request;
use crate::listing::{Group, group_of, is_common, is_from, is_of, lines_of, origin, written_for};
use crate::model::incomplete;
use crate::perspective::Perspective;

/// A field or a method of a model.
pub(crate) trait Member<'v>: Sized {
    /// The command that tells about such members; with `s` it is what an answer calls them.
    const COMMAND: &'static str;

    fn all(model: &ModelRef<'v>) -> impl Iterator<Item = Self>;

    fn find(model: &ModelRef<'v>, name: &str) -> Option<Self>;

    fn definitions(&self) -> impl Iterator<Item = MemberDefinitionRef<'v>>;

    /// Whether a parent of `_inherits` gives it.
    fn is_delegated(&self) -> bool;

    /// The line of a list.
    fn line(&self, seen: &Perspective<'_>, from: Option<&str>) -> String;

    /// Everything about the member with this name.
    fn describe(
        seen: &'v Perspective<'_>,
        model: ModelRef<'v>,
        name: &str,
        request: &Request,
    ) -> Result<String, Mistake>;

    /// Whether the module writes one of its definitions.
    fn is_written_in(&self, module: &str) -> bool {
        self.definitions()
            .any(|step| is_from(&step.owner(), module))
    }
}

/// The answer of the command about members `M`.
pub(crate) fn answer<'v, M: Member<'v>>(
    seen: &'v Perspective<'_>,
    request: &Request,
) -> Result<String, Mistake> {
    let from = request.from.as_deref();
    let Some(first) = request.names.first() else {
        without_code(request)?;
        return Ok(of_module::<M>(seen, from.unwrap_or_default()));
    };
    let (model, attached) = split_model(seen, first);
    let model = match seen.model(model) {
        Ok(model) => model,
        Err(answer) => return Ok(answer),
    };
    let names: Vec<_> = attached
        .into_iter()
        .chain(request.names.iter().skip(1).map(String::as_str))
        .collect();
    if names.is_empty() {
        without_code(request)?;
        return Ok(list::<M>(seen, &model, from));
    }
    let answers = names
        .iter()
        .map(|name| M::describe(seen, model, name, request));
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
fn without_code(request: &Request) -> Result<(), Mistake> {
    if request.with_code {
        let message = "--code needs the name of a field or a method; the files of a model are named by om-struct model";
        return Err(Mistake(message.to_owned()));
    }
    Ok(())
}

fn list<'v, M: Member<'v>>(
    seen: &Perspective<'_>,
    model: &ModelRef<'v>,
    from: Option<&str>,
) -> String {
    let (name, command) = (model.name(), M::COMMAND);
    let written = from.map_or_else(String::new, |from| format!(" from {from}"));
    let mut text = format!("{name} {command}s{written}, {}\n", seen.title());
    text += &incomplete(model);
    let mut lines: Vec<(Group, String)> = Vec::new();
    let mut has_common = false;
    for member in M::all(model) {
        if is_common(seen, model, member.definitions()) {
            has_common = true;
            continue;
        }
        let is_delegated = member.is_delegated();
        if from.is_none_or(|from| !is_delegated && member.is_written_in(from)) {
            let group = if is_delegated {
                Group::Delegated
            } else {
                group_of(name, member.definitions())
            };
            lines.push((group, member.line(seen, from)));
        }
    }
    lines.sort_by_key(|(group, _)| *group);
    text += &joined(lines.into_iter().map(|(_, line)| line));
    if has_common && from.is_none() {
        let _ = writeln!(text, "common to all models: om-struct {command} base");
    }
    text
}

/// Every such member that a module writes.
fn of_module<'v, M: Member<'v>>(seen: &'v Perspective<'_>, from: &str) -> String {
    let mut lines = Vec::new();
    for model in seen.view.models() {
        let names = written_for(seen, &model, Some(from)).into_iter();
        let members = names.filter_map(|name| M::find(&model, name));
        for member in members.filter(|member| member.is_written_in(from)) {
            let line = member.line(seen, Some(from));
            lines.push(format!("{}.{line}", model.name()));
        }
    }
    let title = format!("{}s written in {from}, {}\n", M::COMMAND, seen.title());
    title + &joined(lines.into_iter())
}

/// The lines, or `none`.
fn joined(lines: impl Iterator<Item = String>) -> String {
    let text: String = lines.map(|line| line + "\n").collect();
    if text.is_empty() {
        "none\n".to_owned()
    } else {
        text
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

fn decorator_text(decorator: &Decorator) -> String {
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
