# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The binding gives the same answers as the library in Rust on the real `sale`."""

from __future__ import annotations

import re
import subprocess
from collections.abc import Iterator
from pathlib import Path

import pytest

from om_struct import Computed, Field, MemberDefinition, Method, Model, Project, Value

ROOT = Path(__file__).parents[2]
ARGUMENTS = ("string", "store", "readonly", "related", "compute", "selection")


def source(value: Value) -> str:
    """The value as the library in Rust prints it."""
    match value:
        case Computed():
            return value.text
        case list():
            return f"[{', '.join(map(source, value))}]"
        case tuple():
            return f"({', '.join(map(source, value))}{',' if len(value) == 1 else ''})"
        case str():
            # Unlike `repr`, the library does not escape such characters.
            return re.sub(r"\\x(..)|\\u(....)", unescaped, repr(value))
        case _:
            return repr(value)


def unescaped(match: re.Match[str]) -> str:
    return chr(int(match[1] or match[2], 16))


def model_facts(model: Model) -> Iterator[str]:
    yield f"model {model.name} {model.kind.name.title()}"
    for item in model.linearization:
        yield f"class {item.qualified_name} {item.location}"
    for field in model.fields:
        yield from field_facts(field)
    for method in model.methods:
        yield from method_facts(method)


def field_facts(field: Field) -> Iterator[str]:
    yield f"field {field.model.name}.{field.name} {field.kind}"
    yield f"comodel {source(field.comodel)}"
    for name in ARGUMENTS:
        yield f"{name} {source(field.argument(name))}"
    yield from definition_facts(field.definitions)


def method_facts(method: Method) -> Iterator[str]:
    yield f"method {method.name} {method.binding.name.title()} {method.signature}"
    yield from definition_facts(method.definitions)


def definition_facts(definitions: list[MemberDefinition]) -> Iterator[str]:
    for item in definitions:
        yield f"in {item.owner.qualified_name} {item.location}"


@pytest.mark.parametrize("version", ["17.0", "18.0", "19.0", "20.0"])
def test_sale(odoo_sources: Path, version: str) -> None:
    odoo = odoo_sources / version
    command = ["cargo", "run", "-q", "--profile", "quick", "--example", "dump", str(odoo), "sale"]
    expected = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=True)
    view = Project(odoo).snapshot().view("sale")
    found = [line for model in view.models for line in model_facts(model)]
    assert len(found) > 10_000
    assert "\n".join(found) == expected.stdout.rstrip("\n")
