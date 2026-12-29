// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Paths over relations, as `related`, `@api.depends` and domains write them.

use om_struct::{FieldRef, Lookup, ModelRef, Value, View};

/// Where a path leads.
pub(crate) enum Walk<'v> {
    /// To a field; these are all steps.
    Field(Vec<FieldRef<'v>>),
    /// A model on the way has no such name.
    Missing { model: ModelRef<'v>, name: String },
    /// A field on the way leads to no model, so nothing can follow it.
    NotRelational { field: FieldRef<'v>, rest: String },
    /// The sources do not tell.
    Unknown,
}

/// Follows field names from a model.
pub(crate) fn walk<'v>(view: &'v View, start: ModelRef<'v>, path: &str) -> Walk<'v> {
    let mut model = start;
    let mut steps = Vec::new();
    let mut rest = path;
    loop {
        let (name, following) = match rest.split_once('.') {
            Some((name, following)) => (name, Some(following)),
            None => (rest, None),
        };
        let field = match model.field(name) {
            Lookup::Found(field) => field,
            Lookup::Unknown(_) => return Walk::Unknown,
            Lookup::Absent => {
                return Walk::Missing {
                    model,
                    name: name.to_owned(),
                };
            }
        };
        steps.push(field);
        let Some(following) = following else {
            return Walk::Field(steps);
        };
        if !is_relational(field.kind()) {
            return Walk::NotRelational {
                field,
                rest: following.to_owned(),
            };
        }
        let Some(next) = comodel(view, &field) else {
            return Walk::Unknown;
        };
        model = next;
        rest = following;
    }
}

/// The model that a relation leads to, when the view has it.
pub(crate) fn comodel<'v>(view: &'v View, field: &FieldRef<'_>) -> Option<ModelRef<'v>> {
    if !is_relational(field.kind()) {
        return None;
    }
    match field.comodel()? {
        Value::Str(name) => view.model(&name).found(),
        _ => None,
    }
}

pub(crate) fn is_relational(kind: &str) -> bool {
    matches!(kind, "many2one" | "one2many" | "many2many")
}
