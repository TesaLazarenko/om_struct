// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct model`: the classes of a model.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use om_struct::{DefinitionRef, MemberContent, ModelKind, ModelRef};

use crate::arguments::Request;
use crate::listing::{is_from, is_of, lines_of};
use crate::perspective::Perspective;

pub(crate) fn answer(seen: &Perspective<'_>, request: &Request) -> String {
    let name = request.names.first().map_or("", String::as_str);
    let model = match seen.model(name) {
        Ok(model) => model,
        Err(answer) => return answer,
    };
    let from = request.from.as_deref();
    let kind = match model.kind() {
        ModelKind::Regular => "regular",
        ModelKind::Abstract => "abstract",
        ModelKind::Transient => "transient",
    };
    let mut text = format!("{name}  {kind} model, {}\n", seen.title());
    text += &incomplete(&model);
    for parent in model.inherits() {
        let _ = writeln!(text, "_inherits: {} via {}", parent.model, parent.field);
    }
    let is_shown = |class: &DefinitionRef<'_>| from.is_none_or(|from| is_from(class, from));
    let classes: Vec<_> = model.linearization().filter(is_shown).collect();
    if let (Some(from), true) = (from, classes.is_empty()) {
        let _ = writeln!(text, "\n{from} has no classes of {name}");
        return text;
    }
    let _ = writeln!(text, "\nwritten for {name}, the first is called first:");
    for class in classes.iter().filter(|class| is_of(class, name)) {
        text += &class_line(seen, class, "");
    }
    let is_inherited = |class: &&DefinitionRef<'_>| {
        !is_of(class, name)
            && (name == "base" || !seen.is_of_every_model(class))
            && (class.module().is_some() || has_methods(class))
    };
    let inherited: Vec<_> = classes.iter().filter(is_inherited).collect();
    if !inherited.is_empty() {
        text += "\ninherited from other models:\n";
    }
    for class in inherited {
        let model = match class.model() {
            om_struct::ModelName::Literal(name) => format!("{name}  "),
            _ => "Python class  ".to_owned(),
        };
        text += &class_line(seen, class, &model);
    }
    text += &attributes(seen, &model, from);
    text += &heirs(seen, &model);
    let options = format!(
        "{}{}",
        from.map_or_else(String::new, |from| format!(" --from {from}")),
        seen.option
    );
    text += "\n";
    if name != "base" {
        text += "common to all models: om-struct model base\n";
    }
    let _ = writeln!(text, "fields: om-struct field {name}{options}");
    let _ = writeln!(text, "methods: om-struct method {name}{options}");
    text
}

/// `Model` and the like only set attributes: the kind of the model already says it.
fn has_methods(class: &DefinitionRef<'_>) -> bool {
    class
        .members()
        .any(|member| matches!(member.content(), MemberContent::Method(_)))
}

/// Why the model may have more than is shown, a line for each reason.
pub(crate) fn incomplete(model: &ModelRef<'_>) -> String {
    let gaps = model.gaps();
    gaps.iter()
        .map(|gap| format!("incomplete: {gap}\n"))
        .collect::<Vec<_>>()
        .concat()
}

fn class_line(seen: &Perspective<'_>, class: &DefinitionRef<'_>, model: &str) -> String {
    let module = class.module().map_or("odoo", |module| module.name());
    let lines = seen.lines(&class.extent());
    format!("  {model}{module}  {}  {lines}\n", class.class_name())
}

/// The final `_order`, `_rec_name`, constraints and the like.
fn attributes(seen: &Perspective<'_>, model: &ModelRef<'_>, from: Option<&str>) -> String {
    let mut passed = BTreeSet::from(["_name", "_inherit", "_inherits"]);
    let mut text = String::new();
    let own = model
        .linearization()
        .filter(|class| is_of(class, model.name()));
    let members = own.flat_map(|class| class.members());
    for member in members.filter(|member| matches!(member.content(), MemberContent::Attribute)) {
        let is_shown = from.is_none_or(|from| is_from(&member.owner(), from));
        if !passed.insert(member.name()) || !is_shown {
            continue;
        }
        let code = member.extent().and_then(|extent| extent.text().ok());
        let code = code.as_deref().unwrap_or_default().trim();
        // Longer values are left to the file: the lines are named.
        let shown = if code.contains('\n') || code.is_empty() {
            member.name()
        } else {
            code
        };
        let _ = writeln!(text, "  {shown}  {}", lines_of(seen, &member));
    }
    if text.is_empty() {
        text
    } else {
        format!("\nattributes:\n{text}")
    }
}

/// The models that inherit from an abstract one.
fn heirs(seen: &Perspective<'_>, model: &ModelRef<'_>) -> String {
    let name = model.name();
    if model.kind() != ModelKind::Abstract {
        return String::new();
    }
    if name == "base" {
        return "\ninherited by: all models\n".to_owned();
    }
    let inherits = |heir: &ModelRef<'_>| {
        heir.name() != name && heir.linearization().any(|class| is_of(&class, name))
    };
    let heirs = seen.view.models().filter(inherits).map(|heir| heir.name());
    let heirs: Vec<_> = heirs.collect();
    if heirs.is_empty() {
        String::new()
    } else {
        format!("\ninherited by: {}\n", heirs.join(", "))
    }
}
