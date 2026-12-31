// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records of all visible modules merged in the order of loading, as Odoo writes them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::merged::{Link, Merged, Written};
use super::scope::{ScopedGap, Words};
use crate::gap::Gap;
use crate::record::{LinkCommand, RecordAction, RecordValue};
use crate::snapshot::{RecordPlace, SnapshotData};
use crate::syntax::{DataCall, RecordFacts, WhenAbsent, WrittenField};
use crate::text::{Name, first_part};

const GROUP: &str = "res.groups";
const RULE: &str = "ir.rule";
const CATEGORY: &str = "ir.module.category";
/// The group that `base_data.sql` creates before any file of data.
const FIRST_GROUP: (&str, &str) = ("base.group_user", "Employee");

/// Something a file of data does with a call that is not followed.
#[derive(Debug)]
pub(super) struct Call {
    pub(super) gap: Gap,
    pub(super) words: Words,
}

#[derive(Debug, Default)]
pub(super) struct Merger {
    pub(super) records: Vec<Merged>,
    by_id: FxHashMap<Name, usize>,
    pub(super) calls: Vec<Call>,
    pub(super) gaps: Vec<ScopedGap>,
    /// Links from groups and rules that the named records get when those exist.
    late: Vec<LateLink>,
}

/// `implied_by_ids` or `rule_groups` of a record that names one that is not created yet.
#[derive(Debug)]
struct LateLink {
    from: Name,
    to: Name,
    source: Source,
}

/// A record in its file.
#[derive(Clone, Debug)]
struct Source {
    place: RecordPlace,
    path: Arc<Path>,
    line: u32,
}

impl Merger {
    /// Merges the records of modules, which are given in the order of loading.
    pub(super) fn read(data: &SnapshotData, modules: &[Name]) -> Self {
        let mut merger = Self::default();
        merger.add_given(data);
        let is_visible = |module: &str| modules.iter().any(|name| &**name == module);
        for module in modules {
            for (file, facts) in data.records().of_module(module).iter().enumerate() {
                if let Some(breakage) = &facts.facts.breakage {
                    let gap = Gap::UnreadableFile {
                        path: facts.path.to_path_buf(),
                        line: breakage.line,
                        message: breakage.message.clone(),
                    };
                    merger.note_file(gap, breakage.mentioned.as_ref(), module);
                }
                for call in &facts.facts.calls {
                    merger.note_call(call, &facts.path, module);
                }
                for (record, written) in facts.facts.records.iter().enumerate() {
                    let source = Source {
                        place: RecordPlace {
                            module: module.clone(),
                            file,
                            record,
                        },
                        path: Arc::clone(&facts.path),
                        line: written.place.first_line,
                    };
                    merger.add(written, &source, &is_visible);
                }
            }
        }
        merger.add_late_links();
        merger
    }

    pub(super) fn get(&self, xmlid: &str) -> Option<&Merged> {
        self.records.get(*self.by_id.get(xmlid)?)
    }

    pub(super) fn is_group(&self, xmlid: &str) -> bool {
        self.get(xmlid)
            .is_some_and(|record| &*record.model == GROUP)
    }

    /// What exists before the first file of data: the group of employees and the categories that
    /// manifests of all modules name.
    fn add_given(&mut self, data: &SnapshotData) {
        let (xmlid, name) = FIRST_GROUP;
        self.create(GROUP, xmlid, name);
        for module in data.layout.modules.values() {
            let category = module
                .manifest
                .category
                .as_deref()
                .unwrap_or("Uncategorized");
            let mut xmlid = String::from("base.module_category");
            for part in category.split('/') {
                xmlid.push('_');
                xmlid.push_str(&part.to_lowercase().replace('&', "and").replace(' ', "_"));
                if !self.by_id.contains_key(&*xmlid) {
                    self.create(CATEGORY, &xmlid, part);
                }
            }
        }
    }

    fn create(&mut self, model: &str, xmlid: &str, name: &str) {
        let field = WrittenField {
            name: "name".into(),
            value: RecordValue::Text(name.into()),
            domain: None,
            line: 0,
            problem: None,
        };
        let written = Written {
            field,
            path: Path::new("").into(),
            line: 0,
        };
        self.push(Merged {
            model: model.into(),
            xmlid: Some(xmlid.into()),
            fields: BTreeMap::from([("name".into(), written)]),
            ..Merged::default()
        });
    }

    fn push(&mut self, record: Merged) -> usize {
        let position = self.records.len();
        if let Some(xmlid) = &record.xmlid {
            self.by_id.insert(xmlid.clone(), position);
        }
        self.records.push(record);
        position
    }

    fn note_file(&mut self, gap: Gap, mentioned: Option<&BTreeSet<Name>>, module: &Name) {
        match mentioned {
            Some(words) => self.calls.push(Call {
                gap,
                words: Words::of_text(words.clone(), module),
            }),
            None => self.gaps.push(ScopedGap::everywhere(gap)),
        }
    }

    fn note_call(&mut self, call: &DataCall, path: &Path, module: &Name) {
        let gap = Gap::RecordsChangedByCode {
            path: path.to_path_buf(),
            line: call.line,
        };
        self.calls.push(Call {
            gap,
            words: Words::of_call(call.mentioned.clone(), module),
        });
    }

    fn add(&mut self, written: &RecordFacts, source: &Source, is_visible: &impl Fn(&str) -> bool) {
        let known = written
            .xmlid
            .as_ref()
            .and_then(|xmlid| self.by_id.get(xmlid))
            .copied();
        let position = match (known, &written.xmlid) {
            (Some(position), _) => position,
            (None, Some(xmlid)) if !creates(written, xmlid, source, is_visible) => {
                if written.when_absent == WhenAbsent::Skip && is_visible(first_part(xmlid)) {
                    return;
                }
                let gap = Gap::ChangeOfMissingRecord {
                    module: source.place.module.clone(),
                    missing: xmlid.clone(),
                    path: source.path.to_path_buf(),
                    line: source.line,
                };
                self.gaps.push(ScopedGap::record(xmlid.clone(), gap));
                return;
            }
            (None, xmlid) => self.push(Merged {
                model: written.model.clone(),
                xmlid: xmlid.clone(),
                ..Merged::default()
            }),
        };
        if let Some(record) = self.records.get_mut(position) {
            record.places.push(source.place.clone());
        }
        for field in &written.fields {
            self.write(position, field, source);
        }
    }

    fn write(&mut self, position: usize, field: &WrittenField, source: &Source) {
        let Some(record) = self.records.get_mut(position) else {
            return;
        };
        let is_group = &*record.model == GROUP;
        let inverse = is_group && matches!(&*field.name, "implied_by_ids" | "rule_groups");
        let own = match &*field.name {
            "implied_ids" => is_group,
            "groups" => &*record.model == RULE,
            _ => false,
        };
        match &field.value {
            RecordValue::Commands(commands) if own => {
                if commands.iter().any(replaces) {
                    record.fields.remove(&field.name);
                }
                for command in commands {
                    change(&mut record.links, command, &source.place);
                }
            }
            RecordValue::Commands(commands) if inverse => {
                if commands.iter().any(replaces) {
                    record.fields.remove(&field.name);
                }
                let model = if &*field.name == "rule_groups" {
                    RULE
                } else {
                    GROUP
                };
                if let Some(xmlid) = record.xmlid.clone() {
                    for command in commands {
                        self.change_inverse(&xmlid, model, command, source);
                    }
                }
            }
            RecordValue::Value(value) if (own || inverse) && value.is_literal() => {}
            _ => {
                let written = Written {
                    field: field.clone(),
                    path: Arc::clone(&source.path),
                    line: source.line,
                };
                record.fields.insert(field.name.clone(), written);
            }
        }
    }

    /// Changes the links of other records of `model` to the group `xmlid`.
    fn change_inverse(
        &mut self,
        xmlid: &Name,
        model: &str,
        command: &LinkCommand,
        source: &Source,
    ) {
        let (named, is_kept): (&[Name], bool) = match command {
            LinkCommand::Link(id) => (std::slice::from_ref(id), true),
            LinkCommand::Unlink(id) => {
                self.unlink(id, xmlid, source);
                return;
            }
            LinkCommand::Clear => (&[], false),
            LinkCommand::Set(ids) => (ids, false),
        };
        if !is_kept {
            for record in &mut self.records {
                let is_dropped = &*record.model == model
                    && record.xmlid.as_ref().is_none_or(|id| !named.contains(id))
                    && record.links.iter().any(|link| link.group == *xmlid);
                if is_dropped {
                    record.links.retain(|link| link.group != *xmlid);
                    record.places.push(source.place.clone());
                }
            }
        }
        for id in named {
            if !self.link(id, xmlid, source) {
                self.late.push(LateLink {
                    from: id.clone(),
                    to: xmlid.clone(),
                    source: source.clone(),
                });
            }
        }
    }

    fn link(&mut self, from: &str, to: &Name, source: &Source) -> bool {
        let position = self.by_id.get(from).copied();
        let Some(record) = position.and_then(|position| self.records.get_mut(position)) else {
            return false;
        };
        change(
            &mut record.links,
            &LinkCommand::Link(to.clone()),
            &source.place,
        );
        record.places.push(source.place.clone());
        true
    }

    fn unlink(&mut self, from: &str, to: &Name, source: &Source) {
        let position = self.by_id.get(from).copied();
        if let Some(record) = position.and_then(|position| self.records.get_mut(position)) {
            record.links.retain(|link| link.group != *to);
            record.places.push(source.place.clone());
        }
    }

    fn add_late_links(&mut self) {
        for LateLink { from, to, source } in std::mem::take(&mut self.late) {
            if !self.link(&from, &to, &source) {
                let gap = Gap::MissingRecord {
                    record: to.clone(),
                    missing: from,
                    path: source.path.to_path_buf(),
                    line: source.line,
                };
                self.gaps.push(ScopedGap::record(to, gap));
            }
        }
    }
}

/// Whether Odoo creates a record that does not exist yet.
fn creates(
    written: &RecordFacts,
    xmlid: &str,
    source: &Source,
    is_visible: &impl Fn(&str) -> bool,
) -> bool {
    let is_own = first_part(xmlid) == &*source.place.module;
    let is_foreign = written.when_absent == WhenAbsent::Create && is_visible(first_part(xmlid));
    written.action == RecordAction::Record && (is_own || is_foreign)
}

/// Whether nothing is left of the links before the command.
fn replaces(command: &LinkCommand) -> bool {
    matches!(command, LinkCommand::Clear | LinkCommand::Set(_))
}

fn change(links: &mut Vec<Link>, command: &LinkCommand, place: &RecordPlace) {
    let added = match command {
        LinkCommand::Link(id) => std::slice::from_ref(id),
        LinkCommand::Unlink(id) => {
            links.retain(|link| link.group != *id);
            return;
        }
        LinkCommand::Clear => &[],
        LinkCommand::Set(ids) => ids,
    };
    if !matches!(command, LinkCommand::Link(_)) {
        links.retain(|link| added.contains(&link.group));
    }
    for id in added {
        match links.iter_mut().find(|link| link.group == *id) {
            Some(link) => link.place = Some(place.clone()),
            None => links.push(Link {
                group: id.clone(),
                place: Some(place.clone()),
            }),
        }
    }
}
