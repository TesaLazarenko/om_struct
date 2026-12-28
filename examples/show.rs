// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Prints a model as one module sees it.
//!
//! `show --odoo /src/odoo [--addons DIR]... --module sale [--source] [sale.order [member]]`
//!
//! `--source` prints the code of every class of the model or of every definition of the member.

use std::error::Error;
use std::process::ExitCode;

use om_struct::{Lookup, MemberContent, MemberDefinitionRef, ModelRef, Project, Snapshot, View};

#[derive(Default)]
struct Arguments {
    odoo: String,
    addons: Vec<String>,
    module: String,
    with_source: bool,
    names: Vec<String>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let arguments = arguments()?;
    let snapshot = Project::open(&arguments.odoo, &arguments.addons)?.snapshot();
    let view = snapshot.view(&arguments.module)?;
    for gap in view.gaps() {
        eprintln!("gap: {gap}");
    }
    let mut names = arguments.names.iter();
    let Some(model_name) = names.next() else {
        view.models().for_each(|model| println!("{}", model.name()));
        return Ok(());
    };
    match view.model(model_name) {
        Lookup::Found(model) => match names.next() {
            Some(name) => show_member(&model, name, arguments.with_source)?,
            None => show_model(&model, arguments.with_source)?,
        },
        Lookup::Absent => explain_absence(&snapshot, &view, model_name),
        Lookup::Unknown(gaps) => gaps.iter().for_each(|gap| println!("cannot tell: {gap}")),
    }
    Ok(())
}

fn arguments() -> Result<Arguments, String> {
    let mut arguments = Arguments::default();
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "--odoo" => arguments.odoo = value()?,
            "--addons" => arguments.addons.push(value()?),
            "--module" => arguments.module = value()?,
            "--source" => arguments.with_source = true,
            _ => arguments.names.push(word),
        }
    }
    if arguments.odoo.is_empty() || arguments.module.is_empty() {
        return Err(
            "usage: show --odoo DIR [--addons DIR]... --module NAME [--source] [MODEL [MEMBER]]"
                .into(),
        );
    }
    Ok(arguments)
}

fn show_member(
    model: &ModelRef<'_>,
    name: &str,
    with_source: bool,
) -> Result<(), om_struct::Error> {
    match model.member(name) {
        Lookup::Found(member) => {
            for step in member.definitions() {
                print_definition(&step);
                if with_source && let Some(extent) = step.extent() {
                    println!("{}\n", extent.text()?);
                }
            }
        }
        Lookup::Absent => println!("{} has no {name}", model.name()),
        Lookup::Unknown(gaps) => gaps.iter().for_each(|gap| println!("cannot tell: {gap}")),
    }
    Ok(())
}

fn show_model(model: &ModelRef<'_>, with_source: bool) -> Result<(), om_struct::Error> {
    println!("{} ({:?})", model.name(), model.kind());
    println!("\nclasses:");
    for definition in model.linearization() {
        println!(
            "  {}  {}",
            definition.qualified_name(),
            definition.location()
        );
        if with_source {
            println!("{}\n", definition.extent().text()?);
        }
    }
    println!("\nfields:");
    for field in model.fields() {
        let through = field
            .delegation()
            .map_or_default(|parent| format!("  through {} of {}", parent.field, parent.model));
        println!("  {}: {}{through}", field.name(), field.kind());
        field.definitions().for_each(|step| print_definition(&step));
    }
    println!("\nmethods:");
    for method in model.methods() {
        println!("  {}{}", method.name(), method.signature());
        method
            .definitions()
            .for_each(|step| print_definition(&step));
    }
    Ok(())
}

fn print_definition(step: &MemberDefinitionRef<'_>) {
    let detail = match step.content() {
        MemberContent::Field(field) => field.kind().to_owned(),
        MemberContent::Method(method) => method.signature().to_string(),
        MemberContent::Attribute => "attribute".to_owned(),
    };
    let added = if step.is_implicit() {
        ", added by Odoo"
    } else {
        ""
    };
    println!(
        "      {} {detail}{added}  {}",
        step.owner().qualified_name(),
        step.location()
    );
}

fn explain_absence(snapshot: &Snapshot, view: &View, name: &str) {
    let visible: Vec<_> = view.modules().map(|module| module.name()).collect();
    match snapshot.view_all().model(name) {
        Lookup::Found(model) => {
            let modules = model.declared_by().map(|module| module.name());
            let missing: Vec<_> = modules.filter(|module| !visible.contains(module)).collect();
            println!(
                "{name} is not visible; add to depends: {}",
                missing.join(", ")
            );
        }
        _ => println!("no module declares {name}"),
    }
}
