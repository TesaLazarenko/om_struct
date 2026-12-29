# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""Every class of the package on small sources."""

from __future__ import annotations

import subprocess
import sys
import threading
from importlib import metadata
from pathlib import Path

import pytest

import om_struct
from om_struct import (
    Attribute,
    Binding,
    ChangedFileError,
    Computed,
    Field,
    FieldFacts,
    Method,
    MethodFacts,
    Model,
    ModelKind,
    ParameterKind,
    Project,
    Status,
    View,
)

from conftest import Sources

ORDER = '''
from odoo import api, fields, models


class Order(models.Model):
    _name = "order"
    _inherits = {"res.partner": "partner_id"}

    partner_id = fields.Many2one("res.partner", required=True)
    owner_id = fields.Many2one(related="partner_id.parent_id")
    target_id = fields.Many2one(target())
    kind = fields.Char(help="Kind", copy=False, size=[1, 2.5, ("a", None)], extra=lambda x: x)
    _other = write_all

    @api.depends("kind", "partner_id")
    def confirm(self, force: bool = False, *names, key, **options) -> str:
        return ""

    @staticmethod
    def helper(value, /):
        return value
'''
EXTENSION = '''
from odoo import fields, models


class Order(models.Model):
    _inherit = "order"

    kind = fields.Char("Sort")

    def confirm(self, force=True):
        return super().confirm(force)
'''


@pytest.fixture
def project(sources: Sources) -> Project:
    sources.module("order", ["base"], ORDER)
    sources.module("extra", ["order"], EXTENSION)
    return sources.project()


@pytest.fixture
def order(project: Project) -> Model:
    model = project.snapshot().view("extra").model("order")
    assert model is not None
    return model


def test_modules(project: Project, sources: Sources) -> None:
    snapshot = project.snapshot()
    assert project.version == snapshot.version == "18.0"
    assert [module.name for module in snapshot.modules] == ["base", "order", "extra"]
    extra = snapshot.module("extra")
    assert extra is not None
    assert extra.depends == ["order"]
    assert extra.auto_install is None
    assert extra.unavailability is None
    assert Path(extra.path) == sources.root / "odoo/addons/extra"
    assert [item.qualified_name for item in extra.definitions] == [
        "odoo.addons.extra.models.Order"
    ]
    owner = snapshot.module_of(sources.root / "odoo/addons/extra/models.py")
    assert owner is not None
    assert owner.name == "extra"
    assert snapshot.module("nope") is None
    assert snapshot.module_of("/") is None
    assert snapshot.problems == []


def test_auto_install(sources: Sources) -> None:
    manifests = {"always": "True", "when": "['base']", "never": "False"}
    for name, value in manifests.items():
        manifest = f"{{'depends': ['base', 'order'], 'auto_install': {value}}}"
        sources.file(f"odoo/addons/{name}/__manifest__.py", manifest)
    snapshot = sources.project().snapshot()
    found = {module.name: module.auto_install for module in snapshot.modules}
    assert found["always"] == ["base", "order"]
    assert found["when"] == ["base"]
    assert found["never"] is None
    never = snapshot.module("never")
    assert never is not None
    assert never.unavailability == "depends on order, which is not loaded"
    problem = snapshot.problems[0]
    assert problem.kind == "UnavailableModule"
    assert "always" in str(problem)
    assert problem.module == "always"
    assert Path(problem.path).name == "always"
    assert problem.line is None


def test_view(project: Project) -> None:
    view = project.snapshot().view("extra")
    assert [model.name for model in view.models] == [
        "base",
        "order",
        "res.partner",
        "res.users",
    ]
    assert [module.name for module in view.modules] == ["base", "order", "extra"]
    assert view.gaps == []
    assert view.lookup("order").status is Status.FOUND
    assert view.lookup("nope").status is Status.ABSENT
    assert view.model("nope") is None
    everything = view.snapshot.view_all()
    assert everything.model("order") is not None
    base = view.snapshot.view("base")
    assert base.model("order") is None


def test_model(order: Model) -> None:
    assert order.kind is ModelKind.REGULAR
    assert [module.name for module in order.declared_by] == ["order"]
    assert [(item.field, item.model) for item in order.inherits] == [
        ("partner_id", "res.partner")
    ]
    names = [item.qualified_name for item in order.linearization]
    assert names[:4] == [
        "odoo.addons.extra.models.Order",
        "odoo.addons.order.models.Order",
        "odoo.models.Model",
        "odoo.addons.base.models.Base",
    ]
    assert "name" in [field.name for field in order.fields]
    assert [method.name for method in order.methods] == ["confirm", "helper", "mapped", "write"]
    assert order.gaps == []
    assert isinstance(order.member("kind"), Field)
    assert isinstance(order.member("confirm"), Method)
    other = order.member("_other")
    assert isinstance(other, Attribute)
    assert other.name == "_other"
    assert other.model.name == "order"
    assert [item.content for item in other.definitions] == [None]
    assert order.member("nope") is None


def test_definition(order: Model) -> None:
    extension, original, *_, base = order.linearization
    assert original.class_name == "Order"
    assert original.model == "order"
    assert original.inherit == []
    assert extension.inherit == ["order"]
    assert original.inherits is not None
    assert original.inherits == order.inherits
    assert hash(original.inherits[0]) == hash(order.inherits[0])
    assert original.module is not None
    assert original.module.name == "order"
    assert base.module is None
    assert base.model is None
    assert not base.has_computed_model
    assert original.location.path.endswith("odoo/addons/order/models.py")
    assert original.location.line == 5
    assert "kind" in [member.name for member in original.members]
    kind = original.member("kind")
    assert kind is not None
    assert kind.owner.qualified_name == original.qualified_name
    assert original.member("nope") is None


def test_field(order: Model) -> None:
    kind = order.field("kind")
    assert kind is not None
    assert kind.kind == "char"
    assert kind.model.name == "order"
    assert kind.comodel is None
    assert kind.delegation is None
    assert kind.related_field is None
    assert not kind.has_unpack
    assert kind.argument("string") == "Sort"
    assert kind.argument("help") == "Kind"
    assert kind.argument("copy") is False
    assert kind.argument("size") == [1, 2.5, ("a", None)]
    assert kind.argument("groups") is None
    arguments = kind.arguments
    assert arguments["string"] == "Sort"
    assert "groups" not in arguments
    assert all(value == kind.argument(name) for name, value in arguments.items())
    assert kind.definitions[0].content == kind.definitions[0].content
    assert kind.definitions[0].content != kind.definitions[1].content
    assert kind.argument("groups", 7) == 7
    extra = kind.argument("extra")
    assert isinstance(extra, Computed)
    assert str(extra) == extra.text == "lambda x: x"
    assert repr(extra) == "Computed('lambda x: x')"
    assert extra == kind.argument("extra")
    assert hash(extra) == hash(kind.argument("extra"))

    first, second = kind.definitions
    assert first.location.line == 8
    assert first.location != second.location
    assert not first.is_implicit
    assert isinstance(first.content, FieldFacts)
    assert first.content.kind == "char"
    assert [(item.name, item.value) for item in first.content.arguments] == [("string", "Sort")]
    created = order.field("create_date")
    assert created is not None
    assert created.definitions[0].is_implicit


def test_relations(order: Model) -> None:
    partner = order.field("partner_id")
    owner = order.field("owner_id")
    target = order.field("target_id")
    name = order.field("name")
    assert partner is not None
    assert owner is not None
    assert target is not None
    assert name is not None
    assert partner.comodel == owner.comodel == "res.partner"
    assert isinstance(target.comodel, Computed)
    assert owner.related_field is not None
    assert owner.related_field.model.name == "res.partner"
    assert owner.related_field.name == "parent_id"
    assert name.delegation is not None
    assert name.delegation.field == "partner_id"
    assert name.model.name == "order"
    assert name.argument("related") == "partner_id.name"
    assert name.related_field is not None
    assert name.related_field.model.name == "res.partner"


def test_method(order: Model) -> None:
    confirm = order.method("confirm")
    assert confirm is not None
    assert confirm.model.name == "order"
    assert confirm.binding is Binding.INSTANCE
    assert str(confirm.signature) == "(self, force=True)"
    assert confirm.signature.returns is None
    first, second = [item.content for item in confirm.definitions]
    assert isinstance(first, MethodFacts)
    assert isinstance(second, MethodFacts)
    assert first.signature == confirm.signature
    assert first.signature != second.signature
    assert second.signature.returns == "str"
    assert second.binding is Binding.INSTANCE
    parameters = second.signature.parameters
    assert [(item.name, item.kind) for item in parameters] == [
        ("self", ParameterKind.POSITIONAL_OR_KEYWORD),
        ("force", ParameterKind.POSITIONAL_OR_KEYWORD),
        ("names", ParameterKind.VAR_POSITIONAL),
        ("key", ParameterKind.KEYWORD_ONLY),
        ("options", ParameterKind.VAR_KEYWORD),
    ]
    assert [item.has_default for item in parameters] == [False, True, False, False, False]
    assert parameters[1].default is False
    assert parameters[1].annotation == "bool"
    assert [str(item) for item in parameters[1:3]] == ["force=False", "*names"]
    (depends,) = second.decorators
    assert depends.name == "api.depends"
    assert [item.value for item in depends.arguments] == ["kind", "partner_id"]
    assert not depends.has_unpack
    helper = order.method("helper")
    assert helper is not None
    assert helper.binding is Binding.STATIC
    assert helper.signature.parameters[0].kind is ParameterKind.POSITIONAL_ONLY


def test_directory_without_modules(sources: Sources) -> None:
    addons = sources.root / "clones"
    addons.mkdir()
    [problem] = Project(sources.root, [addons]).snapshot().problems
    assert problem.kind == "NoModules"
    assert Path(problem.path) == addons
    assert (problem.module, problem.line) == (None, None)
    assert "__manifest__.py" in str(problem)


def test_unknown(sources: Sources) -> None:
    models = """
from odoo import models
from .helpers import Mixin

class Order(Mixin, models.Model):
    _name = "order"
"""
    sources.module("order", ["base"], models)
    order = sources.project().snapshot().view("order").model("order")
    assert order is not None
    answer = order.lookup("nope")
    assert answer.status is Status.UNKNOWN
    file, gap = answer.gaps
    assert file.kind == "UnreadableFile"
    assert file.path is not None
    assert Path(file.path) == sources.root / "odoo/addons/order/models.py"
    assert file.line == 3
    assert (gap.path, gap.line, gap.module) == (None, None, None)
    assert gap.kind == "UnresolvedBase"
    assert str(gap) == "the base Mixin of odoo.addons.order.models.Order is not found"
    assert answer.gaps == order.gaps
    assert order.lookup("write").gaps == []


def test_lookup_of_fields_and_methods(sources: Sources) -> None:
    models = """
from odoo import fields, models

class Order(models.Model):
    _name = "order"
    _other = 1

    size = fields.Char()

    made = make()

    def confirm(self):
        pass
"""
    sources.module("order", ["base"], models)
    order = sources.project().snapshot().view("order").model("order")
    assert order is not None
    assert order.lookup("made").status is Status.FOUND
    made = order.lookup_field("made")
    assert made.status is Status.UNKNOWN
    assert [gap.kind for gap in made.gaps] == ["ComputedMember"]
    assert order.lookup_method("made").status is Status.UNKNOWN
    assert order.lookup_field("confirm").status is Status.ABSENT
    assert order.lookup_method("confirm").status is Status.FOUND
    assert order.lookup_field("size").status is Status.FOUND
    assert order.lookup_method("_other").status is Status.ABSENT


def test_equality(project: Project) -> None:
    snapshot = project.snapshot()
    view = snapshot.view("extra")
    first, second = view.model("order"), view.model("order")
    assert first is not None
    assert second is not None
    assert first == second
    assert len({first, second}) == 1
    assert first.field("kind") == second.field("kind") != first.field("partner_id")
    assert first.method("confirm") == second.method("confirm")
    assert first.member("_other") == second.member("_other")
    assert first.linearization == second.linearization
    assert first.fields[0].definitions == second.fields[0].definitions
    assert set(view.modules) == set(snapshot.modules)
    assert view.snapshot == snapshot
    other = snapshot.view("extra")
    assert other != view
    assert other.model("order") != first


def one_of_each(view: View) -> list[object]:
    """One object of every class of the package that is compared, read anew."""
    model = view.model("order")
    assert model is not None
    field, method = model.field("name"), model.method("confirm")
    attribute, kind = model.member("_other"), model.field("kind")
    assert field is not None
    assert method is not None
    assert kind is not None
    assert field.delegation is not None
    definition = model.linearization[1]
    content = method.definitions[1].content
    assert isinstance(content, MethodFacts)
    facts = kind.definitions[0].content
    assert isinstance(facts, FieldFacts)
    [decorator] = content.decorators
    member = method.definitions[0]
    return [
        view.snapshot,
        view,
        view.modules[1],
        definition,
        member,
        member.location,
        member.extent,
        facts,
        content,
        content.signature,
        content.signature.parameters[1],
        decorator,
        decorator.arguments[0],
        model,
        field,
        method,
        attribute,
        field.delegation,
        model.linearization_after(definition),
        kind.argument("extra"),
    ]


def test_objects_are_shown_and_compared(project: Project) -> None:
    view = project.snapshot().view("extra")
    for first, second in zip(one_of_each(view), one_of_each(view), strict=True):
        assert first == second, first
        assert repr(first) == repr(second)
        assert " object at 0x" not in repr(first)
        if type(first).__hash__ is not None:
            assert hash(first) == hash(second), first
    assert repr(view.lookup("nope")) == "<Lookup ABSENT>"
    assert " object at 0x" not in repr(project)


def test_lookup_is_not_a_flag(order: Model) -> None:
    with pytest.raises(TypeError, match="status"):
        bool(order.lookup("kind"))


def test_computed_values(sources: Sources) -> None:
    models = """
from odoo import fields, models
from somewhere import make

class Order(models.Model):
    _name = "order"

    states = fields.Char(states={"draft": [("readonly", make())]})
    clash = fields.Char(states={make(): 1, make(): 2})
    lists = fields.Char(states={(1, [2]): 1})
    mixed = fields.Char(default=["draft", make()])
    made = make()
"""
    sources.module("order", ["base"], models)
    order = sources.project().snapshot().view("order").model("order")
    assert order is not None
    values = {field.name: field.argument("states") for field in order.fields}
    states = values["states"]
    assert isinstance(states, dict)
    assert list(states) == ["draft"]
    [(key, made_later)] = states["draft"]
    assert key == "readonly"
    assert isinstance(made_later, Computed)
    assert made_later.text == "make()"
    mixed = order.field("mixed")
    assert mixed is not None
    default = mixed.argument("default")
    assert isinstance(default, list)
    assert default[0] == "draft"
    assert isinstance(default[1], Computed)
    assert isinstance(values["clash"], Computed)
    assert isinstance(values["lists"], Computed)
    assert order.field("made") is None
    made = order.member("made")
    assert isinstance(made, Attribute)
    assert made.definitions[0].is_computed


def test_kinds(sources: Sources) -> None:
    models = """
from odoo import fields, models

class Mixin(models.AbstractModel):
    _name = "mixin"

class Wizard(models.TransientModel):
    _name = "wizard"

    size = fields.Integer(**options())

    @classmethod
    def build(cls):
        pass

    @property
    def total(self):
        pass
"""
    sources.module("order", ["base"], models)
    view = sources.project().snapshot().view("order")
    mixin, wizard = view.model("mixin"), view.model("wizard")
    assert mixin is not None
    assert wizard is not None
    assert mixin.kind is ModelKind.ABSTRACT
    assert wizard.kind is ModelKind.TRANSIENT
    build, total = wizard.method("build"), wizard.method("total")
    assert build is not None
    assert total is not None
    assert build.binding is Binding.CLASS
    assert total.binding is Binding.PROPERTY
    size = wizard.field("size")
    assert size is not None
    assert size.has_unpack
    [definition] = size.definitions
    assert isinstance(definition.content, FieldFacts)
    assert definition.content.has_unpack
    location = definition.location
    text = Path(location.path).read_text(encoding="utf-8")
    assert text[slice(*location.span)] == "size"
    assert location.column == 4
    assert str(location) == f"{location.path}:{location.line}"
    assert repr(location) == f"<Location {location}>"


def test_stubs_match_the_module(tmp_path: Path) -> None:
    command = [sys.executable, "-m", "mypy.stubtest", "om_struct"]
    result = subprocess.run(command, cwd=tmp_path, capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stdout


def test_version() -> None:
    assert om_struct.__version__ == metadata.version("om_struct")


def test_errors(sources: Sources, tmp_path: Path) -> None:
    with pytest.raises(om_struct.NotOdooError):
        Project(tmp_path / "nope")
    with pytest.raises(om_struct.UnreadableDirectoryError):
        Project(sources.root, [tmp_path / "nope"])
    sources.file("odoo/addons/empty/__manifest__.py", "")
    snapshot = sources.project().snapshot()
    with pytest.raises(om_struct.UnknownModuleError):
        snapshot.view("nope")
    with pytest.raises(om_struct.UnreadableManifestError, match="__manifest__.py:1: the file"):
        snapshot.view("empty")
    assert issubclass(om_struct.UnknownModuleError, om_struct.OmStructError)
    sources.file("odoo/release.py", "version_info = (16, 0, 0, 'final', 0, '')\n")
    with pytest.raises(om_struct.UnsupportedVersionError):
        sources.project()


def test_errors_of_a_project_that_was_read(project: Project, sources: Sources) -> None:
    order = project.snapshot().view("order").model("order")
    assert order is not None
    definition = order.linearization[0]
    # The file stays the same, but the system does not let read it.
    path = Path(definition.location.path)
    path.chmod(0)
    with pytest.raises(om_struct.UnreadableFileError, match="models.py: "):
        definition.extent.text()
    (sources.root / "odoo/release.py").unlink()
    with pytest.raises(om_struct.NotOdooError):
        project.refresh()


def test_refresh_and_fingerprints(project: Project, sources: Sources) -> None:
    files = project.fingerprint("extra")
    structure = project.snapshot().view("extra").fingerprint()
    sources.module("extra", ["order"], f"# Comment\n{EXTENSION}")
    assert project.fingerprint("extra") != files
    assert project.snapshot().view("extra").fingerprint() == structure
    sources.module("extra", ["order"], f"{EXTENSION}\n    size = fields.Integer()\n")
    assert project.snapshot().view("extra").fingerprint() != structure
    sources.module("newer", ["extra"], "")
    assert project.snapshot().module("newer") is None
    project.refresh()
    assert project.snapshot().module("newer") is not None


def test_objects_outlive_their_origin(sources: Sources) -> None:
    sources.module("order", ["base"], ORDER)
    model = sources.project().snapshot().view("order").model("order")
    assert model is not None
    method, field = model.method("confirm"), model.field("kind")
    assert method is not None
    assert field is not None
    del model
    # The project, the snapshot and the view are gone; these still read from them.
    assert method.definitions[0].owner.class_name == "Order"
    assert field.argument("help") == "Kind"


def test_threads(project: Project) -> None:
    counts: list[int] = []

    def read() -> None:
        project.refresh()
        counts.append(len(project.snapshot().view("extra").models))

    threads = [threading.Thread(target=read, daemon=True) for _ in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=30)
    assert counts == [4] * 8


def test_extents(project: Project, sources: Sources) -> None:
    order = project.snapshot().view("extra").model("order")
    assert order is not None
    path = sources.root / "odoo/addons/order/models.py"
    lines = path.read_text(encoding="utf-8").split("\n")
    definition = next(item for item in order.linearization if Path(item.location.path) == path)
    names = {item.name: item for item in definition.members if not item.is_implicit}
    assert len(names) > 3
    for member in names.values():
        extent = member.extent
        assert extent is not None
        assert extent.start_line <= member.location.line <= extent.end_line
        assert extent.text() == "\n".join(lines[extent.start_line - 1 : extent.end_line])
        assert Path(extent.path) == path
        assert str(extent) == f"{path}:{extent.start_line}-{extent.end_line}"
        assert member.extent == extent
        assert hash(member.extent) == hash(extent)
    assert definition.extent.text().startswith("class Order(")
    implicit = definition.member("create_uid")
    assert implicit is not None
    assert implicit.extent is None
    path.write_text("", encoding="utf-8")
    with pytest.raises(ChangedFileError, match="was changed"):
        definition.extent.text()


def test_classes_right_after_one_is_loaded(sources: Sources) -> None:
    sources.module("order", ["base"], ORDER)
    sources.module("extension", ["order"], EXTENSION)
    snapshot = sources.project().snapshot()
    order = snapshot.view("extension").model("order")
    assert order is not None
    last, first = order.linearization[:2]
    found = order.linearization_after(last)
    assert found is not None
    assert (found.classes, found.has_conflict) == (order.linearization, False)
    found = order.linearization_after(first)
    assert found is not None
    assert found.classes == order.linearization[1:]
    partner = snapshot.definition_of("odoo.addons.base.models.Partner")
    assert partner is not None
    assert order.linearization_after(partner) is None


def test_named_version(sources: Sources) -> None:
    sources.file("odoo/release.py", "version_info = ('saas~18', 3, 0, 'final', 0, '')\n")
    with pytest.raises(om_struct.UnsupportedVersionError):
        sources.project()
    project = Project(sources.root, version="18.0")
    project.refresh()
    assert project.version == "18.0"
    assert project.snapshot().view("base").model("res.partner") is not None
    with pytest.raises(ValueError, match="unknown version of Odoo: 16.0"):
        Project(sources.root, version="16.0")


def test_snapshot_knows_whether_its_files_changed(project: Project) -> None:
    snapshot = project.snapshot()
    before = snapshot.has_changed_files()
    path = Path(snapshot.modules[-1].definitions[0].location.path)
    path.write_text(path.read_text() + "\n# more\n")

    assert (before, snapshot.has_changed_files()) == (False, True)
    assert not project.snapshot().has_changed_files()
