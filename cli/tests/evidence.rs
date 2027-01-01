// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What `om-struct check` takes as evidence of the model of a value: `cls`, `env`, annotations,
//! imports.

#[cfg(test)]
#[path = "../../tests/rules/sources.rs"]
#[expect(
    dead_code,
    reason = "shared with the tests of the library, which use the rest"
)]
mod sources;

use om_struct_cli::run;

use self::sources::Sources;

const BASE: &str = "
class Base(models.AbstractModel):
    _inherit = 'base'

    def browse(self, ids=()): pass
    def filtered(self, func): pass
    def search(self, domain, offset=0, limit=None, order=None): pass
    def sudo(self, flag=True): pass
    def is_transient(self): pass
";
const SALE: &str = "
class Order(models.Model):
    _name = 'sale.order'

    name = fields.Char()
    partner_id = fields.Many2one('res.partner')

class Partner(models.Model):
    _name = 'res.partner'

    city = fields.Char()
    order_ids = fields.One2many('sale.order', 'partner_id')
";
const SETTINGS: &str = "
from __future__ import annotations

import pathlib
from typing import TYPE_CHECKING

from odoo.api import Environment

from .circle import Lost

if TYPE_CHECKING:
    from odoo.addons.sale.models import Order


class Settings:
    speed = 1


def refresh(env) -> Settings | None:
    return Settings()


def place() -> pathlib.Path:
    return pathlib.Path()


def orders(env: Environment) -> Order:
    return env['sale.order'].search([])


def anything(env):
    return env['sale.order']
";
const HEAD: &str = "
from __future__ import annotations

import itertools
import time
from pathlib import Path

from odoo import api, models, fields
from odoo.api import Environment
from odoo.models import BaseModel
from odoo.addons.sale.models import Partner

from . import settings
from .settings import refresh as renewed


class Mine(models.Model):
    _inherit = 'sale.order'

    state = fields.Char()
";

/// What `check` says about the methods of a class: problems and everything that is not checked.
#[cfg(test)]
fn said(methods: &str) -> Vec<String> {
    said_by(&mine(methods))
}

fn mine(methods: &str) -> Sources {
    Sources::new("19.0")
        .module("tools", &[], BASE)
        .module("sale", &["tools"], SALE)
        .module("mine", &["sale"], &format!("{HEAD}{methods}"))
        .file("addons/mine/settings.py", SETTINGS)
        .file("addons/mine/circle.py", "from .settings import Lost\n")
        .file("om-struct.toml", "odoo = 'odoo'\naddons = ['addons']\n")
}

#[cfg(test)]
fn said_by(sources: &Sources) -> Vec<String> {
    let words = ["check", "mine", "--unchecked"].map(str::to_owned);
    let output = run(&words, &sources.path(""), None);
    let places = output.text.lines().filter(|line| line.contains(".py:"));
    places
        .map(|line| line.split_once("  ").unwrap().1.to_owned())
        .collect()
}

#[test]
fn cls_is_the_class_of_the_model() {
    let found = said(
        "
    @classmethod
    def act(cls, job):
        cls.act(job)
        cls.partner_id.comodel_name
        cls.pool
        cls.mro()
        cls.atc(job)

    @classmethod
    def other(owner):
        owner.cat()

    @staticmethod
    def free(cls):
        cls.partner_id
",
    );
    assert_eq!(
        found,
        [
            ".atc: sale.order has no atc",
            ".cat: sale.order has no cat",
            "cls.partner_id",
        ]
    );
}

#[test]
fn an_environment_is_known_by_its_class_and_annotation() {
    let found = said(
        "
    def act(self, cr, given: Environment, perhaps: api.Environment | None = None):
        given['sale.order'].nme
        perhaps['res.partner'].ctiy
        own = api.Environment(cr, 1, {})
        own['res.partner'].cyti
        again = own(user=2)
        again['res.partner'].icty
        self.env(user=2)['res.partner'].tciy
        given['sale.ordr']
",
    );
    let wrong = ["nme", "ctiy", "cyti", "icty", "tciy"];
    for name in wrong {
        assert!(
            found
                .iter()
                .any(|line| line.contains(&format!("has no {name}"))),
            "{name} in {found:?}"
        );
    }
    assert!(
        found
            .iter()
            .any(|line| line.starts_with("env: no model sale.ordr"))
    );
    assert_eq!(found.len(), 6, "{found:?}");
}

#[test]
fn annotations_of_parameters_and_results_name_the_model() {
    let found = said(
        "
    def _partners(self) -> Partner:
        return self.partner_id

    def _same(self) -> typing.Self:
        return self

    def _pair(self) -> tuple[Partner, dict[str, 'Mine']]:
        return self.partner_id, {}

    @property
    def _first(self) -> Mine:
        return self

    def act(self, partner: Partner, many: list[Partner], maybe: 'Partner | None' = None):
        def inner(order: Mine):
            return order.nme1
        partner.nme2
        many[0].nme3
        maybe.nme4
        self._partners().nme5
        self._same().nme6
        one, by_name = self._pair()
        one.nme7
        by_name['x'].nme8
        self._first.nme9
        for key, order in by_name.items():
            order.nme10
        local: Partner = self.unknown_one()
        local.nme11
        settings.orders(self.env).nme12
",
    );
    for number in 1..=12 {
        let end = format!("has no nme{number}");
        assert!(
            found
                .iter()
                .any(|line| line.ends_with(&end) || line.contains(&format!("{end};"))),
            "{number} in {found:?}"
        );
    }
}

#[test]
fn loops_keep_the_model_through_enumerate_and_zip() {
    let found = said(
        "
    def act(self, names):
        for index, order in enumerate(self.search([])):
            order.nme1
        for name, (index, order) in zip(names, enumerate(self)):
            order.nme2
        for order in reversed(self):
            order.nme3
        [order.nme4 for index, order in enumerate(self)]
        name, order = names, self
        order.nme5
        first, *others = self
        first.state
",
    );
    for number in 1..=5 {
        let wrong = format!(".nme{number}: sale.order has no nme{number}");
        assert!(
            found.iter().any(|line| line.starts_with(&wrong)),
            "{wrong} in {found:?}"
        );
    }
    assert_eq!(found[5..], ["first.state"], "{found:?}");
}

#[test]
fn a_model_named_by_a_variable_has_what_every_model_has() {
    let found = said(
        "
    def act(self, model, given: BaseModel):
        target = self.env[model].sudo()
        target.is_transient()
        target.browse([1]).id
        target.filtered(lambda record: record.id)
        given.sudo().search([])
        target.partner_id
        self.env[self._name].nme
        either = self if model else self.env[model]
        either.state
",
    );
    assert_eq!(
        found,
        [
            ".nme: sale.order has no nme; similar: name",
            "target.partner_id",
            "either.state",
        ]
    );
}

#[test]
fn objects_of_other_packages_and_ordinary_classes_are_not_records() {
    let found = said(
        "
    def act(self, clock: time.struct_time):
        for path in Path('.').glob('*'):
            path.stat().partner_id
        clock.partner_id
        values = settings.refresh(self.env)
        values.city
        renewed(self.env).city
        settings.place().parent.partner_id
        text = str(self)
        text.partner_id
",
    );
    assert_eq!(found, [""; 0]);
}

#[test]
fn what_may_hold_records_stays_in_doubt() {
    let found = said(
        "
    def act(self, unknown, later: 'Partner' = None):
        values = settings.refresh(self.env)
        values.owner.city
        some = settings.anything(self.env)
        some.city
        both = itertools.chain(self, unknown)
        both.city
        later = unknown
        later.city
        settings_of = unknown
        Path = unknown
        Path('.').city
        made = Path('.')
        made.city
",
    );
    assert_eq!(
        found,
        [
            "values.owner.city",
            "some.city",
            "both.city",
            "later.city",
            "made.city"
        ]
    );
}

#[test]
fn imports_that_lead_in_a_circle_do_not_stop_the_check() {
    let found = said(
        "
    def act(self, value: settings.Lost):
        from .settings import Lost
        value.city
        x: list[Partner] = x[0]
        x.city
",
    );
    assert_eq!(found, ["value.city", "x.city"]);
}

#[test]
fn long_and_growing_values_do_not_stop_the_check() {
    let chain = ".replace('a', 'b')".repeat(60);
    let found = said(&format!(
        "
    def act(self, text, items, one, two):
        text{chain}.city
        path = None
        for item in items:
            path = (path, item)
        rows = zip(one, two)
        rows = zip(rows, items)
        rows = enumerate(rows)
        for order in self:
            order.nme
"
    ));
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0], ".nme: sale.order has no nme; similar: name");
    assert!(found[1].starts_with("text.replace"), "{found:?}");
}

#[test]
fn an_environment_of_another_server_has_its_own_models() {
    let found = said(
        "
    def act(self, given):
        import odoorpc
        server = odoorpc.ODOO('host')
        server.env['remote.model']
        server.env(user=2)['remote.model']
        given.env['remote.model']
        given.env(user=2)['remote.model']
        settings.refresh(self.env).env['remote.model']
        self.env(user=2)['lost.model']
        self.partner_id.env['lost.model']
",
    );
    assert_eq!(found, ["env: no model lost.model"; 2]);
}

#[test]
fn a_value_that_may_be_of_two_models_is_of_neither() {
    let found = said(
        "
    def act(self, by_id: dict[int, Partner], key):
        by_id.get(key, self).state
        next(iter(by_id.values()), self).state
        by_id.get(key).nme1
        by_id.get(key, self.partner_id).nme2
        next(iter(by_id.values()), None).nme3
",
    );
    assert_eq!(found.len(), 4, "{found:?}");
    for number in 1..=3 {
        let wrong = format!(".nme{number}: res.partner has no nme{number}");
        assert!(
            found.iter().any(|line| line.starts_with(&wrong)),
            "{wrong} in {found:?}"
        );
    }
    assert_eq!(found[3], "by_id.get(key, self).state");
}

#[test]
fn the_method_that_is_called_tells_what_it_returns() {
    let below = "
from pathlib import Path
from odoo.addons.sale.models import Partner

class Order(models.Model):
    _inherit = 'sale.order'

    def _who(self) -> Partner:
        return self.partner_id

    def _where(self) -> Path:
        return Path('.')
";
    let methods = "
    def _who(self):
        super()._who().nme
        return self

    def _where(self):
        return super()._where()

    def act(self):
        self._who().sudo()
        self._who().state
        self._where().city
        super()._who().city
";
    let sources = mine(methods)
        .module("below", &["sale"], below)
        .manifest("mine", "{'depends': ['below']}");
    assert_eq!(
        said_by(&sources),
        [".nme: res.partner has no nme", "self._who().state"]
    );
}

#[test]
fn an_import_belongs_to_its_function() {
    let found = said(
        "
    def first(self):
        from odoo.tools import misc as order
        order.city

    def second(self):
        for order in self:
            order.nme1

    def third(self):
        order = self
        def inner():
            from odoo.tools import misc as order
            order.city
        inner()
        order.nme2
",
    );
    assert_eq!(
        found,
        [
            ".nme1: sale.order has no nme1; similar: name",
            ".nme2: sale.order has no nme2; similar: name",
        ]
    );
}

#[test]
fn a_vague_annotation_does_not_hide_evident_records() {
    let found = said(
        "
    def act(self):
        first: typing.Any
        first = self.partner_id
        first.nme1
        second: Unknown | None = None
        second = self.partner_id
        second.nme2
        third: models.Recordset = self.partner_id
        third.nme3
",
    );
    assert_eq!(found.len(), 3, "{found:?}");
    for (number, line) in (1..).zip(&found) {
        let wrong = format!(".nme{number}: res.partner has no nme{number}");
        assert!(line.starts_with(&wrong), "{wrong} in {found:?}");
    }
}

#[test]
fn a_container_has_no_methods_of_records() {
    let found = said(
        "
    def act(self, by_name: dict[str, Partner]):
        rows = sorted(self)
        rows.append(self)
        rows.sudo()
        by_name.city
        pair = self, by_name
        pair.state
",
    );
    assert_eq!(found, ["rows.sudo", "by_name.city", "pair.state"]);
}

#[test]
fn modules_are_found_as_python_finds_them() {
    let twice = "
from odoo import fields, models

class Partner(models.Model):
    _inherit = 'sale.order'

class Partner(models.Model):
    _inherit = 'res.partner'

    last = fields.Char()

def last(env) -> Partner:
    return env['res.partner']
";
    let methods = "
    def act(self):
        from .package.last import last
        from .folder import inner
        last(self.env).last
        last(self.env).nme1
        inner.last(self.env).last
        inner.last(self.env).nme2
";
    let sources = mine(methods)
        .file(
            "addons/mine/package/__init__.py",
            "from .last import last\n",
        )
        .file("addons/mine/package/last.py", twice)
        .file(
            "addons/mine/folder/inner.py",
            "from ..package import last\n",
        )
        .file("addons/mine/__init__.py", "from . import models, package\n");
    assert_eq!(
        said_by(&sources),
        [
            ".nme1: res.partner has no nme1",
            ".nme2: res.partner has no nme2",
        ]
    );
}

#[test]
fn records_from_a_container_of_another_package_stay_in_doubt() {
    let found = said(
        "
    def act(self):
        import weakref
        cache = weakref.WeakValueDictionary()
        one = cache['a']
        one.city
",
    );
    assert_eq!(found, ["one.city"]);
}
