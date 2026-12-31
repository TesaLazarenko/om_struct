// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups outside of access records and fields.

use om_struct::GroupUse;

use super::{group, odoo, with_data};
use crate::sources::model;

const VIEWS: &str = r#"<odoo>
    <record id="group_clerk" model="res.groups">
        <field name="name">Clerk</field>
        <field name="user_ids" eval="[(4, ref('base.user_admin'))]"/>
    </record>
    <menuitem id="menu" name="Shop" groups="group_clerk,-base.group_no_one"/>
    <record id="open" model="ir.actions.server">
        <field name="group_ids" eval="[(4, ref('group_clerk'))]"/>
        <field name="code">if env.user.has_group('shop.group_clerk'): pass</field>
    </record>
    <record id="form" model="ir.ui.view">
        <field name="group_ids" eval="[(6, 0, [ref('group_clerk')])]"/>
        <field name="arch" type="xml">
            <form>
                <field name="one" groups="!shop.group_clerk" options="{'can_edit': 'shop.group_clerk'}"/>
                <field name="two" domain="[('group_ids', 'in', %(group_clerk)d)]"/>
                <xpath expr="//a" position="attributes">
                    <attribute name="groups" add="shop.group_clerk" separator=","/>
                    <attribute name="groups">base.group_user,shop.group_clerk</attribute>
                    <attribute name="groups" remove="shop.group_clerk" separator=","/>
                </xpath>
            </form>
        </field>
    </record>
    <template id="page" groups="group_clerk">
        <t t-if="user.has_groups('shop.group_clerk,!base.group_portal')"/>
    </template>
    <record id="user" model="res.users"><field name="group_ids" eval="[(4, ref('group_clerk'))]"/></record>
    <record id="user" model="res.users"><field name="group_ids" eval="[(3, ref('group_clerk')), Command.link(ref('base.group_user'))]"/></record>
    <menuitem id="menu" groups="-group_clerk"/>
</odoo>"#;
const CODE: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

    kept = fields.Char(default=lambda self: self.env.user.has_group('shop.group_clerk'))

    def look(self):
        def inner():
            return self.env.ref('shop.group_clerk')
        return self.user_has_groups('base.group_user,!shop.group_clerk')

    def name(self):
        needed = 'shop.group_clerk'
        self.check(needed, any_of=['shop.group_clerk'])
        return self.env['res.groups']._is_feature_enabled('shop.group_clerk')
";
const SCRIPT: &str = r#"
const isClerk = await user.hasGroup("shop.group_clerk");
static groups = ["base.group_user,!shop.group_clerk", this.group_clerk];
const other = await user.hasGroup(name) || user.hasGroup( 'shop.group_far' );
/* user.hasGroup("shop.group_clerk") // */ // user.hasGroup("shop.group_clerk")
const site = "https://shop"; /**/ user.hasGroup("shop.group_clerk"); // <!--
"#;

const COMPONENT: &str = r#"<templates>
    <Button groups="shop.group_clerk" title="shop.group_clerk is needed" t-if="user.has_group('shop.group_clerk')"/>
</templates>"#;

fn line(one: &GroupUse) -> String {
    let owner = one.owner().unwrap_or("-");
    let model = one.model().unwrap_or("-");
    let line = one.extent().start_line();
    let removed = if one.is_removed() { " removed" } else { "" };
    let (kind, used_by) = (one.kind(), one.used_by());
    format!("{kind:?} {model} {owner} {used_by} {line}{removed}")
}

#[test]
fn everything_that_names_a_group() {
    let sources = odoo("19.0").module("shop", &["base"], CODE);
    let sources = with_data(sources, "shop", &[("views.xml", VIEWS)])
        .file("addons/shop/static/src/a/clerk.js", SCRIPT)
        .file("addons/shop/static/src/a/clerk.xml", COMPONENT);
    let view = sources.opened();
    let uses = group(&view, "shop.group_clerk").uses();
    let shown: Vec<_> = uses.iter().map(line).collect();
    assert_eq!(
        shown,
        [
            "Record ir.ui.menu shop.menu groups 6",
            "Record ir.actions.server shop.open group_ids 8",
            "Record ir.actions.server shop.open has_group 9",
            "Record ir.ui.view shop.form group_ids 12",
            "ViewPart ir.ui.view shop.form groups 15",
            "ViewPart ir.ui.view shop.form string 15",
            "ViewPart ir.ui.view shop.form string 16",
            "ViewPart ir.ui.view shop.form groups 18",
            "ViewPart ir.ui.view shop.form groups 19",
            "ViewPart ir.ui.view shop.form groups 20 removed",
            "Record ir.ui.view shop.page groups 25",
            "ViewPart ir.ui.view shop.page has_groups 26",
            "Record res.users shop.user group_ids 28",
            "Record res.users shop.user group_ids 29 removed",
            "Record ir.ui.menu shop.menu groups 30 removed",
            "Code - - has_group 6",
            "Code - inner ref 10",
            "Code - look user_has_groups 11",
            "Code - name string 14",
            "Code - name any_of 15",
            "Code - name _is_feature_enabled 16",
            "Script - - hasGroup 2",
            "Script - - hasGroup 6",
            "Script - - string 3",
            "Script - - has_group 2",
            "Script - - string 2",
        ]
    );
    let of_module = view.snapshot().module("shop").unwrap().group_uses();
    let far = of_module
        .iter()
        .filter(|one| one.group() == "shop.group_far");
    assert_eq!(far.map(line).collect::<Vec<_>>(), ["Script - - hasGroup 4"]);
    assert!(of_module.iter().all(|one| one.used_by() != "ref"));
}

#[test]
fn views_that_hide_a_field() {
    const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

    name = fields.Char()
    part_ids = fields.One2many('shop.part', 'thing_id')

class Part(models.Model):
    _name = 'shop.part'

    name = fields.Char()
    thing_id = fields.Many2one('shop.thing')
";
    const VIEWS: &str = r#"<odoo>
    <record id="form" model="ir.ui.view">
        <field name="model">shop.thing</field>
        <field name="arch" type="xml">
            <form>
                <field name="name" groups="base.group_user,!base.group_portal"/>
                <page name="more" groups="base.group_no_one"><field name="name"/></page>
                <field name="part_ids"><list><field name="name" groups="base.group_public"/></list></field>
            </form>
        </field>
    </record>
    <record id="heir" model="ir.ui.view">
        <field name="model">shop.thing</field>
        <field name="arch" type="xml">
            <xpath expr="//field[@name='part_ids']/list/field[@name='name']" position="attributes">
                <attribute name="groups">base.group_user</attribute>
            </xpath>
            <xpath expr="//field[@name='part_ids']" position="after">
                <field name="name" groups="base.group_user"/>
            </xpath>
            <field name="part_ids" position="before"><field name="name" groups="base.group_portal"/></field>
        </field>
    </record>
</odoo>"#;
    let sources = odoo("19.0").module("shop", &["base"], MODELS);
    let view = with_data(sources, "shop", &[("views.xml", VIEWS)]).opened();
    let shown = |name: &str| {
        let field = model(&view, name).field("name").found().unwrap();
        let uses = field.groups_in_views();
        let lines = uses.iter().map(|one| {
            let sign = if one.is_excluded() { "!" } else { "" };
            let line = one.extent().start_line();
            format!("{line} {sign}{} {}", one.group(), one.element().unwrap())
        });
        lines.collect::<Vec<_>>()
    };
    assert_eq!(
        shown("shop.thing"),
        [
            "6 base.group_user field name",
            "6 !base.group_portal field name",
            "7 base.group_no_one page more",
            "19 base.group_user field name",
            "21 base.group_portal field name",
        ]
    );
    assert_eq!(
        shown("shop.part"),
        [
            "8 base.group_public field name",
            "16 base.group_user field name"
        ]
    );
}
