// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups, access records and what they allow.

mod code;
mod decisions;
mod fields;
mod groups;
mod records;
mod reload;
mod uses;

use om_struct::{Decision, GroupRef, ModelRef, Operation, Outcome, RecordFilter, View};

use crate::sources::{Sources, model};

/// The view of `shop` with its files, which are read only when something asks for them.
pub(super) struct Shop {
    _sources: Sources,
    view: View,
}

impl std::ops::Deref for Shop {
    type Target = View;

    fn deref(&self) -> &View {
        &self.view
    }
}

impl Sources {
    fn opened(self) -> Shop {
        Shop {
            view: self.view("shop"),
            _sources: self,
        }
    }
}

const GROUPS: &str = r#"<odoo>
    <record id="group_portal" model="res.groups"><field name="name">Portal</field></record>
    <record id="group_public" model="res.groups"><field name="name">Public</field></record>
    <record id="group_no_one" model="res.groups"><field name="name">Technical</field></record>
    <record id="group_user" model="res.groups">
        <field name="name">User</field>
        <field name="implied_ids" eval="[(4, ref('group_no_one'))]"/>
    </record>
</odoo>"#;

/// Odoo with the usual groups of `base`.
pub(super) fn odoo(version: &str) -> Sources {
    Sources::new(version)
        .file(
            "odoo/odoo/addons/base/__manifest__.py",
            "{'name': 'Base', 'data': ['security/groups.xml']}",
        )
        .file("odoo/odoo/addons/base/security/groups.xml", GROUPS)
}

/// The module `shop` with the models `thing` and `part` and with files of data.
pub(super) fn shop(version: &str, data: &[(&str, &str)]) -> Sources {
    const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

    name = fields.Char()

class Part(models.Model):
    _name = 'shop.part'
    _inherits = {'shop.thing': 'thing_id'}

    thing_id = fields.Many2one('shop.thing')
";
    with_data(
        odoo(version).module("shop", &["base"], MODELS),
        "shop",
        data,
    )
}

/// Adds files of data to a module that depends on `base`.
pub(super) fn with_data(sources: Sources, module: &str, data: &[(&str, &str)]) -> Sources {
    let names: Vec<_> = data.iter().map(|(name, _)| name).collect();
    let manifest = format!("{{'depends': ['base'], 'data': {names:?}}}");
    data.iter().fold(
        sources.manifest(module, &manifest),
        |sources, (name, text)| sources.file(&format!("addons/{module}/{name}"), text),
    )
}

pub(super) fn group<'v>(view: &'v View, xmlid: &str) -> GroupRef<'v> {
    let found = view.group(xmlid).found();
    found.unwrap_or_else(|| panic!("no group {xmlid}"))
}

pub(super) fn ids(groups: &[GroupRef<'_>]) -> Vec<String> {
    groups.iter().map(|group| group.xmlid().into()).collect()
}

pub(super) fn gaps<'g>(gaps: impl IntoIterator<Item = &'g om_struct::Gap>) -> Vec<&'static str> {
    gaps.into_iter().map(om_struct::Gap::kind).collect()
}

pub(super) fn decide<'v>(
    view: &'v View,
    name: &str,
    operation: Operation,
    groups: &[&str],
) -> Decision<'v> {
    let model: ModelRef<'v> = model(view, name);
    model.decision(operation, groups).unwrap()
}

/// `domains` of a filter: `a & (b | c)`, a parent as `field>filter`.
pub(super) fn shown(view: &View, outcome: &Outcome) -> String {
    match outcome {
        Outcome::Allowed(filter) => filter_text(view, filter),
        other => format!("{other:?}"),
    }
}

pub(super) fn filter_text(view: &View, filter: &RecordFilter) -> String {
    let joined = |parts: &[RecordFilter], sign: &str| {
        let parts: Vec<_> = parts.iter().map(|part| filter_text(view, part)).collect();
        format!("({})", parts.join(sign))
    };
    match filter {
        RecordFilter::Domain(record) => {
            let xmlid = record.get(view).unwrap().xmlid().unwrap();
            xmlid.split('.').next_back().unwrap().into()
        }
        RecordFilter::And(parts) => joined(parts, " & "),
        RecordFilter::Or(parts) => joined(parts, " | "),
        RecordFilter::Parent { field, filter, .. } => {
            format!("{field}>{}", filter_text(view, filter))
        }
        other => format!("{other:?}"),
    }
}
