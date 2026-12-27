// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Prints everything that a module sees, one fact per line: `dump ODOO MODULE`.
//!
//! The tests of the Python package compare it with the same facts taken through the binding.

use std::env::args;
use std::error::Error;

use om_struct::{FieldRef, MemberDefinitionRef, MethodRef, ModelRef, Project, Value};

const ARGUMENTS: [&str; 6] = [
    "string",
    "store",
    "readonly",
    "related",
    "compute",
    "selection",
];

fn main() -> Result<(), Box<dyn Error>> {
    let (Some(odoo), Some(module)) = (args().nth(1), args().nth(2)) else {
        return Err("usage: dump ODOO MODULE".into());
    };
    let none: [&str; 0] = [];
    let view = Project::open(odoo, none)?.snapshot().view(&module)?;
    view.models().for_each(show_model);
    Ok(())
}

fn show_model(model: ModelRef<'_>) {
    println!("model {} {:?}", model.name(), model.kind());
    for definition in model.linearization() {
        println!(
            "class {} {}",
            definition.qualified_name(),
            definition.location()
        );
    }
    model.fields().for_each(|field| show_field(&field));
    model.methods().for_each(|method| show_method(&method));
}

fn show_field(field: &FieldRef<'_>) {
    let model = field.model().name();
    println!("field {model}.{} {}", field.name(), field.kind());
    println!("comodel {}", field.comodel().unwrap_or(Value::None));
    for name in ARGUMENTS {
        println!("{name} {}", field.argument(name).unwrap_or(Value::None));
    }
    show_definitions(field.definitions());
}

fn show_method(method: &MethodRef<'_>) {
    let (binding, signature) = (method.binding(), method.signature());
    println!("method {} {binding:?} {signature}", method.name());
    show_definitions(method.definitions());
}

fn show_definitions<'v>(definitions: impl Iterator<Item = MemberDefinitionRef<'v>>) {
    for definition in definitions {
        let owner = definition.owner().qualified_name();
        println!("in {owner} {}", definition.location());
    }
}
