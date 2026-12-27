# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""A trial plugin of mypy: shows that the package is enough for a real consumer.

mypy itself reports `order.nope` once classes of a model stand in the order of Odoo. The plugin
answers only for names in strings, as in `mapped("partner_id.name")`.

The daemon of mypy checks again only what it knows to depend on a changed file, so it may keep an
old answer about a name in a string until the file with that string changes. The same holds for
files that change while mypy starts. A run of mypy without a cache is always right.
"""

from __future__ import annotations

import json
import os
import time
from collections.abc import Callable
from functools import cache, cached_property
from pathlib import Path

from mypy.errors import CompileError
from mypy.nodes import MypyFile, StrExpr, TypeInfo
from mypy.options import Options
from mypy.plugin import ClassDefContext, MethodContext, Plugin, ReportConfigContext
from mypy.types import Instance, Type

from om_struct import (
    Definition,
    Model,
    ModelKind,
    OmStructError,
    Project,
    Snapshot,
    Status,
    UnknownModuleError,
    UnreadableManifestError,
    View,
)

ADDONS = "odoo.addons."
RELATIONAL = {"many2one", "one2many", "many2many", "many2one_reference", "reference"}


def check_path(view: View, model_name: str, path: str) -> str | None:
    """What is wrong with a path of fields; `None` when nothing is or nobody can tell."""
    names = path.split(".") if path else []
    for position, name in enumerate(names, 1):
        model = view.model(model_name)
        if model is None:
            return None
        field = model.field(name)
        if field is None:
            return what_is_missing(model, name)
        if position == len(names):
            return None
        if field.kind not in RELATIONAL:
            return f"{name} of {model_name} does not lead to a model"
        if not isinstance(field.comodel, str):
            return None
        model_name = field.comodel
    return None


def what_is_missing(model: Model, name: str) -> str | None:
    if model.lookup(name).status is Status.ABSENT:
        # A mixin may count on the fields of the models that inherit it.
        is_mixin = model.kind is ModelKind.ABSTRACT
        return None if is_mixin else f"{model.name} has no field {name}"
    member = model.member(name)
    if member is None or member.definitions[0].is_computed:
        return None
    return f"{name} of {model.name} is not a field"


def module_of(dotted: str) -> str | None:
    """`sale` for `odoo.addons.sale.models.sale_order`."""
    if not dotted.startswith(ADDONS):
        return None
    return dotted.removeprefix(ADDONS).split(".")[0]


class Structure:
    """Models of the sources that mypy checks; read only when something asks for them."""

    def __init__(self, cache_directory: Path) -> None:
        self.cache_directory = cache_directory
        addons = os.environ.get("OM_STRUCT_ADDONS", "")
        self.project = Project(
            os.environ.get("OM_STRUCT_ODOO", ""), [path for path in addons.split(":") if path]
        )
        self.fingerprint = cache(self._fingerprint)
        self.view = cache(self._view)
        self.read_at = time.time_ns()

    def refresh(self, path: str) -> None:
        """Forgets everything when the file is newer: the daemon of mypy lives long."""
        if Path(path).stat().st_mtime_ns > self.read_at:
            self.read_at = time.time_ns()
            self.project.refresh()
            self.__dict__.pop("snapshot", None)
            self.fingerprint.cache_clear()
            self.view.cache_clear()

    @cached_property
    def snapshot(self) -> Snapshot:
        trace = os.environ.get("OM_STRUCT_TRACE")
        if trace:
            with Path(trace).open("a", encoding="utf-8") as file:
                file.write("snapshot\n")
        return self.project.snapshot()

    def _view(self, module: str) -> View | None:
        known = self.snapshot.module(module)
        return self.snapshot.view(module) if known else None

    def _fingerprint(self, module: str) -> str | None:
        """The fingerprint of the structure; files are read only when some of them changed."""
        path = self.cache_directory / f"{module}.json"
        try:
            files = self.project.fingerprint(module)
        except (UnknownModuleError, UnreadableManifestError):
            return None
        try:
            known_files, structure = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            known_files = None
        if known_files != files:
            view = self.view(module)
            if view is None:
                return None
            structure = view.fingerprint()
            path.parent.mkdir(parents=True, exist_ok=True)
            draft = path.with_suffix(f".{os.getpid()}")
            draft.write_text(json.dumps([files, structure]), encoding="utf-8")
            draft.replace(path)
        return str(structure)

    def linearization(self, qualified_name: str) -> list[Definition]:
        """The class and what stands below it in its model, as its own module sees that.

        Classes above it are left out: mypy cannot check two classes that inherit each other.
        """
        model = self.model_of(qualified_name)
        classes = model.linearization if model else []
        names = [item.qualified_name for item in classes]
        return classes[names.index(qualified_name) :] if qualified_name in names else []

    def model_of(self, qualified_name: str) -> Model | None:
        """The model that a class builds or extends, as the module of the class sees it."""
        module = module_of(qualified_name)
        definition = self.snapshot.definition_of(qualified_name)
        view = self.view(module) if module else None
        if view is None or definition is None or definition.model is None:
            return None
        return view.model(definition.model)


class OdooPlugin(Plugin):
    def __init__(self, options: Options) -> None:
        super().__init__(options)
        try:
            self.structure = Structure(Path(options.cache_dir) / "om_struct")
        except OmStructError as error:
            hint = "check OM_STRUCT_ODOO and OM_STRUCT_ADDONS"
            raise CompileError([f"om_struct: {error}; {hint}"]) from error

    def report_config_data(self, ctx: ReportConfigContext) -> str | None:
        module = module_of(ctx.id)
        return self.structure.fingerprint(module) if module else None

    def get_additional_deps(self, file: MypyFile) -> list[tuple[int, str, int]]:
        module = module_of(file.fullname)
        if module:
            self.structure.refresh(file.path)
        known = self.structure.snapshot.module(module) if module else None
        if known is None:
            return []
        needed = {
            item.qualified_name.rpartition(".")[0]
            for definition in known.definitions
            if definition.qualified_name.rpartition(".")[0] == file.fullname
            for item in self.structure.linearization(definition.qualified_name)
        }
        return [(10, name, -1) for name in sorted(needed - {file.fullname})]

    def get_customize_class_mro_hook(
        self, fullname: str
    ) -> Callable[[ClassDefContext], None] | None:
        return self.order_classes if fullname.startswith(ADDONS) else None

    def order_classes(self, ctx: ClassDefContext) -> None:
        info = ctx.cls.info
        model = self.structure.model_of(info.fullname)
        if model and (model.gaps or model.inherits):
            # mypy knows neither the fields of other models nor that a name may exist.
            info.fallback_to_any = True
        order = [info]
        for definition in self.structure.linearization(info.fullname):
            symbol = ctx.api.lookup_fully_qualified_or_none(definition.qualified_name)
            if symbol is None or not isinstance(symbol.node, TypeInfo):
                if not ctx.api.final_iteration:
                    ctx.api.defer()
                    return
                continue
            if symbol.node not in order:
                order.append(symbol.node)
        if len(order) > 1:
            rest = [base for base in info.mro if base not in order]
            info.mro = order + rest

    def get_method_hook(self, fullname: str) -> Callable[[MethodContext], Type] | None:
        is_mapped = fullname.startswith(ADDONS) and fullname.endswith(".mapped")
        return self.check_mapped if is_mapped else None

    def check_mapped(self, ctx: MethodContext) -> Type:
        argument = ctx.args[0][0] if ctx.args and ctx.args[0] else None
        if isinstance(ctx.type, Instance) and isinstance(argument, StrExpr):
            name = ctx.type.type.fullname
            snapshot = self.structure.snapshot
            definition = snapshot.definition_of(name)
            checked = snapshot.module_of(ctx.api.path)
            view = self.structure.view(checked.name) if checked else None
            if definition and definition.model and view:
                problem = check_path(view, definition.model, argument.value)
                if problem:
                    ctx.api.fail(problem, argument)
        return ctx.default_return_type


def plugin(version: str) -> type[Plugin]:
    return OdooPlugin
