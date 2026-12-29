// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct module`: what a module depends on and which models it touches.

use std::fmt::Write as _;

use om_struct::ModelName;

use crate::Mistake;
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
    if has_models {
        let _ = write!(
            text,
            "\nfields: om-struct field --from {name} -m {name}\nmethods: om-struct method --from {name} -m {name}\n"
        );
    } else {
        text += "no models\n";
    }
    Ok(text)
}
