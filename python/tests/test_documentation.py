# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The documents have correct examples and say the same in both languages."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

import pytest
from conftest import Sources

ROOT = Path(__file__).parents[2]
LANGUAGES = [".md", ".en.md"]
DOCUMENTS = ["README", "python/README", "docs/architecture", "tests/oracle/README"]
MODELS = """
from odoo import fields, models


class Order(models.Model):
    _name = "sale.order"

    partner_id = fields.Many2one("res.partner", string="Customer")

    def action_confirm(self, force=False):
        return True

    def _prepare_invoice(self):
        return {}
"""


def example(document: str) -> str:
    """All pieces of Python of a document as one program."""
    text = (ROOT / document).read_text(encoding="utf-8")
    return "\n\n".join(re.findall(r"```python\n(.*?)```", text, re.DOTALL))


def run(sources: Sources, code: str) -> list[str]:
    """What the code prints when its paths lead to the sources."""
    addons = sources.root / "addons"
    addons.mkdir(exist_ok=True)
    code = code.replace("/src/odoo", sources.root.as_posix())
    code = code.replace("/src/my_addons", addons.as_posix())
    path = sources.file("example.py", code)
    result = subprocess.run(
        [sys.executable, str(path)], capture_output=True, text=True, check=True
    )
    return result.stdout.splitlines()


def shape(document: str) -> list[str]:
    """Headings, rows of tables, items of lists and borders of code, without their words."""
    text = (ROOT / document).read_text(encoding="utf-8")
    return re.findall(r"^(#+ |\||```\w*|- |\d+\. )", text, re.MULTILINE)


@pytest.mark.parametrize("document", DOCUMENTS)
def test_languages_have_the_same_shape(document: str) -> None:
    assert shape(f"{document}.md") == shape(f"{document}.en.md")


@pytest.mark.parametrize("language", LANGUAGES)
def test_main_example_runs(sources: Sources, language: str) -> None:
    sources.module("sale_stock", ["base"], MODELS)
    lines = run(sources, example(f"README{language}"))
    assert lines[:2] == ["many2one res.partner", "Customer"]
    assert lines[2].startswith("odoo.addons.sale_stock.models.Order ")


@pytest.mark.parametrize("language", LANGUAGES)
def test_example_runs(sources: Sources, language: str) -> None:
    sources.module("sale", ["base"], MODELS)
    sources.module("sale_extra", ["sale"], "")
    lot = MODELS.replace("sale.order", "stock.lot")
    sources.module("stock", ["base"], lot)
    code = example(f"python/README{language}")
    code += '\nassert order is not None\nprint(code(order, "action_confirm"))\n'
    code += 'print(missing_depends(view, "sale.order"), missing_depends(view, "stock.lot"))\n'
    code += 'print(check_path(view, "sale.order", "partner_id.nope"))\n'
    code += 'print(check_path(view, "sale.order", "nope"))\n'
    lines = run(sources, code)
    assert lines[0].startswith("many2one res.partner ")
    assert lines[1] == "(self, force=False)"
    assert lines[2].startswith("odoo.addons.sale.models.Order ")
    assert lines[3] in {"no such name", "такої назви немає"}
    assert lines[4].startswith("# ")
    assert lines[4].endswith("models.py:10-11")
    assert lines[5:] == [
        "    def action_confirm(self, force=False):",
        "        return True",
        "[] ['stock']",
        "res.partner has no field nope",
        "sale.order has no field nope",
    ]


@pytest.mark.parametrize("language", LANGUAGES)
def test_example_is_typed(tmp_path: Path, language: str) -> None:
    path = tmp_path / "example.py"
    path.write_text(example(f"python/README{language}"), encoding="utf-8")
    command = [sys.executable, "-m", "mypy", "--strict", "--cache-dir", str(tmp_path / "cache")]
    result = subprocess.run([*command, str(path)], capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stdout
