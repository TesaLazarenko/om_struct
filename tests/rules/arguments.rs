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
    assert_eq!(argument(order, "looped", "comodel_name"), "-");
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
