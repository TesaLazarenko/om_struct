# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
from odoo import fields, models


class Shelf(models.Model):
    _name = "shop.shelf"

    name = fields.Char()
    company_id = fields.Many2one("res.partner")


class ShelfLine(models.Model):
    _name = "shop.shelf.line"

    shelf_id = fields.Many2one("shop.shelf")


class Order(models.Model):
    _inherit = "sale.order"

    shelf_note = fields.Char(groups="sale.group_menager")
