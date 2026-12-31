# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
from odoo import fields, models


class Order(models.Model):
    _name = "sale.order"

    name = fields.Char()
    user_id = fields.Many2one("res.users")
    partner_id = fields.Many2one("res.partner")
    margin = fields.Integer(groups="sale.group_manager")
    note = fields.Char(groups="base.group_user,!base.group_portal")
    debug = fields.Char(groups="base.group_no_one")
    token = fields.Char(groups=".")

    def _check_access(self, operation):
        return super()._check_access(operation)


class Product(models.Model):
    _name = "sale.product"
    _inherits = {"sale.template": "template_id"}

    template_id = fields.Many2one("sale.template")


class Template(models.Model):
    _name = "sale.template"

    title = fields.Char()


class Log(models.Model):
    _name = "sale.log"


class Mixin(models.AbstractModel):
    _name = "sale.mixin"


class Settings(models.TransientModel):
    _inherit = "res.config.settings"

    group_discount = fields.Selection(implied_group="sale.group_discount")
