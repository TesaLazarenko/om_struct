# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""A tiny Odoo in the layout of `site-packages`, with modules written by a test."""

from __future__ import annotations

import os
from pathlib import Path

import pytest

from om_struct import Project

MODELS = '''
from __future__ import annotations
from typing import Any


class MetaModel(type):
    pass


class BaseModel(metaclass=MetaModel):
    _name: Any = None
    _inherit: Any = ()
    _inherits: Any = {}
    _abstract = True
    _transient = False
    _auto = False
    _register = False

    def write(self, vals: dict[str, Any]) -> bool:
        return True

    def mapped(self, func: str) -> Any:
        return func


AbstractModel = BaseModel


class Model(AbstractModel):
    _auto = True
    _abstract = False
    _register = False


class TransientModel(Model):
    _transient = True
    _register = False
'''
FIELDS = '''
from typing import Any


class Field:
    type: Any = None
    store = True
    readonly = False
    required = False
    copy = True
    company_dependent = False

    def __init__(self, string: str = "", **kwargs: Any) -> None:
        pass


class Char(Field):
    type = "char"


class Integer(Field):
    type = "integer"


class Datetime(Field):
    type = "datetime"


class Many2one(Field):
    type = "many2one"

    def __init__(self, comodel_name: str = "", string: str = "", **kwargs: Any) -> None:
        pass
'''
BASE = """
from odoo import fields, models


class Base(models.AbstractModel):
    _name = "base"


class Users(models.Model):
    _name = "res.users"

    login = fields.Char()


class Partner(models.Model):
    _name = "res.partner"

    name = fields.Char("Name")
    parent_id = fields.Many2one("res.partner")
"""


class Sources:
    """Files of one test."""

    def __init__(self, root: Path) -> None:
        self.root = root
        self.file("odoo/__init__.py", "")
        self.file("odoo/release.py", "version_info = (18, 0, 0, 'final', 0, '')\n")
        self.file("odoo/models.py", MODELS)
        self.file("odoo/fields.py", FIELDS)
        self.file("odoo/addons/__init__.py", "")
        self.module("base", [], BASE)

    def file(self, path: str, text: str) -> Path:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
        return target

    def module(self, name: str, depends: list[str], models: str) -> Path:
        self.file(f"odoo/addons/{name}/__manifest__.py", f"{{'depends': {depends!r}}}\n")
        self.file(f"odoo/addons/{name}/__init__.py", "from . import models\n")
        return self.file(f"odoo/addons/{name}/models.py", models)

    def project(self) -> Project:
        return Project(self.root)


@pytest.fixture
def sources(tmp_path: Path) -> Sources:
    return Sources(tmp_path / "sources")


@pytest.fixture(scope="session")
def odoo_sources() -> Path:
    """The directory with `17.0` … `20.0`, the sources of Odoo."""
    path = os.environ.get("OM_STRUCT_ODOO_SOURCES")
    if not path:
        pytest.skip("needs OM_STRUCT_ODOO_SOURCES")
    return Path(path)
