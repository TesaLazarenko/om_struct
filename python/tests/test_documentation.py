# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The documents have correct examples and say the same in both languages."""

from __future__ import annotations

import ast
import re
import subprocess
import sys
from pathlib import Path

import pytest
from conftest import Sources

ROOT = Path(__file__).parents[2]
DOCUMENTS = ["README", "cli/README", "python/README", "docs/architecture", "tests/oracle/README"]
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


def code_of(document: str) -> str:
    """The examples without what a translation changes: docstrings and printed words."""
    tree = ast.parse(example(document))
    for node in ast.walk(tree):
        match node:
            case ast.Expr(value=ast.Constant(value=str()) as words):
                words.value = ""
            case ast.Call(func=ast.Name(id="print"), args=arguments):
                for words in arguments:
                    if isinstance(words, ast.Constant):
                        words.value = ""
    return ast.dump(tree)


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


@pytest.mark.parametrize("document", ["README", "python/README"])
def test_languages_have_the_same_code(document: str) -> None:
    """So the examples of one language are enough to run."""
    assert code_of(f"{document}.md") == code_of(f"{document}.en.md")


@pytest.mark.parametrize("document", ["README", "python/README"])
@pytest.mark.parametrize("language", ["", ".en"])
def test_the_package_to_install_is_of_this_version(document: str, language: str) -> None:
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = re.findall(r'^version = "(.+)"$', manifest, re.MULTILINE)
    text = (ROOT / f"{document}{language}.md").read_text(encoding="utf-8")
    assert re.findall(r"/download/v(.+)/om_struct-(.+)-cp310", text) == [(version[0],) * 2]


def test_main_example_runs(sources: Sources) -> None:
    sources.module("sale_stock", ["base"], MODELS)
    lines = run(sources, example("README.md"))
    assert lines[:2] == ["many2one res.partner", "Customer"]
    assert lines[2].startswith("odoo.addons.sale_stock.models.Order ")


def test_example_runs(sources: Sources) -> None:
    sources.module("sale", ["base"], MODELS)
    sources.module("sale_extra", ["sale"], "")
    lot = MODELS.replace("sale.order", "stock.lot")
    sources.module("stock", ["base"], lot)
    code = example("python/README.md")
    code += '\nassert order is not None\nprint(code(order, "action_confirm"))\n'
    code += 'print(missing_depends(view, "sale.order"), missing_depends(view, "stock.lot"))\n'
    code += 'print(check_path(view, "sale.order", "partner_id.nope"))\n'
    code += 'print(check_path(view, "sale.order", "nope"))\n'
    lines = run(sources, code)
    assert lines[0].startswith("many2one res.partner ")
    assert lines[1] == "(self, force=False)"
    assert lines[2].startswith("odoo.addons.sale.models.Order ")
    assert lines[3] == "такої назви немає"
    assert lines[4].startswith("# ")
    assert lines[4].endswith("models.py:10-11")
    assert lines[5:] == [
        "    def action_confirm(self, force=False):",
        "        return True",
        "[] ['stock']",
        "res.partner has no field nope",
        "sale.order has no field nope",
    ]


def test_example_is_typed(tmp_path: Path) -> None:
    path = tmp_path / "example.py"
    path.write_text(example("python/README.md"), encoding="utf-8")
    command = [sys.executable, "-m", "mypy", "--strict", "--cache-dir", str(tmp_path / "cache")]
    result = subprocess.run([*command, str(path)], capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stdout
