// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! When the answer is "unknown" and what stays certain at the same time.

use om_struct::{Gap, Lookup, View};

use crate::sources::{Sources, answer, model};

const ORDER: &str = "
class Order(models.Model):
    _name = 'order'

class Line(models.Model):
    _name = 'line'
";

fn missing_field(view: &View, name: &str) -> String {
    answer(model(view, name).member("nothing"))
}

#[test]
fn a_dependency_that_is_not_there() {
    let sources = Sources::new("18.0")
        .module("order", &["base", "missing"], ORDER)
        .module("clean", &["base"], ORDER);
    let view = sources.view("order");
    assert_eq!(missing_field(&view, "order"), "UnavailableModule");
    assert_eq!(answer(view.model("nothing")), "UnavailableModule");
    assert_eq!(answer(model(&view, "order").field("id")), "found");
    assert_eq!(missing_field(&sources.view("clean"), "order"), "absent");
    let all = sources.snapshot().view_all();
    assert_eq!(missing_field(&all, "order"), "absent");
    assert_eq!(all.gaps(), []);
}

#[test]
fn only_the_real_reason_is_named() {
    let view = Sources::new("18.0")
        .manifest("first", "{'depends': ['base', 'missing']}")
        .manifest("second", "{'depends': ['first']}")
        .view("second");
    let gaps: Vec<_> = view.gaps().iter().map(ToString::to_string).collect();
    let expected = "module missing is not loaded: not found in any addons directory";
    assert_eq!(gaps, [expected]);
}

#[test]
fn a_module_that_is_switched_off_still_has_a_full_view() {
    let view = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .manifest("order", "{'depends': ['base'], 'installable': False}")
        .view("order");
    assert_eq!(view.gaps(), []);
    assert_eq!(missing_field(&view, "order"), "absent");
}

#[test]
fn a_broken_file_affects_the_models_that_it_mentions() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module(
            "broken",
            &["order"],
            "
class Order(models.Model):
    _inherit = 'order'

    good = fields.Char()
    bad = fields.Char(

class Child(models.Model):
    _name = 'child'
",
        )
        .module(
            "heir",
            &["broken"],
            "
class Heir(models.Model):
    _name = 'heir'
    _inherits = {'order': 'order_id'}
",
        );
    let view = sources.view("heir");
    assert_eq!(missing_field(&view, "order"), "UnreadableFile");
    assert_eq!(missing_field(&view, "heir"), "UnreadableFile");
    assert_eq!(missing_field(&view, "line"), "absent");
    assert_eq!(answer(model(&view, "order").field("good")), "found");
    let problems = sources.snapshot().problems();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].to_string().contains("models.py:"));
}

#[test]
fn a_broken_init_affects_the_models_of_its_package() {
    let view = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .file("addons/order/__init__.py", "from . import (\n")
        .view("order");
    assert_eq!(answer(view.model("order")), "UnreadableFile");
    assert_eq!(answer(view.model("line")), "UnreadableFile");
    assert_eq!(answer(view.model("nothing")), "absent");
}

#[test]
fn a_file_in_another_encoding() {
    let text = b"from odoo import fields, models\n\nclass Order(models.Model):\n    \
                 _name = 'order'\n    title = fields.Char('\xe9')\n";
    let view = Sources::new("18.0")
        .module("order", &["base"], "")
        .bytes("addons/order/models.py", text)
        .view("order");
    assert_eq!(answer(model(&view, "order").field("title")), "found");
    assert_eq!(missing_field(&view, "order"), "UnreadableFile");
    assert_eq!(missing_field(&view, "res.partner"), "absent");
}

#[test]
fn a_computed_name() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Dynamic(models.Model):
    _name = compute()

class Order(models.Model):
    _name = 'order'
",
        )
        .view("order");
    assert_eq!(answer(view.model("nothing")), "DynamicModel");
    assert_eq!(missing_field(&view, "order"), "absent");
}

#[test]
fn computed_parents() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
    _inherit = parents()

class Heir(models.Model):
    _name = 'heir'
    _inherit = 'order'

class Line(models.Model):
    _name = 'line'
",
        )
        .view("order");
    assert_eq!(missing_field(&view, "order"), "DynamicModel");
    assert_eq!(missing_field(&view, "heir"), "DynamicModel");
    assert_eq!(missing_field(&view, "line"), "absent");
    assert_eq!(answer(view.model("nothing")), "absent");
}

#[test]
fn an_extension_of_an_unknown_model_may_change_any() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Dynamic(models.Model):
    _name = compute()
    _inherit = compute()
",
        )
        .view("order");
    assert_eq!(missing_field(&view, "res.partner"), "DynamicModel");
}

#[test]
fn a_base_class_from_elsewhere() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from pandas import Frame

class Order(models.Model, Frame):
    _name = 'order'

class Line(models.Model):
    _name = 'line'
",
        )
        .view("order");
    assert_eq!(missing_field(&view, "order"), "UnresolvedBase");
    assert_eq!(missing_field(&view, "line"), "absent");
}

#[test]
fn members_added_by_code() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

class Filled(models.Model):
    _name = 'filled'

    @classmethod
    def _fill(cls):
        for name in NAMES:
            setattr(cls, name, fields.Char())

class Line(models.Model):
    _name = 'line'

    def _save(self, record):
        setattr(record, 'name', 1)

add_fields(Order)
",
        )
        .view("order");
    assert_eq!(missing_field(&view, "order"), "RuntimeMembers");
    assert_eq!(missing_field(&view, "filled"), "RuntimeMembers");
    assert_eq!(missing_field(&view, "line"), "absent");
}

#[test]
fn a_module_that_changes_how_models_are_built() {
    let sources = Sources::new("20.0")
        .file(
            "odoo/odoo/orm/model_classes.py",
            "def add_to_registry():\n    pass\n",
        )
        .module(
            "patch",
            &["base"],
            "
from odoo.orm import model_classes

model_classes.add_to_registry = None
",
        )
        .module(
            "check",
            &["base"],
            "
from odoo.orm import model_classes

model_classes._check_inherits = None
",
        )
        .module("order", &["base"], ORDER);
    assert_eq!(
        missing_field(&sources.view("patch"), "res.partner"),
        "PatchedRegistry"
    );
    assert_eq!(
        missing_field(&sources.view("check"), "res.partner"),
        "absent"
    );
    assert_eq!(missing_field(&sources.view("order"), "order"), "absent");
}

#[test]
fn a_forgotten_dependency() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module(
            "extension",
            &["base"],
            "
class Order(models.Model):
    _inherit = 'order'

    size = fields.Integer()

class Mixed(models.Model):
    _name = 'mixed'
    _inherit = ['order', 'res.partner']

class Delegating(models.Model):
    _name = 'delegating'
    _inherits = {'line': 'line_id'}

class Alone(models.Model):
    _name = 'alone'
",
        );
    let view = sources.view("extension");
    assert_eq!(missing_field(&view, "order"), "MissingParent");
    assert_eq!(answer(model(&view, "order").field("size")), "found");
    assert_eq!(missing_field(&view, "mixed"), "MissingParent");
    assert_eq!(missing_field(&view, "delegating"), "MissingParent");
    assert_eq!(missing_field(&view, "alone"), "absent");
    let all = sources.snapshot().view_all();
    let Lookup::Found(order) = all.model("order") else {
        panic!("the model is declared in another module");
    };
    let declared: Vec<_> = order.declared_by().map(|module| module.name()).collect();
    assert_eq!(declared, ["order"]);
}

#[test]
fn an_import_from_a_forgotten_dependency_does_not_declare_a_model() {
    let view = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module(
            "extension",
            &["base"],
            "
from odoo.addons.order.models import Order

class Extension(Order):
    _inherit = 'order'
",
        )
        .view("extension");
    let order = model(&view, "order");
    assert_eq!(order.declared_by().count(), 0);
    let gaps: Vec<_> = order.gaps().iter().map(Gap::kind).collect();
    assert_eq!(gaps, ["MissingParent"]);
}

#[test]
fn a_reason_that_two_parts_of_a_model_share_is_given_once() {
    let part = "
from outside import Mixin

class Partner(Mixin, models.Model):
    _inherit = 'res.partner'
";
    let view = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", "from . import first, second\n")
        .file(
            "addons/order/first.py",
            &format!("from odoo import models\n{part}{part}"),
        )
        .file("addons/order/second.py", "")
        .view("order");
    let gaps = model(&view, "res.partner").gaps();
    let kinds: Vec<_> = gaps.iter().map(Gap::kind).collect();
    assert_eq!(kinds, ["UnresolvedBase"]);
}

#[test]
fn the_parent_that_gives_a_field_is_the_one_that_may_give_it() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class First(models.Model):
    _name = 'first'
    made = make()

class Second(models.Model):
    _name = 'second'
    made = make()

class Heir(models.Model):
    _name = 'heir'
    _inherits = {'first': 'first_id', 'second': 'second_id'}

    first_id = fields.Many2one('first', required=True)
    second_id = fields.Many2one('second', required=True)
",
        )
        .view("order");
    let Lookup::Unknown(gaps) = model(&view, "heir").field("made") else {
        panic!("the field is certain");
    };
    let names: Vec<_> = gaps.iter().map(ToString::to_string).collect();
    assert!(
        names.iter().any(|name| name.contains("Second")),
        "{names:?}"
    );
    assert!(
        !names.iter().any(|name| name.contains("First")),
        "{names:?}"
    );
}

#[test]
fn bases_without_a_common_order() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Left(models.AbstractModel):
    _name = 'left'

class Right(models.AbstractModel):
    _name = 'right'

class LeftRight(models.AbstractModel):
    _name = 'left.right'
    _inherit = ['left', 'right']

class RightLeft(models.AbstractModel):
    _name = 'right.left'
    _inherit = ['right', 'left']

class Conflict(models.Model):
    _name = 'conflict'
    _inherit = ['left.right', 'right.left']

    size = fields.Integer()
",
        )
        .view("order");
    assert_eq!(missing_field(&view, "conflict"), "InheritanceConflict");
    assert_eq!(answer(model(&view, "conflict").field("size")), "found");
    assert_eq!(missing_field(&view, "left.right"), "absent");
}

#[test]
fn service_fields_of_an_abstract_model() {
    let abstract_model = "
class Mixin(models.AbstractModel):
    _name = 'mixin'
";
    let view = Sources::new("18.0")
        .module("mixin", &["base"], abstract_model)
        .view("mixin");
    let mixin = model(&view, "mixin");
    assert_eq!(answer(mixin.member("id")), "AbstractModelField");
    assert_eq!(answer(mixin.member("create_uid")), "AbstractModelField");
    assert_eq!(answer(mixin.member("name")), "absent");
}

#[test]
fn names_that_belong_to_the_database() {
    let view = Sources::new("18.0").view("base");
    assert_eq!(
        answer(model(&view, "res.partner").field("x_size")),
        "DatabaseName"
    );
    assert_eq!(answer(view.model("x_model")), "DatabaseName");
    assert_eq!(answer(view.model("y_model")), "absent");
}

#[test]
fn an_unknown_base_is_named_once_and_with_its_class() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from pandas import Frame

class Mixin(Frame):
    pass

class Other(Mixin):
    pass

class Order(Other, Mixin, models.Model):
    _name = 'order'
",
        )
        .view("order");
    let gaps = model(&view, "order").gaps();
    let shown: Vec<_> = gaps.iter().map(ToString::to_string).collect();
    let expected = "the base Frame of odoo.addons.order.models.Mixin is not found";
    assert_eq!(shown, [expected]);
}

#[test]
fn where_the_trouble_is() {
    let sources = Sources::new("18.0")
        .module("order", &["base", "missing"], "class Order(\n")
        .manifest("broken", "{\n'depends': [}");
    let snapshot = sources.snapshot();
    let gaps = snapshot.view("order").unwrap().gaps();
    let modules: Vec<_> = gaps.iter().filter_map(Gap::module).collect();
    assert_eq!(modules, ["missing"]);
    let file = gaps.iter().find(|gap| gap.path().is_some()).unwrap();
    let path = sources.path("addons/order/models.py");
    assert_eq!((file.path(), file.line()), (Some(&*path), Some(2)));
    let problems = snapshot.problems();
    let broken = problems
        .iter()
        .find(|problem| problem.module() == Some("broken"));
    let manifest = sources.path("addons/broken/__manifest__.py");
    assert_eq!(broken.unwrap().path(), manifest);
    assert_eq!(broken.unwrap().line(), Some(2));
}
