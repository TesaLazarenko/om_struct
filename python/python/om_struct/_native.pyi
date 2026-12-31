# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The compiled part of the package."""

from collections.abc import Sequence
from os import PathLike
from typing import ClassVar, NoReturn, TypeAlias, TypeVar, final

from ._kinds import AccessRole, Binding, ModelKind, Operation, ParameterKind, Status
from ._value import Value

__all__ = [
    "AccessCondition",
    "AccessRecord",
    "Argument",
    "Attribute",
    "ChangedFileError",
    "Computed",
    "Decision",
    "Decorator",
    "Definition",
    "Delegation",
    "ExclusiveGroupsError",
    "Extent",
    "Field",
    "FieldFacts",
    "Gap",
    "Group",
    "GroupField",
    "GroupLink",
    "GroupSwitch",
    "GroupUse",
    "Linearization",
    "LinkCommand",
    "Location",
    "Lookup",
    "MemberDefinition",
    "Method",
    "MethodFacts",
    "Model",
    "Module",
    "NotOdooError",
    "OmStructError",
    "Parameter",
    "ParentDecision",
    "Problem",
    "Project",
    "RecordDefinition",
    "RecordField",
    "RecordFilter",
    "RecordName",
    "RecordValue",
    "Signature",
    "Snapshot",
    "UnknownGroupError",
    "UnknownModuleError",
    "UnreadableDirectoryError",
    "UnreadableFileError",
    "UnreadableManifestError",
    "UnsupportedVersionError",
    "View",
    "Visibility",
    "__version__",
]

__version__: str

_Path: TypeAlias = str | PathLike[str]
_Default = TypeVar("_Default")

class OmStructError(Exception):
    """Nothing can be answered."""

class NotOdooError(OmStructError):
    """The directory does not hold Odoo."""

class UnsupportedVersionError(OmStructError):
    """The version of Odoo is not supported."""

class UnreadableDirectoryError(OmStructError):
    """A directory of modules cannot be listed."""

class UnreadableFileError(OmStructError):
    """The file cannot be read any more."""

class UnknownModuleError(OmStructError):
    """No directory has this module."""

class UnreadableManifestError(OmStructError):
    """The manifest of the module cannot be read."""

class ChangedFileError(OmStructError):
    """The file was changed or removed after the snapshot read it. Take a new snapshot."""

class UnknownGroupError(OmStructError):
    """No module of the view has this group."""

class ExclusiveGroupsError(OmStructError):
    """No user has these groups together, such as `base.group_user` and `base.group_portal`."""

@final
class Project:
    """Sources of Odoo together with directories of modules.

    Opening reads only manifests. Files with models are read by `snapshot`.
    """

    def __new__(
        cls, odoo: _Path, addons: Sequence[_Path] = ..., *, version: str | None = None
    ) -> Project:
        """`odoo` is the directory with the package `odoo`: a clone of the repository or
        `site-packages`. Its own `addons` are added automatically.

        `version`, such as `"18.0"`, names the rules to read the sources by. Without it
        `release.py` tells the version and an intermediate one is an `UnsupportedVersionError`.
        """

    @property
    def version(self) -> str:
        """The version of Odoo: `18.0`."""

    def snapshot(self) -> Snapshot:
        """Reads the files of all modules; unchanged ones are not parsed again."""

    def refresh(self) -> None:
        """Reads the manifests again, so that the next snapshot sees new and removed modules."""

    def fingerprint(self, module: str) -> int:
        """Changes when a Python file of the module, of its dependencies or of Odoo itself does.

        Only names, sizes and times of files are looked at. Manifests count as they were when the
        project was opened or refreshed. The value has 64 bits without a sign and may be stored
        and compared with the one of another process. Another version of the package gives another
        value. Every call lists the files of all dependencies again.
        """

    def data_fingerprint(self, module: str) -> int:
        """Changes when a file that the manifest of the module or of its dependencies names in
        `data` does. Only names, sizes and times are looked at."""

@final
class Snapshot:
    """The definitions of all modules at one moment.

    Modules and definitions of one snapshot compare equal when they stand for the same thing, and
    so do models and members of one view. Those of two snapshots or two views never do. Plain
    data, such as `Signature` or `FieldFacts`, compares by value.
    """

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def version(self) -> str:
        """The version of Odoo: `18.0`."""

    def view(self, module: str) -> View:
        """The models as one module sees them: with itself and all its dependencies."""

    def view_all(self) -> View:
        """The models with every module that Odoo can load."""

    def has_changed_files(self) -> bool:
        """Whether a file that the snapshot read, or looked for in vain, is another one now.

        Its size or time of change differs, it appeared or disappeared. Much cheaper than a new
        snapshot. New and changed manifests do not count.
        """

    @property
    def modules(self) -> list[Module]:
        """The modules with a readable manifest in the order of loading."""

    def module(self, name: str) -> Module | None:
        """The module with this name, if its manifest is readable."""

    def module_of(self, path: _Path) -> Module | None:
        """The module that a file or a directory belongs to."""

    def definition_of(self, qualified_name: str) -> Definition | None:
        """The class by its name: `odoo.addons.sale.models.sale_order.SaleOrder`."""

    @property
    def problems(self) -> list[Problem]:
        """What is wrong with the modules and the files."""

    def data_problems(self) -> list[Problem]:
        """What is wrong with the files of data that manifests name: `UnreadableFile` and
        `MissingDataFile`. The first call for groups or access reads these files."""

@final
class View:
    """The models that a module sees."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def snapshot(self) -> Snapshot:
        """The snapshot that the view is made from."""

    def model(self, name: str) -> Model | None:
        """The model; `None` when it is not found. Whether to trust that, `lookup` tells.

        A model that visible modules only extend is found too, see `Model.declared_by`.
        """

    def lookup(self, name: str) -> Lookup:
        """Whether some visible class declares or extends the model.

        `FOUND` does not mean that the model is complete: when a module is missing in `depends`,
        its models may only be extended. Then `Model.declared_by` is empty.
        """

    @property
    def models(self) -> list[Model]:
        """All models by name."""

    @property
    def modules(self) -> list[Module]:
        """The modules of the view in the order of loading."""

    @property
    def gaps(self) -> list[Gap]:
        """Everything that makes some answers unknown."""

    def fingerprint(self) -> int:
        """Changes only when the structure does, not with comments, lines or bodies of methods.
        The value has 64 bits without a sign."""

    def group(self, xmlid: str) -> Group | None:
        """The group by its external id, such as `base.group_user`; `None` when it is not found.
        Whether to trust that, `lookup_group` tells."""

    def lookup_group(self, xmlid: str) -> Lookup:
        """Whether the group exists."""

    @property
    def groups(self) -> list[Group]:
        """All groups by external id."""

    @property
    def access_records(self) -> list[AccessRecord]:
        """All access records in the order of creation."""

    @property
    def access_gaps(self) -> list[Gap]:
        """Everything that may make groups and access differ from the files."""

    def access_fingerprint(self) -> int:
        """Changes only when groups, access records, groups of fields or the code that decides about
        them do. Fields and methods come from Python files, so keep `fingerprint` next to it."""

@final
class Lookup:
    """One of three answers to "does it exist"."""

    def __bool__(self) -> NoReturn:
        """Raises `TypeError`: compare `status`, an answer may be unknown."""

    @property
    def status(self) -> Status: ...
    @property
    def gaps(self) -> list[Gap]:
        """Why the answer is unknown; empty for other answers."""

@final
class Module:
    """A module of addons."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def path(self) -> str:
        """The directory."""

    @property
    def depends(self) -> list[str]:
        """The direct dependencies from the manifest."""

    @property
    def auto_install(self) -> list[str] | None:
        """The modules after which Odoo installs this one by itself; `None` when it never does.

        Since 18.0 Odoo installs a module with `countries` in its manifest only for companies of
        these countries. That is not told here.
        """

    @property
    def unavailability(self) -> str | None:
        """Why Odoo would not load the module; `None` when it would."""

    @property
    def definitions(self) -> list[Definition]:
        """The classes that build or extend models, in the order of registration."""

    @property
    def data(self) -> list[str]:
        """The files that the manifest names in `data`, in the order of loading."""

    @property
    def records(self) -> list[RecordDefinition]:
        """The groups and access rights that files of the module create or change, in the order of
        loading."""

    def group_uses(self) -> list[GroupUse]:
        """Where the module names groups outside of access records and fields."""

@final
class Definition:
    """One `class` statement: a part of a model, a Python mixin or a class of the ORM."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def class_name(self) -> str: ...
    @property
    def qualified_name(self) -> str:
        """The dotted name: `odoo.addons.sale.models.sale_order.SaleOrder`."""

    @property
    def module(self) -> Module | None:
        """The module of the class; `None` for classes of Odoo itself."""

    @property
    def model(self) -> str | None:
        """The model that the class builds or extends; `None` when there is none or its name is
        computed."""

    @property
    def has_computed_model(self) -> bool:
        """Whether code computes the name of the model."""

    @property
    def inherit(self) -> list[str] | None:
        """`_inherit` of the class; `None` when it is computed."""

    @property
    def inherits(self) -> list[Delegation] | None:
        """`_inherits` of the class; `None` when it is computed."""

    @property
    def location(self) -> Location:
        """Where the name of the class is written."""

    @property
    def extent(self) -> Extent:
        """The lines of the whole class, with its decorators."""

    @property
    def members(self) -> list[MemberDefinition]:
        """The members in source order and those that Odoo adds to the class."""

    def member(self, name: str) -> MemberDefinition | None:
        """The member written in this class under this name."""

@final
class MemberDefinition:
    """One definition of a field, a method or an attribute."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def owner(self) -> Definition:
        """The class that holds the definition."""

    @property
    def location(self) -> Location:
        """Where the name is written; for an implicit member this is the name of the class."""

    @property
    def extent(self) -> Extent | None:
        """The lines of the statement that defines the member, with decorators; `None` when Odoo
        adds the member itself, see `is_implicit`."""

    @property
    def is_implicit(self) -> bool:
        """Whether Odoo adds the member itself, so the file does not have it."""

    @property
    def is_computed(self) -> bool:
        """Whether an attribute gets its value from code, so it may be a field or a method."""

    @property
    def content(self) -> FieldFacts | MethodFacts | None:
        """What the class says; `None` for an attribute that is neither a field nor a method."""

@final
class FieldFacts:
    """One field as it is written in a class."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """The type as Odoo names it: `many2one`."""

    @property
    def arguments(self) -> list[Argument]:
        """The arguments of this definition only."""

    @property
    def has_unpack(self) -> bool:
        """Whether the call has `*args` or `**kwargs` or the class of the field sets arguments
        itself, so `arguments` may be incomplete."""

@final
class MethodFacts:
    """One method as it is written in a class."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def binding(self) -> Binding: ...
    @property
    def signature(self) -> Signature: ...
    @property
    def decorators(self) -> list[Decorator]:
        """The decorators, the outermost first."""

@final
class Model:
    """A model as a view sees it."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def kind(self) -> ModelKind: ...
    @property
    def declared_by(self) -> list[Module]:
        """The module whose class declares the model rather than extends it, the last one when there
        are several. Empty when no visible module does, mostly because of a forgotten `depends`;
        `gaps` has a `MissingParent` then."""

    @property
    def linearization(self) -> list[Definition]:
        """The classes of the model in the order of attribute lookup."""

    def linearization_after(self, definition: Definition) -> Linearization | None:
        """The classes that `super()` reaches from one class of the model, that class first: the
        model as it is right after the class is loaded. Its parents are complete, because Odoo
        extends them in place. `None` when the class is not one of the model."""

    @property
    def inherits(self) -> list[Delegation]:
        """The parent models of `_inherits`."""

    def member(self, name: str) -> Field | Method | Attribute | None:
        """Whatever stands under this name; `None` when nothing is found."""

    def field(self, name: str) -> Field | None:
        """The field, own or delegated; `None` when it is not found."""

    def method(self, name: str) -> Method | None:
        """The method, also when an assignment above hides it; `None` when it is not found."""

    def lookup(self, name: str) -> Lookup:
        """Whether anything stands under this name."""

    def lookup_field(self, name: str) -> Lookup:
        """Whether a field has this name, own or delegated."""

    def lookup_method(self, name: str) -> Lookup:
        """Whether a method has this name."""

    @property
    def fields(self) -> list[Field]:
        """All fields by name, delegated ones included."""

    @property
    def methods(self) -> list[Method]:
        """All methods by name."""

    @property
    def gaps(self) -> list[Gap]:
        """Why the model may have more members than the view shows."""

    @property
    def access(self) -> list[AccessRecord]:
        """The access records of the model in the order of creation."""

    def decision(self, operation: str, groups: Sequence[str]) -> Decision:
        """What users with these groups, and with what those imply, may do. `operation` is `read`,
        `write`, `create` or `unlink`, another word is a `ValueError`.

        Nothing is added to the groups: a real user also has one of `base.group_user`,
        `base.group_portal` and `base.group_public`. Raises `UnknownGroupError` and
        `ExclusiveGroupsError`.
        """

    @property
    def external_ids(self) -> list[str]:
        """External ids of the model, such as `sale.model_sale_order`, the module that declared it
        first."""

    @property
    def checks_inherits_access(self) -> bool:
        """Whether an operation needs to be allowed on the parents of `_inherits` too. Before Odoo
        20 only their rules apply."""

    def checks_parent(self, field: str) -> bool:
        """Whether access to the parent to which this field of `_inherits` leads takes part in
        access to the model. Before Odoo 20 only the rules of the parent do, in Odoo 19 when the
        field is stored."""

    @property
    def access_gaps(self) -> list[Gap]:
        """Why access to the model may differ from what the files say."""

@final
class Field:
    """A field of a model."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def model(self) -> Model:
        """The model that has the field, also when the field is delegated."""

    @property
    def kind(self) -> str:
        """The type as Odoo names it: `many2one`."""

    @property
    def definitions(self) -> list[MemberDefinition]:
        """All definitions, the one that wins first."""

    @property
    def delegation(self) -> Delegation | None:
        """The parent model of `_inherits` that gives the field; `None` for own fields."""

    def argument(self, name: str, default: _Default | None = None) -> Value | _Default:
        """The parameter after all definitions are merged, with what Odoo adds to computed,
        related and delegated fields; `default` when nobody passes it. When `related_field` is not
        found, what Odoo takes from it is `Computed`, except parameters that classes of fields do
        not know, such as `tracking`: those get `default`."""

    @property
    def arguments(self) -> dict[str, Value]:
        """All parameters for which `argument` has a value."""

    @property
    def comodel(self) -> str | Computed | None:
        """`comodel_name`, the model that a relational field leads to; `Computed` when code or a
        path in `related` that is not found decides it. `None` when no visible module passes it, see
        `has_unpack` and `Model.gaps`, or when what it passes is not a name. Look at `kind` too: a
        few fields of other kinds pass a `comodel_name` that Odoo ignores."""

    @property
    def related_field(self) -> Field | None:
        """The field at the end of the path in `related` or the field of the parent model."""

    @property
    def has_unpack(self) -> bool:
        """Whether some definition passes `*args` or `**kwargs` or uses a class of fields with its
        own `__init__`, so a parameter that nobody passes by name may still be set."""

    @property
    def visibility(self) -> Visibility:
        """Which groups of users the field is for. Whether they may read the model at all,
        `Model.decision` tells."""

    def is_visible_to(self, groups: Sequence[str]) -> bool | None:
        """Whether users with these groups, and with what those imply, see the field outside
        developer mode; `None` when code decides that. Raises `UnknownGroupError` and
        `ExclusiveGroupsError`."""

    def groups_in_views(self) -> list[GroupUse]:
        """The attributes `groups` in views of the model that show or hide the field there."""

    @property
    def visibility_gaps(self) -> list[Gap]:
        """Why other users may see the field than `visibility` tells."""

    def visibility_gaps_for(self, groups: Sequence[str]) -> list[Gap]:
        """Why the answer of `is_visible_to` for these groups may be another one: `visibility_gaps`
        and the places where code may give these users a group that changes it. Raises the same
        errors."""

@final
class Method:
    """A method of a model."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def model(self) -> Model:
        """The model that has the method."""

    @property
    def binding(self) -> Binding: ...
    @property
    def signature(self) -> Signature:
        """The parameters of the definition that is called first."""

    @property
    def definitions(self) -> list[MemberDefinition]:
        """All definitions in the order of `super()`."""

@final
class Attribute:
    """An attribute of a model that is neither a field nor a method."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def name(self) -> str: ...
    @property
    def model(self) -> Model:
        """The model that has the attribute."""

    @property
    def definitions(self) -> list[MemberDefinition]:
        """All definitions, the one that wins first."""

@final
class Linearization:
    """The classes of a model in the order of attribute lookup."""

    def __eq__(self, other: object, /) -> bool: ...
    @property
    def classes(self) -> list[Definition]:
        """The classes, the nearest first."""

    @property
    def has_conflict(self) -> bool:
        """Whether Python refuses to order the classes, so that `classes` only lists them."""

@final
class Delegation:
    """The parent model that gives fields through `_inherits`."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def field(self) -> str:
        """The field that leads to the parent."""

    @property
    def model(self) -> str:
        """The parent model."""

@final
class Location:
    """Where something is written."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def path(self) -> str: ...
    @property
    def line(self) -> int:
        """Counted from 1."""

    @property
    def column(self) -> int:
        """In UTF-8 bytes, counted from 0 as `ast` does."""

    @property
    def span(self) -> tuple[int, int]:
        """The first byte of the name and the byte after it, from the beginning of the file."""

@final
class Extent:
    """The whole lines that a definition takes in its file, from the first decorator to the last
    statement. Extents are equal when they come from the same state of the same file."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def path(self) -> str: ...
    @property
    def start_line(self) -> int:
        """The first line, counted from 1."""

    @property
    def end_line(self) -> int:
        """The last line, which belongs to the definition too."""

    def text(self) -> str:
        """Reads these lines from the file as they are written, with their indentation and without
        the last line break. Bytes that are not UTF-8 are replaced. In a file with a syntax error,
        see `Snapshot.problems`, the last line is a guess.

        Raises `ChangedFileError` when the file is not the one that the snapshot was made from, and
        `UnreadableFileError` when the system does not let read it.
        """

@final
class Computed:
    """A value that needs running code. It may also stand inside a list, a tuple or a dictionary."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def text(self) -> str:
        """The expression as it is written."""

@final
class Signature:
    """The parameters of a method as they are written.

    Annotations count in a comparison, but `str()` leaves them out: compare the texts to compare
    only what callers pass.
    """

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def parameters(self) -> list[Parameter]:
        """The parameters in order, `self` included."""

    @property
    def returns(self) -> str | None:
        """The text of the return annotation."""

@final
class Parameter:
    """One parameter of a method."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def name(self) -> str:
        """The name without stars."""

    @property
    def kind(self) -> ParameterKind: ...
    @property
    def has_default(self) -> bool: ...
    @property
    def default(self) -> Value:
        """The default value; `None` also when there is none, which `has_default` tells."""

    @property
    def annotation(self) -> str | None:
        """The text of the annotation."""

@final
class Decorator:
    """A decorator of a method."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def name(self) -> str:
        """The name as it is written: `api.depends`, or `depends` after `from … import depends`."""

    @property
    def arguments(self) -> list[Argument]:
        """The arguments; empty when the decorator is not called."""

    @property
    def has_unpack(self) -> bool:
        """Whether the call has `*args` or `**kwargs`, so `arguments` may be incomplete."""

@final
class Argument:
    """One argument of a call."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def name(self) -> str | None:
        """The keyword, or the parameter that a positional argument fills, if it is known."""

    @property
    def value(self) -> Value: ...

@final
class Gap:
    """A reason why an answer may be incomplete. `str()` explains it."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`UnavailableModule`, `UnreadableFile`, `DynamicModel`, `UnresolvedBase`,
        `RuntimeMembers`, `PatchedRegistry`, `ComputedMember`, `MissingParent`,
        `InheritanceConflict`, `AbstractModelField` or `DatabaseName`; for groups and access also
        `ComputedRecord`, `AccessInCode`, `RecordsChangedByCode`, `MissingRecord` or
        `ChangeOfMissingRecord`."""

    @property
    def module(self) -> str | None:
        """The module of `UnavailableModule`, `PatchedRegistry` and `ChangeOfMissingRecord`."""

    @property
    def path(self) -> str | None:
        """The file of `UnreadableFile`, `PatchedRegistry`, `ComputedRecord`, `RecordsChangedByCode`,
        `MissingRecord` and `ChangeOfMissingRecord`."""

    @property
    def line(self) -> int | None:
        """The line in `path`, counted from 1."""

    @property
    def record(self) -> str | None:
        """The record of `ComputedRecord` and `MissingRecord`."""

    @property
    def field(self) -> str | None:
        """The field that code computes in `ComputedRecord`."""

    @property
    def missing(self) -> str | None:
        """The external id that is not found in `MissingRecord` and `ChangeOfMissingRecord`."""

    @property
    def class_name(self) -> str | None:
        """The dotted name of the class of `AccessInCode`."""

    @property
    def method(self) -> str | None:
        """The method of `AccessInCode`."""

@final
class Problem:
    """Something wrong with modules or files. `str()` explains it."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`DuplicateModule`, `NoModules`, `UnreadableManifest`, `UnavailableModule`,
        `UnreadableFile` or `MissingDataFile`."""

    @property
    def module(self) -> str | None:
        """The module at fault; `None` for `NoModules` and `UnreadableFile`."""

    @property
    def path(self) -> str:
        """The file or the directory at fault."""

    @property
    def line(self) -> int | None:
        """Counted from 1."""

@final
class Group:
    """A group as a view sees it: other modules may add implied groups to it."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def xmlid(self) -> str: ...
    @property
    def name(self) -> str:
        """The name that users see."""

    @property
    def full_name(self) -> str:
        """The name with the one of its privilege, or of its category before Odoo 19:
        `Sales / Administrator`."""

    @property
    def privilege(self) -> RecordName | None:
        """The privilege, since Odoo 19."""

    @property
    def category(self) -> RecordName | None:
        """The category, before Odoo 19."""

    @property
    def implied(self) -> list[GroupLink]:
        """The groups that it gives directly, by external id."""

    @property
    def implied_by(self) -> list[GroupLink]:
        """The groups that give it directly, by external id."""

    @property
    def all_implied(self) -> list[Group]:
        """Everything that it gives, directly or not, by external id."""

    @property
    def all_implied_by(self) -> list[Group]:
        """Everything that gives it, directly or not, by external id."""

    @property
    def disjoint(self) -> list[Group]:
        """`disjoint_ids` of Odoo: for `base.group_user`, `base.group_portal` and `base.group_public` the
        other two, because a user has exactly one of them."""

    def switches(self) -> list[GroupSwitch]:
        """The settings and the functions that give the group to users or take it away."""

    @property
    def access(self) -> list[AccessRecord]:
        """The access records that name the group, in the order of creation."""

    @property
    def fields(self) -> list[GroupField]:
        """The fields that name the group in `groups`, by model and name."""

    def uses(self) -> list[GroupUse]:
        """The places outside of access records and fields that name the group: menus, actions,
        views, users in files of data, Python and scripts."""

    @property
    def definitions(self) -> list[RecordDefinition]:
        """The places in files of data, the last change first. The last one creates the group."""

    @property
    def gaps(self) -> list[Gap]:
        """Why the group or its access records may be others than the files say."""

@final
class GroupLink:
    """A direct link between two groups."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def group(self) -> Group:
        """The other group."""

    @property
    def definition(self) -> RecordDefinition | None:
        """The record that adds the link; `None` when Odoo adds it itself, which depends on all
        installed modules."""

@final
class GroupSwitch:
    """What gives a group to users while Odoo runs."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`setting` or `code`."""

    @property
    def field(self) -> Field | None:
        """The field of `res.config.settings` with `implied_group`."""

    @property
    def groups(self) -> list[str]:
        """The groups that get the group from the setting, or the others that the function names."""

    @property
    def function(self) -> str | None:
        """The name of the function that writes links between groups and names the group, itself or
        in a call."""

    @property
    def extent(self) -> Extent | None:
        """Where the function is."""

@final
class GroupUse:
    """A place that names a group outside of access records and `groups` of fields."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def group(self) -> str:
        """The external id of the group, as the file gives it."""

    @property
    def kind(self) -> str:
        """`record`, `view_part`, `code` or `script`."""

    @property
    def module(self) -> str:
        """The module of the file."""

    @property
    def model(self) -> str | None:
        """The model of the record: `ir.ui.menu`, `ir.actions.server`; `None` in code."""

    @property
    def owner(self) -> str | None:
        """The external id of the record or the name of the function."""

    @property
    def used_by(self) -> str:
        """The field, the attribute or the method that takes the name."""

    @property
    def is_excluded(self) -> bool:
        """Whether the name follows `!`, so the users of the group are left out."""

    @property
    def is_removed(self) -> bool:
        """Whether the record or the view takes the group away: `(3, ref('…'))`, `-` before the name in a menu
        or `remove` of an attribute in an heir of a view."""

    @property
    def element(self) -> str | None:
        """The element of a view with `groups` and its name: `field partner_id`, `page`."""

    @property
    def extent(self) -> Extent:
        """The lines of the element or of the call."""

@final
class GroupField:
    """A field that names a group in `groups`."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def field(self) -> Field:
        """The field in the model that declares it."""

    @property
    def is_excluded(self) -> bool:
        """Whether the group is named with `!`, so it does not see the field."""

@final
class RecordName:
    """A privilege or a category of a group."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def xmlid(self) -> str: ...
    @property
    def name(self) -> str:
        """The name that users see."""

@final
class AccessRecord:
    """A record of `ir.model.access`, `ir.rule` or `ir.access` after all its changes."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def xmlid(self) -> str | None:
        """The external id; `None` when the file gives none."""

    @property
    def name(self) -> str:
        """The name that describes the record."""

    @property
    def role(self) -> AccessRole:
        """Whether it allows or narrows."""

    @property
    def model(self) -> str | None:
        """The model; `None` when it is computed or no visible module has it, see `gaps`."""

    @property
    def groups(self) -> list[str]:
        """External ids of its groups, also of those that no visible module has."""

    @property
    def operations(self) -> list[Operation]:
        """The operations that it is about."""

    @property
    def computed_operations(self) -> list[Operation]:
        """The operations whose flags code computes."""

    @property
    def domain(self) -> str | None:
        """The domain as it is written, without spaces around it; `None` when there is none."""

    @property
    def conditions(self) -> Value:
        """The parsed domain. What depends on the user is `Computed` in it."""

    @property
    def filter(self) -> RecordFilter:
        """Which records the domain lets through: `all`, `nothing` or `domain`."""

    @property
    def asks(self) -> list[AccessCondition]:
        """The conditions on access to other records, since Odoo 20."""

    @property
    def is_active(self) -> bool | None:
        """Whether it is switched on; `None` when code decides that."""

    def switches(self) -> list[Extent]:
        """The functions that name the record and write `active`."""

    @property
    def definitions(self) -> list[RecordDefinition]:
        """The places in files of data, the last change first. The last one creates the record."""

    @property
    def gaps(self) -> list[Gap]:
        """Why the record may be another one than the files say."""

@final
class AccessCondition:
    """`('order_id', 'access', 'read')`: the record is allowed when its other record is."""

    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...
    @property
    def field(self) -> str:
        """The field that leads to the other record."""

    @property
    def model(self) -> str | None:
        """The model of the other record; `None` when it is not found."""

    @property
    def operation(self) -> Operation:
        """The operation that must be allowed on it."""

@final
class Decision:
    """The answer about one operation with everything that it is made of."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def allowed(self) -> bool | None:
        """Whether the operation is allowed for the records of `filter`; `None` when no known
        record allows it, but one that code computes might."""

    @property
    def filter(self) -> RecordFilter | None:
        """Which records pass; `None` when `allowed` is not `True`."""

    @property
    def denial(self) -> str | None:
        """What is missing: `no_grant`, `parent` when the parent model of `_inherits` is closed or
        `creation` when a new record needs a new parent that these users cannot create."""

    @property
    def denied_by(self) -> str | None:
        """The parent model of `parent` and `creation`."""

    @property
    def operation(self) -> Operation: ...
    @property
    def grants(self) -> list[AccessRecord]:
        """The access records that allow the operation to these groups."""

    @property
    def group_rules(self) -> list[AccessRecord]:
        """The rules of these groups; a record needs one of them."""

    @property
    def restrictions(self) -> list[AccessRecord]:
        """The rules without a group; a record needs all of them."""

    @property
    def parents(self) -> list[ParentDecision]:
        """The parents of `_inherits` whose access or rules take part."""

    @property
    def creates_parents(self) -> list[str]:
        """For `create`: the parents that are created together with the record as the same user."""

    def granted_to(self) -> list[Group]:
        """The groups that open the operation, alone or together with the groups that were asked
        about. When a parent is closed or cannot be created, these are the groups that open it."""

    def needs(self) -> list[tuple[str, list[Group]]]:
        """What a refused operation needs when no single group opens it: models with the groups
        that open each of them. A user needs one group for every model."""

    def possibly_granted_to(self) -> list[Group]:
        """The groups of access records whose flag for the operation or `active` code computes."""

    def switched(self) -> list[AccessRecord]:
        """The access records of these groups that are not active in the files but that some
        function switches."""

    @property
    def gaps(self) -> list[Gap]:
        """Why the answer may be another one."""

@final
class ParentDecision:
    """The answer about a parent model of `_inherits`."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def field(self) -> str:
        """The field that leads to the parent."""

    @property
    def model(self) -> str:
        """The parent model."""

    @property
    def decision(self) -> Decision:
        """The answer about the parent. Before Odoo 20 it has only rules."""

@final
class RecordFilter:
    """Which records pass."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`all`, `nothing`, `domain`, `and`, `or` or `parent`."""

    @property
    def record(self) -> AccessRecord | None:
        """The access record of `domain`: the records in its domain pass."""

    @property
    def parts(self) -> list[RecordFilter]:
        """The filters that `and` and `or` join."""

    @property
    def field(self) -> str | None:
        """The field of `parent` that leads to the parent of `_inherits`."""

    @property
    def model(self) -> str | None:
        """The parent model of `parent`."""

    @property
    def filter(self) -> RecordFilter | None:
        """The filter of the parent: a record passes when its parent does."""

@final
class Visibility:
    """Which users see a field and may write it. Until Odoo 18 `create` does not ask about groups
    of fields."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`everyone`, `nobody` for `groups='.'`, `groups` or `unknown` when code computes them."""

    @property
    def any_of(self) -> list[str]:
        """The user needs one of these; when there is none, everyone is let in."""

    @property
    def none_of(self) -> list[str]:
        """A user with one of these does not see the field, whatever else they have."""

@final
class RecordDefinition:
    """One place in a file of data that creates or changes a group or an access right."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def model(self) -> str:
        """The model of the record: `res.groups`."""

    @property
    def xmlid(self) -> str | None:
        """The external id with its module; `None` when the file gives none."""

    @property
    def is_write_call(self) -> bool:
        """Whether the file calls `write` of an existing record with `<function>`."""

    @property
    def module(self) -> Module:
        """The module whose file it is."""

    @property
    def location(self) -> Location:
        """Where the external id is written; in a CSV file this is the row."""

    @property
    def extent(self) -> Extent:
        """The lines of the record."""

    @property
    def problem(self) -> str | None:
        """A row of a CSV file with more or fewer cells than its header."""

    @property
    def fields(self) -> list[RecordField]:
        """The fields in source order."""

@final
class RecordField:
    """A field of a record as it is written."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def name(self) -> str: ...
    @property
    def value(self) -> RecordValue: ...
    @property
    def line(self) -> int:
        """Counted from 1."""

    @property
    def problem(self) -> str | None:
        """A syntax error in the expression or the domain."""

@final
class RecordValue:
    """What a file of data gives to a field."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`text`, `ref`, `value`, `commands`, `model_search` or `computed`."""

    @property
    def text(self) -> str | None:
        """The text, the external id of `ref`, the model of `model_search` or the expression of
        `computed`."""

    @property
    def value(self) -> Value:
        """The literal of `value`."""

    @property
    def commands(self) -> list[LinkCommand]:
        """The changes of links of `commands`."""

@final
class LinkCommand:
    """One change of links with other records."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`link`, `unlink`, `clear` or `set`."""

    @property
    def xmlids(self) -> list[str]:
        """The external ids of the records."""
