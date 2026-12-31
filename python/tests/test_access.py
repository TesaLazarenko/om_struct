# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Groups, access rights and record rules on small sources."""

from __future__ import annotations

import pytest

from om_struct import (
    AccessRole,
    Decision,
    ExclusiveGroupsError,
    Group,
    Operation,
    Project,
    Status,
    UnknownGroupError,
    View,
)

from conftest import Sources

MODELS = '''
from odoo import fields, models


class Order(models.Model):
    _name = "order"
    _inherits = {"res.partner": "partner_id"}

    partner_id = fields.Many2one("res.partner", required=True)
    margin = fields.Integer(groups="shop.manager,!shop.trainee")
    secret = fields.Integer(groups=".")
    code = fields.Integer(groups=compute_groups())


class Settings(models.TransientModel):
    _name = "res.config.settings"

    group_margin = fields.Integer(implied_group="shop.margins")
'''
SWITCHING = '''
from odoo import models


class Order(models.Model):
    _name = "order"

    def switch(self):
        self.env.ref("base.group_user").implied_ids += self.env.ref("shop.margins")
'''
SECURITY = """<?xml version="1.0" encoding="utf-8"?>
<odoo>
    <record id="category" model="ir.module.category">
        <field name="name">Shop</field>
    </record>
    <record id="user" model="res.groups">
        <field name="name">User</field>
        <field name="category_id" ref="category"/>
        <field name="implied_ids" eval="[(4, ref('base.group_user'))]"/>
    </record>
    <record id="manager" model="res.groups">
        <field name="name">Manager</field>
        <field name="implied_ids" eval="[(6, 0, [ref('user')])]"/>
    </record>
    <record id="trainee" model="res.groups">
        <field name="name">Trainee</field>
    </record>
    <record id="margins" model="res.groups">
        <field name="name">Margins</field>
    </record>
    <record id="own" model="ir.rule">
        <field name="name">Own orders</field>
        <field name="model_id" ref="model_order"/>
        <field name="domain_force">[('create_uid', '=', user.id)]</field>
        <field name="groups" eval="[(4, ref('user'))]"/>
    </record>
    <record id="everyone" model="ir.rule">
        <field name="name">Not archived</field>
        <field name="model_id" ref="model_order"/>
        <field name="domain_force">[('active', '=', True)]</field>
    </record>
    <menuitem id="orders" name="Orders" groups="trainee"/>
    <record id="form" model="ir.ui.view">
        <field name="model">order</field>
        <field name="arch" type="xml"><form><field name="secret" groups="!shop.margins"/></form></field>
    </record>
</odoo>
"""
ACCESS = """id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink
order_user,Order of user,model_order,user,1,1,1,0
order_manager,Order of manager,model_order,manager,1,1,1,1
partner_user,Partner of user,base.model_res_partner,user,1,1,1,0
"""
BASE = """<odoo>
    <record id="group_user" model="res.groups"><field name="name">Internal</field></record>
    <record id="group_portal" model="res.groups"><field name="name">Portal</field></record>
    <record id="group_public" model="res.groups"><field name="name">Public</field></record>
</odoo>
"""


@pytest.fixture
def project(sources: Sources) -> Project:
    sources.file("odoo/addons/base/__manifest__.py", "{'data': ['groups.xml']}\n")
    sources.file("odoo/addons/base/groups.xml", BASE)
    sources.module("shop", ["base"], MODELS)
    manifest = "{'depends': ['base'], 'data': ['security.xml', 'ir.model.access.csv', 'no.xml']}\n"
    sources.file("odoo/addons/shop/__manifest__.py", manifest)
    sources.file("odoo/addons/shop/security.xml", SECURITY)
    sources.file("odoo/addons/shop/ir.model.access.csv", ACCESS)
    return sources.project()


@pytest.fixture
def view(project: Project) -> View:
    return project.snapshot().view("shop")


def group(view: View, xmlid: str) -> Group:
    found = view.group(xmlid)
    assert found is not None
    return found


def decide(view: View, operation: str, *groups: str) -> Decision:
    model = view.model("order")
    assert model is not None
    return model.decision(operation, groups)


def ids(groups: list[Group]) -> list[str]:
    return [item.xmlid for item in groups]


def test_groups(view: View) -> None:
    manager, user = group(view, "shop.manager"), group(view, "shop.user")
    assert (user.name, user.full_name) == ("User", "Shop / User")
    assert user.category is not None
    assert (user.category.xmlid, user.category.name) == ("shop.category", "Shop")
    assert user.privilege is None
    [link] = manager.implied
    assert link.group == user
    assert link.definition is not None
    assert link.definition.xmlid == "shop.manager"
    assert [item.group for item in user.implied_by] == [manager]
    assert ids(manager.all_implied) == ["base.group_user", "shop.user"]
    assert ids(group(view, "base.group_user").all_implied_by) == ["shop.manager", "shop.user"]
    assert user.disjoint == []
    assert ids(group(view, "base.group_user").disjoint) == ["base.group_portal", "base.group_public"]
    assert [item.xmlid for item in user.access] == [
        "shop.own",
        "shop.order_user",
        "shop.partner_user",
    ]
    assert "shop.user" in ids(view.groups)
    assert user.gaps == []


def test_lookup_of_groups(view: View) -> None:
    assert view.group("shop.nobody") is None
    assert view.lookup_group("shop.nobody").status is Status.ABSENT
    assert view.lookup_group("shop.user").status is Status.FOUND


def test_switches(view: View) -> None:
    [switch] = group(view, "shop.margins").switches()
    assert switch.kind == "setting"
    assert switch.field is not None
    assert switch.field.name == "group_margin"
    assert switch.groups == ["base.group_user"]
    assert switch.extent is None


def test_switches_in_code(project: Project, sources: Sources) -> None:
    sources.file("odoo/addons/shop/models.py", SWITCHING)
    [switch] = group(project.snapshot().view("shop"), "shop.margins").switches()
    assert (switch.kind, switch.function, switch.field) == ("code", "switch", None)
    assert switch.extent is not None


def test_uses(view: View) -> None:
    [use] = group(view, "shop.trainee").uses()
    assert (use.kind, use.model, use.owner) == ("record", "ir.ui.menu", "shop.orders")
    assert (use.group, use.module, use.used_by) == ("shop.trainee", "shop", "groups")
    assert use.extent.start_line > 1
    module = view.snapshot.module("shop")
    assert module is not None
    assert use in module.group_uses()


def test_groups_in_views(view: View) -> None:
    order = view.model("order")
    assert order is not None
    secret, code = order.field("secret"), order.field("code")
    assert secret is not None
    assert code is not None
    [use] = secret.groups_in_views()
    assert (use.group, use.is_excluded, use.element) == ("shop.margins", True, "field secret")
    assert not use.is_removed
    assert code.groups_in_views() == []


def test_fields(view: View) -> None:
    [seen] = group(view, "shop.manager").fields
    [hidden] = group(view, "shop.trainee").fields
    assert seen.field == hidden.field
    assert (seen.is_excluded, hidden.is_excluded) == (False, True)
    margin = seen.field
    assert margin.visibility.kind == "groups"
    assert margin.visibility.any_of == ["shop.manager"]
    assert margin.visibility.none_of == ["shop.trainee"]
    assert margin.is_visible_to(["shop.manager"]) is True
    assert margin.is_visible_to(["shop.manager", "shop.trainee"]) is False
    order = margin.model
    kinds = {}
    for name in ("partner_id", "secret", "code"):
        field = order.field(name)
        assert field is not None
        kinds[name] = (field.visibility.kind, field.is_visible_to(["shop.user"]))
    assert kinds == {
        "partner_id": ("everyone", True),
        "secret": ("nobody", False),
        "code": ("unknown", None),
    }
    assert margin.visibility_gaps == margin.visibility_gaps_for(["shop.user"]) == []


def test_access_records(view: View) -> None:
    order = view.model("order")
    assert order is not None
    records = {item.xmlid: item for item in order.access}
    assert set(records) == {
        "shop.own",
        "shop.everyone",
        "shop.order_user",
        "shop.order_manager",
    }
    own, grant = records["shop.own"], records["shop.order_user"]
    assert [own.role, records["shop.everyone"].role, grant.role] == [
        AccessRole.GROUP_RULE,
        AccessRole.GLOBAL_RULE,
        AccessRole.GRANT,
    ]
    assert (own.name, own.model, own.groups) == ("Own orders", "order", ["shop.user"])
    assert own.operations == list(Operation)
    assert grant.operations == [Operation.READ, Operation.WRITE, Operation.CREATE]
    assert grant.computed_operations == []
    assert own.domain == "[('create_uid', '=', user.id)]"
    assert (own.filter.kind, grant.filter.kind) == ("domain", "all")
    assert str(own.conditions) == "[('create_uid', '=', Computed('user.id'))]"
    assert (own.is_active, own.asks, own.switches(), own.gaps) == (True, [], [], [])
    assert order.external_ids == ["shop.model_order"]
    assert not order.checks_inherits_access
    assert order.checks_parent("partner_id")
    assert order.access_gaps == []
    assert {item.xmlid for item in view.access_records} > set(records)
    assert view.access_gaps == []


def test_decisions(view: View) -> None:
    allowed = decide(view, "read", "shop.user")
    assert allowed.allowed is True
    assert allowed.operation is Operation.READ
    assert [item.xmlid for item in allowed.grants] == ["shop.order_user"]
    assert [item.xmlid for item in allowed.group_rules] == ["shop.own"]
    assert [item.xmlid for item in allowed.restrictions] == ["shop.everyone"]
    assert allowed.filter is not None
    assert allowed.filter.kind == "and"
    names = {part.record.xmlid for part in allowed.filter.parts if part.record}
    assert names == {"shop.own", "shop.everyone"}
    assert (allowed.denial, allowed.denied_by, allowed.gaps) == (None, None, [])
    assert ids(allowed.granted_to()) == ["shop.manager", "shop.user"]
    assert (allowed.possibly_granted_to(), allowed.switched()) == ([], [])

    denied = decide(view, "unlink", "shop.user")
    assert (denied.allowed, denied.denial, denied.filter) == (False, "no_grant", None)
    assert ids(denied.granted_to()) == ["shop.manager"]
    assert [(model, ids(groups)) for model, groups in denied.needs()] == [
        ("order", ["shop.manager"])
    ]
    assert denied == decide(view, "unlink", "shop.user")
    assert denied != allowed


def test_creation_of_parents(view: View) -> None:
    created = decide(view, "create", "shop.user")
    assert (created.allowed, created.creates_parents) == (True, ["res.partner"])


def test_errors(view: View) -> None:
    with pytest.raises(UnknownGroupError, match="shop.nobody"):
        decide(view, "read", "shop.nobody")
    with pytest.raises(ExclusiveGroupsError, match="base.group_portal"):
        decide(view, "read", "shop.user", "base.group_portal")
    with pytest.raises(ValueError, match="unknown operation: update"):
        decide(view, "update", "shop.user")
    margin = group(view, "shop.manager").fields[0].field
    with pytest.raises(UnknownGroupError):
        margin.is_visible_to(["shop.nobody"])
    with pytest.raises(UnknownGroupError):
        margin.visibility_gaps_for(["shop.nobody"])


def test_records_of_a_module(project: Project) -> None:
    snapshot = project.snapshot()
    module = snapshot.module("shop")
    assert module is not None
    assert module.data == ["security.xml", "ir.model.access.csv", "no.xml"]
    records = {item.xmlid: item for item in module.records}
    user, access = records["shop.user"], records["shop.order_user"]
    assert user.model == "res.groups"
    assert user.module == module
    assert not user.is_write_call
    assert '<field name="name">User</field>' in user.extent.text()
    assert user.location.line == user.extent.start_line
    values = {item.name: item.value for item in user.fields}
    assert (values["name"].kind, values["name"].text) == ("text", "User")
    assert (values["category_id"].kind, values["category_id"].text) == ("ref", "shop.category")
    [command] = values["implied_ids"].commands
    assert (command.kind, command.xmlids) == ("link", ["base.group_user"])
    assert {item.name for item in access.fields} >= {"perm_read", "perm_unlink"}
    assert [item.kind for item in snapshot.data_problems()] == ["MissingDataFile"]


def test_fingerprints(project: Project, view: View, sources: Sources) -> None:
    before = project.data_fingerprint("shop")
    assert not decide(view, "unlink", "shop.user").allowed
    changed = ACCESS.replace("user,1,1,1,0", "user,1,1,1,1", 1)
    sources.file("odoo/addons/shop/ir.model.access.csv", changed + "\n")
    assert view.snapshot.has_changed_files()
    assert project.data_fingerprint("shop") != before
    after = project.snapshot().view("shop")
    assert after.access_fingerprint() != view.access_fingerprint()
    assert after.fingerprint() == view.fingerprint()
    assert decide(after, "unlink", "shop.user").allowed


def test_representations(view: View) -> None:
    user = group(view, "shop.user")
    assert repr(user) == "<Group shop.user>"
    assert repr(user.access[0]) == "<AccessRecord shop.own>"
    assert repr(decide(view, "read", "shop.user")) == "<Decision read: allowed>"
    assert repr(user.definitions[0]) == "<RecordDefinition res.groups shop.user>"
