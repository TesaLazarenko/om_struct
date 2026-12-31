// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct group`: the groups and everything about one of them.

use std::fmt::Write as _;

use std::collections::{BTreeMap, BTreeSet};

use om_struct::{
    AccessRef, AccessRole, GroupLink, GroupRef, GroupSwitch, GroupUse, GroupUseKind, LinkCommand,
    RecordField, RecordValue,
};

use crate::access::lines::{
    Columns, decided_in_code, field_line, group_place, not_certain, part, quoted_name, record_line,
};
use crate::arguments::Request;
use crate::listing::lines_of;
use crate::perspective::Perspective;

pub(crate) fn answer(seen: &Perspective<'_>, request: &Request) -> String {
    match request.names.first() {
        Some(name) => match seen.group(name) {
            Ok(group) => describe(seen, &group),
            Err(answer) => answer,
        },
        None => list(seen, request.from.as_deref()),
    }
}

fn list(seen: &Perspective<'_>, from: Option<&str>) -> String {
    let written = from.map_or_else(String::new, |from| format!(" written in {from}"));
    let mut text = format!("groups{written}, {}\n", seen.title());
    let mut is_empty = true;
    for group in seen.view.groups() {
        let Some(place) = group_place(seen, &group, from) else {
            continue;
        };
        is_empty = false;
        let implies = if let Some(from) = from {
            links_from(&group, from)
        } else {
            let links = group.implied();
            let given: Vec<_> = links.iter().map(|link| link.group().xmlid()).collect();
            listed("implies", &given)
        };
        let name = quoted_name(&group);
        let _ = writeln!(text, "{}  {name}{implies}  {place}", group.xmlid());
    }
    if is_empty {
        text += "none\n";
    }
    text
}

fn listed(title: &str, groups: &[&str]) -> String {
    if groups.is_empty() {
        String::new()
    } else {
        format!("  {title} {}", groups.join(", "))
    }
}

/// The links that the records of the module write, whether or not other modules write them too.
fn links_from(group: &GroupRef<'_>, from: &str) -> String {
    let [mut implies, mut dropped, mut implied_by] = [const { Vec::new() }; 3];
    let steps = group.definitions();
    let steps = steps.iter().rev();
    for step in steps.filter(|step| step.module().name() == from) {
        let is_own = step.xmlid() == Some(group.xmlid());
        for field in step.fields() {
            match field.name() {
                "implied_ids" if is_own => {
                    implies.extend(linked(field, true));
                    dropped.extend(linked(field, false));
                }
                "implied_by_ids" if is_own => implied_by.extend(linked(field, true)),
                // The record of another group links this one to itself.
                "implied_by_ids" => {
                    let is_named = |is_added| linked(field, is_added).contains(&group.xmlid());
                    implies.extend(step.xmlid().filter(|_| is_named(true)));
                    dropped.extend(step.xmlid().filter(|_| is_named(false)));
                }
                _ => {}
            }
        }
    }
    let parts = [
        ("implies", implies),
        ("no longer implies", dropped),
        ("implied by", implied_by),
    ];
    let parts = parts.map(|(title, mut groups)| {
        let mut seen = BTreeSet::new();
        groups.retain(|group| seen.insert(*group));
        listed(title, &groups)
    });
    parts.concat()
}

/// The records that the field links or unlinks.
fn linked(field: RecordField<'_>, is_added: bool) -> Vec<&str> {
    let RecordValue::Commands(commands) = field.value() else {
        return Vec::new();
    };
    let ids = commands.iter().flat_map(|command| match command {
        LinkCommand::Link(id) if is_added => std::slice::from_ref(id),
        LinkCommand::Set(ids) if is_added => ids,
        LinkCommand::Unlink(id) if !is_added => std::slice::from_ref(id),
        _ => &[],
    });
    ids.map(|id| &**id).collect()
}

fn describe(seen: &Perspective<'_>, group: &GroupRef<'_>) -> String {
    let xmlid = group.xmlid();
    let mut text = format!("{xmlid}  {}, {}\n", quoted_name(group), seen.title());
    if let Some(privilege) = group.privilege() {
        let _ = writeln!(text, "privilege: {}", privilege.xmlid());
    }
    if let Some(category) = group.category() {
        let _ = writeln!(text, "category: {}", category.xmlid());
    }
    let disjoint: Vec<_> = group.disjoint().iter().map(GroupRef::xmlid).collect();
    if !disjoint.is_empty() {
        let _ = writeln!(text, "excludes {}", disjoint.join(", "));
    }
    if xmlid == "base.group_no_one" {
        text += "fields: only in developer mode; access and rules: always\n";
    }
    let implied = links(
        seen,
        &group.implied(),
        &group.all_implied(),
        GroupRef::implied_by,
    );
    text += &part("implies:", &implied);
    let implied_by = links(
        seen,
        &group.implied_by(),
        &group.all_implied_by(),
        GroupRef::implied,
    );
    text += &part("implied by:", &implied_by);
    text += &switches(seen, group);
    let records = group.access();
    let grants = own_records(seen, &records, AccessRole::Grant);
    text += &part("grants of its own, the implied groups add theirs:", &grants);
    let rules = own_records(seen, &records, AccessRole::GroupRule);
    text += &part("rules of its own:", &rules);
    let fields = group.fields().into_iter().map(|field| {
        let field = field.field();
        format!("{}.{}", field.model().name(), field_line(seen, &field))
    });
    text += &part("fields:", &fields.collect::<Vec<_>>());
    text += &uses(seen, group);
    let places = group.definitions().into_iter().map(|step| {
        let module = step.module().name();
        format!("{module}  {}", seen.lines(&step.extent()))
    });
    text += &part("defined in:", &places.collect::<Vec<_>>());
    let gaps = group.gaps();
    text + &decided_in_code(seen, &gaps) + &not_certain(seen, &gaps)
}

/// Direct links with their places, then the others with the groups that they go through, which
/// `neighbours` gives.
fn links<'v>(
    seen: &Perspective<'_>,
    direct: &[GroupLink<'v>],
    all: &[GroupRef<'v>],
    neighbours: impl Fn(&GroupRef<'v>) -> Vec<GroupLink<'v>>,
) -> Vec<String> {
    let title = |group: &GroupRef<'_>| format!("{}  {}", group.xmlid(), quoted_name(group));
    let mut lines: Vec<_> = direct
        .iter()
        .map(|link| {
            let place = link.definition().map_or_else(
                || "given by Odoo, depends on installed modules".to_owned(),
                |step| format!("{}  {}", step.module().name(), seen.lines(&step.extent())),
            );
            format!("{}  {place}", title(&link.group()))
        })
        .collect();
    let is_among = |group: &GroupRef<'_>| all.iter().any(|other| other.xmlid() == group.xmlid());
    for group in all {
        if direct
            .iter()
            .any(|link| link.group().xmlid() == group.xmlid())
        {
            continue;
        }
        let near = neighbours(group);
        let between = near.iter().map(GroupLink::group).filter(is_among);
        let through: Vec<_> = between.map(|group| group.xmlid()).collect();
        lines.push(format!("{}  via {}", title(group), through.join(", ")));
    }
    lines
}

fn switches(seen: &Perspective<'_>, group: &GroupRef<'_>) -> String {
    let (mut settings, mut code) = (Vec::new(), Vec::new());
    for switch in group.switches() {
        match switch {
            GroupSwitch::Setting { field, groups } => {
                let definition = field.definitions().next();
                let place = definition.map_or_else(String::new, |step| lines_of(seen, &step));
                let (model, name) = (field.model().name(), field.name());
                let groups = groups.join(", ");
                settings.push(format!("{model}.{name}  gives it to {groups}  {place}"));
            }
            GroupSwitch::Code {
                function,
                groups,
                extent,
            } => {
                let others = if groups.is_empty() {
                    String::new()
                } else {
                    format!("  together with {}", groups.join(", "))
                };
                code.push(format!("{function}{others}  {}", seen.lines(&extent)));
            }
            _ => {}
        }
    }
    part("switched on by a setting:", &settings) + &part("switched by code:", &code)
}

/// Records that have the group, each with its places. A later file may take the group away.
#[derive(Default)]
struct Holders(Vec<(String, String)>);

impl Holders {
    fn add(&mut self, holder: &str, place: &str) {
        let line = (holder.to_owned(), format!("{holder}  {place}"));
        // Several names may be on one line.
        if !self.0.contains(&line) {
            self.0.push(line);
        }
    }

    fn remove(&mut self, holder: &str) {
        self.0.retain(|(known, _)| known != holder);
    }

    fn change(&mut self, command: &LinkCommand, place: &str) {
        match command {
            LinkCommand::Link(id) => self.add(id, place),
            LinkCommand::Unlink(id) => self.remove(id),
            LinkCommand::Clear => self.0.clear(),
            LinkCommand::Set(ids) => {
                self.0.clear();
                for id in ids {
                    self.add(id, place);
                }
            }
        }
    }

    fn part(self, title: &str) -> String {
        let lines: Vec<_> = self.0.into_iter().map(|(_, line)| line).collect();
        part(title, &lines)
    }
}

/// What else names the group: records, parts of views and code.
fn uses(seen: &Perspective<'_>, group: &GroupRef<'_>) -> String {
    let mut users = given_users(seen, group);
    let [mut actions, mut menus, mut others]: [Holders; 3] = Default::default();
    let mut views: Vec<(&str, Vec<&GroupUse>)> = Vec::new();
    let mut code = Vec::new();
    let found = group.uses();
    for one in &found {
        let place = seen.lines(one.extent());
        let owner = one.owner().unwrap_or("a record without an id");
        let is_link = matches!(one.used_by(), "groups_id" | "group_ids");
        let note = |holders: &mut Holders, holder: &str| {
            if one.is_removed() {
                holders.remove(holder);
            } else {
                holders.add(holder, &place);
            }
        };
        match (one.kind(), one.model()) {
            (GroupUseKind::Code | GroupUseKind::Script, _) => {
                let function = one
                    .owner()
                    .map_or_else(String::new, |name| format!("{name}  "));
                code.push(format!("{}  {function}{place}", one.used_by()));
            }
            (_, Some("ir.ui.view")) => match views.iter_mut().find(|(view, _)| *view == owner) {
                Some((_, places)) => places.push(one),
                None => views.push((owner, vec![one])),
            },
            (_, Some("ir.ui.menu")) => note(&mut menus, owner),
            (_, Some("ir.actions.server")) if is_link => note(&mut actions, owner),
            (_, Some("res.users")) => note(&mut users, owner),
            (_, model) => {
                let model = model.unwrap_or_default();
                note(&mut others, &format!("{model}  {owner}  {}", one.used_by()));
            }
        }
    }
    let views: Vec<_> = views
        .into_iter()
        .map(|(owner, places)| format!("{owner}  {}", places_of(seen, &places)))
        .collect();
    code.dedup();
    let mut text = users.part("users of files of data who have it:");
    text += &actions.part("server actions that only their groups may run:");
    text += &menus.part("menus that name it:");
    text += &part("views and templates that name it:", &views);
    text += &others.part("other records that name it:");
    text + &part("named in code:", &code)
}

/// The file with the lines and elements of all places in it: `views/order.xml:12 field name, 40 hides page`.
fn places_of(seen: &Perspective<'_>, uses: &[&GroupUse]) -> String {
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for one in uses {
        let extent = one.extent();
        let places = files.entry(seen.path(extent.path())).or_default();
        let change = match (one.is_removed(), one.is_excluded()) {
            (true, _) => " takes it from",
            (false, true) => " hides",
            (false, false) => "",
        };
        let element = one
            .element()
            .map_or_else(String::new, |name| format!(" {name}"));
        let place = format!("{}{change}{element}", extent.start_line());
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let files = files.into_iter();
    let files = files.map(|(path, places)| format!("{path}:{}", places.join(", ")));
    files.collect::<Vec<_>>().join("  ")
}

/// Users that the records of the group itself put into it.
fn given_users(seen: &Perspective<'_>, group: &GroupRef<'_>) -> Holders {
    let mut found = Holders::default();
    for step in group.definitions().iter().rev() {
        for field in step.fields() {
            let (true, RecordValue::Commands(commands)) =
                (matches!(field.name(), "users" | "user_ids"), field.value())
            else {
                continue;
            };
            let place = seen.lines(&step.extent());
            for command in commands {
                found.change(command, &place);
            }
        }
    }
    found
}

/// Records that name the group: by model, then by the first operation.
fn own_records(seen: &Perspective<'_>, records: &[AccessRef<'_>], role: AccessRole) -> Vec<String> {
    let mut records: Vec<_> = records
        .iter()
        .filter(|record| record.role() == role)
        .collect();
    records.sort_by_key(|record| {
        let first = record.operations().first().copied();
        (record.model().map(str::to_owned), first.is_none(), first)
    });
    let columns = Columns {
        has_model: true,
        has_groups: false,
    };
    let lines = records.iter();
    lines
        .map(|record| record_line(seen, record, columns))
        .collect()
}
