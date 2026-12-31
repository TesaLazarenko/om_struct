// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups and links between them.

use om_struct::{GroupSwitch, Lookup};

use super::{gaps, group, ids, odoo, shop, with_data};

const SHOP: &str = r#"<odoo>
    <record id="category" model="ir.module.category"><field name="name">Shop</field></record>
    <record id="group_clerk" model="res.groups">
        <field name="name">Clerk</field>
        <field name="category_id" ref="category"/>
        <field name="implied_ids" eval="[Command.link(ref('base.group_user'))]"/>
    </record>
    <record id="group_chief" model="res.groups">
        <field name="name">Chief</field>
        <field name="implied_ids" eval="[Command.link(ref('group_clerk'))]"/>
    </record>
</odoo>"#;

#[test]
fn implied_groups_from_both_sides() {
    let view = shop("18.0", &[("groups.xml", SHOP)]).opened();
    let chief = group(&view, "shop.group_chief");
    assert_eq!(
        ids(&chief.all_implied()),
        ["base.group_no_one", "base.group_user", "shop.group_clerk"]
    );
    let direct = chief.implied();
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].definition().unwrap().extent().start_line(), 8);
    let user = group(&view, "base.group_user");
    assert_eq!(
        ids(&user.all_implied_by()),
        ["shop.group_chief", "shop.group_clerk"]
    );
    assert_eq!(user.implied_by()[0].group().xmlid(), "shop.group_clerk");
    assert_eq!(
        ids(&user.disjoint()),
        ["base.group_portal", "base.group_public"]
    );
    assert_eq!(chief.disjoint(), []);
}

#[test]
fn names_have_the_category() {
    let view = shop("18.0", &[("groups.xml", SHOP)]).opened();
    let clerk = group(&view, "shop.group_clerk");
    assert_eq!(clerk.full_name(), "Shop / Clerk");
    assert_eq!(clerk.category().unwrap().xmlid(), "shop.category");
    assert_eq!(clerk.privilege(), None);
    assert_eq!(group(&view, "shop.group_chief").full_name(), "Chief");
}

#[test]
fn categories_come_from_manifests_of_all_modules() {
    let groups = SHOP.replace(
        r#"ref="category""#,
        r#"ref="base.module_category_sales_point_and_sale""#,
    );
    let view = shop("18.0", &[("groups.xml", &groups)])
        .manifest("other", "{'category': 'Sales/Point & Sale'}")
        .opened();
    let clerk = group(&view, "shop.group_clerk");
    assert_eq!(clerk.full_name(), "Point & Sale / Clerk");
}

#[test]
fn another_module_changes_the_links_of_a_group() {
    const EXTRA: &str = r#"<odoo>
        <record id="base.group_user" model="res.groups">
            <field name="implied_ids" eval="[Command.link(ref('group_extra'))]"/>
        </record>
        <record id="group_early" model="res.groups">
            <field name="implied_by_ids" eval="[Command.link(ref('base.group_portal'))]"/>
        </record>
    </odoo>"#;
    const FIRST: &str = r#"<odoo><record id="group_extra" model="res.groups"/></odoo>"#;
    let view = shop("19.0", &[("first.xml", FIRST), ("extra.xml", EXTRA)]).opened();
    let user = group(&view, "base.group_user");
    assert_eq!(
        ids(&user.all_implied()),
        ["base.group_no_one", "shop.group_extra"]
    );
    let modules: Vec<_> = user
        .definitions()
        .iter()
        .map(|definition| definition.module().name())
        .collect();
    assert_eq!(modules, ["shop", "base"]);
    let portal = group(&view, "base.group_portal");
    assert_eq!(ids(&portal.all_implied()), ["shop.group_early"]);
}

#[test]
fn every_command_changes_links() {
    let implied = |commands: &str| {
        let change = format!(
            r#"<odoo><record id="group_chief" model="res.groups">
                <field name="implied_ids" eval="{commands}"/></record></odoo>"#
        );
        let view = shop("18.0", &[("groups.xml", SHOP), ("change.xml", &change)]).opened();
        let links = group(&view, "shop.group_chief").implied();
        let links: Vec<_> = links
            .iter()
            .map(|link| link.group().xmlid().to_owned())
            .collect();
        links.join(" ")
    };
    assert_eq!(implied("[(3, ref('group_clerk'))]"), "");
    assert_eq!(implied("[Command.unlink(ref('group_clerk'))]"), "");
    assert_eq!(implied("[(5,)]"), "");
    assert_eq!(implied("[Command.clear()]"), "");
    assert_eq!(implied("False"), "");
    assert_eq!(implied("None"), "");
    assert_eq!(implied("[]"), "shop.group_clerk");
    assert_eq!(
        implied("[(4, ref('base.group_portal'))]"),
        "base.group_portal shop.group_clerk"
    );
    assert_eq!(
        implied("[(6, 0, [ref('base.group_portal')])]"),
        "base.group_portal"
    );
    assert_eq!(
        implied("[Command.set([ref('base.group_portal')])]"),
        "base.group_portal"
    );
}

#[test]
fn a_group_that_nobody_creates() {
    const LOST: &str = r#"<odoo><record id="group_new" model="res.groups">
        <field name="implied_ids" eval="[(4, ref('group_lost'))]"/></record></odoo>"#;
    let view = shop("18.0", &[("groups.xml", LOST)]).opened();
    assert!(matches!(view.group("shop.group_lost"), Lookup::Absent));
    let new = group(&view, "shop.group_new");
    assert_eq!(new.implied(), []);
    let found = new.gaps();
    assert_eq!(gaps(&found), ["MissingRecord"]);
    assert_eq!(found[0].record(), Some("shop.group_new"));
    assert_eq!(found[0].missing(), Some("shop.group_lost"));
    assert_eq!(found[0].line(), Some(1));
}

#[test]
fn a_broken_file_hides_what_it_mentions() {
    let broken = "<odoo><record id='group_new' model='res.groups'></odoo>";
    let view = shop("18.0", &[("groups.xml", broken)]).opened();
    let Lookup::Unknown(reasons) = view.group("shop.group_new") else {
        panic!("the group is not unknown");
    };
    assert_eq!(gaps(&reasons), ["UnreadableFile"]);
    assert!(matches!(view.group("shop.group_other"), Lookup::Absent));
    assert_eq!(gaps(&view.access_gaps()), ["UnreadableFile"]);
    assert_eq!(view.gaps(), []);
}

/// Odoo 20 gives `base.group_user_regular` to every group but the light ones; of the groups of one
/// privilege that imply each other the third one and the next have no link of their own.
#[test]
fn regular_users_of_odoo_20() {
    const REGULAR: &str = r#"<odoo>
        <record id="privilege" model="res.groups.privilege"><field name="name">Shop</field></record>
        <record id="base.group_user_regular" model="res.groups" forcecreate="1"/>
        <record id="group_light" model="res.groups"/>
        <record id="group_free" model="res.groups">
            <field name="implied_ids" eval="[(4, ref('group_light'))]"/>
        </record>
        <record id="group_low" model="res.groups"><field name="privilege_id" ref="privilege"/></record>
        <record id="group_high" model="res.groups">
            <field name="privilege_id" ref="privilege"/>
            <field name="implied_ids" eval="[(4, ref('group_low')), (4, ref('base.group_user_regular'))]"/>
        </record>
        <record id="group_top" model="res.groups">
            <field name="privilege_id" ref="privilege"/>
            <field name="implied_ids" eval="[(4, ref('group_high'))]"/>
        </record>
    </odoo>"#;
    const MODELS: &str = "
class Groups(models.Model):
    _name = 'res.groups'

    def _get_light_group_xmlids(self):
        '''The light ones.'''
        return ('base.group_user', 'base.group_portal', 'base.group_public',
                'base.group_no_one', 'shop.group_light', *super()._get_light_group_xmlids())
";
    let sources = odoo("20.0").module("shop", &["base"], MODELS);
    let view = with_data(sources, "shop", &[("groups.xml", REGULAR)]).opened();
    let regular = group(&view, "base.group_user_regular");
    let links = regular.implied_by();
    let given: Vec<_> = links.iter().map(|link| link.group().xmlid()).collect();
    assert_eq!(
        given,
        ["shop.group_free", "shop.group_high", "shop.group_low"]
    );
    assert!(links.iter().all(|link| link.definition().is_none()));
    let low = group(&view, "shop.group_low");
    assert_eq!(low.privilege().unwrap().name(), "Shop");
}

#[test]
fn what_switches_a_group_on() {
    const MODELS: &str = "
class Settings(models.TransientModel):
    _name = 'res.config.settings'

    group_extra = fields.Char(implied_group='shop.group_chief')
    group_both = fields.Char(implied_group='shop.group_chief,shop.group_clerk', group='base.group_portal')

class Thing(models.Model):
    _name = 'shop.thing'

    def give(self):
        self.env.ref('base.group_user')._apply_group(self.env.ref('shop.group_chief'))

    def look(self):
        return self.env.ref('shop.group_chief').implied_ids

    def switch(self, name):
        self.env.ref('base.group_user').write({'implied_ids': [(4, self.env.ref(name).id)]})

    def on(self):
        self.switch('shop.group_chief')
";
    let sources = odoo("18.0").module("shop", &["base"], MODELS);
    let view = with_data(sources, "shop", &[("groups.xml", SHOP)]).opened();
    let switches = group(&view, "shop.group_chief").switches();
    let shown: Vec<_> = switches
        .iter()
        .map(|switch| match switch {
            GroupSwitch::Setting { field, groups } => format!("{} {groups:?}", field.name()),
            GroupSwitch::Code {
                function,
                groups,
                extent,
            } => {
                let (start, end) = (extent.start_line(), extent.end_line());
                format!("{function} {groups:?} {start}-{end}")
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        shown,
        [
            r#"group_both ["base.group_portal"]"#,
            r#"group_extra ["base.group_user"]"#,
            r#"give ["base.group_user"] 12-13"#,
            r#"switch ["base.group_user"] 18-19"#,
        ]
    );
}

#[test]
fn a_command_that_replaces_computed_links() {
    const COMPUTED: &str = r#"<odoo><record id="group_new" model="res.groups">
        <field name="implied_ids" eval="[(4, x) for x in obj()]"/></record></odoo>"#;
    let found = |change: &str| {
        let change = format!(
            r#"<odoo><record id="group_new" model="res.groups">
                <field name="implied_ids" eval="{change}"/></record></odoo>"#
        );
        let view = shop("18.0", &[("a.xml", COMPUTED), ("b.xml", &change)]).opened();
        let new = group(&view, "shop.group_new");
        (ids(&new.all_implied()).join(" "), gaps(&new.gaps()))
    };
    let portal = "base.group_portal".to_owned();
    assert_eq!(
        found("[(4, ref('base.group_portal'))]"),
        (portal.clone(), vec!["ComputedRecord"])
    );
    assert_eq!(
        found("[(6, 0, [ref('base.group_portal')])]"),
        (portal, vec![])
    );
    assert_eq!(found("[(5,)]"), (String::new(), vec![]));
}
