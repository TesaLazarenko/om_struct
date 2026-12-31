// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The program over small modules written by a test.

#[cfg(test)]
#[path = "../../tests/rules/sources.rs"]
#[expect(
    dead_code,
    reason = "shared with the tests of the library, which use the rest"
)]
mod sources;

use std::fs;
use std::io::Read;
use std::process::{Command, Stdio};

use om_struct_cli::{Output, run};

use self::sources::Sources;

const SALE: &str = "
class Order(models.Model):
    _name = 'sale.order'
    _order = 'name desc'

    name = fields.Char(required=True)
    partner_id = fields.Many2one('res.partner')

    def confirm(self, force=False):
        return True
";
/// Methods of the real ORM that the tiny one does not have.
const TOOLS: &str = "
class Base(models.AbstractModel):
    _inherit = 'base'

    def filtered(self, func):
        pass

    def mapped(self, func):
        pass

    def search(self, domain, offset=0, limit=None, order=None):
        pass
";
const STOCK: &str = "
class Order(models.Model):
    _inherit = 'sale.order'

    name = fields.Char(help='Number')
    place = fields.Char()

    def confirm(self, force=False):
        return super().confirm(force)
";

fn shop() -> Sources {
    Sources::new("19.0")
        .module("tools", &[], TOOLS)
        .module("sale", &["tools"], SALE)
        .module("stock", &["sale"], STOCK)
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
}

#[cfg(test)]
fn ask(sources: &Sources, words: &str) -> Output {
    let words: Vec<_> = words.split_whitespace().map(str::to_owned).collect();
    let root = fs::canonicalize(sources.path("")).unwrap();
    run(&words, &root, None)
}

fn answer(sources: &Sources, words: &str) -> String {
    let output = ask(sources, words);
    assert_eq!(output.code, 0, "{}", output.text);
    output.text
}

/// The problems that `check` finds in the module `mine`, without the names to check by hand.
#[cfg(test)]
fn problems(sources: Sources) -> Vec<String> {
    let sources = sources.file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n");
    let output = ask(&sources, "check mine");
    let is_problem = |line: &&str| {
        let ends = ["check by hand", "not checked", "never checked"];
        !ends.iter().any(|end| line.starts_with(end))
    };
    let lines = output.text.lines().skip(1).take_while(is_problem);
    let lines: Vec<_> = lines.collect();
    assert_eq!(output.code, u8::from(!lines.is_empty()), "{}", output.text);
    lines
        .iter()
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect()
}

/// A class that extends `sale.order`.
fn extension(body: &str) -> String {
    format!("from odoo import api\nclass Mine(models.Model):\n    _inherit = 'sale.order'\n{body}")
}

/// The problems of one such class.
fn problems_of(body: &str) -> Vec<String> {
    problems(shop().module("mine", &["sale"], &extension(body)))
}

#[test]
fn a_model_is_its_classes_in_the_order_of_super() {
    let expected = "\
sale.order  regular model, seen from stock

written for sale.order, the first is called first:
  stock  Order  addons/stock/models.py:3-10
  sale  Order  addons/sale/models.py:3-11

attributes:
  _order = 'name desc'  addons/sale/models.py:5-5

common to all models: om-struct model base
fields: om-struct field sale.order -m stock
methods: om-struct method sale.order -m stock
";
    assert_eq!(answer(&shop(), "model sale.order -m stock"), expected);
}

#[test]
fn a_list_of_fields_names_everyone_who_writes_them() {
    let text = answer(&shop(), "field sale.order -m stock");
    assert!(text.contains("name  char  required  [stock > sale]  addons/stock/models.py:6-6\n"));
    assert!(text.contains("partner_id  many2one res.partner  [sale]  addons/sale/models.py:8-8\n"));
    assert!(text.contains("create_date  datetime  [sale]  added by Odoo\n"));
    let of_stock = answer(&shop(), "field --from stock");
    assert_eq!(of_stock.lines().count(), 3, "{of_stock}");
}

#[test]
fn one_field_has_merged_parameters_and_all_definitions() {
    let expected = "\
sale.order.name  char, seen from stock
parameters: help='Number', required=True
defined in:
  stock  addons/stock/models.py:6-6
  sale  addons/sale/models.py:7-7
";
    assert_eq!(answer(&shop(), "field sale.order name -m stock"), expected);
    assert_eq!(answer(&shop(), "field sale.order.name -m stock"), expected);
}

#[test]
fn a_path_goes_over_relations_and_names_the_wrong_step() {
    let text = answer(&shop(), "field sale.order partner_id.name -m sale");
    assert!(text.starts_with(
        "sale.order.partner_id  many2one res.partner\nres.partner.name  char, seen from sale\n"
    ));
    let text = answer(&shop(), "field sale.order partner_id.nam -m sale");
    assert!(text.contains("res.partner has no nam, seen from sale\nsimilar: name"));
}

#[test]
fn a_method_is_shown_with_the_code_of_one_module() {
    let expected = "\
sale.order.confirm(self, force=False), seen from stock
only from sale; also defined in: stock
  sale  addons/sale/models.py:10-11
    def confirm(self, force=False):
        return True
";
    let words = "method sale.order confirm --code --from sale -m stock";
    assert_eq!(answer(&shop(), words), expected);
    let text = answer(&shop(), "method sale.order confirm --from base -m stock");
    assert!(text.contains("base does not define sale.order.confirm; defined in: stock, sale"));
}

#[test]
fn a_field_and_a_method_point_to_each_other() {
    let text = answer(&shop(), "field sale.order confirm");
    assert_eq!(
        text,
        "confirm is a method: om-struct method sale.order confirm\n"
    );
    let text = answer(&shop(), "method sale.order name");
    assert_eq!(text, "name is a field: om-struct field sale.order name\n");
}

#[test]
fn a_missing_name_comes_with_the_module_that_adds_it() {
    let text = answer(&shop(), "field sale.order place -m sale");
    assert_eq!(
        text,
        "sale.order has no place, seen from sale\n\
         but only stock adds it, which depends on sale: do not use it here\n"
    );
    let sources = shop().module("other", &[], "");
    let text = answer(&sources, "model sale.order -m other");
    assert_eq!(
        text,
        "no model sale.order, seen from other\nbut sale adds it: put it into depends\n"
    );
    let text = answer(&shop(), "model sale.ordr");
    assert_eq!(
        text,
        "no model sale.ordr, seen from all modules\nsimilar: sale.order\n"
    );
}

#[test]
fn a_module_is_its_depends_and_classes() {
    let expected = "\
stock  addons/stock
depends: sale

extends sale.order  Order  addons/stock/models.py:3-10

fields: om-struct field --from stock -m stock
methods: om-struct method --from stock -m stock
";
    assert_eq!(answer(&shop(), "module stock"), expected);
}

#[test]
fn a_python_class_is_shown_with_the_models_that_use_it() {
    let models = "
class Cached:
    def drop_cache(self):
        pass

class Mine(Cached, models.Model):
    _name = 'mine'
";
    let sources = shop().module("mine", &[], models);
    let text = answer(&sources, "method mine -m mine");
    assert!(text.contains("drop_cache(self)  [Cached]"), "{text}");
    assert!(!text.contains("write("), "{text}");
}

#[test]
fn find_looks_for_a_part_of_a_name() {
    let text = answer(&shop(), "find ORDER");
    assert_eq!(
        text,
        "sale.order  model  addons/stock/models.py:3-10\nsale.order._order  attribute  addons/sale/models.py:5-5\n"
    );
    let text = answer(&shop(), "find nothing");
    assert_eq!(
        text,
        "nothing has nothing in its name, seen from all modules\n"
    );
}

#[test]
fn wrong_usage_has_its_own_code() {
    for (words, expected) in [
        ("fields sale.order", "no command fields"),
        ("model", "a word is missing"),
        (
            "model sale.order --code",
            "--code is only for field and method",
        ),
        ("model sale.order --all", "no option --all"),
        ("module stock -m sale", "the module is written without -m"),
        ("model sale.order -m stok", "no module stok\nsimilar: stock"),
        (
            "model sale.order --from stock -m sale",
            "stock is not visible, seen from sale",
        ),
        ("field sale.order --code", "--code needs the name"),
        ("field --from sale --code", "--code needs the name"),
        ("model sale.order extra", "one word too many"),
        ("check --threads 0", "--threads 0: threads must be"),
        ("check --threads many", "--threads many: threads must be"),
        ("check --threads", "--threads needs a value"),
    ] {
        let output = ask(&shop(), words);
        assert_eq!(output.code, 2, "{words}");
        assert!(output.text.starts_with("error: "), "{}", output.text);
        assert!(output.text.contains(expected), "{words}: {}", output.text);
    }
    let empty = ["find".to_owned(), String::new()];
    assert_eq!(run(&empty, &shop().path(""), None).code, 2);
    assert!(answer(&shop(), "").starts_with("om-struct: what Odoo models consist of"));
}

#[test]
fn a_wrong_settings_file_is_named_with_the_line() {
    for (text, expected) in [
        (
            "odoo = 'odoo'\naddons = 'addons'\n",
            "om-struct.toml:2: addons must be an array",
        ),
        ("odoo = 'odoo'\n", "no key addons"),
        (
            "odoo = 'odoo'\nmodules = []\n",
            "om-struct.toml:2: no key modules",
        ),
        (
            "addons = []\nodoo = 'none'\n",
            "om-struct.toml:2: odoo: no directory",
        ),
        ("odoo = \n", "om-struct.toml:1: "),
        (
            "odoo = 'odoo'\naddons = []\nthreads = 0\n",
            "om-struct.toml:3: threads must be a whole number, 1 or more",
        ),
        (
            "odoo = 'odoo'\naddons = []\nthreads = '2'\n",
            "om-struct.toml:3: threads must be",
        ),
    ] {
        let output = ask(&shop().file("om-struct.toml", text), "module sale");
        assert_eq!(output.code, 2);
        assert!(output.text.contains(expected), "{}", output.text);
    }
}

#[test]
fn options_replace_the_settings_file() {
    let sources = shop().file("om-struct.toml", "odoo = 'none'\naddons = ['addons']\n");
    let text = answer(&sources, "module sale --odoo=odoo --addons addons");
    assert!(text.starts_with("sale  addons/sale\n"), "{text}");
}

#[test]
fn the_number_of_threads_does_not_change_the_answer() {
    let check = |sources: Sources, words: &str| ask(&sources, words).text;
    let expected = check(shop(), "check");
    assert!(expected.contains("sale: "), "{expected}");
    let settings = "odoo = 'odoo'\naddons = ['addons']\nthreads = 1\n";
    let limited = shop().file("om-struct.toml", settings);
    assert_eq!(check(limited, "check"), expected);
    for words in [
        "check --threads 1",
        "check --threads=2",
        "check --threads 1000",
    ] {
        assert_eq!(check(shop(), words), expected);
    }
}

#[test]
fn check_is_silent_about_names_that_exist() {
    let body = "
    total = fields.Char(compute='_compute_total', related='partner_id.name')

    @api.depends('partner_id.name', 'create_date')
    def _compute_total(self):
        for order in self:
            order.total = order.partner_id.name
        self.filtered('partner_id').mapped('partner_id.name')
        self.env['res.partner'].search([('name', '=', 'x')]).write({'name': 'y'})

    def confirm(self, force=False, **options):
        return super().confirm(force=force)
";
    assert_eq!(problems_of(body), [""; 0]);
}

#[test]
fn check_finds_wrong_names_in_fields_and_decorators() {
    let body = "
    first = fields.Char(related='partner_id.nam')
    second = fields.Many2one('res.partnr')
    third = fields.Char(compute='_compute_thrd')

    @api.depends('partner_id.nam')
    def _compute_third(self):
        pass

    @api.constrains('partner_id.name')
    def _check(self):
        pass
";
    assert_eq!(
        problems_of(body),
        [
            "first related: res.partner has no nam; similar: name",
            "second comodel_name: no model res.partnr; similar: res.partner",
            "third compute: sale.order has no _compute_thrd; similar: _compute_third",
            "_compute_third @api.depends('partner_id.nam'): res.partner has no nam; similar: name",
            "_check @api.constrains('partner_id.name'): Odoo ignores names with a dot here",
        ]
    );
}

#[test]
fn check_finds_wrong_names_in_code() {
    let body = "
    def act(self):
        self.nme
        for order in self:
            order.partner_id.nme
        partners = self.mapped('partner_id')
        partners |= self.partner_id
        partners.nme
        self.filtered(lambda order: order.nme)
        [order.nme for order in self]
        self.env['res.partnr']
        self.env['res.partner'].search([('nme', '=', 1)])
        self.write({'nme': 1})
        super().act()
";
    let found = problems_of(body);
    let places: Vec<_> = found
        .iter()
        .map(|line| line.split(':').next().unwrap())
        .collect();
    assert_eq!(
        places,
        [
            ".nme",
            ".nme",
            ".nme",
            ".nme",
            ".nme",
            "env",
            "search('nme')",
            "write('nme')",
            "super().act"
        ],
        "{found:#?}"
    );
}

#[test]
fn check_is_silent_where_the_model_or_the_name_is_not_sure() {
    let body = "
    def act(self, orders, name):
        orders.nme
        self[name].nme
        order = self
        order = orders
        order.nme
        if hasattr(self, 'place'):
            self.place
        try:
            self.nme
        except AttributeError:
            pass
        self.x_studio_name
        self.env
        self.__class__
";
    assert_eq!(problems_of(body), [""; 0]);
    let mixin = "
class Mixin(models.AbstractModel):
    _name = 'mine.mixin'

    def act(self):
        return self.name_of_an_heir
";
    assert_eq!(problems(shop().module("mine", &["sale"], mixin)), [""; 0]);
}

#[test]
fn check_compares_signatures_with_the_next_method() {
    let found = problems_of("    def confirm(self):\n        return super().confirm(True, 1)\n");
    assert_eq!(
        found,
        [
            "confirm(self): does not take force; it overrides confirm(self, force=False) in addons/sale/models.py:10-11",
            "super().confirm(): confirm(self, force=False) in addons/sale/models.py:10-11 takes at most 1 arguments, 2 are passed",
        ]
    );
    let found = problems_of("    def confirm(self, force):\n        pass\n");
    assert!(
        found[0].contains("needs force, which callers may not pass"),
        "{found:?}"
    );
    assert_eq!(
        problems_of("    def confirm(self, **options):\n        pass\n"),
        [""; 0]
    );
}

#[test]
fn check_reads_the_attributes_of_a_class() {
    let models = "
class Thing(models.Model):
    _name = 'thing'
    _order = 'sequence, id desc'
    _rec_name = 'title'
";
    let found = problems(shop().module("mine", &["sale"], models));
    assert_eq!(
        found,
        [
            "thing: no grants, only the superuser can use it; add them to security/ir.model.access.csv",
            "_order: thing has no sequence",
            "_rec_name: thing has no title"
        ]
    );
}

#[test]
fn check_does_not_call_a_module_clean_when_it_cannot_see_everything() {
    let lost = "\nclass Lost(models.Model):\n    _name = 'lost'\n";
    let sources = shop().module("mine", &["no_such"], "").file(
        "addons/mine/lost.py",
        &format!("from odoo import models\n{lost}"),
    );
    let output = ask(&sources, "check mine");
    assert_eq!(output.code, 1);
    let text = output.text;
    assert!(
        text.starts_with("mine: not fully checked, 0 problems in the rest\n"),
        "{text}"
    );
    assert!(
        text.contains("module no_such is not loaded: not found"),
        "{text}"
    );
    assert!(text.contains("addons/mine/lost.py: has models, but nothing imports the file"));
}

#[test]
fn check_names_a_parent_that_nobody_has() {
    let models = "\nclass Mine(models.Model):\n    _inherit = 'sale.ordr'\n    x = fields.Char(related='y')\n";
    let found = problems(shop().module("mine", &["sale"], models));
    assert_eq!(found, ["_inherit: no model sale.ordr; similar: sale.order"]);
}

#[test]
fn the_program_prints_and_survives_a_closed_pipe() {
    let program = env!("CARGO_BIN_EXE_om-struct");
    let output = Command::new(program).arg("--version").output().unwrap();
    assert!(output.stdout.starts_with(b"om-struct "));
    let sources = shop();
    let mut child = Command::new(program)
        .args(["method", "base"])
        .current_dir(sources.path(""))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    assert!(child.wait().unwrap().success());
    let wrong = Command::new(program).arg("wrong").output().unwrap();
    assert_eq!(wrong.status.code(), Some(2));
    assert_eq!(wrong.stdout, b"");
    assert!(wrong.stderr.starts_with(b"error: no command wrong"));
}

const VISITS: &str = "
class Visit(models.Model):
    _name = 'visit'

    place = fields.Char()

    def known(self, order, text):
        order.partner_id
        text.strip()
        text.helper()

    def old(self, order):
        order.partner_ids.mapped('places')
        order.write({'plase': 1})


class Helper:
    def helper(self):
        pass
";

#[cfg(test)]
fn visits() -> Sources {
    const RIGHTS: &str = "id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink\n\
        access_visit,visit,model_visit,base.group_user,1,1,1,1\n";
    let manifest = "{'depends': ['sale'], 'data': ['security/ir.model.access.csv']}";
    shop()
        .module("mine", &["sale"], VISITS)
        .manifest("mine", manifest)
        .file("addons/mine/security/ir.model.access.csv", RIGHTS)
}

#[test]
fn check_lists_names_that_nothing_has_when_the_model_is_not_evident() {
    let sources = visits();
    let output = ask(&sources, "check mine");
    assert_eq!(output.code, 0, "{}", output.text);
    let text = output.text;
    assert!(
        text.starts_with("mine: 0 problems in 3 fields and methods and 1 access record, 3 names to check by hand\n"),
        "{text}"
    );
    for line in [
        ":14  order.partner_ids; similar: partner_id",
        ":14  order.partner_ids.mapped('places'); similar: place",
        ":15  order.write('plase'); similar: place",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    assert!(!text.contains("text.strip"), "{text}");
}

#[test]
fn check_lists_the_other_unchecked_names_on_request() {
    let sources = visits();
    let short = answer(&sources, "check mine");
    assert!(
        short.contains("om-struct check mine --unchecked"),
        "{short}"
    );
    assert!(!short.contains("  order.partner_id\n"), "{short}");
    let full = answer(&sources, "check mine --unchecked");
    assert!(full.contains(":9  order.partner_id\n"), "{full}");
    assert!(full.contains(":11  text.helper\n"), "{full}");
}

#[test]
fn unchecked_is_only_for_check() {
    let output = ask(&shop(), "model sale.order --unchecked");
    assert_eq!(output.code, 2, "{}", output.text);
}

#[test]
fn check_trusts_a_method_that_asks_whether_a_module_is_there() {
    let body = "
    def by_module(self):
        if self.env['ir.module.module']._get('stock').state == 'installed':
            self.place

    def by_group(self):
        if self.env.user.has_group('stock.group_user'):
            self.place

    def by_setting(self):
        if self.module_stock:
            self.place

    def by_field(self):
        return self._fields.get('place') and self.place

    def by_record(self):
        for order in self:
            if 'place' in order and order.place:
                return True

    def by_nothing(self):
        self.place
";
    let sources = shop().module("mine", &["sale"], &extension(body));
    let found = problems(sources);
    let of_place: Vec<_> = found
        .iter()
        .filter(|text| text.contains(".place"))
        .collect();
    let expected = ".place: sale.order has no place; but stock adds it: put it into depends";
    assert_eq!(of_place, [expected]);
}

#[test]
fn licenses_of_everything_inside_are_printed() {
    let text = answer(&shop(), "--licenses");
    for part in [
        "Copyright 2026 Taras Shabaranskyi",
        "Apache License",
        "- ruff_python_parser ",
        "- toml ",
        "GNU LESSER GENERAL PUBLIC LICENSE",
    ] {
        assert!(text.contains(part), "{part}");
    }
}
