# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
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
        self.mapped("")
        self.mapped("total.nope")
        self.mapped("confirm")
"""
FOUND = [
    '15: error: "Order" has no attribute "nope"  [attr-defined]',
    "17: error: res.partner has no field nope  [misc]",
    "18: error: sale.order has no field nope  [misc]",
    "20: error: total of sale.order does not lead to a model  [misc]",
    "21: error: confirm of sale.order is not a field  [misc]",
]


PACKAGE = ("-p", "odoo.addons.extra")


AFTER_RENAMING = [
    '12: error: "Order" has no attribute "total"  [attr-defined]',
    "17: error: res.partner has no field nope  [misc]",
    "18: error: nope of sale.order does not lead to a model  [misc]",
    "20: error: sale.order has no field total  [misc]",
    "21: error: confirm of sale.order is not a field  [misc]",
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
        """The mistakes that mypy finds."""
        return self.mistakes("mypy", "--config-file", str(self.config), *options, *PACKAGE)

    def run_daemon(self) -> list[str]:
        """The same in one process that stays between the runs."""
        status = ["--status-file", str(self.root / "daemon.json")]
        options = ["--config-file", str(self.config), *PACKAGE]
        return self.mistakes("mypy.dmypy", *status, "run", "--", *options)

    def stop_daemon(self) -> None:
        self.mistakes("mypy.dmypy", "--status-file", str(self.root / "daemon.json"), "stop")

    def mistakes(self, program: str, *arguments: str) -> list[str]:
        result = self.start(program, self.root, *arguments)
        assert not result.stderr, result.stderr
        assert result.returncode in {0, 1}, result.stdout
        assert "INTERNAL ERROR" not in result.stdout, result.stdout
        errors = [line for line in result.stdout.splitlines() if ": error: " in line]
        return [line.split("models.py:", 1)[1] for line in errors]

    def start(self, program: str, odoo: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
        # Settings of the developer must not change what mypy and the plugin do.
        own = {
            name: value
            for name, value in os.environ.items()
            if not name.startswith(("MYPY", "OM_STRUCT_"))
        }
        environment = {
            **own,
            "OM_STRUCT_ODOO": str(odoo),
            "OM_STRUCT_TRACE": str(self.trace),
        }
        self.trace.write_text("")
        return subprocess.run(
            [sys.executable, "-m", program, *arguments],
            cwd=self.root,
            env=environment,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )

    def has_read_models(self) -> bool:
        return bool(self.trace.read_text())


@pytest.fixture
def checker(sources: Sources) -> Checker:
    sources.module("sale", ["base"], SALE)
    sources.module("extra", ["sale"], EXTRA)
    return Checker(sources)


def test_workers(checker: Checker) -> None:
    assert checker.run("--num-workers", "2") == FOUND


def test_silence_when_unknown(checker: Checker, sources: Sources) -> None:
    sources.file(
        "odoo/addons/extra/__manifest__.py", "{'depends': ['sale', 'module_that_is_missing']}"
    )
    assert checker.run() == FOUND[3:4]


def test_cache(checker: Checker, sources: Sources) -> None:
    assert checker.run() == FOUND
    assert checker.has_read_models()
    assert checker.run() == FOUND
    assert not checker.has_read_models()
    sources.module("sale", ["base"], SALE.replace("total = ", "nope = "))
    assert checker.run() == AFTER_RENAMING


def test_daemon(checker: Checker, sources: Sources) -> None:
    try:
        assert checker.run_daemon() == FOUND
        assert checker.run_daemon() == FOUND
        sources.module("sale", ["base"], SALE.replace("total = ", "nope = "))
        assert checker.run_daemon() == AFTER_RENAMING
    finally:
        checker.stop_daemon()


def test_package_without_manifest(checker: Checker, sources: Sources) -> None:
    sources.file("odoo/addons/library/__init__.py", "SIZE = 1\n")
    sources.file("odoo/addons/extra/models.py", f"from odoo.addons.library import SIZE\n{EXTRA}")
    # The import takes one more line of the checked file.
    moved = [f"{int(line.split(':')[0]) + 1}:{line.split(':', 1)[1]}" for line in FOUND]
    assert checker.run() == moved


def test_relation_from_a_missing_module(checker: Checker, sources: Sources) -> None:
    models = """
from odoo import fields, models


class Order(models.Model):
    _inherit = "sale.order"

    carrier_id = fields.Many2one(readonly=True)

    def check(self) -> None:
        self.mapped("carrier_id.name")
        self.mapped("total.nope")
"""
    sources.module("extra", ["sale", "module_that_is_missing"], models)
    # The second line shows that the plugin looks at the first one and keeps silent.
    assert checker.run() == ["12: error: total of sale.order does not lead to a model  [misc]"]


def test_mixin(checker: Checker, sources: Sources) -> None:
    models = """
from odoo import fields, models


class Mixin(models.AbstractModel):
    _name = "sale.mixin"

    partner_id = fields.Many2one("res.partner")

    def check(self) -> None:
        self.mapped("total")
        self.mapped("partner_id.nope")
"""
    sources.module("extra", ["sale"], models)
    assert checker.run() == ["12: error: res.partner has no field nope  [misc]"]


def test_delegated_fields(checker: Checker, sources: Sources) -> None:
    models = """
from odoo import fields, models


class Manager(models.Model):
    _name = "manager"
    _inherits = {"res.partner": "partner_id"}

    partner_id = fields.Many2one("res.partner")

    def check(self) -> None:
        self.name
        self.mapped("name")
        self.mapped("nope")
"""
    sources.module("extra", ["base"], models)
    assert checker.run() == ["14: error: manager has no field nope  [misc]"]


def test_wrong_configuration(checker: Checker, tmp_path: Path) -> None:
    result = checker.start(
        "mypy", tmp_path / "nope", "--config-file", str(checker.config), *PACKAGE
    )
    output = result.stdout + result.stderr
    assert "check OM_STRUCT_ODOO" in output
    assert "INTERNAL ERROR" not in output
    assert "Traceback" not in output


def test_view_of_the_checked_file(checker: Checker, sources: Sources) -> None:
    sources.file(
        "odoo/addons/extra/models.py",
        f"""{EXTRA}

from odoo.addons.sale.models import Order as Sale

def weigh(orders: Sale) -> None:
    orders.mapped("weight")
    orders.mapped("nope_here")
""",
    )
    # `weight` comes from the checked module, which the module of the class does not see.
    assert checker.run() == [*FOUND, "28: error: sale.order has no field nope_here  [misc]"]
