// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Who sees one field.

use std::fmt::Write as _;

use om_struct::{FieldRef, GroupUse, ModelRef, Operation, Outcome, Visibility};

use super::lines::{but_code, decided_in_code, not_certain, part, who, writers};
use super::users::Users;
use crate::Mistake;
use crate::field::{End, follow};
use crate::listing::lines_of;
use crate::perspective::Perspective;

pub(super) fn answer(
    seen: &Perspective<'_>,
    model: ModelRef<'_>,
    path: &str,
    users: Option<&Users<'_>>,
) -> Result<String, Mistake> {
    let model = seen.view.model(model.name()).found().unwrap_or(model);
    let heading = |model: &ModelRef<'_>, field: &FieldRef<'_>| {
        let line = visible(seen, model, field, users);
        line.unwrap_or_else(|Mistake(problem)| problem) + "\n"
    };
    let End {
        passed,
        model,
        field,
    } = match follow(seen, model, path, heading) {
        Ok(end) => end,
        Err(answer) => return Ok(answer),
    };
    let mut text = format!(
        "{passed}{}, {}\n",
        visible(seen, &model, &field, users)?,
        seen.title()
    );
    let visibility = field.visibility();
    if visibility != Visibility::Everyone {
        if users.is_some() {
            let _ = writeln!(text, "groups: {}", who(&visibility));
        }
        text += "groups written in:\n";
        for step in writers(&field) {
            let class = step.owner();
            let module = class.module().map_or("odoo", |module| module.name());
            let _ = writeln!(text, "  {module}  {}", lines_of(seen, &step));
        }
    }
    let gaps = match users {
        Some(users) => field.visibility_gaps_for(&users.names)?,
        None => field.visibility_gaps(),
    };
    for part in [decided_in_code(seen, &gaps), not_certain(seen, &gaps)] {
        text += part.trim_start_matches('\n');
    }
    text += &in_views(seen, &field);
    let options = users.map_or("", |users| &users.options);
    let _ = writeln!(
        text,
        "the model: om-struct access {}{options}{}",
        model.name(),
        seen.option
    );
    Ok(text)
}

/// `sale.view_order  shown to base.group_user, not to base.group_portal  file:12`.
fn in_views(seen: &Perspective<'_>, field: &FieldRef<'_>) -> String {
    let uses = field.groups_in_views();
    let mut places: Vec<Vec<&GroupUse>> = Vec::new();
    for one in &uses {
        let is_same = |place: &&mut Vec<&GroupUse>| {
            place
                .first()
                .is_some_and(|first| first.extent() == one.extent())
        };
        match places.iter_mut().find(is_same) {
            Some(place) => place.push(one),
            None => places.push(vec![one]),
        }
    }
    let lines = places.iter().filter_map(|place| {
        let first = place.first()?;
        let named = |title: &str, is_meant: &dyn Fn(&GroupUse) -> bool| {
            let meant = place.iter().filter(|one| is_meant(one));
            let groups: Vec<_> = meant.map(|one| one.group()).collect();
            (!groups.is_empty()).then(|| format!("{title} {}", groups.join(", ")))
        };
        let changes = [
            named("shown to", &|one| !one.is_removed() && !one.is_excluded()),
            named("hidden from", &|one| !one.is_removed() && one.is_excluded()),
            named("no longer names", &GroupUse::is_removed),
        ];
        let shown: Vec<_> = changes.into_iter().flatten().collect();
        let element = first.element().unwrap_or_default();
        let around = if element == format!("field {}", field.name()) {
            String::new()
        } else {
            format!("  with its {element}")
        };
        let owner = first.owner().unwrap_or("a view without an id");
        let extent = first.extent();
        Some(format!(
            "{owner}  {}{around}  {}:{}",
            shown.join(", "),
            seen.path(extent.path()),
            extent.start_line()
        ))
    });
    let lines: Vec<_> = lines.collect();
    part("views that look at groups themselves:", &lines)
}

/// `sale.order.margin  visible to base.group_user`.
fn visible(
    seen: &Perspective<'_>,
    model: &ModelRef<'_>,
    field: &FieldRef<'_>,
    users: Option<&Users<'_>>,
) -> Result<String, Mistake> {
    let model_name = model.name();
    let name = format!("{model_name}.{}", field.name());
    let visibility = field.visibility();
    let code = but_code(&field.visibility_gaps());
    let Some(users) = users else {
        return Ok(if visibility == Visibility::Unknown {
            format!("{name}  not certain who sees it")
        } else {
            format!("{name}  visible to {}{code}", who(&visibility))
        });
    };
    let names = users.names.join(", ");
    Ok(match field.is_visible_to(&users.names)? {
        None => format!("{name}  not certain who sees it"),
        Some(false) => format!("{name}  hidden from {names}"),
        Some(true) => {
            let own = may_read(model, users)?;
            let (closed, unclear) = parents_not_read(seen, field, users)?;
            let unclear = unclear.or(own.is_none().then_some(model_name));
            let read = match (own, closed, unclear) {
                (Some(false), ..) => format!(", which cannot read {model_name}"),
                (_, Some(parent), _) => {
                    return Ok(format!(
                        "{name}  cannot be read by {names}: it is a field of {parent}, and read on {parent} is closed"
                    ));
                }
                (.., Some(model)) => format!(", but read on {model} is not certain"),
                _ => String::new(),
            };
            format!("{name}  visible to {names}{read}{code}")
        }
    })
}

/// Whether the users may read the model; `None` when it is not certain.
fn may_read(model: &ModelRef<'_>, users: &Users<'_>) -> Result<Option<bool>, Mistake> {
    let decision = model.decision(Operation::Read, &users.names)?;
    Ok(match decision.outcome() {
        Outcome::Allowed(_) => Some(true),
        Outcome::Denied(_) => Some(false),
        _ => None,
    })
}

/// The models of `_inherits` that give the field: one that the users may not read and one for
/// which that is not certain.
fn parents_not_read<'v>(
    seen: &'v Perspective<'_>,
    field: &FieldRef<'v>,
    users: &Users<'_>,
) -> Result<(Option<&'v str>, Option<&'v str>), Mistake> {
    let (mut closed, mut unclear) = (None, None);
    let mut given = field.delegation();
    while let Some(delegation) = given {
        let Some(parent) = seen.view.model(delegation.model).found() else {
            break;
        };
        match may_read(&parent, users)? {
            Some(true) => {}
            Some(false) => closed = closed.or(Some(delegation.model)),
            None => unclear = unclear.or(Some(delegation.model)),
        }
        let next = parent.field(field.name()).found();
        given = next.and_then(|next| next.delegation());
    }
    Ok((closed, unclear))
}
