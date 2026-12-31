// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a part of a view with the attribute `groups` covers.

use roxmltree::Node;

use super::views::is_record;
use crate::text::Name;

/// A part of a view that only some groups see.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ViewPart {
    /// The element with its name: `field partner_id`, `button action_confirm`, `page`.
    pub(crate) element: Name,
    /// The model of the view; an heir of a template has none.
    pub(crate) model: Option<Name>,
    /// The fields in this part, each after the fields whose own views it is in.
    pub(crate) fields: Vec<Vec<Name>>,
}

impl ViewPart {
    /// What the attribute `groups` of an element or an `<attribute>` for it covers.
    pub(super) fn of(node: Node<'_, '_>) -> Self {
        let holder = if node.has_tag_name("attribute") {
            node.parent().unwrap_or(node)
        } else {
            node
        };
        let label = |tag: &str, name: Option<&str>| match name {
            Some(name) => format!("{tag} {name}").into(),
            None => tag.into(),
        };
        let mut fields = Vec::new();
        let element = if holder.has_tag_name("xpath") {
            let path = holder.attribute("expr").unwrap_or_default();
            let step = path.rsplit('/').next().unwrap_or_default();
            let tag = step.split('[').next().unwrap_or_default();
            let name = fields_of(step).pop();
            if name.is_some() {
                let outer = outer_fields(holder).into_iter();
                fields.push(outer.chain(fields_of(path)).collect());
            }
            label(tag, name.as_deref())
        } else {
            let own =
                |node: Node<'_, '_>| node.has_tag_name("field").then(|| path_to(node)).flatten();
            if holder.has_tag_name("field") {
                fields.extend(own(holder));
            } else {
                fields.extend(holder.descendants().filter_map(own));
            }
            label(holder.tag_name().name(), holder.attribute("name"))
        };
        let record = node
            .ancestors()
            .find(|holder| holder.has_tag_name("record"));
        let model = record.and_then(|record| {
            let mut written = record
                .children()
                .filter(|child| child.has_tag_name("field"));
            let model = written.find(|field| field.attribute("name") == Some("model"))?;
            model.text().map(|model| model.trim().into())
        });
        Self {
            element,
            model,
            fields,
        }
    }
}

/// The name of a field in a view after the fields whose own views it is in.
fn path_to(field: Node<'_, '_>) -> Option<Vec<Name>> {
    let mut path = outer_fields(field);
    path.push(field.attribute("name")?.into());
    Some(path)
}

fn outer_fields(node: Node<'_, '_>) -> Vec<Name> {
    let around = node.ancestors().skip(1);
    let around = around.take_while(|holder| !holder.parent().is_some_and(is_record));
    let mut outer: Vec<_> = around
        .map(|holder| {
            let mut names = if holder.has_tag_name("field") {
                holder
                    .attribute("name")
                    .map(Name::from)
                    .into_iter()
                    .collect()
            } else {
                fields_of(holder.attribute("expr").unwrap_or_default())
            };
            // Such a place is beside the field that the heir of a view names.
            let is_beside = holder
                .attribute("position")
                .is_some_and(|position| position != "inside");
            let last = holder
                .attribute("expr")
                .and_then(|path| path.rsplit('/').next());
            if is_beside && last.is_none_or(|step| step.starts_with("field")) {
                names.pop();
            }
            names
        })
        .collect();
    outer.reverse();
    outer.concat()
}

/// The names in `//field[@name='order_line']/list/field[@name='price']`.
fn fields_of(path: &str) -> Vec<Name> {
    let steps = path.split("field[@name=").skip(1);
    let names = steps.filter_map(|rest| {
        let quote = rest
            .chars()
            .next()
            .filter(|sign| matches!(sign, '\'' | '"'))?;
        rest.split(quote).nth(1)
    });
    names.map(Name::from).collect()
}
