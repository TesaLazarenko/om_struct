// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Who sees a field.

use om_struct::Visibility;

use super::{Shop, gaps, group, odoo, with_data};
use crate::sources::model;

const MODELS: &str = "
HIDDEN = {'groups': 'base.group_user'}
OPEN = {'string': 'Open'}

def options():
    return {'string': 'Any'}

def closed():
    return {'groups': 'base.group_user'}

class Thing(models.Model):
    _name = 'shop.thing'

    free = fields.Char()
    none = fields.Char(groups=None)
    nobody = fields.Char(groups='.')
    one = fields.Char(groups='base.group_user, base.group_portal')
    other = fields.Char(groups='!base.group_portal')
    both = fields.Char(groups='base.group_no_one,!base.group_public')
    computed = fields.Char(groups=','.join(models.GROUPS))
    constant = fields.Char(**HIDDEN)
    open_constant = fields.Char(**OPEN)
    harmless = fields.Char(**options())
    unclear = fields.Char(**closed())
";

fn opened() -> Shop {
    odoo("18.0").module("shop", &["base"], MODELS).opened()
}

fn visibility(shop: &Shop, field: &str) -> String {
    let field = model(shop, "shop.thing").field(field).found().unwrap();
    match field.visibility() {
        Visibility::Groups { any_of, none_of } => format!("{any_of:?} {none_of:?}"),
        other => format!("{other:?}"),
    }
}

#[test]
fn groups_of_fields() {
    let shop = opened();
    let ask = |field: &str| visibility(&shop, field);
    assert_eq!(ask("free"), "Everyone");
    assert_eq!(ask("none"), "Everyone");
    assert_eq!(ask("nobody"), "Nobody");
    assert_eq!(ask("one"), r#"["base.group_user", "base.group_portal"] []"#);
    assert_eq!(ask("other"), r#"[] ["base.group_portal"]"#);
    assert_eq!(ask("computed"), "Unknown");
}

#[test]
fn groups_that_come_with_two_stars() {
    let shop = opened();
    let ask = |field: &str| visibility(&shop, field);
    assert_eq!(ask("constant"), r#"["base.group_user"] []"#);
    assert_eq!(ask("open_constant"), "Everyone");
    assert_eq!(ask("harmless"), "Everyone");
    assert_eq!(ask("unclear"), "Unknown");
    let field = model(&shop, "shop.thing").field("unclear").found().unwrap();
    let found = field.visibility_gaps();
    assert_eq!(gaps(&found), ["ComputedRecord"]);
    assert_eq!(found[0].record(), Some("shop.thing.unclear"));
    assert_eq!(found[0].field(), Some("groups"));
}

#[test]
fn who_sees_a_field() {
    let shop = opened();
    let ask = |field: &str, groups: &[&str]| {
        let field = model(&shop, "shop.thing").field(field).found().unwrap();
        field.is_visible_to(groups).unwrap()
    };
    let user = ["base.group_user"];
    let portal = ["base.group_portal"];
    assert_eq!(ask("free", &[]), Some(true));
    assert_eq!(ask("nobody", &user), Some(false));
    assert_eq!(ask("one", &[]), Some(false));
    assert_eq!(ask("one", &user), Some(true));
    assert_eq!(ask("other", &user), Some(true));
    assert_eq!(ask("other", &portal), Some(false));
    assert_eq!(ask("computed", &user), None);
    assert_eq!(ask("both", &user), Some(false));
    let field = model(&shop, "shop.thing").field("one").found().unwrap();
    assert!(field.is_visible_to(&["shop.lost"]).is_err());
}

#[test]
fn a_method_that_decides_about_fields() {
    let models = format!("{MODELS}\n    def _has_field_access(self, field, operation): pass\n");
    let shop = odoo("19.0").module("shop", &["base"], &models).opened();
    let field = model(&shop, "shop.thing").field("free").found().unwrap();
    assert_eq!(gaps(&field.visibility_gaps()), ["AccessInCode"]);
}

#[test]
fn fields_of_a_group() {
    let shop = opened();
    let named = |xmlid: &str| {
        let fields = group(&shop, xmlid).fields();
        let fields = fields.iter().map(|field| {
            let sign = if field.is_excluded() { "!" } else { "" };
            format!("{sign}{}", field.field().name())
        });
        fields.collect::<Vec<_>>()
    };
    assert_eq!(named("base.group_portal"), ["one", "!other"]);
    assert_eq!(named("base.group_public"), ["!both"]);
    assert_eq!(named("base.group_user"), ["constant", "one"]);
}

#[test]
fn users_whose_groups_code_computes() {
    let ask = |field: &str, changed: &str, link: &str, user: &str| {
        let data = format!(
            r#"<odoo><record id="own" model="res.groups"/><record id="{changed}" model="res.groups">
                <field name="{link}" eval="[(4, x) for x in obj()]"/></record></odoo>"#
        );
        let sources = odoo("18.0").module("shop", &["base"], MODELS);
        let shop = with_data(sources, "shop", &[("groups.xml", &data)]).opened();
        let field = model(&shop, "shop.thing").field(field).found().unwrap();
        let found = field.visibility_gaps_for(&[user]).unwrap();
        let answer = field.is_visible_to(&[user]).unwrap();
        let expected: &[&str] = if answer.is_none() {
            &["ComputedRecord"]
        } else {
            &[]
        };
        assert_eq!(gaps(&found), expected);
        answer
    };
    let computed = |field| ask(field, "own", "implied_ids", "shop.own");
    assert_eq!(computed("one"), None);
    assert_eq!(computed("other"), None);
    assert_eq!(computed("both"), Some(false));
    assert_eq!(computed("free"), Some(true));
    let reversed = |field, group| ask(field, group, "implied_by_ids", "shop.own");
    assert_eq!(reversed("one", "base.group_portal"), None);
    assert_eq!(reversed("other", "base.group_portal"), None);
    assert_eq!(reversed("other", "base.group_public"), Some(true));
    assert_eq!(reversed("one", "base.group_public"), Some(false));
    let user = |field| ask(field, "shop.own", "implied_ids", "base.group_user");
    assert_eq!(user("one"), Some(true));
}

#[test]
fn a_method_that_decides_about_groups_of_users() {
    const USERS: &str = "
class Users(models.Model):
    _name = 'res.users'

    def has_group(self, group): return True
";
    let models = format!("{MODELS}{USERS}");
    let shop = odoo("19.0").module("shop", &["base"], &models).opened();
    let of_field = |name: &str| {
        let field = model(&shop, "shop.thing").field(name).found().unwrap();
        gaps(&field.visibility_gaps())
    };
    assert_eq!(of_field("one"), ["AccessInCode"]);
    assert_eq!(of_field("free"), [""; 0]);
}
