# Copyright 2026 Taras Shabaranskyi
# SPDX-License-Identifier: Apache-2.0
"""The compiled part of the package."""

from collections.abc import Sequence
from os import PathLike
from typing import ClassVar, NoReturn, TypeAlias, TypeVar, final

from ._kinds import Binding, ModelKind, ParameterKind, Status
from ._value import Value

__all__ = [
    "Argument",
    "Attribute",
    "ChangedFileError",
    "Computed",
    "Decorator",
    "Definition",
    "Delegation",
    "Extent",
    "Field",
    "FieldFacts",
    "Gap",
    "Linearization",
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
    "Problem",
    "Project",
    "Signature",
    "Snapshot",
    "UnknownModuleError",
    "UnreadableDirectoryError",
    "UnreadableFileError",
    "UnreadableManifestError",
    "UnsupportedVersionError",
    "View",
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
        """Whether a Python file that the snapshot read, or looked for in vain, is another one now.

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
        `InheritanceConflict`, `AbstractModelField` or `DatabaseName`."""

    @property
    def module(self) -> str | None:
        """The module of `UnavailableModule` and `PatchedRegistry`."""

    @property
    def path(self) -> str | None:
        """The file of `UnreadableFile` and `PatchedRegistry`."""

    @property
    def line(self) -> int | None:
        """The line of `UnreadableFile`, counted from 1."""

@final
class Problem:
    """Something wrong with modules or files. `str()` explains it."""

    def __eq__(self, other: object, /) -> bool: ...
    __hash__: ClassVar[None]  # type: ignore[assignment]
    @property
    def kind(self) -> str:
        """`DuplicateModule`, `NoModules`, `UnreadableManifest`, `UnavailableModule` or
        `UnreadableFile`."""

    @property
    def module(self) -> str | None:
        """The module at fault; `None` for `NoModules` and `UnreadableFile`."""

    @property
    def path(self) -> str:
        """The file or the directory at fault."""

    @property
    def line(self) -> int | None:
        """Counted from 1."""
