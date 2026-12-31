# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
from odoo import fields, models


class Base(models.AbstractModel):
    _name = "base"

    def _check_access(self, operation):
        pass


class Groups(models.Model):
    _name = "res.groups"

    name = fields.Char()
    implied_ids = fields.Many2many("res.groups")


class Settings(models.TransientModel):
    _name = "res.config.settings"


class Partner(models.Model):
    _name = "res.partner"

    name = fields.Char()
    signup_token = fields.Char(groups="base.group_system")


class Users(models.Model):
    _name = "res.users"

    login = fields.Char()
    name = fields.Char(user_writeable=True)
    email = fields.Char(user_writeable=True)

    def has_group(self, group):
        return True
