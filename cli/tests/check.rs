// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! `om-struct check` over small modules: arguments of ORM methods, code outside of models, and what
//! must stay silent.

#[cfg(test)]
#[path = "../../tests/rules/sources.rs"]
#[expect(
    dead_code,
    reason = "shared with the tests of the library, which use the rest"
)]
mod sources;

use om_struct_cli::{Output, run};

use self::sources::Sources;

/// Methods of the real ORM that the tiny one does not have.
const TOOLS: &str = "
class Base(models.AbstractModel):
    _inherit = 'base'

    def filtered(self, func): pass
    def mapped(self, func): pass
    def sorted(self, key=None, reverse=False): pass
    def sudo(self, flag=True): pass
    def search(self, domain, offset=0, limit=None, order=None): pass
    def search_read(self, domain=None, fields=None): pass
    def _read_group(self, domain, groupby=(), aggregates=()): pass

class Module(models.Model):
    _name = 'ir.module.module'

    state = fields.Char()

    def _get(self, name): pass
";
const SALE: &str = "
class Order(models.Model):
    _name = 'sale.order'

    name = fields.Char()
    amount = fields.Float()
    line_ids = fields.One2many('sale.line', 'order_id')

    def create(self, vals_list):
        for vals in vals_list:
            vals.pop('template', None)
        return super().create(vals_list)

class Line(models.Model):
    _name = 'sale.line'

    order_id = fields.Many2one('sale.order')
";
const STOCK: &str = "
class Place(models.Model):
    _name = 'stock.place'

    code = fields.Char()

class Order(models.Model):
    _inherit = 'sale.order'

    place_id = fields.Many2one('stock.place')
";

fn shop() -> Sources {
    Sources::new("19.0")
        .module("tools", &[], TOOLS)
        .module("sale", &["tools"], SALE)
        .module("stock", &["sale"], STOCK)
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
}

fn ask(sources: &Sources, words: &str) -> Output {
    let words: Vec<_> = words.split(' ').map(str::to_owned).collect();
    run(&words, &sources.path(""), None)
}

/// The findings in the module `mine` with this code, without files and lines.
fn problems(models: &str) -> Vec<String> {
    problems_in(&shop().module("mine", &["sale"], models))
}

fn problems_in(sources: &Sources) -> Vec<String> {
    let output = ask(sources, "check mine");
    let findings = output
        .text
        .lines()
        .skip(1)
        .take_while(|line| line.contains(".py:"));
    findings
        .filter_map(|line| Some(line.split_once("  ")?.1.to_owned()))
        .collect()
}

fn method(code: &str) -> String {
    format!(
        "\nclass Mine(models.Model):\n    _inherit = 'sale.order'\n\n    def act(self):\n{code}"
    )
}

#[test]
fn names_in_arguments_are_checked_wherever_they_are() {
    let cases = [
        ("self.search(domain=[('a1', '=', 1)])", "search('a1')"),
        ("self.search_read([('a2', '=', 1)])", "search_read('a2')"),
        ("self.search_read([], ['a3'])", "search_read('a3')"),
        ("self.read(['name', 'a4'])", "read('a4')"),
        ("self.search([], order='name, a5 desc')", "search('a5')"),
        ("self.sorted('a6')", "sorted('a6')"),
        (
            "self._read_group([], ['a7'], ['__count'])",
            "_read_group('a7')",
        ),
        (
            "self._read_group([], ['name'], ['a8:sum'])",
            "_read_group('a8')",
        ),
        ("self.search(Domain('a9', '=', 1))", "search('a9')"),
        (
            "self.search(Domain.AND([[('b1', '=', 1)]]))",
            "search('b1')",
        ),
        ("self.search([] + [('b2', '=', 1)])", "search('b2')"),
        (
            "self.search([('line_ids', 'any', [('b3', '=', 1)])])",
            "search('b3')",
        ),
        ("self.write(vals={'b4': 1})", "write('b4')"),
        ("self.create(dict(b5=1))", "create('b5')"),
        (
            "self.write({'line_ids': [(0, 0, {'b6': 1})]})",
            "write('b6')",
        ),
        (
            "self.write({'line_ids': [Command.create({'b7': 1})]})",
            "write('b7')",
        ),
        (
            "self.write({'line_ids': [Command.update(1, {'b8': 1})]})",
            "write('b8')",
        ),
    ];
    for (code, expected) in cases {
        let found = problems(&method(&format!("        {code}\n")));
        assert_eq!(found.len(), 1, "{code}: {found:?}");
        assert!(found[0].starts_with(expected), "{code}: {found:?}");
    }
}

#[test]
fn right_arguments_are_silent() {
    let code = "
        self.search(['|', ('name', '=', 1), ('line_ids.order_id', 'any', [('amount', '>', 1)])])
        self.search(~Domain('name', '=', 1) & Domain([('amount', '=', 1)]), order='amount desc, id')
        self._read_group([], ['create_date:month'], ['__count', 'amount:sum'])
        self.write({'line_ids': [Command.link(1), (6, 0, [1]), (0, 0, {'order_id': 1})]})
        self.create({'template': 1, 'name': 'x'})
        self.sorted(lambda order: order.amount)
";
    assert_eq!(problems(&method(code)), [""; 0]);
}

#[test]
fn parameters_of_fields_name_fields_and_methods() {
    let models = "
class Mine(models.Model):
    _name = 'mine'
    _order: str = 'c1'
    _parent_name = 'c2'
    _rec_names_search = ('c3',)

    amount = fields.Monetary(currency_field='c4')
    kind = fields.Selection(selection='_c5')
    any_id = fields.Many2oneReference(model_field='c6')
    order_id = fields.Many2one('sale.order', domain=[('c7', '=', 1)])
    other_id = fields.Many2one('sale.order', domain=\"[('c8', '=', name), ('name', '=', 1)]\")
    third_id = fields.Many2one('sale.order', domain=lambda self: [('c9', '=', 1)])
";
    let found = problems(models);
    for name in 1..=9 {
        let has = found.iter().any(|text| text.contains(&format!("c{name}")));
        assert!(has, "c{name}: {found:?}");
    }
    assert!(found[0].starts_with("mine: no grants"), "{found:?}");
    assert_eq!(found.len(), 10, "{found:?}");
}

#[test]
fn a_question_about_a_name_covers_every_use_of_it() {
    let uses = "
            self.place_id
            self.mapped('place_id.code')
            self.filtered('place_id')
            self.search([('place_id.code', '=', 1)])
            self.write({'place_id': 1})
            self.env['stock.place']
";
    for question in [
        "'place_id' in self._fields",
        "hasattr(self, 'place_id')",
        "self.env['ir.module.module']._get('stock').state == 'installed'",
        "'stock.place' in self.env",
    ] {
        let found = problems(&method(&format!("        if {question}:{uses}")));
        assert_eq!(found, [""; 0], "{question}");
    }
    assert_eq!(
        problems(&method(&format!("        if self:{uses}"))).len(),
        6
    );
}

#[test]
fn a_model_used_as_a_mixin_may_name_what_its_heirs_have() {
    let models = "
class Shared(models.Model):
    _name = 'mine.shared'

    def act(self):
        self.locked = self.nowhere
        self.write({'locked': True})

class Doc(models.Model):
    _name = 'mine.doc'
    _inherit = 'mine.shared'

    locked = fields.Boolean()
";
    let found = problems(models);
    let found: Vec<_> = found
        .iter()
        .filter(|text| !text.contains("no grants"))
        .collect();
    assert_eq!(found, [".nowhere: mine.shared has no nowhere"]);
}

#[test]
fn variables_of_other_scopes_are_not_mixed_up() {
    let code = "
        order = self.env['sale.order']
        [found.code for order in self.env['stock.place'].search([]) if (found := order)]

        def change():
            nonlocal order
            order = self.env['stock.place']
            order.code

        change()
        return order.code
";
    let sources = shop().module("mine", &["stock"], &method(code));
    assert_eq!(problems_in(&sources), [""; 0]);
}

#[test]
fn controllers_and_functions_are_checked_too() {
    let models = "
def hook(env):
    env['no.model']
    env['sale.order'].search([]).wrong

def other(env):
    env['PATH']

class Mine(models.Model):
    _inherit = 'sale.order'

    def check(self, env):
        env['interactive']
";
    let controller = "
from odoo.http import request

class Shop:
    def page(self):
        self.anything.at_all
        self.server.env['remote.model']
        self.order.env['sale.order'].lost
        orders = request.env['sale.order'].sudo().search([])
        return orders.missing
";
    let sources = shop()
        .module("mine", &["sale"], models)
        .file("addons/mine/controllers/main.py", controller);
    let found = problems_in(&sources);
    let expected = [
        ".lost: sale.order has no lost",
        ".missing: sale.order has no missing",
        "env: no model no.model",
        ".wrong: sale.order has no wrong",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_model_that_is_only_extended_does_not_exist() {
    let models = "
class Lost(models.Model):
    _inherit = 'lost.model'
";
    let user = method("        self.env['lost.model']\n");
    let sources = shop()
        .module("broken", &[], models)
        .module("mine", &["sale", "broken"], &user);
    let found = problems_in(&sources);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("env: no model lost.model"),
        "{found:?}"
    );
}

#[cfg(unix)]
#[test]
fn links_that_point_back_do_not_stop_the_check() {
    let sources = shop().module("mine", &["sale"], &method("        self.wrong\n"));
    for link in ["a", "b"] {
        std::os::unix::fs::symlink(".", sources.path(&format!("addons/mine/{link}"))).unwrap();
    }
    let output = ask(&sources, "check mine");
    assert!(
        output.text.starts_with("mine: 1 problem in "),
        "{}",
        output.text
    );
}

#[test]
fn a_module_may_be_given_as_its_directory() {
    let sources = shop();
    let expected = ask(&sources, "check stock").text;
    for word in ["addons/stock", "addons/stock/", "./addons/stock"] {
        assert_eq!(ask(&sources, &format!("check {word}")).text, expected);
    }
    let by_path = ask(&sources, "field sale.order name -m addons/stock").text;
    assert_eq!(
        by_path,
        ask(&sources, "field sale.order name -m stock").text
    );
}

#[test]
fn a_module_that_cannot_be_read_is_named_with_the_reason() {
    let sources = shop()
        .file("addons/broken/__init__.py", "")
        .manifest("broken", "{'name': 'x', 'depends': ['base'");
    let text = ask(&sources, "check broken").text;
    assert!(text.starts_with("error: no module broken: "), "{text}");
    assert!(text.contains("addons/broken/__manifest__.py:1"), "{text}");
    let itself = shop().file(
        "om-struct.toml",
        "odoo = 'odoo'\naddons = ['addons/stock']\n",
    );
    let text = ask(&itself, "check stock").text;
    assert!(
        text.contains("addons must name the directory that holds it"),
        "{text}"
    );
}

#[test]
fn a_wrong_name_gets_similar_ones_even_when_the_sources_do_not_tell_everything() {
    let models = "
NAME = compute()
class Computed(models.Model):
    _name = NAME
";
    let sources = shop().module("mine", &["sale"], models);
    let text = ask(&sources, "model sale.ordr").text;
    let expected = "no sources have model sale.ordr, seen from all modules\nsimilar: sale.order\n";
    assert!(text.starts_with(expected), "{text}");
    assert!(text.contains("computes the name of its model"), "{text}");
}
