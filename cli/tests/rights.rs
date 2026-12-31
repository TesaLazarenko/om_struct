// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct check` over files with groups and access rights that Odoo refuses or ignores.

#[cfg(test)]
#[path = "../../tests/rules/sources.rs"]
#[expect(
    dead_code,
    reason = "shared with the tests of the library, which use the rest"
)]
mod sources;

use om_struct_cli::run;

use self::sources::Sources;

const MODELS: &str = "
class Thing(models.Model):
    _name = 'mine.thing'

    name = fields.Char()
    user_id = fields.Many2one('res.users')
";
const USERS: &str = "
class Users(models.Model):
    _name = 'res.users'

    login = fields.Char()
    company_id = fields.Many2one('res.company')

    def has_group(self, group): pass

class Company(models.Model):
    _name = 'res.company'

    name = fields.Char()

class Groups(models.Model):
    _name = 'res.groups'

    name = fields.Char()

class Action(models.Model):
    _name = 'ir.actions.server'

    group_ids = fields.One2many('res.groups')

class Rule(models.Model):
    _name = 'ir.rule'

    name = fields.Char()
    model_id = fields.Many2one('ir.model')
    domain_force = fields.Text()
    groups = fields.Many2many('res.groups')
    perm_read = fields.Boolean()
    perm_write = fields.Boolean()
    perm_create = fields.Boolean()
    perm_unlink = fields.Boolean()

    def _eval_context(self): pass

class ModelAccess(models.Model):
    _name = 'ir.model.access'

    name = fields.Char()
    model_id = fields.Many2one('ir.model')
    group_id = fields.Many2one('res.groups')
    perm_read = fields.Boolean()
    perm_write = fields.Boolean()
    perm_create = fields.Boolean()
    perm_unlink = fields.Boolean()

class Access(models.Model):
    _name = 'ir.access'

    name = fields.Char()
    model_id = fields.Many2one('ir.model')
    group_id = fields.Many2one('res.groups')
    operation = fields.Char()
    for_read = fields.Boolean()
    domain = fields.Char()
";
const GROUPS: &str = r#"<odoo>
    <record id="group_clerk" model="res.groups"><field name="name">Clerk</field></record>
</odoo>"#;
const HEADER: &str =
    "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\n";
const RIGHT: &str = "access,a,model_mine_thing,group_clerk,1,1,1,1\n";

/// What the check says about files of the module `mine`, without files and lines.
#[cfg(test)]
fn problems_of(version: &str, files: &[(&str, &str)], models: &str) -> Vec<String> {
    let mut sources = Sources::new(version)
        .module("users", &[], USERS)
        .module("mine", &["users"], models)
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .file("addons/mine/security/groups.xml", GROUPS);
    let mut data = vec!["'security/groups.xml'".to_owned()];
    for (name, text) in files {
        sources = sources.file(&format!("addons/mine/{name}"), text);
        data.push(format!("'{name}'"));
    }
    let data = data.join(", ");
    let manifest = format!("{{'name': 'Mine', 'depends': ['users'], 'data': [{data}]}}");
    let sources = sources.manifest("mine", &manifest);
    let words = ["check", "mine"].map(str::to_owned);
    let output = run(&words, &sources.path(""), None).text;
    let findings = output.lines().skip(1).filter_map(|line| {
        let (place, finding) = line.split_once("  ")?;
        place.contains(':').then(|| finding.to_owned())
    });
    findings.take_while(|line| !line.is_empty()).collect()
}

#[cfg(test)]
fn table(lines: &str) -> Vec<String> {
    let text = format!("{HEADER}{RIGHT}{lines}");
    problems_of("19.0", &[("security/ir.model.access.csv", &text)], MODELS)
}

#[test]
fn a_right_table_is_silent() {
    assert_eq!(
        table("b,b,model_mine_thing,group_clerk,yes,False,0,\n"),
        [""; 0]
    );
}

#[test]
fn values_in_tables() {
    let cases = [
        (
            "b,b,mine.thing,group_clerk,1,0,0,0",
            "model_id:id: mine.thing is not the id of a model, which is model_ and the name with _ for every dot; similar: mine.model_mine_thing",
        ),
        (
            "b,b,mine_thing,group_clerk,1,0,0,0",
            "model_id:id: mine.mine_thing is not the id of a model, which is model_ and the name with _ for every dot; similar: mine.model_mine_thing",
        ),
        (
            "b,b,model_mine.thing,group_clerk,1,0,0,0",
            "model_id:id: model_mine.thing is not the id of a model, which is model_ and the name with _ for every dot; similar: mine.model_mine_thing",
        ),
        (
            "b,b,model_mine_thing,group_clerk,x,0,0,0",
            "perm_read: x is not true or false; write 1 or 0",
        ),
        (
            "b,,model_mine_thing,group_clerk,1,0,0,0",
            "no value for name, which Odoo requires",
        ),
        (
            "b,b,,group_clerk,1,0,0,0",
            "no value for model_id, which Odoo requires",
        ),
        (
            "access,b,model_mine_thing,group_clerk,1,0,0,0",
            "mine.access is already on line 2, this record replaces its values",
        ),
    ];
    for (line, problem) in cases {
        assert_eq!(table(&format!("{line}\n")), [problem], "{line}");
    }
}

#[test]
fn a_column_of_ids_without_id() {
    let text = "id,name,model_id:id,group_id,perm_read\nb,b,model_mine_thing,mine.group_clerk,1\n";
    let found = problems_of("19.0", &[("security/ir.model.access.csv", text)], MODELS);
    assert_eq!(
        found,
        ["group_id: mine.group_clerk is an external id, so name the column group_id:id"]
    );
}

#[test]
fn the_name_of_a_table_is_a_model() {
    let text = format!("{HEADER}{RIGHT}");
    let found = problems_of("19.0", &[("security/access.csv", &text)], MODELS);
    assert!(found.contains(
        &"data: security/access.csv: the name of the file tells the model of its lines, but there is no model access; similar: ir.access, ir.model.access"
            .to_owned()
    ), "{found:?}");
}

#[cfg(test)]
fn rule(version: &str, domain: &str) -> Vec<String> {
    let domain = domain.replace('&', "&amp;").replace('<', "&lt;");
    let (model, field, more) = if version == "20.0" {
        (
            "ir.access",
            "domain",
            r#"<field name="operation">crud</field><field name="group_id" ref="group_clerk"/>"#,
        )
    } else {
        ("ir.rule", "domain_force", "")
    };
    let text = format!(
        r#"<odoo><record id="rule" model="{model}">
<field name="name">r</field><field name="model_id" ref="model_mine_thing"/>{more}
<field name="{field}">{domain}</field></record></odoo>"#
    );
    let table = format!("{HEADER}{RIGHT}");
    let mut files = vec![("security/rules.xml", &*text)];
    if version != "20.0" {
        files.push(("security/ir.model.access.csv", &table));
    }
    problems_of(version, &files, MODELS)
}

#[test]
fn right_domains_are_silent() {
    let domains = [
        "[]",
        "[(1, '=', 1)]",
        "['|', ('user_id', '=', False), ('user_id', '=', user.id)]",
        "[('user_id.company_id', 'in', company_ids + [False])]",
        "['&', '!', ('name', '=', 1), ('user_id', 'any', [('login', '=', user.company_id.name)])]",
        "[('name', 'in', [one.name for one in user.company_id])] if user.company_id else []",
        "['&', *[('name', '=', 'a')]]",
        "['|', ('name', '=', 'a')] + [('name', '=', 'b')]",
        "['|'] + [('name', '=', 'a'), ('name', '=', 'b')]",
        "['&', ('name', '=', 1)] + ([('name', '=', 2)] if user.id else [('name', '=', 3)])",
        "[('user_id', 'in', [user.company_id.id]), ('name', '=', str(company_id))]",
    ];
    for version in ["17.0", "19.0", "20.0"] {
        for domain in domains {
            assert_eq!(rule(version, domain), [""; 0], "{version} {domain}");
        }
    }
    assert_eq!(rule("18.0", "[('name', '=', time.time())]"), [""; 0]);
    assert_eq!(rule("19.0", "(('name', '=', 'a'),)"), [""; 0]);
    assert_eq!(rule("19.0", "[('name', 'ILIKE', 'a')]"), [""; 0]);
    assert_eq!(rule("20.0", "[('name', 'ILIKE', 'a')]").len(), 1);
    assert_eq!(rule("20.0", "[('user_id', 'access', 'read')]"), [""; 0]);
}

#[test]
fn wrong_domains() {
    let cases = [
        ("[('user_id', '=', uid)]", "no name uid; write user.id"),
        (
            "[('user_id', '=', usr.id)]",
            "no name usr; a domain may use user, company_id and company_ids",
        ),
        (
            "[('user_id', '=', user.compani_id.id)]",
            "res.users has no compani_id; similar: company_id",
        ),
        (
            "[('user_id', '=', user.company_id.nam)]",
            "res.company has no nam; similar: name",
        ),
        (
            "[('user_id', '=')]",
            "a condition has 3 parts, a field, an operator and a value, but here is 2",
        ),
        (
            "['&', ('name', '=', 1)]",
            "1 more condition must follow the signs & | !",
        ),
        (
            "user.id and ['|', ('name', '=', 1)] or []",
            "1 more condition must follow the signs & | !",
        ),
        (
            "['and', ('name', '=', 1)]",
            "'and' is not a condition nor one of & | !",
        ),
        (
            "[('name', 'likes', 1)]",
            "no operator 'likes'; similar: like, =like, ilike",
        ),
        (
            "[('user_id', 'any', [('login', 'is', 1)])]",
            "no operator 'is'; similar: in",
        ),
        (
            "('user_id', '=', user.id)",
            "one condition is not a domain: write a list of them, [(…)]",
        ),
        (
            "[('user_id', 'any!', [('login', '=', 'x')])]",
            "no operator 'any!'; similar: any",
        ),
    ];
    for (domain, problem) in cases {
        assert_eq!(
            rule("19.0", domain),
            [format!("domain_force: {problem}")],
            "{domain}"
        );
        assert_eq!(
            rule("20.0", domain),
            [format!("domain: {problem}")],
            "{domain}"
        );
    }
    assert_eq!(
        rule("20.0", "[('user_id', 'access', 'reed')]"),
        ["domain: 'access' needs read, write, create or unlink, not 'reed'"]
    );
    assert_eq!(rule("19.0", "[('user_id', 'access', 'read')]").len(), 1);
}

#[test]
fn a_name_that_a_module_adds_to_domains() {
    let text = r#"<odoo><record id="rule" model="ir.rule"><field name="model_id" ref="model_mine_thing"/>
<field name="domain_force">[('name', '=', website)]</field></record></odoo>"#;
    let table = format!("{HEADER}{RIGHT}");
    let files = [
        ("security/rules.xml", text),
        ("security/ir.model.access.csv", &*table),
    ];
    let found = |context: &str| {
        let models = format!(
            "{MODELS}
class Rule(models.Model):
    _inherit = 'ir.rule'

    def _eval_context(self):
        {context}
"
        );
        problems_of("19.0", &files, &models).len()
    };
    let known = [
        "return dict(super()._eval_context(), website=1)",
        "return {**super()._eval_context(), 'website': 1}",
        "context = super()._eval_context()\n        context['website'] = 1\n        return context",
        "context = super()._eval_context()\n        context.update(website = 1)\n        return context",
    ];
    for context in known {
        assert_eq!(found(context), 0, "{context}");
    }
    let website = "website = self.env.company\n        return super()._eval_context()";
    assert_eq!(found(website), 1);
    assert_eq!(problems_of("19.0", &files, MODELS).len(), 1);
}

#[test]
fn names_in_eval() {
    let text = r#"<odoo><record id="b" model="ir.model.access">
<field name="name">b</field><field name="model_id" ref="model_mine_thing"/>
<field name="group_id" ref="group_clerk"/>
<field name="perm_read" eval="Tru"/><field name="perm_write" eval="True"/></record></odoo>"#;
    let found = problems_of("19.0", &[("security/access.xml", text)], MODELS);
    assert_eq!(found, ["perm_read: eval knows no name Tru"]);
}

#[test]
fn groups_that_do_not_exist() {
    let views = r#"<odoo>
<menuitem id="menu" groups="group_clerk,group_clrk"/>
<record id="open" model="ir.actions.server"><field name="group_ids" eval="[(4, ref('group_none'))]"/></record>
<record id="act" model="ir.actions.server"><field name="code">if env.user.has_group('mine.group_z'): pass</field></record>
<record id="form" model="ir.ui.view"><field name="arch" type="xml"><form><a groups="mine.group_x"/></form></field></record>
</odoo>"#;
    let models = format!(
        "{MODELS}
    def act(self):
        self.env.user.has_group('mine.group_clerk')
        self.env.user.has_group('mine.group_y')
        self.env.user.has_group('mine.group_clerk' if self._name == 'mine.thing' else 'mine.group_v')
"
    );
    let table = format!("{HEADER}{RIGHT}");
    let files = [
        ("views.xml", views),
        ("security/ir.model.access.csv", &*table),
    ];
    let found = problems_of("19.0", &files, &models);
    let named: Vec<_> = found
        .iter()
        .map(|line| line.split(';').next().unwrap())
        .collect();
    assert_eq!(
        named,
        [
            "has_group: no group mine.group_y",
            "has_group: no group mine.group_v",
            "groups: no group mine.group_clrk",
            "group_ids: no group mine.group_none",
            "has_group: no group mine.group_z",
            "groups: no group mine.group_x",
        ]
    );
}

#[test]
fn groups_in_scripts() {
    let script = "
// user.hasGroup('mine.group_a')
/* user.hasGroup('mine.group_b') */
user.hasGroup(`mine.group_${kind}`) || user.hasGroup('mine.group_' + kind);
const text = \"é hasGroup('\";
user.hasGroup('mine.group_c');
";
    let sources = Sources::new("19.0")
        .module("users", &[], USERS)
        .module("mine", &["users"], "")
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .file("addons/mine/static/src/a.js", script);
    let words = ["check", "mine"].map(str::to_owned);
    let text = run(&words, &sources.path(""), None).text;
    let found: Vec<_> = text
        .lines()
        .filter(|line| line.contains("hasGroup"))
        .collect();
    assert_eq!(found.len(), 1, "{text}");
    assert!(found[0].contains("a.js:6  hasGroup: no group mine.group_c"));
}

#[test]
fn names_of_groups_without_a_module() {
    let views = r#"<odoo><menuitem id="menu" groups="group_clerk"/>
<record id="form" model="ir.ui.view"><field name="arch" type="xml">
    <form><field name="name" groups="group_clerk"/></form>
</field></record></odoo>"#;
    let models = format!(
        "{MODELS}    code = fields.Char(groups='group_clerk')

    def run(self):
        self.env.ref('something')
        return self.env.user.has_group('group_clerk')
"
    );
    let table = format!("{HEADER}{RIGHT}");
    let files = [
        ("views.xml", views),
        ("security/ir.model.access.csv", &*table),
    ];
    let mut found = problems_of("19.0", &files, &models);
    found.sort();
    let needs = "group_clerk needs the name of its module before it; similar: mine.group_clerk";
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().all(|line| line.ends_with(needs)), "{found:?}");
}

#[test]
fn groups_in_domains() {
    let domain = |group: &str| format!("[] if user.has_group('{group}') else [('name', '=', 1)]");
    assert_eq!(rule("19.0", &domain("mine.group_clerk")), [""; 0]);
    assert_eq!(
        rule("19.0", &domain("mine.group_clrk")),
        ["domain_force: no group mine.group_clrk; similar: mine.group_clerk"]
    );
}

#[test]
fn rows_with_another_number_of_cells() {
    let cases = [
        (
            "b,b,model_mine_thing,group_clerk,1,1,1",
            "7 cells, the header has 8: nothing is left for perm_unlink",
        ),
        (
            "b,model_mine_thing,group_clerk,1,1,1,1",
            "7 cells, the header has 8: nothing is left for perm_unlink",
        ),
        (
            "b,b,model_mine_thing,group_clerk,1,1,1,1,1",
            "9 cells, the header has 8: values are in wrong columns or lost",
        ),
    ];
    for (line, problem) in cases {
        assert_eq!(table(&format!("{line}\n")), [problem], "{line}");
    }
    assert_eq!(
        table("b,b,model_mine_thing,group_clerk,1,1,1,1,\n"),
        [""; 0]
    );
}

#[test]
fn a_column_of_models_without_id() {
    let text = "id,name,model_id,group_id:id,perm_read\nb,b,model_mine_thing,group_clerk,1\n";
    let found = problems_of("19.0", &[("security/ir.model.access.csv", text)], MODELS);
    let advice = "model_id: model_mine_thing is an external id, so name the column model_id:id";
    assert!(found.contains(&advice.to_owned()), "{found:?}");
}

#[test]
fn a_model_whose_name_looks_like_an_id() {
    let models = "class Thing(models.Model):\n    _name = 'mine.model_thing'\n";
    let text = "id,name,model_id,group_id:id,operation\nb,b,mine.model_thing,group_clerk,crud\n";
    let found = problems_of("20.0", &[("security/ir.access.csv", text)], models);
    assert_eq!(found, [""; 0]);
}

#[test]
fn a_field_of_a_parent_that_the_group_may_not_read() {
    let models = "
class Whole(models.Model):
    _name = 'mine.whole'

    title = fields.Char()
    code = fields.Char()

class Thing(models.Model):
    _name = 'mine.thing'
    _inherits = {'mine.whole': 'whole_id'}

    whole_id = fields.Many2one('mine.whole')
    code = fields.Char(related='whole_id.code')
";
    let table = format!("{HEADER}{RIGHT}");
    let manifest = "{'name': 'Mine', 'depends': ['users'], 'data': ['security/groups.xml', 'security/ir.model.access.csv']}";
    let sources = Sources::new("19.0")
        .module("users", &[], USERS)
        .module("mine", &["users"], models)
        .manifest("mine", manifest)
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .file("addons/mine/security/groups.xml", GROUPS)
        .file("addons/mine/security/ir.model.access.csv", &table);
    let words = "access mine.thing title code --group mine.group_clerk -m mine";
    let words: Vec<_> = words.split(' ').map(str::to_owned).collect();
    let text = run(&words, &sources.path(""), None).text;
    let found: Vec<_> = text
        .lines()
        .filter(|line| line.contains("mine.thing."))
        .collect();
    assert_eq!(
        found,
        [
            "mine.thing.title  cannot be read by mine.group_clerk: it is a field of mine.whole, and read on mine.whole is closed, seen from mine",
            "mine.thing.code  visible to mine.group_clerk, seen from mine",
        ]
    );
}

#[test]
fn links_that_a_module_adds_to_groups() {
    let groups = r#"<odoo>
<record id="group_clerk" model="res.groups"><field name="name">Clerk</field></record>
<record id="group_chief" model="res.groups"><field name="name">Chief</field>
    <field name="implied_ids" eval="[(4, ref('group_clerk'))]"/></record>
<record id="group_low" model="res.groups"><field name="name">Low</field>
    <field name="implied_ids" eval="[(4, ref('group_clerk'))]"/>
    <field name="implied_by_ids" eval="[(4, ref('group_chief'))]"/></record>
</odoo>"#;
    let sources = Sources::new("19.0")
        .module("users", &[], USERS)
        .module("mine", &["users"], MODELS)
        .manifest(
            "mine",
            "{'name': 'Mine', 'depends': ['users'], 'data': ['groups.xml']}",
        )
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
        .file("addons/mine/groups.xml", groups);
    let words = ["group", "--from", "mine", "-m", "mine"].map(str::to_owned);
    let text = run(&words, &sources.path(""), None).text;
    let found: Vec<_> = text
        .lines()
        .skip(1)
        .filter_map(|line| line.split("  [").next())
        .collect();
    assert_eq!(
        found,
        [
            r#"mine.group_chief  "Chief"  implies mine.group_clerk, mine.group_low"#,
            r#"mine.group_clerk  "Clerk""#,
            r#"mine.group_low  "Low"  implies mine.group_clerk  implied by mine.group_chief"#,
        ]
    );
}

#[test]
fn records_of_other_modules_that_do_not_exist() {
    let text = r#"<odoo>
<record id="users.group_clrk" model="res.groups"><field name="name">Clerk</field></record>
<record id="mine.group_clerk" model="res.groups"><field name="name">Clerk</field></record>
<record id="users.rule" model="ir.rule"><field name="name">Rule</field></record>
<record id="users.group_new" model="res.groups" forcecreate="1"><field name="name">New</field></record>
</odoo>"#;
    let table = format!("{HEADER}{RIGHT}");
    let files = [("a.xml", text), ("security/ir.model.access.csv", &*table)];
    let found = problems_of("19.0", &files, MODELS);
    assert_eq!(
        found,
        [
            "no group users.group_clrk; similar: users.group_new, mine.group_clerk",
            "no record users.rule to change",
        ]
    );
}

#[test]
fn translated_names() {
    let text = r#"<odoo><record id="group_new" model="res.groups">
<field name="name">New</field><field name="name@uk">Нова</field></record></odoo>"#;
    let table = format!("{HEADER}{RIGHT}");
    let files = [("a.xml", text), ("security/ir.model.access.csv", &*table)];
    assert_eq!(problems_of("19.0", &files, MODELS), [""; 0]);
    assert_eq!(
        problems_of("18.0", &files, MODELS),
        ["res.groups has no name@uk; similar: name, _name"]
    );
}

#[test]
fn rules_that_odoo_refuses() {
    let table = format!("{HEADER}{RIGHT}");
    let found = |fields: &str| {
        let text = format!(
            r#"<odoo><record id="rule" model="ir.rule"><field name="name">r</field>
<field name="model_id" ref="model_mine_thing"/>{fields}</record></odoo>"#
        );
        let files = [
            ("security/rules.xml", &*text),
            ("security/ir.model.access.csv", &table),
        ];
        problems_of("19.0", &files, MODELS)
    };
    let off = |names: &[&str]| -> String {
        let fields = names
            .iter()
            .map(|name| format!(r#"<field name="perm_{name}" eval="False"/>"#));
        fields.collect()
    };
    assert_eq!(found(&off(&["read", "write", "create"])), [""; 0]);
    assert_eq!(
        found(&off(&["read", "write", "create", "unlink"])),
        ["all of perm_read, perm_write, perm_create and perm_unlink are off, which Odoo refuses"]
    );
    assert_eq!(
        found(r#"<field name="groups" ref="group_clerk"/>"#),
        ["groups: a list of groups takes eval=\"[(4, ref('mine.group_clerk'))]\", not ref"]
    );
}

#[test]
fn flags_give_the_operation_of_a_grant() {
    let found = |fields: &str| {
        let text = format!(
            r#"<odoo><record id="grant" model="ir.access"><field name="name">g</field>
<field name="model_id" ref="model_mine_thing"/><field name="group_id" ref="group_clerk"/>{fields}</record></odoo>"#
        );
        problems_of("20.0", &[("security/access.xml", &text)], MODELS)
    };
    assert_eq!(found(r#"<field name="for_read" eval="True"/>"#), [""; 0]);
    assert_eq!(found(""), ["no value for operation, which Odoo requires"]);
}
