// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in files of data.

use std::sync::Arc;

use roxmltree::{Document, Node, ParsingOptions};

use super::text::{arguments_of, asked, names_outside_calls};
use super::{GroupName, GroupUseKind, QUESTIONS, STRING, ViewPart};
use crate::record::{LinkCommand, RecordValue};
use crate::syntax::data::{field_value, full_id, is_access_model, span};
use crate::text::{LineIndex, Name};

/// Fields of records that link to groups.
const LINK_FIELDS: [&str; 3] = ["groups", "groups_id", "group_ids"];
/// Elements that stand for records.
const RECORDS: [(&str, &str); 3] = [
    ("record", ""),
    ("menuitem", "ir.ui.menu"),
    ("template", "ir.ui.view"),
];

/// Whether the element stands for a record.
pub(super) fn is_record(node: Node<'_, '_>) -> bool {
    let tag = node.tag_name().name();
    RECORDS.iter().any(|(record, _)| *record == tag)
}

/// Names of groups in a file of data.
pub(crate) fn parse_views(text: &str, module: &str) -> Vec<GroupName> {
    if !text.contains("group") {
        return Vec::new();
    }
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let Ok(document) = Document::parse_with_options(text, options) else {
        return Vec::new();
    };
    let mut reader = Views {
        module,
        lines: LineIndex::new(text),
        found: Vec::new(),
    };
    for node in document.descendants().filter(Node::is_element) {
        reader.element(node);
    }
    reader.found
}

struct Views<'m> {
    module: &'m str,
    lines: LineIndex,
    found: Vec<GroupName>,
}

/// The record around an element.
struct Owner {
    model: Name,
    xmlid: Option<Name>,
    /// What the names of groups in the element belong to.
    kind: GroupUseKind,
}

/// What a list of groups does with those that an heir of the view already has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Names,
    Removes,
}

/// A name of a group in an element.
struct Mention<'u> {
    group: Name,
    used_by: &'u str,
    is_excluded: bool,
    is_removed: bool,
    is_certain: bool,
    part: Option<Arc<ViewPart>>,
}

impl<'u> Mention<'u> {
    fn of(group: Name, used_by: &'u str) -> Self {
        Self {
            group,
            used_by,
            is_excluded: false,
            is_removed: false,
            is_certain: false,
            part: None,
        }
    }
}

impl Views<'_> {
    fn element(&mut self, node: Node<'_, '_>) {
        let Some(owner) = self.owner(node) else {
            return;
        };
        if is_access_model(&owner.model) {
            return;
        }
        let is_field = node.has_tag_name("field")
            && node
                .parent()
                .is_some_and(|parent| parent.has_tag_name("record"));
        if is_field {
            self.field(&owner, node);
            return;
        }
        for attribute in node.attributes() {
            let (name, value) = (attribute.name(), attribute.value());
            if name == "groups" {
                self.list(&owner, node, value, Change::Names);
            } else {
                self.questions(&owner, node, value);
            }
        }
        // An heir of a view changes the attribute of another view.
        if node.has_tag_name("attribute") && node.attribute("name") == Some("groups") {
            let changes = [
                (node.attribute("add"), Change::Names),
                (node.attribute("remove"), Change::Removes),
                (node.text(), Change::Names),
            ];
            for (list, change) in changes {
                self.list(&owner, node, list.unwrap_or_default(), change);
            }
        }
    }

    fn owner(&self, node: Node<'_, '_>) -> Option<Owner> {
        node.ancestors().find_map(|holder| {
            let tag = holder.tag_name().name();
            let (_, model) = RECORDS.iter().find(|(name, _)| *name == tag)?;
            // An attribute of a view may be called `record` too, but it has no model.
            let model = if model.is_empty() {
                holder.attribute("model")?
            } else {
                model
            };
            Some(Owner {
                model: model.into(),
                xmlid: holder.attribute("id").map(|id| full_id(self.module, id)),
                kind: if holder == node
                    || holder.has_tag_name("record") && node.parent() == Some(holder)
                {
                    GroupUseKind::Record
                } else {
                    GroupUseKind::ViewPart
                },
            })
        })
    }

    /// A field of a record: links to groups and questions in code.
    fn field(&mut self, owner: &Owner, node: Node<'_, '_>) {
        let name = node.attribute("name").unwrap_or_default();
        let is_certain = LINK_FIELDS.contains(&name);
        let written = node.attribute("eval").unwrap_or_default();
        let unlinked = if is_certain {
            self.unlinked(name, written)
        } else {
            Vec::new()
        };
        let links = node.attribute("ref").into_iter();
        for id in links.chain(arguments_of(written, "ref")) {
            let group = full_id(self.module, id.trim());
            let mention = Mention {
                is_removed: unlinked.contains(&group),
                is_certain,
                ..Mention::of(group, name)
            };
            self.add(owner, node, mention);
        }
        self.questions(owner, node, node.text().unwrap_or_default());
    }

    /// The groups that the commands of `eval` take away from the record.
    fn unlinked(&self, field: &str, written: &str) -> Vec<Name> {
        let Ok(RecordValue::Commands(commands)) = field_value(field, written, self.module) else {
            return Vec::new();
        };
        let mut found: Vec<Name> = Vec::new();
        for command in commands {
            match command {
                LinkCommand::Unlink(id) => found.push(id),
                LinkCommand::Link(id) => found.retain(|unlinked| *unlinked != id),
                LinkCommand::Set(ids) => found.retain(|unlinked| !ids.contains(unlinked)),
                LinkCommand::Clear => {}
            }
        }
        found
    }

    /// `base.group_user,!base.group_portal`.
    fn list(&mut self, owner: &Owner, node: Node<'_, '_>, list: &str, change: Change) {
        let part = (owner.kind == GroupUseKind::ViewPart).then(|| Arc::new(ViewPart::of(node)));
        for written in list.split(',').map(str::trim) {
            let name = written.trim_start_matches(['!', '-']);
            if name.is_empty() || name == "." || name.contains(['%', '(']) {
                continue;
            }
            // Only a menu takes ids of its own module.
            let group = match owner.kind {
                GroupUseKind::ViewPart => name.into(),
                _ => full_id(self.module, name),
            };
            let mention = Mention {
                is_excluded: written.starts_with('!'),
                is_removed: change == Change::Removes || written.starts_with('-'),
                is_certain: true,
                part: part.clone(),
                ..Mention::of(group, "groups")
            };
            self.add(owner, node, mention);
        }
    }

    fn questions(&mut self, owner: &Owner, node: Node<'_, '_>, text: &str) {
        for method in QUESTIONS {
            for asked in arguments_of(text, method).flat_map(asked) {
                let mention = Mention {
                    is_excluded: asked.is_excluded,
                    is_certain: true,
                    ..Mention::of(asked.group, method)
                };
                self.add(owner, node, mention);
            }
        }
        for group in names_outside_calls(text) {
            self.add(owner, node, Mention::of(group.into(), STRING));
        }
        // `%(base.group_user)d` in a domain or a context stands for the number of the group.
        let numbers = text.split("%(").skip(1);
        for (id, _) in numbers.filter_map(|rest| rest.split_once(")d")) {
            if id.contains("group") {
                let group = full_id(self.module, id.trim());
                self.add(owner, node, Mention::of(group, STRING));
            }
        }
    }

    fn add(&mut self, owner: &Owner, node: Node<'_, '_>, mention: Mention<'_>) {
        let whole = span(&node.range());
        self.found.push(GroupName {
            group: mention.group,
            kind: owner.kind,
            model: Some(owner.model.clone()),
            owner: owner.xmlid.clone(),
            used_by: mention.used_by.into(),
            is_excluded: mention.is_excluded,
            is_removed: mention.is_removed,
            part: mention.part,
            is_certain: mention.is_certain,
            place: self.lines.place(whole, whole),
        });
    }
}
