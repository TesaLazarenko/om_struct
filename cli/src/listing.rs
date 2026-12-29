// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! One line about a field or a method, the same in all lists.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use om_struct::{
    Binding, DefinitionRef, FieldRef, MemberDefinitionRef, MethodRef, ModelName, ModelRef, Value,
};

use crate::perspective::Perspective;

/// Where a name of a list comes from; lists go in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    /// Written in the classes of the model itself.
    Own,
    /// Only in the models that it inherits from.
    Inherited,
    /// Only in the parents of `_inherits`.
    Delegated,
}

/// Whether every model has the name, because the ORM or the model `base` defines it.
pub(crate) fn is_common<'v>(
    seen: &Perspective<'_>,
    model: &ModelRef<'_>,
    mut definitions: impl Iterator<Item = MemberDefinitionRef<'v>>,
) -> bool {
    model.name() != "base" && definitions.all(|step| seen.is_of_every_model(&step.owner()))
}

/// Whether the class is written for the model.
pub(crate) fn is_of(class: &DefinitionRef<'_>, model: &str) -> bool {
    matches!(class.model(), ModelName::Literal(name) if **name == *model)
}

pub(crate) fn is_from(class: &DefinitionRef<'_>, module: &str) -> bool {
    class
        .module()
        .is_some_and(|written| written.name() == module)
}

pub(crate) fn group_of<'v>(
    model: &str,
    mut definitions: impl Iterator<Item = MemberDefinitionRef<'v>>,
) -> Group {
    if definitions.any(|step| is_of(&step.owner(), model)) {
        Group::Own
    } else {
        Group::Inherited
    }
}

/// Names written for the model itself, in one module when it is given, by the alphabet.
pub(crate) fn written_for<'v>(
    seen: &Perspective<'_>,
    model: &ModelRef<'v>,
    module: Option<&str>,
) -> BTreeSet<&'v str> {
    let name = model.name();
    let own = model.linearization().filter(|class| {
        let is_written_here = module.is_none_or(|module| is_from(class, module));
        // A Python class belongs to every model that uses it, unless all of them do.
        let is_plain = matches!(class.model(), ModelName::NotAModel);
        let is_shown = is_plain && (name == "base" || !seen.is_of_every_model(class));
        is_written_here && (is_of(class, name) || is_shown)
    });
    own.flat_map(|class| class.members())
        .filter(|member| !member.is_implicit())
        .map(|member| member.name())
        .collect()
}

/// The module of an own class, the model of an inherited one, or the name of a Python class.
pub(crate) fn origin(class: &DefinitionRef<'_>, model: &str) -> String {
    match (class.model(), class.module()) {
        (ModelName::Literal(name), Some(module)) if **name == *model => module.name().to_owned(),
        (ModelName::Literal(name), _) => name.to_string(),
        _ => class.class_name().to_owned(),
    }
}

/// `warehouse_id  many2one stock.warehouse  [sale_stock]  file:27-30`.
pub(crate) fn field_line(
    seen: &Perspective<'_>,
    field: &FieldRef<'_>,
    from: Option<&str>,
) -> String {
    let mut line = format!("{}  {}", field.name(), kind(field));
    if field.argument("required") == Some(Value::Bool(true)) {
        line += "  required";
    }
    if field.argument("store") == Some(Value::Bool(false)) {
        line += "  not stored";
    }
    if let Some(parent) = field.delegation() {
        let _ = write!(line, "  [{} via {}]", parent.model, parent.field);
    } else {
        line += &origins(field.model().name(), field.definitions());
    }
    line + &place(seen, field.definitions(), from)
}

/// `_action_confirm(self)  [sale_stock > sale]  file:219-221`.
pub(crate) fn method_line(
    seen: &Perspective<'_>,
    method: &MethodRef<'_>,
    from: Option<&str>,
) -> String {
    let origins = origins(method.model().name(), method.definitions());
    let place = place(seen, method.definitions(), from);
    format!("{}{origins}{place}", heading(method))
}

/// `@property is_html(self)`.
pub(crate) fn heading(method: &MethodRef<'_>) -> String {
    let binding = match method.binding() {
        Binding::Instance => "",
        Binding::Class => "@classmethod ",
        Binding::Static => "@staticmethod ",
        Binding::Property => "@property ",
    };
    format!("{binding}{}{}", method.name(), method.signature())
}

/// `many2one stock.warehouse`.
pub(crate) fn kind(field: &FieldRef<'_>) -> String {
    let kind = field.kind();
    match field.comodel() {
        Some(comodel) if crate::path::is_relational(kind) => match comodel.as_str() {
            Some(name) => format!("{kind} {name}"),
            None => format!("{kind} {comodel}"),
        },
        _ => kind.to_owned(),
    }
}

fn origins<'v>(model: &str, definitions: impl Iterator<Item = MemberDefinitionRef<'v>>) -> String {
    let mut found: Vec<String> = definitions
        .map(|step| origin(&step.owner(), model))
        .collect();
    found.dedup();
    format!("  [{}]", found.join(" > "))
}

fn place<'v>(
    seen: &Perspective<'_>,
    mut definitions: impl Iterator<Item = MemberDefinitionRef<'v>>,
    from: Option<&str>,
) -> String {
    let first = definitions.find(|step| from.is_none_or(|from| is_from(&step.owner(), from)));
    first.map_or_else(String::new, |step| format!("  {}", lines_of(seen, &step)))
}

/// `file:first-last`, or that Odoo adds the member itself.
pub(crate) fn lines_of(seen: &Perspective<'_>, step: &MemberDefinitionRef<'_>) -> String {
    step.extent()
        .map_or_else(|| "added by Odoo".to_owned(), |extent| seen.lines(&extent))
}
