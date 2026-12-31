// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What users with some groups may do with a model.

use std::fmt::Write as _;

use om_struct::{
    AccessRef, AccessRole, Decision, Denial, GroupRef, ModelKind, ModelRef, Operation, Outcome,
    RecordFilter,
};

use super::lines::{
    Columns, but_code, decided_in_code, field_line, not_certain, part, record_line,
};
use super::users::{EVERY_USER, Users};
use super::{NO_RECORDS, RESTRICTIONS, all_gaps, besides, conditions, parent_line, restricted};
use crate::Mistake;
use crate::perspective::Perspective;

const COLUMNS: Columns = Columns {
    has_model: false,
    has_groups: true,
};

pub(super) fn answer(
    seen: &Perspective<'_>,
    model: &ModelRef<'_>,
    users: &Users<'_>,
) -> Result<String, Mistake> {
    let mut text = format!(
        "{}  access of {}, {}\n",
        model.name(),
        users.names.join(", "),
        seen.title()
    );
    let all = users.all.iter().map(String::as_str);
    let implied: Vec<_> = all.filter(|group| !users.names.contains(group)).collect();
    if !implied.is_empty() {
        let _ = writeln!(text, "with the implied {}", implied.join(", "));
    }
    if !users.are_complete() {
        let _ = writeln!(
            text,
            "every user is also in one of {}: add it with --group",
            EVERY_USER.join(", ")
        );
    }
    text += &besides(model);
    let mut decisions = Vec::new();
    for operation in Operation::ALL {
        decisions.push(model.decision(operation, &users.names)?);
    }
    let is_abstract = model.kind() == ModelKind::Abstract;
    text += &if is_abstract && model.access().is_empty() {
        NO_RECORDS.to_owned()
    } else {
        operations(seen, &decisions)
    };
    text += &parents(seen, model, users)?;
    let own: Vec<_> = model
        .access()
        .into_iter()
        .filter(|record| users.matches(record))
        .collect();
    let asked = without_refused(&decisions, &own);
    text += &conditions(seen, &asked, &users.options);
    let fields = restricted(model);
    text += &hidden(seen, &fields, users)?;
    let mut gaps = all_gaps(model, &fields);
    for decision in &decisions {
        gaps.extend_from_slice(decision.gaps());
    }
    text += &decided_in_code(seen, &gaps);
    text += &part("switched by code:", &switched(seen, &own));
    Ok(text + &not_certain(seen, &gaps))
}

/// The records without restrictions of what the user may not do anyway.
fn without_refused<'v>(
    decisions: &[Decision<'v>],
    records: &[AccessRef<'v>],
) -> Vec<AccessRef<'v>> {
    let refused: Vec<_> = decisions
        .iter()
        .filter(|decision| matches!(decision.outcome(), Outcome::Denied(_)))
        .map(Decision::operation)
        .collect();
    let matter = records.iter().filter(|record| {
        let mut operations = record.operations().iter();
        record.role() == AccessRole::Grant || operations.any(|one| !refused.contains(one))
    });
    matter.copied().collect()
}

/// The answers for all operations; the same ones stand together.
fn operations(seen: &Perspective<'_>, decisions: &[Decision<'_>]) -> String {
    let mut answers: Vec<(Vec<String>, String)> = Vec::new();
    for decision in decisions {
        let body = format!(
            "{}\n{}",
            verdict(decision),
            reasons(seen, decision, 1, true)
        );
        let name = decision.operation().to_string();
        match answers.iter_mut().find(|(_, other)| *other == body) {
            Some((names, _)) => names.push(name),
            None => answers.push((vec![name], body)),
        }
    }
    let answers = answers
        .iter()
        .map(|(names, body)| format!("\n{}  {body}", names.join(" ")));
    answers.collect()
}

/// `yes, only some records` or `no, granted to ...`.
fn verdict(decision: &Decision<'_>) -> String {
    let code = but_code(decision.gaps());
    match decision.outcome() {
        Outcome::Allowed(RecordFilter::All) => format!("yes, all records{code}"),
        Outcome::Allowed(RecordFilter::Nothing) => format!("yes, no records{code}"),
        Outcome::Allowed(_) => format!("yes, only some records{code}"),
        Outcome::Denied(Denial::Parent(parent)) => format!(
            "no, its {parent} is closed: access to it is {}",
            granted(decision)
        ),
        Outcome::Denied(Denial::Creation(parent)) => format!(
            "no, creating it also creates its {parent}: create on it is {}",
            granted(decision)
        ),
        Outcome::Denied(_) => format!("no, {}", granted(decision)),
        _ => "not certain".to_owned(),
    }
}

fn granted(decision: &Decision<'_>) -> String {
    let known = least_first(&decision.granted_to());
    let needs = decision.needs();
    if known.is_empty() && needs.len() > 1 {
        let operation = decision.operation();
        let needs = needs.into_iter().map(|(model, groups)| {
            let model = model.name();
            format!(
                "{operation} on {model} is granted to {}",
                least_first(&groups)
            )
        });
        let needs: Vec<_> = needs.collect();
        return format!("a user needs a group for each: {}", needs.join("; "));
    }
    let known = if known.is_empty() { "nobody" } else { &known };
    let possible = names(&decision.possibly_granted_to().iter().collect::<Vec<_>>());
    let in_code = if possible.is_empty() {
        String::new()
    } else {
        format!("; code decides about {possible}")
    };
    let is_grant = |record: &AccessRef<'_>| record.role() == AccessRole::Grant;
    let switched = if decision.switched().iter().any(is_grant) {
        "; code can open it to these groups, see \"switched by code\""
    } else {
        ""
    };
    format!("granted to {known}{in_code}{switched}")
}

fn names(groups: &[&GroupRef<'_>]) -> String {
    let names: Vec<_> = groups.iter().map(|group| group.xmlid()).collect();
    names.join(", ")
}

/// The groups that open something by themselves, then those that only imply them.
fn least_first(groups: &[GroupRef<'_>]) -> String {
    let (more, least): (Vec<_>, Vec<_>) = groups.iter().partition(|group| {
        let implied = group.all_implied();
        groups.iter().any(|other| implied.contains(other))
    });
    if more.is_empty() {
        names(&least)
    } else {
        format!(
            "{} and to those that imply it: {}",
            names(&least),
            names(&more)
        )
    }
}

/// The records that an allowed operation is made of, those of the parents deeper.
/// A parent before Odoo 20 gives only its rules, so `needs_grant` is false for it.
fn reasons(
    seen: &Perspective<'_>,
    decision: &Decision<'_>,
    depth: usize,
    needs_grant: bool,
) -> String {
    let mut text = String::new();
    if !matches!(decision.outcome(), Outcome::Allowed(_)) {
        return text;
    }
    let indent = "  ".repeat(depth);
    let parts = [
        (
            "grants, one is enough:",
            if needs_grant { decision.grants() } else { &[] },
        ),
        (
            "rules of groups, a record needs one of them:",
            decision.group_rules(),
        ),
        (RESTRICTIONS, decision.restrictions()),
    ];
    for (title, records) in parts {
        if !records.is_empty() {
            let _ = writeln!(text, "{indent}{title}");
        }
        for record in records {
            let _ = writeln!(text, "{indent}  {}", record_line(seen, record, COLUMNS));
        }
    }
    for parent in decision.parents() {
        let is_free = matches!(
            parent.decision().outcome(),
            Outcome::Allowed(RecordFilter::All)
        );
        let needs_grant = seen.view.snapshot().version().asks_access_to_parents();
        let inner = reasons(seen, parent.decision(), depth + 1, needs_grant);
        if !is_free && !inner.is_empty() {
            let (model, field) = (parent.model(), parent.field());
            let _ = writeln!(
                text,
                "{indent}its {model} via {field}:\n{}",
                inner.trim_end()
            );
        }
    }
    for parent in decision.creates_parents() {
        let _ = writeln!(
            text,
            "{indent}creating it also creates its {parent}: create on it is granted too"
        );
    }
    text
}

/// The parents of `_inherits` that are not asked about but whose fields need access.
fn parents(
    seen: &Perspective<'_>,
    model: &ModelRef<'_>,
    users: &Users<'_>,
) -> Result<String, Mistake> {
    let mut text = String::new();
    if model.checks_inherits_access() {
        return Ok(text);
    }
    for delegation in model.inherits() {
        let parent = delegation.model;
        let decision = match seen.view.model(parent).found() {
            Some(found) => found.decision(Operation::Read, &users.names)?,
            None => continue,
        };
        if matches!(decision.outcome(), Outcome::Denied(_)) {
            let _ = writeln!(
                text,
                "\n_inherits: {parent} via {}; read on it is closed, so its fields cannot be read, except those that {} declares itself: om-struct access {parent}{}{}",
                delegation.field,
                model.name(),
                users.options,
                seen.option
            );
        } else if seen.view.snapshot().version().asks_access_to_parents() {
            let line = parent_line(seen, model, delegation, &users.options);
            let _ = writeln!(text, "\n{line}");
        }
    }
    Ok(text)
}

fn hidden(
    seen: &Perspective<'_>,
    fields: &[om_struct::FieldRef<'_>],
    users: &Users<'_>,
) -> Result<String, Mistake> {
    let mut lines = Vec::new();
    for field in fields {
        if field.is_visible_to(&users.names)? == Some(false) {
            lines.push(field_line(seen, field));
        }
    }
    let title = if users.are_complete() {
        "hidden fields:".to_owned()
    } else {
        format!("hidden fields, counted without {}:", EVERY_USER.join(", "))
    };
    Ok(part(&title, &lines))
}

/// The records that are off or unclear in the files and that some function switches.
fn switched(seen: &Perspective<'_>, records: &[AccessRef<'_>]) -> Vec<String> {
    let off = records
        .iter()
        .filter(|record| record.is_active() != Some(true));
    let lines = off.flat_map(|record| {
        let line = record_line(seen, record, COLUMNS);
        let places = record.switches().into_iter();
        places.map(move |place| format!("{line}  switched in {}", seen.lines(&place)))
    });
    lines.collect()
}
