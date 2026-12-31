// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Changes of files of data.

use super::{odoo, shop, with_data};
use crate::sources::Sources;

const THING: &str = "from odoo import models

class Thing(models.Model):
    _name = 'shop.thing'
";

fn rule(domain: &str) -> String {
    format!(
        r#"<odoo><record id="own" model="ir.rule">
    <field name="model_id" ref="model_shop_thing"/>
    <field name="domain_force">{domain}</field>
</record></odoo>"#
    )
}

fn domains(sources: &Sources) -> Vec<String> {
    let view = sources.view("shop");
    let records = view.access_records();
    records
        .map(|record| record.domain().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn an_edited_file() {
    let sources = shop("18.0", &[("rule.xml", &rule("[(1, '=', 1)]"))]);
    let mut project = sources.project();
    let first = project.snapshot();
    assert_eq!(first.view("shop").unwrap().access_records().count(), 1);
    let (before, python) = (
        project.data_fingerprint("shop").unwrap(),
        project.fingerprint("shop").unwrap(),
    );
    assert!(!first.has_changed_files());
    let sources = sources.file("addons/shop/rule.xml", &rule("[('name', '=', 'longer')]"));
    assert!(first.has_changed_files());
    assert_ne!(project.data_fingerprint("shop").unwrap(), before);
    assert_eq!(project.fingerprint("shop").unwrap(), python);
    project.refresh().unwrap();
    let view = project.snapshot().view("shop").unwrap();
    let record = view.access_records().next().unwrap();
    assert_eq!(record.domain(), Some("[('name', '=', 'longer')]"));
    drop(sources);
}

#[test]
fn files_that_appear_and_disappear() {
    let sources = shop("18.0", &[("rule.xml", &rule("[]"))]);
    std::fs::remove_file(sources.path("addons/shop/rule.xml")).unwrap();
    let project = sources.project();
    let without = project.data_fingerprint("shop").unwrap();
    let snapshot = project.snapshot();
    assert_eq!(snapshot.view("shop").unwrap().access_records().count(), 0);
    let sources = sources.file("addons/shop/rule.xml", &rule("[]"));
    assert!(snapshot.has_changed_files());
    assert_ne!(project.data_fingerprint("shop").unwrap(), without);
    assert_eq!(domains(&sources), ["[]"]);
}

#[test]
fn a_manifest_that_names_other_files() {
    let sources = shop("18.0", &[("rule.xml", &rule("[]"))]);
    let mut project = sources.project();
    let before = project.data_fingerprint("shop").unwrap();
    let sources = sources.manifest("shop", "{'depends': ['base'], 'data': []}");
    project.refresh().unwrap();
    assert_ne!(project.data_fingerprint("shop").unwrap(), before);
    let view = project.snapshot().view("shop").unwrap();
    assert_eq!(view.access_records().count(), 0);
    drop(sources);
}

#[test]
fn a_fingerprint_of_access() {
    let print = |text: &str| {
        let shop = shop("18.0", &[("rule.xml", text)]).opened();
        (shop.access_fingerprint(), shop.fingerprint())
    };
    let first = print(&rule("[]"));
    assert_eq!(print(&format!("\n\n{}", rule("[]"))), first);
    let other = print(&rule("[(1, '=', 1)]"));
    assert_ne!(other.0, first.0);
    assert_eq!(other.1, first.1);
    let deleted = |id: &str| {
        print(&format!(
            r#"<odoo><delete model="ir.rule" id="{id}"/></odoo>"#
        ))
    };
    assert_ne!(deleted("base.one").0, deleted("base.two").0);
}

#[test]
fn an_edited_hook() {
    let hook = |domain: &str| {
        format!(
            "def after(env):\n    env.ref('shop.own').write({{'domain_force': \"{domain}\"}})\n"
        )
    };
    let sources = shop("18.0", &[("rule.xml", &rule("[]"))])
        .manifest(
            "shop",
            "{'depends': ['base'], 'data': ['rule.xml'], 'post_init_hook': 'after'}",
        )
        .file("addons/shop/__init__.py", &hook("[(1, '=', 1)]"));
    let mut project = sources.project();
    let first = project.snapshot();
    let domain = |view: &om_struct::View| {
        let record = view.access_records().next().unwrap();
        record.domain().unwrap().to_owned()
    };
    let before = first.view("shop").unwrap();
    assert_eq!(domain(&before), "[(1, '=', 1)]");
    let python = project.fingerprint("shop").unwrap();
    let sources = sources.file("addons/shop/__init__.py", &hook("[('name', '=', 'x')]"));
    assert!(first.has_changed_files());
    assert_ne!(project.fingerprint("shop").unwrap(), python);
    project.refresh().unwrap();
    let after = project.snapshot().view("shop").unwrap();
    assert_eq!(domain(&after), "[('name', '=', 'x')]");
    assert_ne!(before.access_fingerprint(), after.access_fingerprint());
    drop(sources);
}

/// The files of models tell nothing about these, so the fingerprint of access has to.
#[test]
fn groups_that_code_gives() {
    const MODELS: &str = "
from .params import PARAMS

class Thing(models.Model):
    _name = 'shop.thing'

    name = fields.Char(**PARAMS)
";
    const GROUPS: &str = r#"<odoo>
        <record id="one" model="res.groups"/><record id="two" model="res.groups"/>
    </odoo>"#;
    let opened = |field: &str, switched: &str, shift: &str| {
        let sources = odoo("18.0").module("shop", &["base"], MODELS);
        with_data(sources, "shop", &[("groups.xml", GROUPS)])
            .file(
                "addons/shop/params.py",
                &format!("{shift}PARAMS = {{'groups': '{field}'}}\n"),
            )
            .file(
                "addons/shop/__init__.py",
                &format!(
                    "from . import models\n{shift}
def switch(env):
    env.ref('base.group_user').write({{'implied_ids': [(4, env.ref('{switched}').id)]}})
"
                ),
            )
            .opened()
    };
    let first = opened("shop.one", "shop.one", "");
    let same = opened("shop.one", "shop.one", "\n\n");
    assert_eq!(same.access_fingerprint(), first.access_fingerprint());
    let field = opened("shop.two", "shop.one", "");
    assert_ne!(field.access_fingerprint(), first.access_fingerprint());
    let switch = opened("shop.one", "shop.two", "");
    assert_ne!(switch.access_fingerprint(), first.access_fingerprint());
}

/// Views and scripts are read only for the names of groups in them.
#[test]
fn files_that_name_groups() {
    const VIEW: &str = r#"<odoo><menuitem id="menu" groups="base.group_user"/></odoo>"#;
    const SCRIPT: &str = "user.hasGroup('base.group_user');\n";
    let sources = shop("18.0", &[("menu.xml", VIEW)]).file("addons/shop/static/src/a.js", SCRIPT);
    let mut project = sources.project();
    let uses = |snapshot: &om_struct::Snapshot| {
        let view = snapshot.view("shop").unwrap();
        let group = view.group("base.group_user").found().unwrap();
        (
            group.uses().len(),
            snapshot.module("shop").unwrap().group_uses().len(),
        )
    };
    let mut expect_change = |path: &str, text: Option<&str>, before: usize, after: usize| {
        project.refresh().unwrap();
        let snapshot = project.snapshot();
        assert_eq!(uses(&snapshot), (before, before), "{path}");
        assert!(!snapshot.has_changed_files(), "{path}");
        let file = sources.path(path);
        match text {
            Some(text) => std::fs::write(file, text).unwrap(),
            None => std::fs::remove_file(file).unwrap(),
        }
        assert!(snapshot.has_changed_files(), "{path}");
        assert_eq!(uses(&snapshot), (before, before), "{path}");
        project.refresh().unwrap();
        assert_eq!(uses(&project.snapshot()), (after, after), "{path}");
    };
    expect_change("addons/shop/static/src/a.js", Some("nothing"), 2, 1);
    expect_change("addons/shop/static/src/b.js", Some(SCRIPT), 1, 2);
    expect_change("addons/shop/menu.xml", Some("<odoo/>"), 2, 1);
    expect_change("addons/shop/static/src/b.js", None, 1, 0);
}

/// A view keeps what it found first; a view of the next snapshot sees edits.
#[test]
fn an_edited_method() {
    let code = |refusal: &str, group: &str| {
        format!(
            "from odoo import models\nfrom odoo.exceptions import AccessError\n\n\
             class Thing(models.Model):\n    _inherit = 'shop.thing'\n\n    \
             def write(self, vals):\n        self.env.user.has_group('{group}')\n        \
             {refusal}\n"
        )
    };
    let sources = shop("18.0", &[]).file(
        "addons/shop/__init__.py",
        "from . import thing\nfrom . import more\n",
    );
    let sources = sources.file("addons/shop/thing.py", THING).file(
        "addons/shop/more.py",
        &code("return True", "base.group_user"),
    );
    let mut project = sources.project();
    let first = project.snapshot().view("shop").unwrap();
    let answers = |view: &om_struct::View| {
        let of_code = |gap: &&om_struct::Gap| matches!(gap, om_struct::Gap::AccessInCode { .. });
        let refusals = view.access_gaps().iter().filter(of_code).count();
        let uses = view.group("base.group_user").found().unwrap().uses();
        (refusals, uses.len())
    };
    let before = (0, 1);
    assert_eq!(answers(&first), before);
    let path = sources.path("addons/shop/more.py");
    std::fs::write(path, code("raise AccessError('no more')", "shop.other")).unwrap();
    assert_eq!(answers(&first), before);
    project.refresh().unwrap();
    let after = (1, 0);
    assert_eq!(answers(&project.snapshot().view("shop").unwrap()), after);
}
