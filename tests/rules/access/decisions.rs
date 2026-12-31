// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What groups allow.

use om_struct::{Denial, Error, Operation, Outcome};

use super::{decide, filter_text, gaps, ids, odoo, shop, shown, with_data};
use crate::sources::{Sources, model};

const USER: &str = "base.group_user";
const PORTAL: &str = "base.group_portal";
const HEADER: &str = "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink";

fn csv(rows: &str) -> String {
    format!("{HEADER}\n{rows}")
}

fn rules(records: &[(&str, &str, &str, &str)]) -> String {
    let records = records.iter().map(|(id, model, domain, groups)| {
        let groups = if groups.is_empty() {
            String::new()
        } else {
            format!(r#"<field name="groups" eval="[(4, ref('{groups}'))]"/>"#)
        };
        format!(
            r#"<record id="{id}" model="ir.rule">
                <field name="model_id" ref="model_{model}"/>
                <field name="domain_force">{domain}</field>{groups}
            </record>"#
        )
    });
    format!("<odoo>{}</odoo>", records.collect::<String>())
}

#[test]
fn rows_without_a_group_are_for_everyone() {
    let access =
        csv("a,a,model_shop_thing,,1,0,0,0\nb,b,model_shop_thing,base.group_user,1,1,,True\n");
    let view = shop("18.0", &[("ir.model.access.csv", &access)]).opened();
    let ask = |operation, groups: &[&str]| {
        shown(
            &view,
            decide(&view, "shop.thing", operation, groups).outcome(),
        )
    };
    assert_eq!(ask(Operation::Read, &[]), "All");
    assert_eq!(ask(Operation::Write, &[USER]), "All");
    assert_eq!(ask(Operation::Unlink, &[USER]), "All");
    assert_eq!(ask(Operation::Create, &[USER]), "Denied(NoGrant)");
    assert_eq!(ask(Operation::Write, &[PORTAL]), "Denied(NoGrant)");
    let denied = decide(&view, "shop.thing", Operation::Write, &[PORTAL]);
    assert_eq!(ids(&denied.granted_to()), [USER]);
}

#[test]
fn rules_narrow_the_records() {
    let access = csv("a,a,model_shop_thing,,1,1,1,1\n");
    let rules = rules(&[
        (
            "company",
            "shop_thing",
            "[('company_id', 'in', company_ids)]",
            "",
        ),
        ("own", "shop_thing", "[('user_id', '=', user.id)]", USER),
        ("shared", "shop_thing", "[('shared', '=', True)]", USER),
        ("closed", "shop_thing", "[(0, '=', 1)]", PORTAL),
    ]);
    let files = [("ir.model.access.csv", &*access), ("rules.xml", &rules)];
    let view = shop("18.0", &files).opened();
    let ask = |groups: &[&str]| {
        shown(
            &view,
            decide(&view, "shop.thing", Operation::Read, groups).outcome(),
        )
    };
    assert_eq!(ask(&[]), "company");
    assert_eq!(ask(&[USER]), "(company & (own | shared))");
    assert_eq!(ask(&[PORTAL]), "Nothing");
}

#[test]
fn what_one_record_lets_through() {
    let rules = rules(&[
        ("all", "shop_thing", "[(1, '=', 1)]", ""),
        ("empty", "shop_thing", "[]", ""),
        ("nothing", "shop_thing", "[(0, '=', 1)]", ""),
        ("own", "shop_thing", "[('user_id', '=', user.id)]", ""),
    ]);
    let view = shop("18.0", &[("rules.xml", &rules)]).opened();
    let records = view.access_records();
    let filters: Vec<_> = records
        .map(|record| filter_text(&view, &record.filter()))
        .collect();
    assert_eq!(filters, ["All", "All", "Nothing", "own"]);
}

#[test]
fn parents_of_inherits_before_odoo_20() {
    let access = csv(
        "a,a,model_shop_part,base.group_user,1,1,1,1\nb,b,model_shop_thing,base.group_portal,1,1,1,1\n",
    );
    let rules = rules(&[("own", "shop_thing", "[('user_id', '=', user.id)]", "")]);
    let files = [("ir.model.access.csv", &*access), ("rules.xml", &rules)];
    let view = shop("18.0", &files).opened();
    let read = decide(&view, "shop.part", Operation::Read, &[USER]);
    assert_eq!(shown(&view, read.outcome()), "thing_id>own");
    assert_eq!(read.parents()[0].model(), "shop.thing");
    let create = decide(&view, "shop.part", Operation::Create, &[USER]);
    let denial = Denial::Creation("shop.thing".into());
    assert_eq!(create.outcome(), &Outcome::Denied(denial));
    assert_eq!(ids(&create.granted_to()), [PORTAL]);
}

#[test]
fn creation_that_needs_two_groups() {
    const MANAGER: &str = "shop.group_manager";
    let groups = r#"<odoo><record id="group_manager" model="res.groups">
        <field name="name">Manager</field>
    </record></odoo>"#;
    let access = csv(
        "a,a,model_shop_part,shop.group_manager,1,1,1,1\nb,b,model_shop_thing,base.group_user,1,1,1,1\n",
    );
    let files = [("groups.xml", groups), ("ir.model.access.csv", &*access)];
    let view = shop("18.0", &files).opened();
    let ask = |groups: &[&str]| {
        let create = decide(&view, "shop.part", Operation::Create, groups);
        let needs = create.needs().into_iter();
        let needs = needs.map(|(model, groups)| (model.name().to_owned(), ids(&groups)));
        (ids(&create.granted_to()), needs.collect::<Vec<_>>())
    };
    let need = |model: &str, group: &str| (model.to_owned(), vec![group.to_owned()]);
    let part = need("shop.part", MANAGER);
    let thing = need("shop.thing", USER);
    assert_eq!(ask(&[USER]), (vec![MANAGER.into()], vec![part.clone()]));
    assert_eq!(ask(&[MANAGER]), (vec![USER.into()], vec![thing.clone()]));
    let both = (vec![], vec![part, thing]);
    assert_eq!(ask(&[PORTAL]), both);
    assert_eq!(ask(&[]), both);
    assert_eq!(ask(&[USER, MANAGER]).1, []);
}

#[test]
fn a_parent_that_the_superuser_creates() {
    const MODELS: &str = r#"
class Thing(models.Model):
    _name = 'shop.thing'

class Part(models.Model):
    _name = 'shop.part'
    _inherits = {'shop.thing': 'thing_id'}

    def create(self, values):
        self.env["shop.thing"].sudo().create(values)
"#;
    let access = csv("a,a,model_shop_part,base.group_user,1,1,1,1\n");
    let sources = odoo("18.0").module("shop", &["base"], MODELS);
    let view = with_data(sources, "shop", &[("ir.model.access.csv", &access)]).opened();
    let create = decide(&view, "shop.part", Operation::Create, &[USER]);
    assert_eq!(shown(&view, create.outcome()), "All");
    assert_eq!(create.creates_parents(), []);
}

#[test]
fn odoo_19_skips_parents_whose_field_is_not_stored() {
    let sources = |store: &str| {
        let models = format!(
            "
class Thing(models.Model):
    _name = 'shop.thing'

class Part(models.Model):
    _name = 'shop.part'
    _inherits = {{'shop.thing': 'thing_id'}}

    thing_id = fields.Many2one('shop.thing', store={store})
"
        );
        let access = csv("a,a,model_shop_part,,1,1,1,1\n");
        let rules = rules(&[("own", "shop_thing", "[('user_id', '=', user.id)]", "")]);
        let files = [("ir.model.access.csv", &*access), ("rules.xml", &rules)];
        with_data(
            odoo("19.0").module("shop", &["base"], &models),
            "shop",
            &files,
        )
    };
    let ask = |store: &str| {
        let view = sources(store).opened();
        let part = view.model("shop.part").found().unwrap();
        let decision = decide(&view, "shop.part", Operation::Read, &[]);
        let outcome = shown(&view, decision.outcome());
        (part.checks_parent("thing_id"), outcome)
    };
    assert_eq!(ask("False"), (false, "All".to_owned()));
    assert_eq!(ask("True"), (true, "thing_id>own".to_owned()));
}

const NEW_HEADER: &str = "id,name,model_id,group_id/id,operation,domain";

#[test]
fn odoo_20_joins_grants_and_restrictions() {
    let access = format!(
        "{NEW_HEADER}
own,own,shop.thing,base.group_user,crud,\"[('user_id', '=', user.id)]\"
shared,shared,shop.thing,base.group_user,r,\"[('shared', '=', True)]\"
nothing,nothing,shop.thing,base.group_portal,r,\"[(0, '=', 1)]\"
company,company,shop.thing,,crud,\"[('company_id', 'in', company_ids)]\"
part,part,shop.part,base.group_portal,r,
part_user,part,shop.part,base.group_user,r,
"
    );
    let view = shop("20.0", &[("ir.access.csv", &access)]).opened();
    let ask = |name: &str, operation, groups: &[&str]| {
        shown(&view, decide(&view, name, operation, groups).outcome())
    };
    let read = Operation::Read;
    assert_eq!(
        ask("shop.thing", read, &[USER]),
        "(company & (own | shared))"
    );
    assert_eq!(
        ask("shop.thing", Operation::Write, &[USER]),
        "(company & own)"
    );
    assert_eq!(ask("shop.thing", read, &[PORTAL]), "Denied(NoGrant)");
    assert_eq!(ask("shop.thing", read, &[]), "Denied(NoGrant)");
    assert_eq!(
        ask("shop.part", read, &[USER]),
        "thing_id>(company & (own | shared))"
    );
    assert_eq!(
        ask("shop.part", read, &[PORTAL]),
        r#"Denied(Parent("shop.thing"))"#
    );
    let denied = decide(&view, "shop.part", read, &[PORTAL]);
    assert_eq!(ids(&denied.granted_to()), [USER]);
}

#[test]
fn a_group_of_the_parent_opens_what_the_groups_of_the_model_do_not() {
    let access = format!(
        "{NEW_HEADER}
part,part,shop.part,base.group_user,crud,
thing,thing,shop.thing,base.group_user,r,
manager,manager,shop.thing,shop.group_manager,crud,
"
    );
    let groups = r#"<odoo><record id="group_manager" model="res.groups">
        <field name="name">Manager</field>
        <field name="implied_ids" eval="[Command.link(ref('base.group_user'))]"/>
    </record></odoo>"#;
    let files = [("groups.xml", groups), ("ir.access.csv", &*access)];
    let view = shop("20.0", &files).opened();
    let denied = decide(&view, "shop.part", Operation::Write, &[USER]);
    let denial = Denial::Parent("shop.thing".into());
    assert_eq!(denied.outcome(), &Outcome::Denied(denial));
    let portal = decide(&view, "shop.part", Operation::Write, &[PORTAL]);
    assert_eq!(portal.outcome(), &Outcome::Denied(Denial::NoGrant));
    for decision in [denied, portal] {
        assert_eq!(ids(&decision.granted_to()), ["shop.group_manager"]);
    }
}

#[test]
fn a_condition_on_access_to_another_record() {
    const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

class Note(models.Model):
    _name = 'shop.note'

    thing_id = fields.Many2one('shop.thing')
";
    let ask = |domain: &str, groups: &[&str]| {
        let access = format!(
            "{NEW_HEADER}\nthing,thing,shop.thing,base.group_user,r,\nnote,note,shop.note,base.group_user,r,\"{domain}\"\nportal,note,shop.note,base.group_portal,r,\"{domain}\"\n"
        );
        let sources = odoo("20.0").module("shop", &["base"], MODELS);
        let view = with_data(sources, "shop", &[("ir.access.csv", &access)]).opened();
        let decision = decide(&view, "shop.note", Operation::Read, groups);
        shown(&view, decision.outcome())
    };
    let condition = "('thing_id', 'access', 'read')";
    let closed = "Denied(NoGrant)";
    assert_eq!(ask(&format!("[{condition}]"), &[USER]), "note");
    assert_eq!(ask(&format!("[{condition}]"), &[PORTAL]), closed);
    assert_eq!(
        ask(&format!("['|', {condition}, ('a', '=', 1)]"), &[PORTAL]),
        "portal"
    );
    assert_eq!(
        ask(&format!("[('a', '=', 1), {condition}]"), &[PORTAL]),
        closed
    );
    assert_eq!(ask(&format!("['!', {condition}]"), &[PORTAL]), "portal");
}

#[test]
fn a_model_of_odoo_20_may_not_ask_about_its_parent() {
    const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

class Part(models.Model):
    _name = 'shop.part'
    _inherits = {'shop.thing': 'thing_id'}
    _check_inherits_access = False
";
    let access = format!("{NEW_HEADER}\npart,part,shop.part,base.group_user,crud,\n");
    let sources = odoo("20.0").module("shop", &["base"], MODELS);
    let view = with_data(sources, "shop", &[("ir.access.csv", &access)]).opened();
    assert!(!model(&view, "shop.part").checks_inherits_access());
    let ask = |operation| {
        let decision = decide(&view, "shop.part", operation, &[USER]);
        shown(&view, decision.outcome())
    };
    assert_eq!(ask(Operation::Read), "All");
    assert_eq!(ask(Operation::Create), r#"Denied(Creation("shop.thing"))"#);
}

#[test]
fn models_that_inherit_each_other() {
    const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'
    _inherits = {'shop.part': 'part_id'}

class Part(models.Model):
    _name = 'shop.part'
    _inherits = {'shop.thing': 'thing_id'}
";
    for version in ["17.0", "18.0", "19.0", "20.0"] {
        let (name, access) = if version == "20.0" {
            let rows = "a,a,shop.thing,base.group_user,crud,\nb,b,shop.part,base.group_user,crud,";
            ("ir.access.csv", format!("{NEW_HEADER}\n{rows}\n"))
        } else {
            let rows = "a,a,model_shop_thing,,1,1,1,1\nb,b,model_shop_part,,1,1,1,1\n";
            ("ir.model.access.csv", csv(rows))
        };
        let sources = odoo(version).module("shop", &["base"], MODELS);
        let view = with_data(sources, "shop", &[(name, &access)]).opened();
        for operation in Operation::ALL {
            let decision = decide(&view, "shop.part", operation, &[USER]);
            assert_eq!(shown(&view, decision.outcome()), "All", "{version}");
        }
    }
}

/// Odoo converts the same words in other ways when it reads a table and when it reads XML.
#[test]
fn words_of_flags() {
    let of_table = |word: &str| {
        let row = csv(&format!("a,a,model_shop_thing,{USER},{word},0,0,0\n"));
        shop("18.0", &[("ir.model.access.csv", &row)])
    };
    let of_xml = |word: &str| {
        let text = format!(
            r#"<odoo><record id="a" model="ir.model.access">
                <field name="model_id" ref="model_shop_thing"/>
                <field name="group_id" ref="base.group_user"/>
                <field name="perm_read">{word}</field>
            </record></odoo>"#
        );
        shop("18.0", &[("access.xml", &text)])
    };
    let is_allowed = |sources: Sources| {
        let view = sources.opened();
        let read = decide(&view, "shop.thing", Operation::Read, &[USER]);
        matches!(read.outcome(), Outcome::Allowed(_))
    };
    for (word, in_table, in_xml) in [
        ("1", true, true),
        ("True", true, true),
        ("yes", true, true),
        ("0", false, false),
        ("False", false, false),
        ("No", false, true),
        ("", false, true),
        (" 0 ", false, true),
    ] {
        assert_eq!(is_allowed(of_table(word)), in_table, "{word:?} in a table");
        assert_eq!(is_allowed(of_xml(word)), in_xml, "{word:?} in XML");
    }
}

#[test]
fn a_flag_that_code_computes() {
    const ACCESS: &str = r#"<odoo><record id="maybe" model="ir.model.access">
        <field name="model_id" ref="model_shop_thing"/>
        <field name="group_id" ref="base.group_user"/>
        <field name="perm_read" eval="1"/>
        <field name="perm_write" eval="obj().env.company.id"/>
    </record></odoo>"#;
    let view = shop("18.0", &[("access.xml", ACCESS)]).opened();
    let write = decide(&view, "shop.thing", Operation::Write, &[USER]);
    assert_eq!(write.outcome(), &Outcome::Unknown);
    assert_eq!(gaps(write.gaps()), ["ComputedRecord"]);
    assert_eq!(write.gaps()[0].field(), Some("perm_write"));
    assert_eq!(ids(&write.possibly_granted_to()), [USER]);
    let read = decide(&view, "shop.thing", Operation::Read, &[USER]);
    assert_eq!(shown(&view, read.outcome()), "All");
    let portal = decide(&view, "shop.thing", Operation::Write, &[PORTAL]);
    assert_eq!(portal.outcome(), &Outcome::Denied(Denial::NoGrant));
}

#[test]
fn wrong_groups() {
    let view = shop("18.0", &[]).opened();
    let ask = |groups: &[&str]| model(&view, "shop.thing").decision(Operation::Read, groups);
    let error = ask(&["shop.nothing"]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "group shop.nothing is not found in the modules of the view"
    );
    let error = ask(&[PORTAL, USER]).unwrap_err();
    assert!(matches!(error, Error::ExclusiveGroups { .. }));
    assert_eq!(
        error.to_string(),
        "base.group_user and base.group_portal exclude each other, no user has both"
    );
}

#[test]
fn a_rule_about_an_unknown_model() {
    let access = csv("a,a,model_shop_thing,base.group_user,1,1,1,1\n");
    let rule = |active: &str| {
        format!(
            r#"<odoo><record id="any" model="ir.rule">
                <field name="model_id" eval="obj().search([])"/>
                <field name="active" eval="{active}"/>
            </record></odoo>"#
        )
    };
    let found = |active: &str| {
        let data = [
            ("ir.model.access.csv", &*access),
            ("rule.xml", &rule(active)),
        ];
        let view = shop("18.0", &data).opened();
        let read = decide(&view, "shop.thing", Operation::Read, &[USER]);
        (shown(&view, read.outcome()), gaps(read.gaps()))
    };
    assert_eq!(found("True"), ("All".into(), vec!["ComputedRecord"]));
    assert_eq!(found("False"), ("All".into(), vec![]));
}

#[test]
fn links_of_groups_that_code_computes() {
    let access = csv("a,a,model_shop_thing,group_two,1,1,1,1\n");
    let found = |one: &str, two: &str| {
        let groups = format!(
            r#"<odoo>
                <record id="group_two" model="res.groups">{two}</record>
                <record id="group_one" model="res.groups">{one}</record>
            </odoo>"#
        );
        let view = shop(
            "18.0",
            &[("groups.xml", &groups), ("ir.model.access.csv", &access)],
        )
        .opened();
        let gaps_for = |model: &str, group: &str| {
            let read = decide(&view, model, Operation::Read, &[group]);
            let fields = read.gaps().iter().filter_map(om_struct::Gap::field);
            fields.collect::<Vec<_>>().join(" ")
        };
        ["shop.group_one", "shop.group_two"]
            .map(|group| ["shop.thing", "shop.part"].map(|model| gaps_for(model, group)))
    };
    let computed =
        |field: &str| format!(r#"<field name="{field}" eval="[(4, x) for x in obj()]"/>"#);
    let none = || [String::new(), String::new()];
    assert_eq!(found("", ""), [none(), none()]);
    let both = |field: &str| [field.to_owned(), field.to_owned()];
    assert_eq!(
        found(&computed("implied_ids"), ""),
        [both("implied_ids"), none()]
    );
    let of_thing = || ["implied_by_ids".to_owned(), String::new()];
    assert_eq!(
        found("", &computed("implied_by_ids")),
        [of_thing(), of_thing()]
    );
    let rules = || both("rule_groups");
    assert_eq!(found("", &computed("rule_groups")), [rules(), rules()]);
}

#[test]
fn flags_of_odoo_20_give_the_operation() {
    const DATA: &str = r#"<odoo><record id="own" model="ir.access">
        <field name="name">own</field>
        <field name="model_id" ref="model_shop_thing"/>
        <field name="group_id" ref="base.group_user"/>
        <field name="for_read" eval="True"/>
        <field name="for_write" eval="False"/>
    </record></odoo>"#;
    let view = shop("20.0", &[("own.xml", DATA)]).opened();
    let ask = |operation| {
        let decision = decide(&view, "shop.thing", operation, &[USER]);
        shown(&view, decision.outcome())
    };
    assert_eq!(ask(Operation::Read), "All");
    assert_eq!(ask(Operation::Write), "Denied(NoGrant)");
}

#[test]
fn needed_groups_that_the_user_may_have() {
    const GROUPS: &str = r#"<odoo>
        <record id="one" model="res.groups"><field name="name">One</field>
            <field name="implied_ids" eval="[(4, ref('base.group_user'))]"/></record>
        <record id="two" model="res.groups"><field name="name">Two</field>
            <field name="implied_ids" eval="[(4, ref('base.group_user'))]"/></record>
    </odoo>"#;
    let access = csv(
        "a,a,model_shop_part,base.group_portal,1,1,1,1\nb,b,model_shop_part,shop.one,1,1,1,1\nc,c,model_shop_thing,shop.two,1,1,1,1\n",
    );
    let files = [("groups.xml", GROUPS), ("ir.model.access.csv", &*access)];
    let view = shop("18.0", &files).opened();
    let create = decide(&view, "shop.part", Operation::Create, &[USER]);
    let needs = create.needs().into_iter();
    let needs: Vec<_> = needs
        .map(|(model, groups)| (model.name().to_owned(), ids(&groups).join(" ")))
        .collect();
    let need = |model: &str, group: &str| (model.to_owned(), group.to_owned());
    assert_eq!(
        needs,
        [
            need("shop.part", "shop.one"),
            need("shop.thing", "shop.two")
        ]
    );
}
