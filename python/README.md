# om_struct

Static structure of Odoo models for Python tools: which fields and methods a model has from the point of view of one
module, with which arguments, who adds or overrides them and where that is written. Odoo is not started and no database
is needed. Odoo 17.0 to 20.0 is supported.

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

`None` only means "not found". `lookup` tells whether that can be trusted: `ABSENT` is an error of the caller, `UNKNOWN`
means that something which could define the name was not understood, and `gaps` say what.

## The code of a definition

A class, a field and a method know the lines that they take and can give their text, for example to print it or to pass
it on. `location` is the place of the name; `extent` is the whole definition with its decorators.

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
a string in the code has lines without indentation. `text()` reads the file when it is called. If the file is not the
one that the snapshot was made from, it raises `ChangedFileError`: take a new snapshot.

## Before you report a mistake

**Look at `snapshot.problems` first.** Broken files, manifests that cannot be read and directories without modules are
listed there and are not errors. A wrong path in the list of addons is one of them.

**Ask all modules who has the name.** A view sees only `depends`. `view_all()` sees everything, so it knows which module
is missing there:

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

**Do not trust `ABSENT` in a mixin.** An abstract model may use fields that only the models inheriting it have. The
library answers for the model that you ask, so skip those with `ModelKind.ABSTRACT` or ask their heirs. The same goes
for files under `tests/`: Odoo does not load the models that they declare, and the library does not either.

**A value may be `Computed`.** `field.argument("selection")` is a list when the source tells it, also through a constant
from another file when that file sets it once. What needs running code is a `Computed` with the text of the expression,
and it may stand inside a list too: `[("draft", Computed)]`.

**A step of a method may have no `content`.** `method.definitions` has everything that stands under the name. An
assignment such as `_compute_name = other_function` is neither a field nor a method, so its `content` is `None`.

## What it does not do

- It does not know types of data; that is the work of a type checker.
- It does not read XML, JavaScript and access rights.
- Fields created in the database (`x_...`) and members added by running code are not seen; the answer about them is
  `UNKNOWN`.
- Classes made inside functions or by `type(...)` and code that patches classes in a loop are not seen.
- A signature is shown as it is written. A decorator may change what callers really pass.

## For tools that run often

`project.fingerprint(module)` looks only at names, sizes and times of files. If it did not change since the last run,
nothing has to be read. If it did, compare `view.fingerprint()`: it changes only when the structure does, not with
comments or bodies of methods. Both change with the version of the package, because its answers may. In a long process
call `project.refresh()` and take a new snapshot; unchanged files are not parsed again.

Neither notices a file that changed without a new size or time, and `project.fingerprint` does not look at modules that
are imported but missing in `depends`. A process that forks should do so before it starts threads that use a project.
