// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct access`: who may do what with the records of a model and who sees its fields.

pub(crate) mod lines;
mod of_field;
mod of_groups;
mod users;
mod written;

use std::fmt::Write as _;

use om_struct::{
    AccessRef, AccessRole, Delegation, FieldRef, Gap, ModelKind, ModelName, ModelRef, Value,
    Visibility,
};

use self::lines::{Columns, decided_in_code, field_line, not_certain, part, record_line};
use self::users::Users;
pub(crate) use self::written::is_written_in;
use self::written::written_in;
use crate::Mistake;
use crate::arguments::{Command, NAMED_FIELD, Request};
use crate::member_commands::split_model;
use crate::perspective::Perspective;

const GRANTS: &str = "grants, a user needs one of them:";
const GROUP_RULES: &str = "rules of groups, a record needs one of those that apply to the user; if none applies, they do not narrow:";
const NO_RECORDS: &str = "\nno grants; an abstract model has no records of its own\n";
pub(crate) const RESTRICTIONS: &str = "restrictions for everyone, a record needs all of them:";

pub(crate) fn answer(seen: &Perspective<'_>, request: &Request) -> Result<String, Mistake> {
    let users = Users::new(seen, &request.groups)?;
    let from = request.from.as_deref();
    let Some(first) = request.names.first() else {
        return Ok(written_in(seen, from.unwrap_or_default(), None));
    };
    let (name, attached) = split_model(seen, first);
    if from.is_some() && attached.is_some() {
        let usage = Command::Access.usage();
        return Err(Mistake(format!("{NAMED_FIELD}: {usage}")));
    }
    let model = match seen.model(name) {
        Ok(model) => model,
        Err(answer) => return Ok(answer),
    };
    let named = request.names.iter().skip(1).map(String::as_str);
    let paths: Vec<_> = attached.into_iter().chain(named).collect();
    if !paths.is_empty() {
        let answers = paths
            .iter()
            .map(|path| of_field::answer(seen, model, path, users.as_ref()));
        return Ok(answers.collect::<Result<Vec<_>, _>>()?.join("\n"));
    }
    match (from, users) {
        (Some(from), _) => Ok(written_in(seen, from, Some(&model))),
        (None, Some(users)) => of_groups::answer(seen, &model, &users),
        (None, None) => Ok(of_model(seen, &model)),
    }
}

fn of_model(seen: &Perspective<'_>, model: &ModelRef<'_>) -> String {
    let name = model.name();
    let mut text = format!("{name}  access, {}\n", seen.title());
    for parent in model.inherits() {
        let _ = writeln!(text, "{}", parent_line(seen, model, parent, ""));
    }
    text += &model_id(seen, model);
    text += &besides(model);
    let records = model.access();
    let grants_something = |record: &AccessRef<'_>| {
        record.role() == AccessRole::Grant
            && record.is_active() != Some(false)
            && !(record.operations().is_empty() && record.computed_operations().is_empty())
    };
    let is_open = records.iter().any(grants_something);
    if !is_open {
        text += if model.kind() == ModelKind::Abstract {
            NO_RECORDS
        } else {
            "\nno grants: only the superuser can use it\n"
        };
    }
    let columns = Columns {
        has_model: false,
        has_groups: true,
    };
    text += &by_role(seen, &records, columns, is_open);
    text += &conditions(seen, &records, "");
    let fields = restricted(model);
    let lines: Vec<_> = fields.iter().map(|field| field_line(seen, field)).collect();
    text += &part("fields for some users only:", &lines);
    let gaps = all_gaps(model, &fields);
    text += &decided_in_code(seen, &gaps);
    text += &part("switched by code:", &switches(seen, &records));
    text + &not_certain(seen, &gaps)
}

/// Who reaches the records besides those whom access records name.
fn besides(model: &ModelRef<'_>) -> String {
    let is_shared = model.linearization().any(
        |class| matches!(class.model(), ModelName::Literal(name) if &**name == "portal.mixin"),
    );
    let mut text = String::new();
    if is_shared {
        text += "portal.mixin: a page of the site that checks the access token shows the record to anyone who has it\n";
    }
    if model.method("SELF_WRITEABLE_FIELDS").found().is_some() {
        text += "SELF_READABLE_FIELDS, SELF_WRITEABLE_FIELDS: users read and change these fields of their own record without the rights below\n";
    }
    let fields = model.fields();
    let own = fields.filter(|field| field.argument("user_writeable") == Some(Value::Bool(true)));
    let names: Vec<_> = own.map(|field| field.name()).collect();
    if !names.is_empty() {
        let _ = writeln!(
            text,
            "user_writeable: without base.group_erp_manager users change only these fields: {}",
            names.join(", ")
        );
    }
    text
}

/// How an external id of the model is written in a CSV file.
fn model_id(seen: &Perspective<'_>, model: &ModelRef<'_>) -> String {
    let name = model.name();
    if seen.view.snapshot().version().names_models_in_tables() {
        return format!("model_id for a CSV file: {name}\n");
    }
    let ids = model.external_ids();
    let own = seen
        .module()
        .map(|module| format!("{}.model_{}", module.name(), name.replace('.', "_")));
    let is_own = own.is_some_and(|own| ids.iter().any(|id| **id == *own));
    let Some(id) = ids.first() else {
        return String::new();
    };
    let short = id.split_once('.').map_or(&**id, |(_, short)| short);
    format!(
        "model_id:id for a CSV file: {}\n",
        if is_own { short } else { id }
    )
}

/// The access records in parts by what they do.
fn by_role(
    seen: &Perspective<'_>,
    records: &[AccessRef<'_>],
    columns: Columns,
    is_open: bool,
) -> String {
    let grants = if is_open {
        GRANTS
    } else {
        "access records, none of them grants anything:"
    };
    let parts = [
        (AccessRole::Grant, grants),
        (AccessRole::GroupRule, GROUP_RULES),
        (AccessRole::GlobalRule, RESTRICTIONS),
    ];
    let lines = |is_wanted: &dyn Fn(&AccessRef<'_>) -> bool| -> Vec<_> {
        let records = records.iter().filter(|record| is_wanted(record));
        records
            .map(|record| record_line(seen, record, columns))
            .collect()
    };
    let is_off = |record: &AccessRef<'_>| record.is_active() == Some(false);
    let parts = parts.map(|(role, title)| {
        let lines = lines(&|record| record.role() == role && !is_off(record));
        part(title, &lines)
    });
    parts.concat() + &part("switched off, these do nothing:", &lines(&is_off))
}

/// `_inherits: product.template via product_tmpl_id; the same access to it is needed: ...`.
/// `groups` are the options `--group` for the command in it.
fn parent_line(
    seen: &Perspective<'_>,
    model: &ModelRef<'_>,
    parent: Delegation<'_>,
    groups: &str,
) -> String {
    let Delegation {
        field,
        model: parent,
        ..
    } = parent;
    let needs_access = seen.view.snapshot().version().asks_access_to_parents();
    let need = match (needs_access, model.checks_parent(field)) {
        (false, false) => {
            format!("its rules do not apply, {field} is not stored; its fields need access to it")
        }
        (false, true) => {
            "its rules and restrictions apply too, its fields need access to it".to_owned()
        }
        (true, true) => "the same access to it is needed".to_owned(),
        (true, false) => {
            "only its fields need access to it, _check_inherits_access is False".to_owned()
        }
    };
    format!(
        "_inherits: {parent} via {field}; {need}: om-struct access {parent}{groups}{}",
        seen.option
    )
}

/// The part about conditions with the operator `access`.
fn conditions(seen: &Perspective<'_>, records: &[AccessRef<'_>], groups: &str) -> String {
    let mut lines = Vec::new();
    let active = records
        .iter()
        .filter(|record| record.is_active() != Some(false));
    for condition in active.flat_map(AccessRef::asks) {
        let (field, operation) = (condition.field(), condition.operation());
        let line = match condition.model() {
            Some(model) => format!(
                "{field} access {operation}: {operation} access to that {model}: om-struct access {model}{groups}{}",
                seen.option
            ),
            None => format!("{field} access {operation}: the model of {field} is not certain"),
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    part("conditions on access to another model:", &lines)
}

/// The fields that not everyone sees, by name.
fn restricted<'v>(model: &ModelRef<'v>) -> Vec<FieldRef<'v>> {
    let fields = model.fields();
    fields
        .filter(|field| field.visibility() != Visibility::Everyone)
        .collect()
}

/// Reasons about the records of a model and about groups of its fields.
fn all_gaps(model: &ModelRef<'_>, fields: &[FieldRef<'_>]) -> Vec<Gap> {
    let mut gaps = model.access_gaps();
    for gap in fields.iter().flat_map(FieldRef::visibility_gaps) {
        if !gaps.contains(&gap) {
            gaps.push(gap);
        }
    }
    gaps
}

/// `project.rule  file:41-62` for each function that switches a record.
fn switches(seen: &Perspective<'_>, records: &[AccessRef<'_>]) -> Vec<String> {
    let lines = records.iter().flat_map(|record| {
        let places = record.switches().into_iter();
        let xmlid = record.xmlid().unwrap_or("without an id");
        places.map(move |place| format!("{xmlid}  {}", seen.lines(&place)))
    });
    lines.collect()
}
