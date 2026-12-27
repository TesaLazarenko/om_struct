"""The trial plugin finds mistakes, keeps silent when it cannot tell and reuses the cache."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

from conftest import Sources

SALE = """
from odoo import fields, models


class Order(models.Model):
    _name = "sale.order"

    partner_id = fields.Many2one("res.partner")
    total = fields.Integer()

    def confirm(self) -> int:
        return 1
"""
EXTRA = """
from odoo import fields, models


class Order(models.Model):
    _inherit = "sale.order"

    weight = fields.Integer()

    def check(self) -> None:
        self.confirm()
        self.total
        self.weight
        self.write({})
        self.nope
        self.mapped("partner_id.parent_id.name")
        self.mapped("partner_id.nope")
        self.mapped("nope.name")
"""
FOUND = [
    '15: error: "Order" has no attribute "nope"  [attr-defined]',
    "17: error: res.partner has no field nope  [misc]",
    "18: error: sale.order has no field nope  [misc]",
]


class Checker:
    """Runs mypy over the module `extra`."""

    def __init__(self, sources: Sources) -> None:
        self.root = sources.root
        self.trace = self.root / "trace"
        plugin = Path(__file__).with_name("mypy_plugin.py")
        self.config = sources.file(
            "mypy.ini", f"[mypy]\nplugins = {plugin}\ncache_dir = {self.root}/cache\n"
        )

    def run(self, *options: str) -> list[str]:
        environment = {
            **os.environ,
            "OM_STRUCT_ODOO": str(self.root),
            "OM_STRUCT_TRACE": str(self.trace),
        }
        self.trace.write_text("")
        command = [sys.executable, "-m", "mypy", "--config-file", str(self.config), *options]
        result = subprocess.run(
            [*command, "-p", "odoo.addons.extra"],
            cwd=self.root,
            env=environment,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        assert not result.stderr, result.stderr
        assert "INTERNAL ERROR" not in result.stdout, result.stdout
        errors = [line for line in result.stdout.splitlines() if ": error: " in line]
        return [line.split("models.py:", 1)[1] for line in errors]

    def has_read_models(self) -> bool:
        return bool(self.trace.read_text())


@pytest.fixture
def checker(sources: Sources) -> Checker:
    sources.module("sale", ["base"], SALE)
    sources.module("extra", ["sale"], EXTRA)
    return Checker(sources)


def test_mistakes(checker: Checker) -> None:
    assert checker.run() == FOUND


def test_workers(checker: Checker) -> None:
    assert checker.run("--num-workers", "2") == FOUND


def test_silence_when_unknown(checker: Checker, sources: Sources) -> None:
    sources.file(
        "odoo/addons/extra/__manifest__.py", "{'depends': ['sale', 'module_that_is_missing']}"
    )
    assert checker.run() == FOUND[:1]


def test_cache(checker: Checker, sources: Sources) -> None:
    assert checker.run() == FOUND
    assert checker.has_read_models()
    assert checker.run() == FOUND
    assert not checker.has_read_models()
    sources.module("sale", ["base"], SALE.replace("total = ", "nope = "))
    assert [line.split(": ", 2)[2] for line in checker.run()] == [
        '"Order" has no attribute "total"  [attr-defined]',
        "res.partner has no field nope  [misc]",
    ]
