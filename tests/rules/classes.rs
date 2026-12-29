// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which classes build a model and in what order they stand.

use om_struct::{Lookup, ModelKind};

use crate::sources::{Sources, answer, classes, model};

const ORDER: &str = "
class Order(models.Model):
    _name = 'order'
";

#[test]
fn an_extension_stands_before_what_it_extends() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module(
            "left",
            &["order"],
            "
class First(models.Model):
    _inherit = 'order'

class Second(models.Model):
    _inherit = 'order'
",
        )
        .module(
            "right",
            &["order"],
            "
class Order(models.Model):
    _inherit = 'order'
",
        )
        .manifest("both", "{'depends': ['left', 'right']}");
    let expected = ["left.Second", "left.First", "order.Order", "base.Base"];
    assert_eq!(classes(model(&sources.view("left"), "order")), expected);
    let expected = [
        "right.Order",
        "left.Second",
        "left.First",
        "order.Order",
        "base.Base",
    ];
    assert_eq!(classes(model(&sources.view("both"), "order")), expected);
    assert_eq!(answer(sources.view("base").model("order")), "absent");
}

#[test]
fn a_model_declared_again_replaces_the_old_one() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module("again", &["order"], ORDER);
    let view = sources.view("again");
    assert_eq!(classes(model(&view, "order")), ["again.Order", "base.Base"]);
}

#[test]
fn several_parents_stand_in_the_written_order() {
    let view = Sources::new("20.0")
        .module(
            "mail",
            &["base"],
            "
class Thread(models.AbstractModel):
    _name = 'mail.thread'

class Tag(models.AbstractModel):
    _name = 'tag'

class Order(models.Model):
    _name = 'order'
    _inherit = ['tag', 'mail.thread']
",
        )
        .view("mail");
    let order = model(&view, "order");
    let expected = ["mail.Order", "mail.Tag", "mail.Thread", "base.Base"];
    assert_eq!(classes(order), expected);
    let declared: Vec<_> = order.declared_by().map(|module| module.name()).collect();
    assert_eq!(declared, ["mail"]);
    assert_eq!(order.kind(), ModelKind::Regular);
    assert_eq!(model(&view, "mail.thread").kind(), ModelKind::Abstract);
}

#[test]
fn extending_a_parent_reaches_the_models_that_inherit_it() {
    let view = Sources::new("18.0")
        .module(
            "mail",
            &["base"],
            "
class Thread(models.AbstractModel):
    _name = 'mail.thread'

class Order(models.Model):
    _name = 'order'
    _inherit = 'mail.thread'

class ThreadExtension(models.AbstractModel):
    _inherit = 'mail.thread'
",
        )
        .view("mail");
    let expected = [
        "mail.Order",
        "mail.ThreadExtension",
        "mail.Thread",
        "base.Base",
    ];
    assert_eq!(classes(model(&view, "order")), expected);
}

#[test]
fn a_list_in_inherit_without_a_name() {
    let write = |version| {
        Sources::new(version)
            .module(
                "order",
                &["base"],
                "
class Order(models.Model):
    _name = 'order'

class SaleOrderLine(models.Model):
    _inherit = ['order']
",
            )
            .view("order")
    };
    let old = write("18.0");
    let expected = ["order.SaleOrderLine", "order.Order", "base.Base"];
    assert_eq!(classes(model(&old, "order")), expected);
    assert_eq!(answer(old.model("sale.order.line")), "absent");
    let new = write("19.0");
    assert_eq!(classes(model(&new, "order")), ["order.Order", "base.Base"]);
    assert_eq!(classes(model(&new, "sale.order.line")), expected);
}

#[test]
fn a_class_without_a_name_is_named_after_itself() {
    let name = |version| {
        let models = "
class SaleOrder(models.TransientModel):
    pass
";
        let view = Sources::new(version)
            .module("order", &["base"], models)
            .view("order");
        let wizard = view
            .models()
            .find(|model| model.kind() == ModelKind::Transient);
        wizard.unwrap().name().to_owned()
    };
    assert_eq!(name("18.0"), "SaleOrder");
    assert_eq!(name("19.0"), "sale.order");
}

#[test]
fn names_assigned_earlier_are_known() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
PREFIX = 'sale'

class Order(models.Model):
    _name = PREFIX + '.order'

class Extension(models.Model):
    _name = 'sale.order'
    _inherit = _name

class Wrapped(models.Model):
    _name = 'sale.order'
    _inherit = [_name, 'res.partner']
",
        )
        .view("order");
    let expected = [
        "order.Wrapped",
        "order.Extension",
        "order.Order",
        "base.Partner",
        "base.Base",
    ];
    assert_eq!(classes(model(&view, "sale.order")), expected);
}

#[test]
fn python_mixins_take_part_in_the_order() {
    let view = Sources::new("20.0")
        .module(
            "order",
            &["base"],
            "
from odoo.addons.base.mixins import Printable
from .tools import Named as Titled

class Order(Titled, Printable, models.Model):
    _name = 'order'
",
        )
        .file(
            "addons/order/tools.py",
            "class Named:\n    def title(self):\n        pass\n",
        )
        .file(
            "odoo/odoo/addons/base/mixins.py",
            "class Printable:\n    def print(self):\n        pass\n",
        )
        .view("order");
    let order = model(&view, "order");
    let expected = ["order.Order", "order.Named", "base.Printable", "base.Base"];
    assert_eq!(classes(order), expected);
    assert_eq!(answer(order.method("title")), "found");
    assert_eq!(answer(order.method("print")), "found");
}

#[test]
fn imports_and_not_file_names_give_the_order() {
    let sources = Sources::new("18.0")
        .manifest("order", "{'depends': ['base']}")
        .file("addons/order/__init__.py", "from . import zebra, folder\n")
        .file(
            "addons/order/zebra.py",
            "from odoo import models\n\nclass Zebra(models.Model):\n    _name = 'order'\n",
        )
        .file(
            "addons/order/folder/__init__.py",
            "from .apple import Apple\n",
        )
        .file(
            "addons/order/folder/apple.py",
            "from odoo import models\n\nclass Apple(models.Model):\n    _inherit = 'order'\n",
        )
        .file(
            "addons/order/forgotten.py",
            "from odoo import models\n\nclass Forgotten(models.Model):\n    _inherit = 'order'\n",
        );
    let view = sources.view("order");
    let expected = ["order.Apple", "order.Zebra", "base.Base"];
    assert_eq!(classes(model(&view, "order")), expected);
}

#[test]
fn statements_around_classes() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    class Checked(models.Model):
        _name = 'checked'

try:
    import something

    class Tried(models.Model):
        _name = 'tried'
except ImportError:
    class Failed(models.Model):
        _name = 'failed'

if something:
    class Yes(models.Model):
        _name = 'yes'
else:
    class No(models.Model):
        _name = 'no'

def build():
    class Inner(models.Model):
        _name = 'inner'

class Hidden(models.Model):
    _name = 'hidden'
    _register = False
",
        )
        .view("order");
    let exists = |name| matches!(view.model(name), Lookup::Found(_));
    let names = ["checked", "tried", "failed", "yes", "no", "inner", "hidden"];
    let found: Vec<_> = names.into_iter().filter(|name| exists(name)).collect();
    assert_eq!(found, ["tried", "yes", "no"]);
}

#[test]
fn a_class_of_another_module_is_registered_once_and_there() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module(
            "child",
            &["order"],
            "
from odoo.addons.order.models import Order

class Child(Order):
    _name = 'child'
",
        );
    let snapshot = sources.snapshot();
    let names = |module| {
        let module = snapshot.module(module).unwrap();
        let names = module
            .definitions()
            .map(|class| class.class_name().to_owned());
        names.collect::<Vec<_>>()
    };
    assert_eq!(names("order"), ["Order"]);
    assert_eq!(names("child"), ["Child"]);
    let view = sources.view("child");
    let expected = ["child.Child", "order.Order", "base.Base"];
    assert_eq!(classes(model(&view, "child")), expected);
}

#[test]
fn a_base_without_registration_gives_its_parents() {
    for version in ["18.0", "20.0"] {
        let view = Sources::new(version)
            .module(
                "order",
                &["base"],
                "
class Shared(models.Model):
    _register = False
    _inherit = ['res.partner']

class Real(Shared):
    _name = 'real'

class Mixin:
    _inherits = {'res.users': 'user_id'}

class Delegating(Mixin, models.Model):
    _name = 'delegating'

    user_id = fields.Many2one('res.users', required=True, ondelete='cascade')
",
            )
            .view("order");
        assert_eq!(answer(model(&view, "real").field("name")), "found");
        assert_eq!(answer(model(&view, "delegating").field("login")), "found");
    }
}

#[test]
fn who_declares_a_model_with_computed_parents() {
    let snapshot = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Partner(models.Model):
    _name = 'res.partner'
    _inherit = parents()
",
        )
        .snapshot();
    let view = snapshot.view("order").unwrap();
    let declared = model(&view, "res.partner").declared_by();
    let names: Vec<_> = declared.map(|module| module.name()).collect();
    assert_eq!(names, ["base"]);
}

#[test]
fn who_declares_a_model_that_is_declared_again() {
    let sources = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
",
        )
        .module(
            "again",
            &["order"],
            "
class Order(models.Model):
    _name = 'order'
",
        )
        .module(
            "heir",
            &["again"],
            "
from odoo.addons.again.models import Order

class Heir(Order):
    _name = 'order'
",
        );
    for (module, expected) in [("order", "order"), ("again", "again"), ("heir", "heir")] {
        let view = sources.view(module);
        let declared = model(&view, "order").declared_by();
        let names: Vec<_> = declared.map(|module| module.name()).collect();
        assert_eq!(names, [expected]);
    }
}

#[test]
fn a_class_reaches_what_was_loaded_before_it() {
    let view = Sources::new("18.0")
        .module(
            "mail",
            &["base"],
            "
class Thread(models.AbstractModel):
    _name = 'mail.thread'

class Order(models.Model):
    _name = 'order'
    _inherit = 'mail.thread'

class First(models.Model):
    _inherit = 'order'

class Second(models.Model):
    _name = 'order'
    _inherit = ['order', 'missing']

class ThreadExtension(models.AbstractModel):
    _inherit = 'mail.thread'
",
        )
        .view("mail");
    let order = model(&view, "order");
    let after = |class: &str| {
        let class = view.snapshot().definition_of(class)?;
        let found = order.linearization_after(&class)?;
        assert!(!found.has_conflict);
        let names = found.classes.iter().filter_map(|class| {
            let class = class.get();
            class.module().map(|_| class.class_name().to_owned())
        });
        Some(names.collect::<Vec<_>>().join(" "))
    };
    let first = "First Order ThreadExtension Thread Base";
    assert_eq!(after("odoo.addons.mail.models.First").unwrap(), first);
    let second = after("odoo.addons.mail.models.Second").unwrap();
    assert_eq!(second, format!("Second {first}"));
    assert_eq!(after("odoo.addons.mail.models.Thread"), None);
}

#[test]
fn a_class_with_contradicting_parents_has_a_conflict() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class A(models.AbstractModel):
    _name = 'a'

class B(models.AbstractModel):
    _name = 'b'
    _inherit = 'a'

class Order(models.Model):
    _name = 'order'
    _inherit = ['a', 'b']
",
        )
        .view("order");
    let class = view
        .snapshot()
        .definition_of("odoo.addons.order.models.Order");
    let found = model(&view, "order").linearization_after(&class.unwrap());
    assert!(found.unwrap().has_conflict);
}

#[test]
fn a_mixin_that_is_listed_before_the_model_itself_comes_first() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Thread(models.AbstractModel):
    _name = 'mail.thread'

class Order(models.Model):
    _name = 'order'

class Extension(models.Model):
    _name = 'order'
    _inherit = ['mail.thread', 'order']
",
        )
        .view("order");
    let expected = [
        "order.Extension",
        "order.Thread",
        "order.Order",
        "base.Base",
    ];
    assert_eq!(classes(model(&view, "order")), expected);
}
