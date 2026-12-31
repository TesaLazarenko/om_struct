// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Questions about groups and access: the program must repeat `access/<version>.txt` word for word.
//!
//! `OM_STRUCT_UPDATE_ANSWERS=1 cargo test -p om_struct_cli --test access` writes the files anew.

#[cfg(test)]
#[path = "../../tests/rules/sources.rs"]
#[expect(
    dead_code,
    reason = "shared with the tests of the library, which use the rest"
)]
mod sources;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use om_struct_cli::run;

use self::sources::Sources;

const COMMAND: &str = "$ om-struct ";

/// Adds all files under a directory.
#[cfg(test)]
fn with_files(mut sources: Sources, root: &Path, directory: &Path) -> Sources {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources = with_files(sources, root, &path);
        } else {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            sources = sources.bytes(name, &fs::read(&path).unwrap());
        }
    }
    sources
}

#[cfg(test)]
fn answers_are_as_written(version: &str) {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/access");
    let files = directory.join(version);
    let sources = with_files(Sources::new(version), &files, &files)
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n");
    let root = fs::canonicalize(sources.path("")).unwrap();
    let written = directory.join(format!("{version}.txt"));
    let expected = fs::read_to_string(&written).unwrap();
    let mut given = String::new();
    for command in expected
        .lines()
        .filter_map(|line| line.strip_prefix(COMMAND))
    {
        let words: Vec<_> = command.split_whitespace().map(str::to_owned).collect();
        let output = run(&words, &root, None);
        let text = output.text.trim_end();
        let separator = if given.is_empty() { "" } else { "\n" };
        let code = output.code;
        write!(given, "{separator}{COMMAND}{command}\n{text}\n[{code}]\n").unwrap();
    }
    if std::env::var_os("OM_STRUCT_UPDATE_ANSWERS").is_some() {
        fs::write(&written, given).unwrap();
    } else {
        assert_eq!(given, expected);
    }
}

#[test]
fn questions_about_odoo_19() {
    answers_are_as_written("19.0");
}

#[test]
fn questions_about_odoo_20() {
    answers_are_as_written("20.0");
}

const HEADER: &str =
    "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\n";

/// The answer about the module `shop` with its files of data in the order of loading.
#[cfg(test)]
fn answer(models: &str, data: &[(&str, &str)], question: &str) -> String {
    let mut sources = Sources::new("19.0")
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .module("shop", &[], models);
    for (name, text) in data {
        sources = sources.file(&format!("addons/shop/{name}"), text);
    }
    let names: Vec<_> = data.iter().map(|(name, _)| name).collect();
    let sources = sources.manifest("shop", &format!("{{'data': {names:?}}}"));
    let words: Vec<_> = question.split_whitespace().map(str::to_owned).collect();
    run(&words, &sources.path(""), None).text
}

const THING: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

    parent_id = fields.Many2one('shop.thing')
    price = fields.Char()
";
const TWO_GROUPS: &str = r#"<odoo>
<record id="one" model="res.groups"><field name="name">One</field></record>
<record id="two" model="res.groups"><field name="name">Two</field></record>
</odoo>"#;

#[test]
fn related_fields_that_lead_to_each_other() {
    let models = format!(
        "{THING}
    mark = fields.Char(related='parent_id.mark')
    first = fields.Char(related='parent_id.second')
    second = fields.Char(related='parent_id.first')
"
    );
    for field in ["mark", "first"] {
        let text = answer(&models, &[], &format!("access shop.thing {field}"));
        let start = format!("shop.thing.{field}  not certain who sees it");
        assert!(text.starts_with(&start), "{text}");
    }
}

#[test]
fn a_grant_with_computed_flags() {
    let access = r#"<odoo><record id="maybe" model="ir.model.access">
<field name="name">Maybe</field><field name="model_id" ref="model_shop_thing"/>
<field name="group_id" ref="one"/><field name="perm_read" eval="1 if ref('one') else 0"/>
</record></odoo>"#;
    let data = [("groups.xml", TWO_GROUPS), ("access.xml", access)];
    let text = answer(THING, &data, "access shop.thing");
    assert!(!text.contains("no grants"), "{text}");
    assert!(text.contains("(read not certain)"), "{text}");
    let text = answer(THING, &data, "access shop.thing price --group shop.one");
    let seen = "visible to shop.one, but read on shop.thing is not certain";
    assert!(text.contains(seen), "{text}");
}

#[test]
fn a_field_of_a_parent_whose_reading_is_not_certain() {
    let models = format!(
        "{THING}
class Part(models.Model):
    _name = 'shop.part'
    _inherits = {{'shop.thing': 'thing_id'}}

    thing_id = fields.Many2one('shop.thing')
"
    );
    let access = r#"<odoo><record id="maybe" model="ir.access"><field name="name">Maybe</field>
<field name="model_id" ref="model_shop_thing"/><field name="group_id" ref="one"/>
<field name="operation" eval="'r' if ref('one') else 'c'"/></record>
<record id="part" model="ir.access"><field name="name">Part</field>
<field name="model_id" ref="model_shop_part"/><field name="group_id" ref="one"/>
<field name="operation">r</field></record></odoo>"#;
    let sources = Sources::new("20.0")
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .module("shop", &[], &models)
        .manifest("shop", "{'data': ['groups.xml', 'access.xml']}")
        .file("addons/shop/groups.xml", TWO_GROUPS)
        .file("addons/shop/access.xml", access);
    let words = ["access", "shop.part", "price", "--group", "shop.one"].map(str::to_owned);
    let text = run(&words, &sources.path(""), None).text;
    let seen = "visible to shop.one, but read on shop.thing is not certain";
    assert!(text.contains(seen), "{text}");
}

#[test]
fn groups_that_code_may_give() {
    let models = THING.replace("Char()", "Char(groups='shop.two')");
    let computed = r#"<odoo><record id="one" model="res.groups">
<field name="implied_ids" eval="[(4, x) for x in [ref('two')]]"/></record></odoo>"#;
    let table = format!("{HEADER}a,a,model_shop_thing,two,1,1,1,1\n");
    let data = [
        ("groups.xml", TWO_GROUPS),
        ("late.xml", computed),
        ("ir.model.access.csv", &*table),
    ];
    let reason = "late.xml:1: code computes implied_ids of shop.one";
    let text = answer(&models, &data, "access shop.thing --group shop.one");
    assert!(text.contains("no, granted to shop.two"), "{text}");
    assert!(text.contains(reason), "{text}");
    let text = answer(&models, &data, "access shop.thing price --group shop.one");
    assert!(
        text.starts_with("shop.thing.price  not certain who sees it"),
        "{text}"
    );
    assert!(text.contains(reason), "{text}");
    let text = answer(&models, &data, "access shop.thing price --group shop.two");
    assert!(!text.contains(reason), "{text}");
}

#[test]
fn users_that_lose_a_group() {
    let given = r#"<odoo><record id="one" model="res.groups">
<field name="user_ids" eval="[(4, ref('ann')), (4, ref('bob')), (4, ref('eve'))]"/></record>
<record id="sam" model="res.users"><field name="group_ids" eval="[(4, ref('one'))]"/></record>
</odoo>"#;
    let taken = r#"<odoo><record id="one" model="res.groups">
<field name="user_ids" eval="[(3, ref('bob'))]"/></record>
<record id="eve" model="res.users"><field name="group_ids" eval="[(3, ref('one'))]"/></record>
</odoo>"#;
    let users = |late: &str| {
        let data = [
            ("groups.xml", TWO_GROUPS),
            ("given.xml", given),
            ("late.xml", late),
        ];
        let text = answer(THING, &data, "group shop.one");
        let lines = text
            .lines()
            .skip_while(|line| !line.starts_with("users of"));
        let lines = lines.skip(1).take_while(|line| !line.is_empty());
        let names = lines.map(|line| line.trim_start().split("  ").next().unwrap().to_owned());
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(users("<odoo/>"), "shop.ann shop.bob shop.eve shop.sam");
    assert_eq!(users(taken), "shop.ann shop.sam");
    let command = |eval: &str| {
        format!(
            r#"<odoo><record id="one" model="res.groups"><field name="user_ids" eval="{eval}"/></record></odoo>"#
        )
    };
    assert_eq!(users(&command("[(5,)]")), "shop.sam");
    assert_eq!(
        users(&command("[(6, 0, [ref('tom')])]")),
        "shop.tom shop.sam"
    );
}

#[test]
fn a_view_that_takes_a_group_away() {
    let views = r#"<odoo><record id="form" model="ir.ui.view">
<field name="model">shop.thing</field><field name="arch" type="xml">
<field name="price" position="attributes">
<attribute name="groups" add="shop.two" remove="shop.one" separator=","/>
</field></field></record></odoo>"#;
    let data = [("groups.xml", TWO_GROUPS), ("views.xml", views)];
    let text = answer(THING, &data, "access shop.thing price");
    let shown = "shop.form  shown to shop.two, no longer names shop.one  ";
    assert!(text.contains(shown), "{text}");
    let text = answer(THING, &data, "group shop.one");
    assert!(
        text.contains("views.xml:4 takes it from field price"),
        "{text}"
    );
    let text = answer(THING, &data, "group shop.two");
    assert!(text.contains("views.xml:4 field price"), "{text}");
}

#[test]
fn a_field_with_groups_from_a_constant() {
    let models = format!(
        "PARAMS = {{'groups': 'shop.one'}}\n{}",
        THING.replace("Char()", "Char(**PARAMS)")
    );
    let text = answer(&models, &[("groups.xml", TWO_GROUPS)], "group shop.one");
    assert!(text.contains("shop.thing.price  shop.one  "), "{text}");
}
