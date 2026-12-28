# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Writes the structure of the models that the real Odoo builds, without a database.

usage: dump.py ODOO OUTPUT [--addons DIR]... [--stub-missing] [--preload PACKAGE]... [--jobs N]

The files in OUTPUT are described in README.en.md next to this script. They are kept while
everything that they are made from stays the same.
"""

from __future__ import annotations

import argparse
import ast
import hashlib
import importlib
import importlib.abc
import importlib.machinery
import importlib.metadata
import inspect
import logging
import multiprocessing
import os
import sys
import types
import unittest.mock
import warnings
from collections import defaultdict
from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import Any

sys.dont_write_bytecode = True
sys.setrecursionlimit(20000)

ALL = "*"
STUB = Path(__file__).resolve().parents[2] / "target/oracle/stub"
# python-ldap needs system headers; no model depends on what is inside it.
LDAP = """import sys, types
for name in ("filter", "sasl"):
    module = types.ModuleType("ldap." + name)
    module.filter_format = None
    sys.modules["ldap." + name] = module
    globals()[name] = module
"""
KINDS = {
    inspect.Parameter.POSITIONAL_ONLY: "/",
    inspect.Parameter.VAR_POSITIONAL: "*",
    inspect.Parameter.KEYWORD_ONLY: "k",
    inspect.Parameter.VAR_KEYWORD: "**",
}
FACTS = (
    "comodel_name",
    "store",
    "readonly",
    "required",
    "related",
    "compute",
    "inverse",
    "search",
    "company_dependent",
    "groups",
    "copy",
)
# `~` after such a value means that it is the default of the class of the field.
WITH_DEFAULTS = (
    "aggregator",
    "group_operator",
    "sanitize",
    "sanitize_attributes",
    "strip_style",
    "currency_field",
    "size",
    "trim",
    "tracking",
)


class FakeModule(unittest.mock.MagicMock):
    """Stands for a Python package that is not installed."""

    __path__: list[str] = []
    __version__ = "99"


class FakeFinder(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    """Finds packages that nothing else finds. Submodules of real packages stay missing."""

    def find_spec(self, fullname: str, path: Any = None, target: Any = None) -> Any:
        top = fullname.partition(".")[0]
        parent = sys.modules.get(top)
        is_known = top == "odoo" or top in sys.stdlib_module_names
        if is_known or (parent is not None and not isinstance(parent, FakeModule)):
            return None
        return importlib.machinery.ModuleSpec(fullname, self, is_package=True)

    def create_module(self, spec: Any) -> FakeModule:
        return FakeModule(name=spec.name)

    def exec_module(self, module: Any) -> None:
        pass


class Odoo:
    """The imported Odoo with all its modules."""

    def __init__(self, source: Path, addons: list[Path], stub_missing: bool) -> None:
        self.source = source
        sys.path = [str(source), *(path for path in sys.path[1:]), str(STUB)]
        sys.argv = ["odoo-bin"]
        import odoo
        from odoo.tools import config

        directories = [source / "odoo/addons", *addons, source / "addons"]
        config.parse_config(["--addons-path", ",".join(map(str, directories[1:]))])
        from odoo.modules import module

        module.initialize_sys_path()
        logging.disable(logging.CRITICAL)
        warnings.simplefilter("ignore")
        import odoo.addons

        odoo.addons.__path__ = [str(directory) for directory in directories]
        from odoo import models, release

        self.models = models
        self.is_new = release.version_info[0] >= 19
        self.modules = self.load_order(directories)
        self.own = {
            name for name in self.modules if any((root / name).is_dir() for root in addons)
        }
        self.failed = self.import_modules(stub_missing)
        self.check_origin([source, *addons, STUB])

    def load_order(self, directories: list[Path]) -> dict[str, list[str]]:
        """All installable modules with their dependencies, sorted as Odoo's own graph does."""
        names = sorted({
            path.parent.name for root in directories for path in root.glob("*/__manifest__.py")
        })
        if self.is_new:
            from odoo.modules.module import Manifest
            from odoo.modules.module_graph import ModuleGraph

            manifests = {name: Manifest.for_addon(name) for name in names}
            graph = ModuleGraph(unittest.mock.MagicMock())
            graph._update_from_database = lambda *args, **kwargs: None
            graph._imported_modules = set(names)
            graph.extend([n for n, found in manifests.items() if found and found["installable"]])
            return {node.name: list(manifests[node.name]["depends"]) for node in graph}
        from odoo.modules.graph import Graph
        from odoo.modules.module import get_manifest

        found = {name: get_manifest(name) for name in names}
        installable = [name for name, manifest in found.items() if manifest.get("installable")]
        cursor = unittest.mock.MagicMock()
        cursor.dictfetchall.return_value = []
        graph = Graph()
        graph.add_modules(cursor, installable)
        return {node.name: list(found[node.name]["depends"]) for node in graph}

    def import_modules(self, stub_missing: bool) -> dict[str, str]:
        failed = {}
        own_last = sorted(self.modules, key=lambda name: name in self.own)
        for name in own_last:
            if stub_missing and name in self.own and not isinstance(sys.meta_path[-1], FakeFinder):
                sys.meta_path.append(FakeFinder())
            try:
                __import__(f"odoo.addons.{name}")
            except Exception as error:  # noqa: BLE001 - any failure of a module is reported
                failed[name] = f"{type(error).__name__}: {error}"[:200]
        return failed

    @staticmethod
    def check_origin(allowed: list[Path]) -> None:
        """Stops when a part of Odoo came from an installation in the system."""
        roots = tuple(f"{path}/" for path in allowed)
        for name, module in list(sys.modules.items()):
            path = getattr(module, "__file__", None)
            if name.partition(".")[0] == "odoo" and path and not path.startswith(roots):
                raise SystemExit(f"{name} is imported from {path}")

    def definitions(self, module: str) -> list[type]:
        meta = self.models.MetaModel
        by_module = meta._module_to_models__ if self.is_new else meta.module_to_models
        return by_module.get(module, [])

    def closure(self, module: str) -> list[str]:
        found = {"base"}
        waiting = [module]
        while waiting:
            name = waiting.pop()
            if name not in found or name == module:
                found.add(name)
                waiting += [other for other in self.modules[name] if other not in found]
        return [name for name in self.modules if name in found]


class Registry(dict):  # type: ignore[type-arg]
    """What the ORM needs from the registry before any database exists."""

    _init_modules = ()
    _database_translated_fields: dict[str, str] = {}
    _database_company_dependent_fields: tuple[str, ...] = ()
    db_name = "oracle"
    __hash__ = object.__hash__

    def __init__(self) -> None:
        super().__init__()
        from odoo.modules.registry import Registry as Real
        from odoo.tools import OrderedSet
        from odoo.tools.misc import Collector

        self.many2one_company_dependents = Collector()
        self.field_inverses = Collector()
        self.field_setup_dependents = Collector()
        self.many2many_relations = defaultdict(OrderedSet)
        self._m2m = defaultdict(list)
        self.field_depends: dict[Any, Any] = {}
        self.field_depends_context: dict[Any, Any] = {}
        self._real = Real

    def descendants(self, names: Iterable[str], *kinds: str) -> Any:
        return self._real.descendants(self, names, *kinds)


class Environment:
    """Gives empty recordsets."""

    su = True
    uid = 1
    context: dict[str, Any] = {}

    def __init__(self, registry: Registry) -> None:
        self.registry = registry

    def __getitem__(self, name: str) -> Any:
        return self.registry[name](self, (), ())


def build(odoo: Odoo, modules: Iterable[str]) -> tuple[Registry, list[str]]:
    """The registry classes of a set of modules with complete `_fields`."""
    registry, errors = Registry(), []
    if odoo.is_new:
        from odoo.orm import model_classes
    for module in modules:
        for definition in odoo.definitions(module):
            try:
                if odoo.is_new:
                    model_classes.add_to_registry(registry, definition)
                else:
                    definition._build_model(registry, None)
            except Exception as error:  # noqa: BLE001 - reported with the view
                errors.append(f"{module}.{definition.__name__}: {error!r}"[:300])
    environment = Environment(registry)
    for name in registry:
        if odoo.is_new:
            model_classes._prepare_setup(registry[name])
        else:
            environment[name]._prepare_setup()
    for name in registry:
        try:
            if odoo.is_new:
                model_classes._setup(registry[name], environment)
            else:
                environment[name]._setup_base()
        except Exception as error:  # noqa: BLE001 - reported with the view
            errors.append(f"setup of {name}: {error!r}"[:300])
    return registry, errors


def dotted(definition: type) -> str:
    return f"{definition.__module__}.{definition.__name__}"


def signature(function: Any) -> str:
    """Names and kinds of parameters; a default is written when its text is unambiguous."""
    parts = []
    for parameter in inspect.signature(inspect.unwrap(function)).parameters.values():
        text = KINDS.get(parameter.kind, "") + parameter.name
        if parameter.default is not inspect.Parameter.empty:
            is_plain = parameter.default is None or type(parameter.default) in (bool, int)
            text += "=" + (repr(parameter.default) if is_plain else "")
        parts.append(text)
    return ",".join(parts)


def methods(definition: type) -> Iterator[tuple[str, str, str]]:
    """Every `def` of a class body as name, binding and signature."""
    for name, value in vars(definition).items():
        if isinstance(value, classmethod | staticmethod):
            binding, function = type(value).__name__, value.__func__
        elif isinstance(value, types.FunctionType):
            binding, function = "instance", value
        elif isinstance(value, property):
            binding, function = "property", value.fget
        elif callable(getattr(value, "fget", None)) or callable(getattr(value, "func", None)):
            binding, function = "property", getattr(value, "fget", None) or value.func
        else:
            continue
        inner = inspect.unwrap(function)
        qualified = getattr(inner, "__qualname__", "")
        is_wrapper = "<locals>" in qualified and "<lambda>" not in qualified
        own = f"{definition.__name__}.{name}"
        unmangled = f"{definition.__name__}.{name.removeprefix('_' + definition.__name__.lstrip('_'))}"
        if qualified in (own, unmangled):
            yield name, binding, signature(function)
        elif is_wrapper:
            yield name, binding, "?"


def write_classes(odoo: Odoo, output: Path) -> None:
    with (output / "classes.tsv").open("w") as file:
        for module in odoo.modules:
            for definition in odoo.definitions(module):
                print("C", module, dotted(definition), definition._name, sep="\t", file=file)
                for field in sorted(definition._field_definitions, key=lambda field: field.name):
                    if vars(definition).get(field.name) is field:
                        print("F", field.name, field.type, sep="\t", file=file)
                for name, binding, text in sorted(methods(definition)):
                    print("M", name, binding, text, sep="\t", file=file)
        base = build(odoo, ["base"])[0]["base"]
        names = {name for name in dir(base) if name not in base._fields}
        print("B", *sorted(names), sep="\t", file=file)


def write_lines(output: Path) -> None:
    """The first and the last line of every statement that may define a class or a member.

    Files of modules that cannot be installed are here too: nothing is imported for this.
    """
    roots = map(Path, sys.modules["odoo.addons"].__path__)
    paths = {path for root in roots for path in root.rglob("*.py")}
    with (output / "lines.tsv").open("w") as file:
        for path in sorted({path.resolve() for path in paths}):
            try:
                tree = ast.parse(path.read_bytes())
            except (SyntaxError, ValueError):  # templates of modules; a class there is a difference
                continue
            for line, start, end in sorted(set(statements(tree))):
                print(path, line, start, end, sep="\t", file=file)


def statements(tree: ast.AST) -> Iterator[tuple[int, int, int]]:
    """The line of the name, the first and the last line."""
    for node in ast.walk(tree):
        match node:
            case ast.ClassDef() | ast.FunctionDef() | ast.AsyncFunctionDef():
                start = min(item.lineno for item in [node, *node.decorator_list])
                yield node.lineno, start, node.end_lineno
            case ast.Assign() | ast.AnnAssign():
                targets = node.targets if isinstance(node, ast.Assign) else [node.target]
                for target in (part for target in targets for part in ast.walk(target)):
                    if isinstance(target, ast.Name | ast.Attribute):
                        yield target.end_lineno, node.lineno, node.end_lineno
            case ast.Call(func=ast.Name(id="setattr"), args=[_, name, _]):
                yield name.lineno, node.lineno, node.end_lineno


def describe(odoo: Odoo, name: str, model: type, errors: list[str]) -> str:
    """The order of classes and the delegated fields of one model of one view.

    `errors` gets the fields that differ from what the classes define.
    """
    is_registry_class = lambda cls: vars(cls).get("pool") is not None  # noqa: E731
    order = [cls for cls in model.mro() if cls is not object and not is_registry_class(cls)]
    own: dict[str, str] = {}
    for cls in reversed(order):
        if isinstance(cls, odoo.models.MetaModel):
            own.update((field.name, field.type) for field in cls._field_definitions)
    delegated = []
    for field_name, field in sorted(model._fields.items()):
        if field.inherited_field is None:
            if own.pop(field_name, None) != field.type:
                errors.append(f"{name}.{field_name} has the type of another definition")
            continue
        path = field.related.split(".") if isinstance(field.related, str) else field.related
        delegated.append(f"{field_name}:{path[0]}:{field.inherited_field.model_name}")
        own.pop(field_name, None)
    if own:
        errors.append(f"{name} lost the fields {sorted(own)}")
    names = [dotted(cls) for cls in order if cls.__module__ not in ("typing", "builtins")]
    kind = "abstract" if model._abstract else "transient" if model._transient else "regular"
    return "\t".join([kind, " ".join(names), " ".join(delegated)])


def describe_view(module: str) -> tuple[str, dict[str, str], list[str]]:
    names = usable(ODOO) if module == ALL else ODOO.closure(module)
    registry, errors = build(ODOO, names)
    models = {name: describe(ODOO, name, model, errors) for name, model in registry.items()}
    return module, models, errors


def usable(odoo: Odoo) -> list[str]:
    """The modules that do not depend on a module that failed to import."""
    good: set[str] = set()
    for name, depends in odoo.modules.items():
        if name not in odoo.failed and all(other in good for other in depends):
            good.add(name)
    return [name for name in odoo.modules if name in good]


def write_views(odoo: Odoo, output: Path, jobs: int) -> list[str]:
    """One line per model and distinct result with the views that share it."""
    good = usable(odoo)
    wanted = [name for name in good if not odoo.own or name in odoo.own]
    results: dict[tuple[str, str], list[str]] = defaultdict(list)
    errors = []
    with multiprocessing.get_context("fork").Pool(jobs, maxtasksperchild=40) as pool:
        for module, models, failures in pool.imap(describe_view, [*wanted, ALL], chunksize=4):
            errors += [f"{module}\t{failure}" for failure in failures]
            for name, result in models.items():
                results[name, result].append(module)
    with (output / "models.tsv").open("w") as file:
        for (name, result), views in sorted(results.items()):
            print(name, " ".join(views), result, sep="\t", file=file)
    (output / "errors.txt").write_text("".join(f"{line}\n" for line in sorted(errors)))
    return errors


def write_fields(odoo: Odoo, output: Path) -> None:
    """The final attributes of every field when all modules are installed."""
    registry, _ = build(odoo, usable(odoo))
    environment = Environment(registry)
    lines, errors = [], []
    for name in registry:
        for field_name, field in registry[name]._fields.items():
            try:
                field.setup(environment[name])
            except Exception as error:  # noqa: BLE001 - reported
                errors.append(f"{name}.{field_name}\t{error!r}"[:300])
    for name, model in registry.items():
        for field_name, field in model._fields.items():
            facts = [f"{fact}={plain(getattr(field, fact, None))}" for fact in FACTS]
            facts += [f"{fact}={with_default(field, fact)}" for fact in WITH_DEFAULTS]
            facts.append(f"selection={plain(getattr(last_field(field), 'selection', None))}")
            lines.append("\t".join([name, field_name, field.type, *facts]))
    (output / "fields.tsv").write_text("".join(f"{line}\n" for line in sorted(lines)))
    (output / "field-errors.txt").write_text("".join(f"{line}\n" for line in sorted(errors)))


def last_field(field: Any) -> Any:
    """The field that a chain of related fields ends with: it holds the real choices."""
    while getattr(field, "related_field", None):
        field = field.related_field
    return field


def with_default(field: Any, fact: str) -> str:
    value = getattr(field, fact, None)
    default = getattr(type(last_field(field)), fact, None)
    return f"{plain(value)}~" if value == default else plain(value)


def plain(value: Any) -> str:
    """The literal, or `?` for functions and other objects."""
    if isinstance(value, tuple):
        value = list(value)
    if isinstance(value, list):
        value = [tuple(item) if isinstance(item, list) else item for item in value]
        is_plain = all(
            isinstance(item, str)
            or (isinstance(item, tuple) and all(isinstance(part, str) for part in item))
            for item in value
        )
        return repr(value) if is_plain else "?"
    if value is None or isinstance(value, bool | int | str):
        return repr(value)
    return "?"


def write_stub() -> None:
    STUB.mkdir(parents=True, exist_ok=True)
    # Several dumps run at once: none of them may see a half of the file.
    written = STUB / f"ldap.{os.getpid()}"
    written.write_text(LDAP)
    written.replace(STUB / "ldap.py")


def fingerprint(roots: list[Path]) -> str:
    """Changes with everything that a dump is made from."""
    packages = sorted(
        f"{package.metadata['Name']}=={package.version}"
        for package in importlib.metadata.distributions()
    )
    made_by = (sys.version, sys.argv[1:], os.environ.get("PYTHONHASHSEED"), packages)
    digest = hashlib.sha256(repr(made_by).encode())
    digest.update(Path(__file__).read_bytes())
    for root in roots:
        for path in sorted(root.rglob("*.py")):
            content = path.read_bytes()
            digest.update(f"{path}\0{len(content)}\0".encode())
            digest.update(content)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("odoo", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--addons", type=Path, action="append", default=[])
    parser.add_argument("--stub-missing", action="store_true")
    parser.add_argument("--preload", action="append", default=[])
    parser.add_argument("--jobs", type=int, default=6)
    arguments = parser.parse_args()
    output = arguments.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    source = arguments.odoo.resolve()
    addons = [path.resolve() for path in arguments.addons]
    write_stub()
    key, current = output / "key", fingerprint([source, *addons])
    if key.is_file() and key.read_text() == current:
        print("nothing has changed: the files are kept")
        return
    key.unlink(missing_ok=True)
    for package in arguments.preload:  # they look for optional packages, which must stay missing
        importlib.import_module(package)
    global ODOO
    ODOO = Odoo(source, addons, arguments.stub_missing)
    (output / "modules.txt").write_text("".join(f"{name}\n" for name in ODOO.modules))
    failed = sorted(f"{name}\t{error}" for name, error in ODOO.failed.items())
    (output / "failed.txt").write_text("".join(f"{line}\n" for line in failed))
    if failed and not arguments.stub_missing:
        raise SystemExit("modules that cannot be imported:\n" + "\n".join(failed))
    write_classes(ODOO, output)
    write_lines(output)
    errors = write_views(ODOO, output, arguments.jobs)
    write_fields(ODOO, output)
    if errors and not addons:
        raise SystemExit(f"{len(errors)} errors, see {output / 'errors.txt'}")
    # Written last: a dump that stopped halfway is made again.
    key.write_text(current)
    print(f"{len(ODOO.modules)} modules, {len(failed)} failed")


ODOO: Odoo

if __name__ == "__main__":
    main()
