// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct find`: models, fields, methods and groups by a part of the name.

use std::fmt::Write as _;

use om_struct::{MemberContent, MemberRef};

use crate::access::lines::{group_place, quoted_name};
use crate::arguments::Request;
use crate::listing::{field_line, is_from, is_of, lines_of, method_line, written_for};
use crate::perspective::Perspective;

pub(crate) fn answer(seen: &Perspective<'_>, request: &Request) -> String {
    let asked = request.names.first().map_or("", String::as_str);
    let part = asked.to_lowercase();
    let from = request.from.as_deref();
    let matches = |name: &str| name.to_lowercase().contains(&part);
    let (mut models, mut fields, mut methods, mut attributes) = (vec![], vec![], vec![], vec![]);
    for model in seen.view.models() {
        let name = model.name();
        let mut own = model.linearization().filter(|class| is_of(class, name));
        if matches(name)
            && let Some(class) = own.find(|class| from.is_none_or(|from| is_from(class, from)))
        {
            models.push(format!("{name}  model  {}", seen.lines(&class.extent())));
        }
        for member in written_for(seen, &model, from) {
            if !matches(member) {
                continue;
            }
            match model.member(member).found() {
                Some(MemberRef::Field(field)) => {
                    fields.push(format!("{name}.{}", field_line(seen, &field, from)));
                }
                Some(MemberRef::Method(method)) => {
                    methods.push(format!("{name}.{}", method_line(seen, &method, from)));
                }
                Some(MemberRef::Attribute(attribute)) => {
                    let mut steps = attribute.definitions();
                    let step = steps.find(|step| {
                        from.is_none_or(|from| is_from(&step.owner(), from))
                            && matches!(step.content(), MemberContent::Attribute)
                    });
                    let place = step.map_or_else(String::new, |step| lines_of(seen, &step));
                    attributes.push(format!("{name}.{member}  attribute  {place}"));
                }
                None => {}
            }
        }
    }
    let mut groups = Vec::new();
    for group in seen.view.groups() {
        let (xmlid, name) = (group.xmlid(), quoted_name(&group));
        if (matches(xmlid) || matches(&group.full_name()))
            && let Some(place) = group_place(seen, &group, from)
        {
            groups.push(format!("{xmlid}  group  {name}  {place}"));
        }
    }
    let found = [models, fields, methods, attributes, groups].concat();
    if found.is_empty() {
        return format!("nothing has {asked} in its name, {}\n", seen.title());
    }
    let mut text = String::new();
    for line in found {
        let _ = writeln!(text, "{line}");
    }
    text
}
