# om_struct for Python

[Українська](README.md) | **English**

The package tells which fields and methods an Odoo model has from the point of view of one module, with which arguments,
who adds or overrides them, who has access to the model and its records, and where that is written. Odoo is not started
and no database is needed. What the library is and what it supports is described in the [main README](../README.en.md).

If you need an answer in the terminal and not in your own code, take the [program `om-struct`](../cli/README.en.md): it
answers the same questions with one command.

- [Installation](#installation)
- [First example](#first-example)
- [Objects of the package](#objects-of-the-package)
- [Ready examples](#ready-examples)
- [Before you report a mistake](#before-you-report-a-mistake)
- [Errors](#errors)
- [For tools that run often](#for-tools-that-run-often)

## Installation

Python 3.10 or newer is required. On Linux the command itself takes the ready package for your processor; run it in a
virtual environment (`python3 -m venv venv && . venv/bin/activate`):

```bash
pip install "https://github.com/TesaLazarenko/om_struct/releases/download/v0.5.1/om_struct-0.5.1-cp310-abi3-manylinux_2_17_$(uname -m).whl"
```

The files of all versions are on the page of [releases](https://github.com/TesaLazarenko/om_struct/releases). One file
suits all versions of Python, so choose it by your system:

| System | The name of the file has |
|---|---|
| Linux, Intel or AMD | `manylinux_2_17_x86_64` |
| Linux, ARM | `manylinux_2_17_aarch64` |

On Alpine Linux and macOS the package has to be built, which needs [Rust](https://rustup.rs). From a clone of the
repository:

```bash
pip install ./python
```

Or straight from GitHub:

```bash
pip install "git+https://github.com/TesaLazarenko/om_struct.git#subdirectory=python"
```

## First example

The first argument of `Project` is the directory that holds the package `odoo`. The second one lists directories that
**hold** your modules, not the modules themselves.

```python
from om_struct import Project, Status

project = Project("/src/odoo", ["/src/my_addons"])
view = project.snapshot().view("sale_extra")  # the module with everything it depends on

order = view.model("sale.order")  # Model or None
if order is not None:
    field = order.field("partner_id")  # Field or None
    if field is not None:
        print(field.kind, field.comodel, field.definitions[0].location)
    method = order.method("action_confirm")
    if method is not None:
        print(method.signature)
        for step in method.definitions:  # in the order of super()
            print(step.owner.qualified_name, step.location)

    answer = order.lookup("total_weight")
    if answer.status is Status.ABSENT:
        print("no such name")
    elif answer.status is Status.UNKNOWN:
        print("cannot tell:", *answer.gaps)
```

`None` only means "not found". `lookup` tells whether that can be trusted:

- `ABSENT`: there is no such name, using it is an error;
- `UNKNOWN`: something that could define the name was not understood, and `gaps` say what.

When `UNKNOWN` happens is described in the [main README](../README.en.md#three-answers-instead-of-two).

## Objects of the package

```text
Project → Snapshot → View → Model → Field, Method, Attribute
                       │      │       └ definitions → MemberDefinition → owner (Definition), extent, content
                       │      └ decision → Decision → grants, group_rules, restrictions (AccessRecord)
                       └ groups → Group → access (AccessRecord), implied, fields
```

| Object | What it is | Main members |
|---|---|---|
| `Project` | where the sources are | `snapshot()`, `refresh()`, `fingerprint(module)`, `version` |
| `Snapshot` | all modules at one moment | `view(module)`, `view_all()`, `modules`, `module_of(path)`, `definition_of(name)`, `problems`, `has_changed_files()` |
| `View` | what one module sees | `model(name)`, `lookup(name)`, `models`, `modules`, `gaps`, `fingerprint()`, `group(name)`, `groups`, `access_records` |
| `Module` | a module | `name`, `path`, `depends`, `auto_install`, `definitions`, `unavailability`, `records`, `group_uses()` |
| `Model` | a model as the view sees it | `field(name)`, `method(name)`, `member(name)`, `lookup(name)`, `lookup_field(name)`, `lookup_method(name)`, `fields`, `methods`, `linearization`, `declared_by`, `kind`, `inherits`, `gaps`, `access`, `decision(operation, groups)` |
| `Field` | a field after all definitions are merged | `kind`, `comodel`, `argument(name)`, `arguments`, `definitions`, `delegation`, `related_field`, `visibility`, `is_visible_to(groups)`, `groups_in_views()` |
| `Method` | a method with all its overrides | `signature`, `binding`, `definitions` |
| `Attribute` | an attribute that is neither a field nor a method | `name`, `definitions` |
| `Definition` | one `class` in a file | `qualified_name`, `module`, `model`, `inherit`, `members`, `location`, `extent` |
| `MemberDefinition` | one definition of a field or a method | `owner`, `location`, `extent`, `content`, `is_implicit`, `is_computed` |
| `Group` | a group of users | `xmlid`, `full_name`, `implied`, `all_implied`, `all_implied_by`, `access`, `fields`, `uses()`, `switches()` |
| `AccessRecord` | a grant, a rule or a restriction | `role`, `model`, `groups`, `operations`, `domain`, `filter`, `is_active`, `definitions` |
| `Decision` | what a user with these groups may do | `allowed`, `filter`, `grants`, `group_rules`, `restrictions`, `granted_to()`, `needs()`, `denial`, `gaps` |
| `RecordDefinition` | one record in a file of data | `model`, `xmlid`, `fields`, `extent` |
| `Signature` | parameters of a method | `parameters` (`name`, `kind`, `default`, `annotation`), `returns` |

`location` is the place of the name; `extent` is the whole definition with its decorators: `path`, `start_line`,
`end_line` and `text()`. The package is typed and every member has a docstring, so an editor shows the rest.

## Ready examples

### Print the code of a field or a method

```python
from om_struct import Model


def code(model: Model, name: str) -> str:
    """Every definition of a member, the one that wins first."""
    member = model.member(name)
    extents = [step.extent for step in member.definitions] if member is not None else []
    # `None` stands for members that Odoo adds itself, such as `create_uid`.
    return "\n\n".join(f"# {extent}\n{extent.text()}" for extent in extents if extent)
```

The text keeps its indentation, so it can be found in the file again. `textwrap.dedent` mostly removes it, but not when
a string in the code has lines without indentation. `text()` reads the file when it is called.

### Find a forgotten `depends`

A view sees only `depends`. `view_all()` sees everything, so it knows which module is missing there:

```python
from om_struct import View


def missing_depends(view: View, name: str) -> list[str]:
    """Modules that declare a model which the view does not have or only extends."""
    model = view.model(name)
    if model is not None and model.declared_by:
        return []
    everywhere = view.snapshot.view_all().model(name)
    return [module.name for module in everywhere.declared_by] if everywhere is not None else []
```

A model that visible modules only extend is found as well, but its `declared_by` is empty.

### Check a path such as `partner_id.country_id.code`

```python
from om_struct import Model, ModelKind, Status, View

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
    if model.lookup_field(name).status is not Status.ABSENT:
        return None
    if model.lookup(name).status is Status.FOUND:
        return f"{name} of {model.name} is not a field"
    # A mixin may count on the fields of the models that inherit it.
    is_mixin = model.kind is ModelKind.ABSTRACT
    return None if is_mixin else f"{model.name} has no field {name}"
```

A whole trial plugin of mypy is in [tests/mypy_plugin.py](tests/mypy_plugin.py).

### Tell what a group may do

For `explain(order, "write", ["sales_team.group_sale_salesman"])` these are the grant, the rules and the restrictions
with their domains and lines in files, and for `"unlink"` the name of the group that may delete:

```python
from om_struct import Model


def explain(model: Model, operation: str, groups: list[str]) -> str:
    """The records that open the operation, or the groups that have it."""
    decision = model.decision(operation, groups)
    if decision.allowed is False:
        openers = ", ".join(group.xmlid for group in decision.granted_to()) or "nobody"
        return f"{operation} on {model.name} is granted to {openers}"
    records = [*decision.grants, *decision.group_rules, *decision.restrictions]
    return "\n".join(
        f"{record.role.value} {record.xmlid} {record.domain} {record.definitions[0].location}"
        for record in records
    )
```

An operation is `"read"`, `"write"`, `"create"` or `"unlink"`. Groups are named by external ids; those that they imply
are added. `field.is_visible_to([…])` tells whether a group sees a field.

- **`allowed` is about the model, `filter` about records.** `filter.kind` is `"all"` when everything is visible and
  `"nothing"` when no record passes. Otherwise these are domains joined by `"and"`, `"or"` and `"parent"` (a step to the
  parent of `_inherits`). The domain is in `filter.record.domain` as text.
- **`base.group_user` is not added by itself.** Every user of Odoo has it, `base.group_portal` or `base.group_public`.
  If your group does not imply it, name both.
- **`gaps` name the places where code has a say:** an override of `_check_access`, a computed domain, an installation
  hook.

## Before you report a mistake

**Look at `snapshot.problems` first.** Broken files, manifests that cannot be read and directories without modules are
listed there and are not errors. If the list of addons names a module itself and not the directory that holds it, that
is there too. If a directory does not exist at all, `Project` raises `UnreadableDirectoryError` at once.

**Do not trust `ABSENT` in a mixin.** An abstract model may use fields that only the models inheriting it have. The
library answers for the model that you ask, so skip those with `ModelKind.ABSTRACT` or ask their heirs. The same goes
for files under `tests/`: Odoo does not load the models that they declare, and the library does not either.

**A value may be `Computed`.** `field.argument("selection")` is a list when the source tells it, also through a constant
from another file when that file sets it once. What needs running code is a `Computed` with the text of the expression,
and it may stand inside a list too: `[("draft", Computed)]`.

**A step of a method may have no `content`.** `method.definitions` has everything that stands under the name. An
assignment such as `_compute_name = other_function` is neither a field nor a method, so its `content` is `None`.

**A signature is shown as it is written.** A decorator may change what callers really pass.

## Errors

All errors inherit `OmStructError`.

| Error | When |
|---|---|
| `NotOdooError` | the first path does not hold the package `odoo` |
| `UnsupportedVersionError` | the version is not 17.0, 18.0, 19.0 or 20.0. For an intermediate one, such as `saas~18.3`, name the rules yourself: `Project(odoo, addons, version="18.0")` |
| `UnreadableDirectoryError` | a directory of modules cannot be listed |
| `UnknownModuleError` | `view` got a name that no directory has |
| `UnreadableManifestError` | the manifest of the module that `view` got cannot be read |
| `ChangedFileError` | the file was changed after the snapshot: take a new one |
| `UnreadableFileError` | the file cannot be read any more |
| `UnknownGroupError` | `decision` or `is_visible_to` got a group that the view does not have |
| `ExclusiveGroupsError` | the named groups exclude each other, for example `base.group_user` and `base.group_portal` |

## For tools that run often

- `project.fingerprint(module)` looks only at names, sizes and times of files. If it did not change since the last run,
  nothing has to be read.
- If it did, compare `view.fingerprint()`: it changes only when the structure does, not with comments or bodies of
  methods.
- Access rights have a pair of their own: `project.data_fingerprint(module)` looks at files of data,
  `view.access_fingerprint()` at groups, access records and groups of fields. Keep them together with the first two:
  fields and methods themselves come from Python.
- Access rights are read when they are first asked about and match the files at that moment. Their problems are in
  `snapshot.data_problems()`.
- Fingerprints change with the version of the package, because its answers may.
- In a long process call `project.refresh()` and take a new snapshot; unchanged files are not parsed again, and after a
  change of contents only the files that it reaches run again.
- No fingerprint of files notices a file that changed without a new size or time, and `project.fingerprint` does not
  look at modules that are imported but missing in `depends`.
- A process that forks should do so before it starts threads that use a project.
