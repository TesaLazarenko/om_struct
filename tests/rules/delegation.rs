// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Fields that come through `_inherits`.

use om_struct::ModelRef;

use crate::sources::{Sources, answer, model};

/// `through field of model` for a delegated field, `own` for others.
fn origin(model: ModelRef<'_>, name: &str) -> String {
    let field = model.field(name).found().unwrap();
    field.delegation().map_or_else(
        || "own".into(),
        |parent| format!("{} of {}", parent.field, parent.model),
    )
}

#[test]
fn parents_give_their_fields_but_not_methods() {
    let view = Sources::new("20.0")
        .module(
            "users",
            &["base"],
            "
class Extension(models.Model):
    _inherit = 'res.partner'

    email = fields.Char()

    def send(self):
        pass

class User(models.Model):
    _name = 'user'
    _inherits = {'res.partner': 'partner_id'}

    partner_id = fields.Many2one('res.partner', required=True, ondelete='cascade')

class Employee(models.Model):
    _name = 'employee'
    _inherits = {'user': 'user_id'}

    user_id = fields.Many2one('user', required=True, ondelete='cascade')
    name = fields.Char()
",
        )
        .view("users");
    let user = model(&view, "user");
    assert_eq!(origin(user, "email"), "partner_id of res.partner");
    assert_eq!(origin(user, "partner_id"), "own");
    assert_eq!(answer(user.member("send")), "absent");
    let employee = model(&view, "employee");
    assert_eq!(origin(employee, "email"), "user_id of user");
    assert_eq!(origin(employee, "partner_id"), "user_id of user");
    assert_eq!(origin(employee, "name"), "own");
    let email = employee.field("email").found().unwrap();
    let owner = email.definitions().next().unwrap().owner();
    assert_eq!(owner.class_name(), "Extension");
    assert!(employee.fields().any(|field| field.name() == "email"));
}

#[test]
fn the_last_parent_wins() {
    let view = Sources::new("18.0")
        .module(
            "both",
            &["base"],
            "
class Both(models.Model):
    _name = 'both'
    _inherits = {'res.partner': 'partner_id', 'res.users': 'user_id'}

class Partner(models.Model):
    _inherit = 'res.partner'

    login = fields.Html()
",
        )
        .view("both");
    let both = model(&view, "both");
    assert_eq!(origin(both, "login"), "user_id of res.users");
    assert_eq!(origin(both, "name"), "partner_id of res.partner");
}

#[test]
fn a_mixin_passes_its_parents() {
    let view = Sources::new("18.0")
        .module(
            "mixin",
            &["base"],
            "
class Mixin(models.AbstractModel):
    _name = 'mixin'
    _inherits = {'res.partner': 'partner_id'}

class Order(models.Model):
    _name = 'order'
    _inherit = 'mixin'
",
        )
        .view("mixin");
    assert_eq!(answer(model(&view, "mixin").field("name")), "absent");
    let order = model(&view, "order");
    assert_eq!(origin(order, "name"), "partner_id of res.partner");
}

#[test]
fn delegate_of_a_field_counts_until_18() {
    let write = |version| {
        Sources::new(version)
            .module(
                "cron",
                &["base"],
                "
class Cron(models.Model):
    _name = 'cron'

    partner_id = fields.Many2one('res.partner', delegate=True)
",
            )
            .view("cron")
    };
    let old = write("18.0");
    let cron = model(&old, "cron");
    assert_eq!(origin(cron, "name"), "partner_id of res.partner");
    let new = write("19.0");
    assert_eq!(answer(model(&new, "cron").field("name")), "absent");
}

#[test]
fn another_module_may_change_the_parent() {
    let sources = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
    _inherits = {'res.partner': 'partner_id'}
",
        )
        .module(
            "extension",
            &["order"],
            "
class Order(models.Model):
    _inherit = 'order'
    _inherits = {'res.partner': 'owner_id', 'res.users': 'user_id'}
",
        );
    let origin_in = |module, field| {
        let view = sources.view(module);
        origin(model(&view, "order"), field)
    };
    assert_eq!(origin_in("order", "name"), "partner_id of res.partner");
    assert_eq!(origin_in("extension", "name"), "owner_id of res.partner");
    assert_eq!(origin_in("extension", "login"), "user_id of res.users");
}

#[test]
fn models_that_delegate_to_each_other() {
    let view = Sources::new("18.0")
        .module(
            "loop",
            &["base"],
            "
class Left(models.Model):
    _name = 'left'
    _inherits = {'right': 'right_id'}

class Right(models.Model):
    _name = 'right'
    _inherits = {'left': 'left_id'}

    size = fields.Integer()
",
        )
        .view("loop");
    let left = model(&view, "left");
    assert_eq!(origin(left, "size"), "right_id of right");
    assert_eq!(answer(left.field("nothing")), "absent");
}
