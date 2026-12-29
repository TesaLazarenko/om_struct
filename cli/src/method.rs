// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct method`: the methods of a model and everything about one of them.

use om_struct::{Lookup, MemberRef, ModelRef};

use crate::Mistake;
use crate::arguments::Request;
use crate::field::{definitions, split_model, without_code};
use crate::listing::{
    Group, group_of, heading, is_common, is_from, lines_of, method_line, written_for,
};
use crate::model::incomplete;
use crate::perspective::Perspective;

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
    let names: Vec<_> = attached
        .into_iter()
        .chain(request.names.iter().skip(1).map(String::as_str))
        .collect();
    if names.is_empty() {
        without_code(request)?;
        return Ok(list(seen, &model, from));
    }
    let answers = names.iter().map(|name| one(seen, &model, name, request));
    Ok(answers.collect::<Result<Vec<_>, _>>()?.join("\n"))
}

fn list(seen: &Perspective<'_>, model: &ModelRef<'_>, from: Option<&str>) -> String {
    let name = model.name();
    let written = from.map_or_else(String::new, |from| format!(" from {from}"));
    let mut text = format!("{name} methods{written}, {}\n", seen.title());
    text += &incomplete(model);
    let mut lines: Vec<(Group, String)> = Vec::new();
    let mut has_common = false;
    for method in model.methods() {
        if is_common(seen, model, method.definitions()) {
            has_common = true;
        } else if from.is_none_or(|from| {
            method
                .definitions()
                .any(|step| is_from(&step.owner(), from))
        }) {
            let group = group_of(name, method.definitions());
            lines.push((group, method_line(seen, &method, from)));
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
        text += "common to all models: om-struct method base\n";
    }
    text
}

/// Every method that a module writes.
fn of_module(seen: &Perspective<'_>, from: &str) -> String {
    let mut text = format!("methods written in {from}, {}\n", seen.title());
    let mut lines = Vec::new();
    for model in seen.view.models() {
        for name in written_for(seen, &model, Some(from)) {
            if let Some(method) = model.method(name).found()
                && method
                    .definitions()
                    .any(|step| is_from(&step.owner(), from))
            {
                let line = method_line(seen, &method, Some(from));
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
    model: &ModelRef<'_>,
    name: &str,
    request: &Request,
) -> Result<String, Mistake> {
    let model_name = model.name();
    if let Lookup::Found(method) = model.method(name) {
        let full = format!("{model_name}.{name}");
        let mut text = format!("{model_name}.{}, {}\n", heading(&method), seen.title());
        let title = "defined in, the first is called first";
        text += &definitions(
            seen,
            (model_name, &full),
            method.definitions(),
            request,
            title,
        )?;
        return Ok(text);
    }
    Ok(match model.member(name) {
        Lookup::Found(MemberRef::Attribute(attribute)) => {
            let place = attribute.definitions().next();
            let place = place.map_or_else(String::new, |step| lines_of(seen, &step));
            format!("{model_name}.{name} is an attribute, not a method  {place}\n")
        }
        Lookup::Found(_) => format!(
            "{name} is a field: om-struct field {model_name} {name}{}\n",
            seen.option
        ),
        _ => seen.missing_member(model, name),
    })
}
