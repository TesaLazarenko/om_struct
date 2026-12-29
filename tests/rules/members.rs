// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Fields, methods and attributes of models.

use om_struct::{Binding, MemberContent, MemberRef, ModelRef};

use crate::sources::{Sources, answer, file_name, model};

fn fields(model: ModelRef<'_>) -> Vec<&str> {
    model.fields().map(|field| field.name()).collect()
}

#[test]
fn definitions_stand_in_the_order_of_super() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    state = fields.Char()

    def confirm(self, force=False):
        pass

class Extension(models.Model):
    _inherit = 'order'

    state = fields.Html()

    def confirm(self, force=False, *, notify=True):
        return super().confirm(force)
",
        )
        .view("order");
    let order = model(&view, "order");
    let confirm = order.method("confirm").found().unwrap();
    let owners: Vec<_> = confirm
        .definitions()
        .map(|step| step.owner().class_name())
        .collect();
    assert_eq!(owners, ["Extension", "Order"]);
    let signature = confirm.signature().to_string();
    assert_eq!(signature, "(self, force=False, *, notify=True)");
    let state = order.field("state").found().unwrap();
    assert_eq!(state.kind(), "html");
    assert_eq!(state.definitions().count(), 2);
    assert_eq!(answer(order.member("nothing")), "absent");
}

#[test]
fn an_attribute_may_hide_a_method() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
def check(self):
    pass

class Order(models.Model):
    _name = 'order'
    write = check
",
        )
        .view("order");
    let order = model(&view, "order");
    let write = order.member("write").found().unwrap();
    assert!(matches!(write, MemberRef::Attribute(_)));
    assert_eq!(write.definitions().count(), 2);
    let method = order.method("write").found().unwrap();
    assert_eq!(method.signature().to_string(), "(self, vals)");
}

#[test]
fn service_fields_of_a_regular_model() {
    let log = ["create_date", "create_uid", "write_date", "write_uid"];
    for version in ["18.0", "20.0"] {
        let view = Sources::new(version)
            .module(
                "order",
                &["base"],
                "
class Order(models.Model):
    _name = 'order'

class Mixin(models.AbstractModel):
    _name = 'mixin'

class Report(models.Model):
    _name = 'report'
    _auto = False

class Logged(models.Model):
    _name = 'logged'
    _auto = False
    _log_access = True

class Extension(models.Model):
    _inherit = 'report'
    _log_access = True
",
            )
            .view("order");
        let order = model(&view, "order");
        let names = [&log[..2], &["display_name", "id"], &log[2..]].concat();
        assert_eq!(fields(order), names, "{version}");
        assert_eq!(fields(model(&view, "logged")), names, "{version}");
        assert_eq!(fields(model(&view, "report")), ["display_name", "id"]);
        let abstract_fields = fields(model(&view, "mixin"));
        let expected: &[&str] = if version == "18.0" {
            &[]
        } else {
            &["display_name", "id"]
        };
        assert_eq!(abstract_fields, expected, "{version}");
        let created = order.field("create_uid").found().unwrap();
        let definition = created.definitions().next().unwrap();
        assert!(definition.is_implicit());
        assert_eq!(definition.location(), definition.owner().location());
        assert_eq!(created.kind(), "many2one");
    }
}

#[test]
fn a_written_service_field_is_kept() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    create_date = fields.Datetime('When')
",
        )
        .view("order");
    let field = model(&view, "order").field("create_date").found().unwrap();
    assert!(!field.definitions().next().unwrap().is_implicit());
}

#[test]
fn every_model_has_service_attributes() {
    let view = Sources::new("18.0").view("base");
    let partner = model(&view, "res.partner");
    for name in ["env", "pool", "_ids", "_fields", "__class__", "_name"] {
        assert_eq!(answer(partner.member(name)), "found", "{name}");
        assert_eq!(answer(partner.field(name)), "absent", "{name}");
    }
}

#[test]
fn members_assigned_after_the_class() {
    let view = Sources::new("18.0")
        .module(
            "rule",
            &["base"],
            "
class Rule(models.Model):
    _name = 'rule'

global_ = fields.Integer()
setattr(Rule, 'global', global_)
global_.__set_name__(Rule, 'global')
Rule.other = fields.Char()
",
        )
        .view("rule");
    let rule = model(&view, "rule");
    assert_eq!(rule.field("global").found().unwrap().kind(), "integer");
    assert_eq!(rule.field("other").found().unwrap().kind(), "char");
    assert_eq!(rule.gaps(), []);
}

#[test]
fn private_names_are_mangled() {
    let sources = Sources::new("18.0").module(
        "order",
        &["base"],
        "
class _Order(models.Model):
    _name = 'order'

    def __secret(self):
        pass
",
    );
    let view = sources.view("order");
    let order = model(&view, "order");
    assert_eq!(answer(order.method("__secret")), "absent");
    let secret = order.method("_Order__secret").found().unwrap();
    let location = secret.definitions().next().unwrap().location();
    assert_eq!(file_name(location.path()), "models.py");
    assert_eq!((location.line(), location.column()), (6, 8));
}

#[test]
fn names_in_slots_are_attributes() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
    __slots__ = ('cache', '__path')

class Extension(models.Model):
    _inherit = 'order'
    __slots__ = 'single'
",
        )
        .view("order");
    let order = model(&view, "order");
    for name in ["cache", "_Order__path", "single"] {
        let member = order.member(name).found().unwrap();
        assert!(matches!(member, MemberRef::Attribute(_)), "{name}");
    }
    assert_eq!(answer(order.member("__path")), "absent");
}

#[test]
fn unpacked_arguments_of_a_decorator() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    @api.depends(*DAYS, 'size')
    def _compute_day(self):
        pass

    @api.depends('size')
    def _compute_size(self):
        pass
",
        )
        .view("order");
    let has_unpack = |name| {
        let method = model(&view, "order").method(name).found().unwrap();
        let definition = method.definitions().next().unwrap();
        let MemberContent::Method(facts) = definition.content() else {
            panic!("{name} is not a method");
        };
        facts.decorators()[0].has_unpack
    };
    assert!(has_unpack("_compute_day"));
    assert!(!has_unpack("_compute_size"));
}

#[test]
fn a_column_counts_bytes() {
    let sources = Sources::new("18.0").module(
        "order",
        &["base"],
        "
class Order(models.Model):
    _name = 'order'

    x = 'їжак'; name = fields.Char('Назва')
",
    );
    let view = sources.view("order");
    let field = model(&view, "order").field("name").found().unwrap();
    let location = field.definitions().next().unwrap().location();
    assert_eq!((location.line(), location.column()), (6, 20));
    let text = std::fs::read_to_string(sources.path("addons/order/models.py")).unwrap();
    let span = location.span();
    assert_eq!(&text[span.start as usize..span.end as usize], "name");
}

#[test]
fn new_field_classes_of_a_module() {
    let field_class = "from odoo import fields\n\nclass Json(fields.Field):\n    type = 'json'\n";
    let view = Sources::new("20.0")
        .module(
            "order",
            &["base"],
            "
from .json import Json
from . import patch

class Order(models.Model):
    _name = 'order'

    own = Json()
    data = fields.Data()
    helper = models.helper()
",
        )
        .file("addons/order/json.py", field_class)
        .file(
            "addons/order/patch.py",
            "from odoo import fields\nfrom .json import Json\n\nfields.Data = Json\n",
        )
        .view("order");
    let order = model(&view, "order");
    assert_eq!(order.field("own").found().unwrap().kind(), "json");
    assert_eq!(order.field("data").found().unwrap().kind(), "json");
    let helper = order.member("helper").found().unwrap();
    let content = helper.definitions().next().unwrap().content();
    assert!(matches!(content, MemberContent::Attribute));
}

#[test]
fn signatures_are_given_as_written() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    @api.model
    def search(self, domain: list, /, limit=-1, *args, order='id', **kwargs) -> 'Order':
        pass

    @classmethod
    def build(cls):
        pass

    @property
    def total(self):
        pass

    @total.setter
    def total(self, value):
        pass
",
        )
        .view("order");
    let order = model(&view, "order");
    let signature = |name| order.method(name).found().unwrap().signature().to_string();
    let expected = "(self, domain, /, limit=-1, *args, order='id', **kwargs)";
    assert_eq!(signature("search"), expected);
    let search = order.method("search").found().unwrap().signature();
    assert_eq!(search.returns(), Some("'Order'"));
    let binding = |name| order.method(name).found().unwrap().binding();
    assert_eq!(binding("search"), Binding::Instance);
    assert_eq!(binding("build"), Binding::Class);
    assert_eq!(binding("total"), Binding::Property);
    assert_eq!(search.parameters()[1].annotation.as_deref(), Some("list"));
    assert_eq!(signature("total"), "(self)");
    assert_eq!(signature("build"), "(cls)");
}

#[test]
fn the_last_of_several_definitions_in_a_class_counts() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    first = fields.Char()
    second = fields.Char()
    third = fields.Char()
    first = fields.Html()

    def second(self):
        pass

    third = None
",
        )
        .view("order");
    let order = model(&view, "order");
    assert_eq!(order.field("first").found().unwrap().kind(), "html");
    assert_eq!(answer(order.field("second")), "absent");
    assert_eq!(answer(order.method("second")), "found");
    assert_eq!(answer(order.field("third")), "absent");
    assert_eq!(answer(order.member("third")), "found");
}

#[test]
fn service_fields_use_the_field_classes_of_that_moment() {
    let view = Sources::new("18.0")
        .module(
            "zone",
            &["base"],
            "
class ZonedDatetime(fields.Datetime):
    type = 'zoned'

class Before(models.Model):
    _name = 'before'

fields.Datetime = ZonedDatetime

class After(models.Model):
    _name = 'after'
",
        )
        .view("zone");
    let kind = |name| {
        let field = model(&view, name).field("create_date");
        field.found().unwrap().kind().to_owned()
    };
    assert_eq!(kind("before"), "datetime");
    assert_eq!(kind("after"), "zoned");
}

#[test]
fn an_annotation_without_a_value_does_not_change_a_name() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
fields: object
models: object
LABEL: str
LABEL = 'Label'

class Order(models.Model):
    _name = 'order'
    LABEL: str

    title = fields.Char(LABEL)

class SameFile(models.Model):
    _name = 'same.file'

    title = fields.Char(LABEL)
",
        )
        .module(
            "importing",
            &["order"],
            "
from odoo.addons.order.models import LABEL

class Importing(models.Model):
    _name = 'importing'

    title = fields.Char(LABEL)
",
        )
        .view("importing");
    for name in ["order", "same.file", "importing"] {
        let title = model(&view, name).field("title").found().unwrap();
        let label = title.argument("string").unwrap();
        assert_eq!(label.to_string(), "'Label'", "{name}");
    }
}
