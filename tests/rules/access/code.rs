// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Code that decides about access or changes its records.

use om_struct::{Gap, Operation, View};

use super::{gaps, odoo, shop, with_data};
use crate::sources::{Sources, model};

const RULE: &str = r#"<odoo><record id="own" model="ir.rule">
    <field name="model_id" ref="model_shop_thing"/>
</record></odoo>"#;

const MODELS: &str = "
class Thing(models.Model):
    _name = 'shop.thing'

class Part(models.Model):
    _name = 'shop.part'
";

fn of_model(sources: Sources, name: &str) -> Vec<&'static str> {
    let view = sources.opened();
    gaps(&model(&view, name).access_gaps())
}

#[test]
fn hooks() {
    let sources = |hook: &str| {
        let sources = odoo("18.0").module("shop", &["base"], MODELS);
        sources
            .manifest(
                "shop",
                "{'depends': ['base'], 'data': ['rule.xml'], 'post_init_hook': 'after'}",
            )
            .file("addons/shop/rule.xml", RULE)
            .file(
                "addons/shop/__init__.py",
                "from . import models\nfrom .hooks import after\n",
            )
            .file("addons/shop/hooks.py", hook)
    };
    let named = "\
def after(env):
    change(env)

def change(env):
    env.ref('shop.own').write({'active': False})
";
    let of_records = ["RecordsChangedByCode"];
    assert_eq!(of_model(sources(named), "shop.thing"), of_records);
    assert_eq!(of_model(sources(named), "shop.part"), [""; 0]);
    let view = sources(named).opened();
    let gap = view.access_gaps().remove(0);
    assert_eq!(gap.line(), Some(1));
    assert_eq!(gap.path().unwrap().file_name().unwrap(), "hooks.py");
    let all = "def after(env):\n    env['ir.rule'].search([]).unlink()\n";
    assert_eq!(of_model(sources(all), "shop.part"), of_records);
    for branch in ["except ImportError:\n    pass\nelse", "finally"] {
        let body = all.replace('\n', "\n    ");
        let hook = format!("try:\n    import shop\n{branch}:\n    {body}\n");
        assert_eq!(of_model(sources(&hook), "shop.part"), of_records);
    }
    let unrelated = "def after(env):\n    env['shop.thing'].search([]).unlink()\n";
    assert_eq!(sources(unrelated).opened().access_gaps(), []);
}

#[test]
fn plain_changes_in_hooks() {
    const HOOK: &str = "\
def after(env):
    'Opens parts to everybody.'
    rule = env.ref('shop.own')
    rule.write({'domain_force': \"[('name', '=', 'x')]\"})
    groups = env.ref('base.group_portal') + env.ref('base.group_public')
    groups.write({'implied_ids': [(4, env.ref('shop.seller').id)]})
    env.ref('shop.off').active = False
    env.ref('shop.thing').active = False
    env.cr.execute('select 1')
";
    const DATA: &str = r#"<odoo>
        <record id="seller" model="res.groups"><field name="name">Seller</field></record>
        <record id="off" model="ir.rule">
            <field name="name">Off</field><field name="model_id" ref="model_shop_part"/>
        </record>
    </odoo>"#;
    let sources = |hook: &str| {
        odoo("18.0")
            .module("shop", &["base"], MODELS)
            .manifest(
                "shop",
                "{'depends': ['base'], 'data': ['rule.xml', 'data.xml'], 'post_init_hook': 'after'}",
            )
            .file("addons/shop/rule.xml", RULE)
            .file("addons/shop/data.xml", DATA)
            .file("addons/shop/__init__.py", &format!("from . import models\n{hook}"))
    };
    let view = sources(HOOK).opened();
    assert_eq!(view.access_gaps(), []);
    let record = |view: &View, id: &str| {
        let mut records = view.access_records();
        let found = records.find(|record| record.xmlid() == Some(id)).unwrap();
        let lines = found.definitions();
        let line = lines.first().unwrap().extent().start_line();
        (
            found.domain().map(str::to_owned),
            found.is_active(),
            found.switches().len(),
            line,
        )
    };
    let domain = Some("[('name', '=', 'x')]".to_owned());
    assert_eq!(record(&view, "shop.own"), (domain, Some(true), 0, 5));
    assert_eq!(record(&view, "shop.off"), (None, Some(false), 0, 8));
    for id in ["base.group_portal", "base.group_public"] {
        let group = view.group(id).found().unwrap();
        let implied = group.implied();
        assert!(
            implied
                .iter()
                .any(|link| link.group().xmlid() == "shop.seller")
        );
    }
    for rest in [
        "    if env.user:\n        rule.active = False\n",
        "    rule.unlink()\n",
        "    env.ref('shop.own').active = env.user.active\n",
    ] {
        let view = sources(&format!("{HOOK}{rest}")).opened();
        let gaps = |name| gaps(&model(&view, name).access_gaps());
        assert_eq!(gaps("shop.thing"), ["RecordsChangedByCode"], "{rest}");
        assert_eq!(gaps("shop.part"), [""; 0], "{rest}");
    }
    let maybe = HOOK.replace("    rule =", "    if env.user:\n        return\n    rule =");
    let view = sources(&maybe).opened();
    assert_eq!(record(&view, "shop.off").1, Some(true));
    assert_eq!(record(&view, "shop.off").2, 1);
}

#[test]
fn a_model_that_changes_rights_when_odoo_starts() {
    let models = format!(
        "{MODELS}
    def _register_hook(self):
        self.env.ref('shop.own').unlink()
"
    );
    let sources = odoo("18.0").module("shop", &["base"], &models);
    let sources = with_data(sources, "shop", &[("rule.xml", RULE)]);
    assert_eq!(of_model(sources, "shop.thing"), ["RecordsChangedByCode"]);
}

#[test]
fn a_call_in_a_file_of_data() {
    let call = r#"<odoo><function model="ir.rule" name="switch" eval="[ref('own')]"/></odoo>"#;
    let sources = || shop("18.0", &[("rule.xml", RULE), ("call.xml", call)]);
    assert_eq!(of_model(sources(), "shop.thing"), ["RecordsChangedByCode"]);
    assert_eq!(of_model(sources(), "shop.part"), [""; 0]);
}

#[test]
fn a_deleted_record() {
    let found = |tag: &str, name: &str| {
        let text = format!("<odoo>{tag}</odoo>");
        let sources = shop("18.0", &[("rule.xml", RULE), ("delete.xml", &text)]);
        of_model(sources, name)
    };
    let changed = ["RecordsChangedByCode"];
    let by_id = r#"<delete model="ir.rule" id="own"/>"#;
    assert_eq!(found(by_id, "shop.thing"), changed);
    assert_eq!(found(by_id, "shop.part"), [""; 0]);
    let by_search = r#"<delete model="ir.rule" search="[('name', 'like', 'x')]"/>"#;
    assert_eq!(found(by_search, "shop.part"), changed);
    let other = r#"<delete model="ir.ui.view" id="own"/>"#;
    assert_eq!(found(other, "shop.thing"), [""; 0]);
}

#[test]
fn methods_of_a_model() {
    let found = |version: &str, method: &str| {
        let models = format!("{MODELS}\n    def {method}\n");
        let sources = odoo(version).module("shop", &["base"], &models);
        let view = sources.opened();
        let part = model(&view, "shop.part").access_gaps();
        assert_eq!(model(&view, "shop.thing").access_gaps(), []);
        let part = part.iter().map(|gap| gap.method().unwrap().to_owned());
        part.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        found("17.0", "check_access_rule(self, operation): pass"),
        "check_access_rule"
    );
    assert_eq!(found("17.0", "_check_access(self, operation): pass"), "");
    assert_eq!(
        found("18.0", "_check_access(self, operation): pass"),
        "_check_access"
    );
    assert_eq!(
        found("20.0", "_access_domain(self, operation): pass"),
        "_access_domain"
    );
    assert_eq!(found("18.0", "_search(self, domain): return []"), "");
    assert_eq!(
        found(
            "18.0",
            "_search(self, domain): return self._own(self.env.is_superuser())"
        ),
        "_search"
    );
    assert_eq!(
        found(
            "18.0",
            "_search(self, domain): return self._filtered_access('read')"
        ),
        "_search"
    );
}

#[test]
fn methods_of_the_models_that_hold_rights() {
    let central = |body: &str| {
        let models = format!(
            "{MODELS}
class Rule(models.Model):
    _name = 'ir.rule'

    def _compute_domain(self, model_name, mode):
        {body}
"
        );
        odoo("18.0").module("shop", &["base"], &models)
    };
    let named = "return [] if model_name == 'shop.thing' else None";
    assert_eq!(of_model(central(named), "shop.thing"), ["AccessInCode"]);
    assert_eq!(of_model(central(named), "shop.part"), [""; 0]);
    assert_eq!(
        of_model(central("return []"), "shop.part"),
        ["AccessInCode"]
    );
}

#[test]
fn methods_that_refuse() {
    let models = format!(
        "{MODELS}
    def create(self, values):
        if not self.env.user.karma:
            raise AccessError('no')
        return super().create(values)

    def write(self, values):
        try:
            return super().write(values)
        except AccessError:
            return True

    @api.ondelete(at_uninstall=False)
    def _unlink_except_used(self):
        raise exceptions.AccessError('no')

    @api.constrains('name')
    def _check_name(self):
        raise ValidationError('no')

    def action(self):
        raise AccessError('no')

    def read(self, fields=None):
        self._check_reader()
        return super().read(fields)

    def _check_reader(self):
        if not self.env.user.karma:
            raise AccessError('no')
"
    );
    let sources = odoo("18.0").module("shop", &["base"], &models);
    let view = sources.opened();
    let part = model(&view, "shop.part");
    let methods = |gaps: Vec<Gap>| {
        let names = gaps.iter().map(|gap| gap.method().unwrap().to_owned());
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        methods(part.access_gaps()),
        "_unlink_except_used create read"
    );
    let decided = |operation| {
        let decision = part.decision(operation, &["base.group_user"]).unwrap();
        methods(decision.gaps().to_vec())
    };
    assert_eq!(decided(Operation::Create), "create");
    assert_eq!(decided(Operation::Unlink), "_unlink_except_used");
    assert_eq!(decided(Operation::Read), "read");
    assert_eq!(decided(Operation::Write), "");
}

#[test]
fn hooks_that_replace_links() {
    const DATA: &str = r#"<odoo>
        <record id="seller" model="res.groups"><field name="name">Seller</field>
            <field name="implied_ids" eval="[(4, ref('base.group_portal'))]"/></record>
        <record id="own" model="ir.rule">
            <field name="model_id" ref="model_shop_thing"/>
            <field name="groups" eval="[(4, ref('seller'))]"/>
        </record>
    </odoo>"#;
    let after = |change: &str| {
        let hook = format!("from . import models\n\ndef after(env):\n    {change}\n");
        let view = odoo("18.0")
            .module("shop", &["base"], MODELS)
            .manifest(
                "shop",
                "{'depends': ['base'], 'data': ['data.xml'], 'post_init_hook': 'after'}",
            )
            .file("addons/shop/data.xml", DATA)
            .file("addons/shop/__init__.py", &hook)
            .opened();
        assert_eq!(view.access_gaps(), [], "{change}");
        let rule = view.access_records().next().unwrap();
        let groups: Vec<_> = rule.groups().map(str::to_owned).collect();
        let seller = super::group(&view, "shop.seller");
        (
            groups.join(" "),
            super::ids(&seller.all_implied()).join(" "),
        )
    };
    let expected = |groups: &str, implied: &str| (groups.to_owned(), implied.to_owned());
    let (seller, portal) = ("shop.seller", "base.group_portal");
    assert_eq!(
        after("env.ref('shop.own').groups = env.ref('base.group_public')"),
        expected("base.group_public", portal)
    );
    assert_eq!(
        after(
            "env.ref('shop.own').write({'groups': env.ref('shop.seller') + env.ref('base.group_public')})"
        ),
        expected("shop.seller base.group_public", portal)
    );
    assert_eq!(
        after("env.ref('shop.own').write({'groups': False})"),
        expected("", portal)
    );
    assert_eq!(
        after("env.ref('shop.seller').implied_ids = env.ref('base.group_public')"),
        expected(seller, "base.group_public")
    );
    assert_eq!(
        after("env.ref('shop.seller').implied_ids = None"),
        expected(seller, "")
    );
}

#[test]
fn a_hook_that_switches_a_setting_on() {
    const DATA: &str = r#"<odoo>
        <record id="seller" model="res.groups"><field name="name">Seller</field></record>
        <record id="other" model="res.groups"><field name="name">Other</field></record>
    </odoo>"#;
    const SETTINGS: &str = "
class Settings(models.TransientModel):
    _name = 'res.config.settings'

    group_seller = fields.Char(implied_group='shop.seller')
";
    const HOOK: &str = "from . import models

def after(env):
    env['res.config.settings'].create({'group_seller': True}).execute()
";
    let view = odoo("19.0")
        .module("shop", &["base"], &format!("{MODELS}{SETTINGS}"))
        .manifest(
            "shop",
            "{'depends': ['base'], 'data': ['data.xml'], 'post_init_hook': 'after'}",
        )
        .file("addons/shop/data.xml", DATA)
        .file("addons/shop/__init__.py", HOOK)
        .opened();
    let of_group = |id: &str| gaps(&view.group(id).found().unwrap().gaps());
    assert_eq!(of_group("shop.seller"), ["RecordsChangedByCode"]);
    assert_eq!(of_group("base.group_user"), ["RecordsChangedByCode"]);
    assert_eq!(of_group("shop.other"), [""; 0]);
    assert_eq!(gaps(&model(&view, "shop.part").access_gaps()), [""; 0]);
}

#[test]
fn a_hook_behind_imports_in_circles() {
    let names: Vec<_> = (0..12).map(|number| format!("part{number}")).collect();
    let imports = |own: &str| {
        let others = names.iter().filter(|name| **name != own);
        let lines: Vec<_> = others
            .map(|name| format!("from .{name} import *"))
            .collect();
        lines.join("\n")
    };
    let mut sources = odoo("19.0")
        .module("shop", &["base"], MODELS)
        .manifest("shop", "{'depends': ['base'], 'post_init_hook': 'after'}")
        .file("addons/shop/__init__.py", &imports(""));
    for name in &names {
        sources = sources.file(&format!("addons/shop/{name}.py"), &imports(name));
    }
    assert_eq!(sources.opened().access_gaps(), []);
}
