// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A small linter: methods whose parameters differ from those of the first definition.
//!
//! `changed_signatures ODOO OWN_ADDONS [OTHER_ADDONS]...`

use std::error::Error;
use std::path::Path;

use om_struct::{
    DefinitionRef, Lookup, MemberContent, MemberDefinitionRef, ModelName, ModelRef, Project, View,
};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [odoo, addons @ ..] = &arguments[..] else {
        return Err("usage: changed_signatures ODOO OWN_ADDONS [OTHER_ADDONS]...".into());
    };
    let own = addons.first().ok_or("OWN_ADDONS is missing")?;
    let snapshot = Project::open(odoo, addons)?.snapshot();
    for problem in snapshot.problems() {
        eprintln!("{problem}");
    }
    let is_own = |path: &Path| path.starts_with(own);
    for module in snapshot.modules().filter(|module| is_own(module.path())) {
        let view = snapshot.view(module.name())?;
        for gap in view.gaps() {
            eprintln!("{}: {gap}", module.name());
        }
        for definition in module.definitions() {
            check_class(&view, &definition);
        }
    }
    Ok(())
}

fn check_class(view: &View, definition: &DefinitionRef<'_>) {
    let ModelName::Literal(name) = definition.model() else {
        return;
    };
    let Lookup::Found(model) = view.model(name) else {
        return;
    };
    for member in definition.members() {
        if let Some((own, first)) = changed(&model, &member) {
            println!("{}: {}{own}", member.location(), member.name());
            println!("    first defined as {}{first}", member.name());
        }
    }
}

/// The parameters of a method and those of its first definition when they differ.
fn changed(model: &ModelRef<'_>, member: &MemberDefinitionRef<'_>) -> Option<(String, String)> {
    let parameters = |definition: &MemberDefinitionRef<'_>| match definition.content() {
        MemberContent::Method(method) => Some(method.signature().to_string()),
        _ => None,
    };
    let own = parameters(member)?;
    let method = model.method(member.name()).found()?;
    let first = parameters(&method.definitions().next_back()?)?;
    (own != first).then_some((own, first))
}
