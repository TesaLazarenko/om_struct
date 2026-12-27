# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The examples of the README are correct code and give what they say."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

from conftest import Sources

README = Path(__file__).parents[1] / "README.md"
MODELS = """
from odoo import fields, models


class Order(models.Model):
    _name = "sale.order"

    partner_id = fields.Many2one("res.partner")

    def action_confirm(self, force=False):
        return True
"""


def example() -> str:
    """All pieces of code of the README as one program."""
    parts = re.findall(r"```python\n(.*?)```", README.read_text(encoding="utf-8"), re.DOTALL)
    return "\n\n".join(parts)


def test_example_runs(sources: Sources) -> None:
    sources.module("sale", ["base"], MODELS)
    sources.module("sale_extra", ["sale"], "")
    lot = MODELS.replace("sale.order", "stock.lot")
    sources.module("stock", ["base"], lot)
    addons = sources.root / "addons"
    addons.mkdir()
    code = example().replace("/src/odoo", str(sources.root)).replace("/src/my_addons", str(addons))
    code += '\nassert order is not None\nprint(code(order, "action_confirm"))\n'
    code += 'print(missing_depends(view, "sale.order"), missing_depends(view, "stock.lot"))\n'
    path = sources.file("example.py", code)
    result = subprocess.run(
        [sys.executable, str(path)], capture_output=True, text=True, check=True
    )
    lines = result.stdout.splitlines()
    assert lines[0].startswith("many2one res.partner ")
    assert lines[1] == "(self, force=False)"
    assert lines[2].startswith("odoo.addons.sale.models.Order ")
    assert lines[3] == "no such name"
    assert lines[4].startswith("# ")
    assert lines[4].endswith("models.py:10-11")
    assert lines[5:] == [
        "    def action_confirm(self, force=False):",
        "        return True",
        "[] ['stock']",
    ]


def test_example_is_typed(tmp_path: Path) -> None:
    path = tmp_path / "example.py"
    path.write_text(example(), encoding="utf-8")
    command = [sys.executable, "-m", "mypy", "--strict", "--cache-dir", str(tmp_path / "cache")]
    result = subprocess.run([*command, str(path)], capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stdout
