// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of fields after merging.

use om_struct::{ModelRef, Value};

use crate::sources::{Sources, model};

/// The final value as Python source; `-` when nobody passes the parameter.
fn argument(model: ModelRef<'_>, field: &str, name: &str) -> String {
    let field = model.field(field).found().unwrap();
    field
        .argument(name)
        .map_or_else(|| "-".into(), |value| value.to_string())
}

#[test]
fn later_definitions_replace_single_parameters() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    title = fields.Char('Title', required=True, help='Old')
    total = fields.Integer(help='Lost')

class Extension(models.Model):
    _inherit = 'order'

    title = fields.Char(help='New')
    total = fields.Char(string='Total')
",
        )
        .view("order");
    let order = model(&view, "order");
    assert_eq!(argument(order, "title", "string"), "'Title'");
    assert_eq!(argument(order, "title", "help"), "'New'");
    assert_eq!(argument(order, "title", "required"), "True");
    assert_eq!(argument(order, "title", "groups"), "-");
    assert_eq!(argument(order, "total", "string"), "'Total'");
    assert_eq!(argument(order, "total", "help"), "-");
}

#[test]
fn a_subclass_keeps_the_parameters_of_its_base() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    note = fields.Char(help='Kept')
    text = fields.Html(help='Lost')

class Extension(models.Model):
    _inherit = 'order'

    note = fields.Html()
    text = fields.Char()
",
        )
        .view("order");
    let order = model(&view, "order");
    assert_eq!(argument(order, "note", "help"), "'Kept'");
    assert_eq!(argument(order, "text", "help"), "-");
}

#[test]
fn flags_that_odoo_derives() {
    let view = Sources::new("20.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    plain = fields.Integer()
    computed = fields.Integer(compute='_compute')
    editable = fields.Integer(compute='_compute', store=True, readonly=False)
    inversible = fields.Integer(compute='_compute', inverse='_inverse')
    by_function = fields.Integer(compute=lambda self: None)
    switched_off = fields.Integer(compute=False)
    state = fields.Char()
",
        )
        .view("order");
    let order = model(&view, "order");
    let flags = |field| {
        let flags = ["store", "readonly", "copy"].map(|name| argument(order, field, name));
        flags.join(" ")
    };
    assert_eq!(flags("plain"), "True False True");
    assert_eq!(flags("computed"), "False True False");
    assert_eq!(flags("editable"), "True False True");
    assert_eq!(flags("inversible"), "False False False");
    assert_eq!(flags("by_function"), "False True False");
    assert_eq!(flags("switched_off"), "True False True");
    assert_eq!(flags("state"), "True False False");
}

#[test]
fn related_fields_take_parameters_from_the_target() {
    let view = Sources::new("20.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    user_id = fields.Many2one('user')
    partner_id = fields.Many2one(related='user_id.partner_id', string='Own')
    partner_name = fields.Char(related=['partner_id', 'name'])
    looped = fields.Many2one(related='looped')

class User(models.Model):
    _name = 'user'
    _inherits = {'res.partner': 'partner_id'}

    partner_id = fields.Many2one('res.partner', 'Contact', help='Who', required=True)

class Partner(models.Model):
    _inherit = 'res.partner'

    name = fields.Char(help='Full name', readonly=True, compute='_compute_name')
",
        )
        .view("order");
    let order = model(&view, "order");
    let partner = order.field("partner_id").found().unwrap();
    assert_eq!(partner.comodel(), Some(Value::Str("res.partner".into())));
    let target = partner.related_field().unwrap();
    assert_eq!(target.name(), "partner_id");
    assert_eq!(argument(order, "partner_id", "string"), "'Own'");
    assert_eq!(argument(order, "partner_id", "help"), "'Who'");
    assert_eq!(argument(order, "partner_id", "store"), "False");
    assert_eq!(argument(order, "partner_id", "required"), "False");
    assert_eq!(argument(order, "partner_name", "help"), "'Full name'");
    assert_eq!(argument(order, "looped", "comodel_name"), "'looped'");
    let user = model(&view, "user");
    assert_eq!(argument(user, "name", "related"), "'partner_id.name'");
    assert_eq!(argument(user, "name", "help"), "'Full name'");
    assert_eq!(argument(user, "name", "readonly"), "True");
    assert_eq!(argument(user, "name", "store"), "False");
    assert_eq!(argument(user, "name", "compute"), "-");
    assert_eq!(argument(user, "partner_id", "delegate"), "True");
}

#[test]
fn choices_are_extended() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    state = fields.Selection([('draft', 'Draft'), ('done', 'Done')])
    kind = fields.Selection(selection='_kinds')
    size = fields.Selection(SIZES)

class Extension(models.Model):
    _inherit = 'order'

    state = fields.Selection(
        selection_add=[('draft',), ('sent', 'Sent'), ('done', 'Finished')],
        ondelete={'sent': 'cascade'},
    )
    size = fields.Selection(selection_add=[('xl', 'Extra')])

class Another(models.Model):
    _inherit = 'order'

    state = fields.Selection(selection_add=[('lost', 'Lost')])
",
        )
        .view("order");
    let order = model(&view, "order");
    let expected = "[('draft', 'Draft'), ('sent', 'Sent'), ('done', 'Finished'), ('lost', 'Lost')]";
    assert_eq!(argument(order, "state", "selection"), expected);
    let expected = "{'sent': 'cascade', 'lost': 'set null'}";
    assert_eq!(argument(order, "state", "ondelete"), expected);
    assert_eq!(argument(order, "kind", "selection"), "'_kinds'");
    let size = order.field("size").found().unwrap();
    assert!(matches!(
        size.argument("selection"),
        Some(Value::Computed(_))
    ));
}

#[test]
fn unpacked_arguments() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
KNOWN = {'readonly': True, 'copy': False}

class Order(models.Model):
    _name = 'order'

    known = fields.Integer('Size', **KNOWN)
    unknown = fields.Integer('Size', **arguments())
",
        )
        .view("order");
    let order = model(&view, "order");
    assert_eq!(argument(order, "known", "readonly"), "True");
    assert_eq!(argument(order, "known", "store"), "True");
    assert_eq!(argument(order, "unknown", "string"), "'Size'");
    assert_eq!(argument(order, "unknown", "store"), "-");
    let has_unpack = |name| order.field(name).found().unwrap().has_unpack();
    assert!(!has_unpack("known"));
    assert!(has_unpack("unknown"));
}

#[test]
fn parameters_that_classes_of_fields_do_not_know() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Tracked(models.AbstractModel):
    _name = 'tracked'

    def _valid_field_parameter(self, field, name):
        return name == 'tracking'

class Order(models.Model):
    _name = 'order'
    _inherit = 'tracked'

    size = fields.Integer(tracking=5)
    own = fields.Integer(related='size')
    twice = fields.Integer(related='own')

class Line(models.Model):
    _name = 'line'

    order_id = fields.Many2one('order')
    size = fields.Integer(related='order_id.size')

class Base(models.AbstractModel):
    _inherit = 'base'

    def _valid_field_parameter(self, field, name):
        return self._abstract

class Mixin(models.AbstractModel):
    _name = 'mixin'

    note = fields.Char(tracking=True)

class Page(models.Model):
    _name = 'page'
    _inherit = 'mixin'

    page_id = fields.Many2one('page')
    copied = fields.Char(related='page_id.note')
",
        )
        .view("order");
    let copied = model(&view, "page").field("copied").found().unwrap();
    assert_eq!(
        copied.argument("tracking"),
        Some(Value::Computed("True".into()))
    );
    let order = model(&view, "order");
    assert_eq!(argument(order, "own", "tracking"), "5");
    assert_eq!(argument(order, "twice", "tracking"), "-");
    let size = model(&view, "line").field("size").found().unwrap();
    assert_eq!(size.argument("tracking"), Some(Value::Computed("5".into())));
}

#[test]
fn old_names_and_short_forms_of_parameters() {
    let text = "
class Order(models.Model):
    _name = 'order'

    size = fields.Integer(aggregator='max')
    rate = fields.Integer(group_operator='max')
    note = fields.Html(sanitize='email_outgoing', sanitize_tags=True)

class Extension(models.Model):
    _inherit = 'order'

    size = fields.Integer(group_operator='min')
    rate = fields.Integer(aggregator='sum')
";
    for (version, size, rate) in [("18.0", "'min'", "'max'"), ("20.0", "'max'", "'sum'")] {
        let view = Sources::new(version)
            .module("order", &["base"], text)
            .view("order");
        let order = model(&view, "order");
        assert_eq!(argument(order, "size", "aggregator"), size);
        assert_eq!(argument(order, "rate", "aggregator"), rate);
        assert_eq!(argument(order, "note", "sanitize"), "True");
        assert_eq!(argument(order, "note", "sanitize_tags"), "True");
        assert_eq!(argument(order, "note", "sanitize_attributes"), "False");
    }
}

#[test]
fn a_class_of_fields_with_its_own_defaults() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Price(fields.Integer):
    def __init__(self, string='Price', **kwargs):
        kwargs.setdefault('copy', False)
        super().__init__(string=string, **kwargs)

class Order(models.Model):
    _name = 'order'

    price = Price('Total', readonly=True)
",
        )
        .view("order");
    let order = model(&view, "order");
    let price = order.field("price").found().unwrap();
    assert!(price.has_unpack());
    assert_eq!(price.argument("copy"), None);
    assert_eq!(argument(order, "price", "string"), "'Total'");
    assert_eq!(argument(order, "price", "readonly"), "True");
}

#[test]
fn all_parameters_at_once() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    size = fields.Integer('Size', help='How big')
    copied = fields.Integer(related='size')
",
        )
        .view("order");
    let order = model(&view, "order");
    let arguments = order.field("copied").found().unwrap().arguments();
    let shown: Vec<_> = arguments
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let expected = [
        "company_dependent=False",
        "copy=False",
        "help='How big'",
        "readonly=True",
        "related='size'",
        "required=False",
        "store=False",
        "string='Size'",
    ];
    assert_eq!(shown, expected);
}

#[test]
fn long_chains_of_related_fields_end() {
    let link = |step| {
        let previous = step - 1;
        format!("    f{step} = fields.Many2one(related='f{previous}.f{previous}')")
    };
    let links = (1..40).map(link).collect::<Vec<_>>().join("\n");
    let text = format!(
        "class Order(models.Model):\n    _name = 'order'\n    f0 = fields.Many2one('order')\n{links}"
    );
    let view = Sources::new("18.0")
        .module("order", &["base"], &text)
        .view("order");
    let order = model(&view, "order");
    assert_eq!(argument(order, "f3", "comodel_name"), "'order'");
    let last = order.field("f39").found().unwrap().comodel();
    assert!(matches!(last, Some(Value::Computed(_))));
}

#[test]
fn all_arguments_include_those_that_others_imply() {
    let view = Sources::new("19.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
    body = fields.Html(sanitize='email_outgoing')
",
        )
        .view("order");
    let order = model(&view, "order");
    let body = order.field("body").found().unwrap();
    let all = body.arguments();
    for name in ["sanitize_tags", "sanitize_output_method"] {
        assert!(body.argument(name).is_some());
        assert_eq!(all.get(name).cloned(), body.argument(name));
    }
}

#[test]
fn all_arguments_of_models_that_lead_to_each_other() {
    let view = Sources::new("18.0")
        .module(
            "loop",
            &["base"],
            "
class Left(models.Model):
    _name = 'left'
    _inherits = {'right': 'right_id'}

    right_id = fields.Many2one('right')
    size = fields.Integer(related='right_id.size', help='Left')
    level = fields.Integer(related='right_id.left_id.level', tracking=True)

class Right(models.Model):
    _name = 'right'
    _inherits = {'left': 'left_id'}

    left_id = fields.Many2one('left')
    size = fields.Integer(related='left_id.size', group_operator='max')
    weight = fields.Integer(related='left_id.right_id.weight', digits=(16, 3))
",
        )
        .view("loop");
    for model in view.models() {
        for field in model.fields() {
            for (name, value) in field.arguments() {
                let what = format!("{name} of {}.{}", model.name(), field.name());
                assert_eq!(field.argument(&name), Some(value), "{what}");
            }
        }
    }
    let size = model(&view, "left").field("size").found().unwrap();
    assert!(size.arguments().contains_key("group_operator"));
}
