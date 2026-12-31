# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
from odoo import models


class Order(models.Model):
    _inherit = "sale.order"

    def count(self):
        return self.env.user.has_group("stock.group_stock")


class Portal(models.AbstractModel):
    _name = "portal.mixin"


class Letter(models.Model):
    _name = "stock.letter"
    _inherit = "portal.mixin"
