// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct module`: what a module depends on and which models and groups it touches.

use std::fmt::Write as _;

use om_struct::{ModelName, ModuleRef};

use crate::Mistake;
use crate::access::is_written_in;
use crate::access::lines::quoted_name;
use crate::perspective::Perspective;

pub(crate) fn answer(seen: &Perspective<'_>) -> Result<String, Mistake> {
    let module = seen
        .module()
        .ok_or_else(|| Mistake("om-struct module MODULE".to_owned()))?;
    let name = module.name();
    let mut text = format!("{name}  {}\n", seen.path(module.path()));
    if let Some(reason) = module.unavailability() {
        let _ = writeln!(text, "Odoo does not load it: {reason}");
    }
    let depends: Vec<_> = module.depends().collect();
    let _ = writeln!(text, "depends: {}\n", depends.join(", "));
    let mut has_models = false;
    for class in module.definitions() {
        let role = match class.model() {
            ModelName::Literal(model) => {
                let parents = class.inherit().unwrap_or_default();
                let role = if parents.contains(&&**model) {
                    "extends"
                } else {
                    "new"
                };
                format!("{role} {model}")
            }
            ModelName::Dynamic => "a model with a computed name".to_owned(),
            ModelName::NotAModel => "Python class".to_owned(),
        };
        has_models = true;
        let lines = seen.lines(&class.extent());
        let _ = writeln!(text, "{role}  {}  {lines}", class.class_name());
    }
    if !has_models {
        text += "no models\n";
    }
    let groups = groups(seen, module);
    if !groups.is_empty() {
        let _ = write!(text, "\n{groups}");
    }
    let commands = [
        ("fields", "field", has_models),
        ("methods", "method", has_models),
        ("access", "access", is_written_in(seen, name)),
        ("groups", "group", !groups.is_empty()),
    ];
    if commands.iter().any(|(_, _, has_some)| *has_some) {
        text += "\n";
    }
    for (title, command, _) in commands.iter().filter(|(_, _, has_some)| *has_some) {
        let _ = writeln!(text, "{title}: om-struct {command} --from {name} -m {name}");
    }
    Ok(text)
}

/// The groups that the module adds or changes, in the order of its files.
fn groups(seen: &Perspective<'_>, module: ModuleRef<'_>) -> String {
    let mut lines = Vec::new();
    let files: Vec<_> = module.data().map(|file| module.path().join(file)).collect();
    for group in seen.view.groups() {
        let definitions = group.definitions();
        for (position, step) in definitions.iter().rev().enumerate() {
            if step.module().name() != module.name() {
                continue;
            }
            let extent = step.extent();
            let file = files.iter().position(|file| *file == extent.path());
            let role = if position == 0 { "new" } else { "extends" };
            let (xmlid, name) = (group.xmlid(), quoted_name(&group));
            let line = format!("{role} group {xmlid}  {name}  {}\n", seen.lines(&extent));
            lines.push((file, extent.start_line(), position > 0, line));
        }
    }
    lines.sort();
    lines.into_iter().map(|(_, _, _, line)| line).collect()
}
