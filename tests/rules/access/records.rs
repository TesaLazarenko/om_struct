// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Every way to write a record.

use om_struct::{
    AccessRole, LinkCommand, Operation, Problem, RecordAction, RecordDefinitionRef, RecordValue,
    Value,
};

use super::{gaps, shop};

const HEADER: &str = "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink";

/// All records of the file in the module `shop` as `id model action: field=value`.
fn written(name: &str, text: &str) -> Vec<String> {
    let sources = shop("18.0", &[(name, text)]);
    let snapshot = sources.snapshot();
    let module = snapshot.module("shop").unwrap();
    module.records().iter().map(shown).collect()
}

fn shown(record: &RecordDefinitionRef<'_>) -> String {
    let fields = record.fields();
    let fields = fields.iter().map(|field| {
        let value = match field.value() {
            RecordValue::Text(text) => format!("{text:?}"),
            RecordValue::Ref(id) => format!("@{id}"),
            RecordValue::Value(value) => format!("{value}"),
            RecordValue::Commands(commands) => {
                let commands: Vec<_> = commands.iter().map(command).collect();
                format!("[{}]", commands.join(" "))
            }
            RecordValue::ModelSearch(model) => format!("?{model}"),
            RecordValue::Computed(code) => format!("`{code}`"),
            other => panic!("{other:?}"),
        };
        format!("{}={value}", field.name())
    });
    let id = record.xmlid().unwrap_or("-");
    let action = if record.action() == RecordAction::Write {
        " write"
    } else {
        ""
    };
    let fields: Vec<_> = fields.collect();
    format!("{id} {}{action}: {}", record.model(), fields.join(", "))
}

fn command(command: &LinkCommand) -> String {
    match command {
        LinkCommand::Link(id) => format!("+{id}"),
        LinkCommand::Unlink(id) => format!("-{id}"),
        LinkCommand::Clear => "clear".into(),
        LinkCommand::Set(ids) => format!("={}", ids.join("|")),
    }
}

#[test]
fn values_of_fields() {
    let text = r#"<?xml version="1.0"?>
<odoo>
    <data noupdate="1">
        <record id="a" model="ir.rule">
            <field name="name">One</field>
            <field name="model_id" ref="model_shop_thing"/>
            <field name="groups" eval="[(4, ref('base.group_user')), Command.unlink(ref('b')), (5, 0, 0), (6, 0, [ref('b')])]"/>
            <field name="perm_read" eval="False"/>
            <field name="global" eval="user.id"/>
        </record>
    </data>
    <record model="ir.model.access">
        <field name="model_id" search="[('model', '=', 'shop.thing')]"/>
        <field name="group_id" search="[('name', '=', 'x')]"/>
    </record>
    <record id="c" model="res.partner"><field name="name">res.groups</field></record>
</odoo>"#;
    let expected = [
        "shop.a ir.rule: name=\"One\", model_id=@shop.model_shop_thing, \
         groups=[+base.group_user -shop.b clear =shop.b], perm_read=False, global=`user.id`",
        "- ir.model.access: model_id=?shop.thing, group_id=`[('name', '=', 'x')]`",
    ];
    assert_eq!(written("a.xml", text), expected);
}

#[test]
fn a_call_of_write() {
    let text = r#"<odoo>
    <function model="ir.rule" name="write">
        <value eval="[ref('base.rule'), ref('own')]"/>
        <value eval="{'active': False}"/>
    </function>
</odoo>"#;
    let expected = [
        "base.rule ir.rule write: active=False",
        "shop.own ir.rule write: active=False",
    ];
    assert_eq!(written("a.xml", text), expected);
}

#[test]
fn records_in_fields_of_other_records() {
    let text = r#"<odoo>
    <record id="chief" model="res.groups">
        <field name="model_access">
            <record id="right" model="ir.model.access">
                <field name="group_id" ref="base.group_user"/>
                <field name="model_id" ref="model_shop_thing"/>
            </record>
        </field>
    </record>
    <record id="model_shop_thing" model="ir.model">
        <field name="rule_ids"><record id="rule" model="ir.rule"/></field>
    </record>
    <record id="own" model="shop.thing">
        <field name="other_ids"><record id="lost" model="ir.rule"/></field>
    </record>
</odoo>"#;
    assert_eq!(
        written("data.xml", text)[1..],
        [
            "shop.right ir.model.access: model_id=@shop.model_shop_thing, group_id=@shop.chief",
            "shop.rule ir.rule: model_id=@shop.model_shop_thing",
        ]
    );
    let view = shop("18.0", &[("data.xml", text)]).opened();
    assert_eq!(gaps(&view.access_gaps()), ["RecordsChangedByCode"]);
}

#[test]
fn rows_of_csv() {
    let text = "id,name,model_id/id,\"group_id:id\",perm_read\n\
                a,\"One, two\",base.model_res_partner,,1\n\
                \n\
                shop.b,B,model_shop_thing,base.group_user,\n";
    let found = written("security/ir.model.access.csv", text);
    let expected = [
        "shop.a ir.model.access: name=\"One, two\", model_id=@base.model_res_partner, perm_read=\"1\"",
        "shop.b ir.model.access: name=\"B\", model_id=@shop.model_shop_thing, group_id=@base.group_user",
    ];
    assert_eq!(found.len(), 2, "{found:?}");
    for (found, expected) in found.iter().zip(expected) {
        for part in expected.split(", ") {
            assert!(found.contains(part), "{found} has no {part}");
        }
    }
}

#[test]
fn a_record_changed_by_other_modules() {
    const RULE: &str = r#"<odoo><record id="own" model="ir.rule">
        <field name="name">Own</field>
        <field name="model_id" ref="model_shop_thing"/>
        <field name="domain_force"> [('user_id', '=', user.id)] </field>
        <field name="groups" eval="[(4, ref('base.group_user'))]"/>
    </record></odoo>"#;
    const CHANGE: &str = r#"<odoo><record id="own" model="ir.rule">
        <field name="domain_force">[(1, '=', 1)]</field>
        <field name="perm_unlink" eval="0"/>
        <field name="active" eval="False"/>
    </record></odoo>"#;
    let files = [("rule.xml", RULE), ("change.xml", CHANGE)];
    let view = shop("18.0", &files).opened();
    let records: Vec<_> = view.access_records().collect();
    let [rule] = records[..] else {
        panic!("{records:?}")
    };
    assert_eq!(rule.xmlid(), Some("shop.own"));
    assert_eq!(rule.name(), "Own");
    assert_eq!(rule.role(), AccessRole::GroupRule);
    assert_eq!(rule.model(), Some("shop.thing"));
    assert_eq!(rule.groups().collect::<Vec<_>>(), ["base.group_user"]);
    assert_eq!(rule.domain(), Some("[(1, '=', 1)]"));
    assert!(matches!(rule.conditions(), Some(Value::List(_))));
    assert_eq!(
        rule.operations(),
        [Operation::Read, Operation::Write, Operation::Create]
    );
    assert_eq!(rule.is_active(), Some(false));
    let files: Vec<_> = rule
        .definitions()
        .iter()
        .map(|definition| crate::sources::file_name(definition.location().path()).to_owned())
        .collect();
    assert_eq!(files, ["change.xml", "rule.xml"]);
    assert_eq!(rule.detach().get(&view), Some(rule));
}

#[test]
fn ids_of_models() {
    let model_of = |id: &str| {
        let access = format!("{HEADER}\na,a,{id},,1,1,1,1\n");
        let view = shop("18.0", &[("ir.model.access.csv", &access)]).opened();
        let record = view.access_records().next().unwrap();
        (record.model().map(str::to_owned), gaps(&record.gaps()))
    };
    assert_eq!(
        model_of("model_shop_thing"),
        (Some("shop.thing".into()), vec![])
    );
    assert_eq!(
        model_of("base.model_res_partner"),
        (Some("res.partner".into()), vec![])
    );
    assert_eq!(model_of("model_shop_lost"), (None, vec!["MissingRecord"]));
}

#[test]
fn a_change_of_a_record_that_nobody_creates() {
    let text = r#"<odoo><record id="other.lost" model="ir.rule"><field name="active" eval="0"/></record></odoo>"#;
    let view = shop("18.0", &[("a.xml", text)]).opened();
    assert_eq!(view.access_records().count(), 0);
    let found = view.access_gaps();
    assert_eq!(gaps(&found), ["ChangeOfMissingRecord"]);
    assert_eq!(found[0].missing(), Some("other.lost"));
}

#[test]
fn operations_of_odoo_20() {
    let text = "id,name,model_id,group_id/id,operation,domain\n\
                a,a,shop.thing,base.group_user,ru,\n\
                b,b,shop.thing,,crud,\"[(1, '=', 1)]\"\n";
    let view = shop("20.0", &[("ir.access.csv", text)]).opened();
    let records: Vec<_> = view.access_records().collect();
    assert_eq!(records[0].role(), AccessRole::Grant);
    assert_eq!(records[1].role(), AccessRole::GlobalRule);
    let names = records.iter().map(|record| {
        let names = record.operations().iter().map(|one| one.name());
        names.collect::<Vec<_>>().join(" ")
    });
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["read write", "read write create unlink"]
    );
}

#[test]
fn files_that_cannot_be_read() {
    let sources = shop(
        "18.0",
        &[("broken.xml", "<odoo>\n<record model='ir.rule'>\n</odoo>")],
    );
    let sources = sources.manifest(
        "shop",
        "{'depends': ['base'], 'data': ['broken.xml', 'lost.xml']}",
    );
    let snapshot = sources.snapshot();
    let problems = snapshot.data_problems();
    let kinds: Vec<_> = problems.iter().map(Problem::kind).collect();
    assert_eq!(kinds, ["UnreadableFile", "MissingDataFile"]);
    assert_eq!(problems[0].line(), Some(3));
    assert_eq!(problems[1].module(), Some("shop"));
    assert_eq!(snapshot.problems(), []);
}

#[test]
fn records_of_other_modules_that_do_not_exist() {
    let found = |record: &str, data: &str| {
        let text = format!(
            r#"<odoo><data {data}><record id="base.group_new" model="res.groups" {record}>
                <field name="name">New</field></record></data></odoo>"#
        );
        let view = shop("19.0", &[("a.xml", &text)]).opened();
        let is_known = view.group("base.group_new").found().is_some();
        (is_known, gaps(&view.access_gaps()))
    };
    assert_eq!(found("", ""), (false, vec!["ChangeOfMissingRecord"]));
    assert_eq!(found("forcecreate='1'", ""), (true, vec![]));
    let kept = "noupdate='1'";
    assert_eq!(found("", kept), (false, vec!["ChangeOfMissingRecord"]));
    assert_eq!(found("forcecreate='False'", kept), (false, vec![]));
    assert_eq!(
        found("forcecreate='False'", "noupdate='0'"),
        (false, vec!["ChangeOfMissingRecord"])
    );
    let row = "id,name\nbase.group_new,New\n";
    let view = shop("19.0", &[("res.groups.csv", row)]).opened();
    assert!(view.group("base.group_new").found().is_some());
}
