# Architecture of `om_struct`

[Українська](architecture.md) | **English**

This document is for those who want to understand **what** the library does with the sources of Odoo and **why**, or who
are going to change its code. To just use it, the [README](../README.en.md) and the
[guide for Python](../python/README.en.md) are enough.

- [1. What it is](#1-what-it-is)
- [2. Main decisions](#2-main-decisions)
- [3. How it is checked](#3-how-it-is-checked)
- [4. Layers](#4-layers)
- [5. Rules of Odoo](#5-rules-of-odoo)
- [6. "Unknown" and what it affects](#6-unknown-and-what-it-affects)
- [7. Data structures](#7-data-structures)
- [8. API for Rust](#8-api-for-rust)
- [9. Code and dependencies](#9-code-and-dependencies)
- [10. Alternatives considered](#10-alternatives-considered)
- [11. Known limits](#11-known-limits)

## 1. What it is

The name is short for "Odoo module structure". The library gets the sources of Odoo and directories of addons and,
without starting Odoo or having a database, tells what a model consists of from the point of view of a chosen module.

| Question | What the library answers with |
|---|---|
| Which classes a model consists of and in which order | `view.model("sale.order")`, `linearization()` |
| Which fields and methods there are | `fields()`, `methods()`, `field(…)`, `method(…)` |
| Which arguments a method takes | `signature()` |
| Which parameters a field has after everything that overrides it | `argument(…)`, `arguments()`, `comodel()` |
| Where that is written | `location()`: the place of the name; `extent()`: the lines and the text of the whole definition |
| Whether the answer "no" can be trusted | `Lookup` with three answers, `gaps()` |
| Whether anything has to be computed again | `fingerprint(…)` |

**Out of scope:** XML, CSV, JavaScript, groups and access rights, routes, types of data. This is neither an LSP server
nor a linter: the library gives the structure and a list of what it could not read; the rules belong to its consumers.

**What files do not tell:** which modules are installed, fields from the database and Studio (`x_…`), methods replaced
at run time.

## 2. Main decisions

1. **One core in Rust** and a thin PyO3 binding for Python. The core knows nothing about mypy or other consumers.
2. **Three layers:** facts of a file → a snapshot of all modules → the view of a module. The syntax tree is dropped at
   once.
3. **An answer is always given for a set of modules:** a module with all its `depends`, or all available modules
   together for searching.
4. **The list of definitions is shared, while the order of inheritance is computed anew for every view.**
5. **Three answers:** "yes", "no" and "unknown, because…". A consumer reports an error only on "no".
6. **The sources of Odoo are required.** Without them there is neither `BaseModel` nor the module `base` that every
   model inherits, so almost every answer would be "unknown". Classes of the ORM are read from these sources rather than
   built into the library.
7. **No incremental engine like salsa and no cache on disk** until a real consumer shows that they are needed. Threads
   have passed that check: with them loading takes 8.5 % of a cold start of mypy instead of 16 %. To run only the files
   that a change reaches, a record of what every file took from others is enough.
8. **Odoo itself checks the correctness:** its classes are built without a database and compared with our result.

## 3. How it is checked

The test [`tests/oracle.rs`](../tests/oracle.rs) compares the answers with the real classes of Odoo in all views of all
modules. How to run it is described in [tests/oracle](../tests/oracle/README.en.md).

| What is compared | Odoo 17 / 18 / 19 / 20 | OCA 19.0 together with Odoo |
|---|---|---|
| Modules and their order | 609 / 656 / 669 / 668, all equal | 2401, all equal |
| Kind of the model, order of inheritance, fields, origin of a delegated field | 485 / 556 / 588 / 605 thousand comparisons, 0 differences | 1.41 million, 0 differences |
| Kinds of own fields and signatures of methods | 0 differences | 0, except one class whose fields are added by code |
| Final values of 22 parameters of fields | 290 / 320 / 339 / 370 thousand, 0 differences | 755 thousand, 0 differences |
| First and last line and the text of every definition, compared with `ast` of Python | 82 / 93 / 100 / 110 thousand, 0 differences | 212 thousand, 0 differences |
| `compute`, `inverse`, `search`, `related` lead to something that exists | all, except three names that Odoo really does not have | not checked |

What cannot be compared:

- **Signatures behind a decorator without `functools.wraps`:** 6 / 9 / 27 / 25 methods, only their names are checked.
- **Models whose name is computed by code:** 29 / 17 / 17 / 0, almost all of them in tests. The library says "unknown"
  about them.
- **Parameters computed by code:** 315-411 per version, about 1100 in OCA, and 52 more fields of Odoo 20 with arguments
  passed through `**…`.

What has not been checked:

- OCA for 17.0 and 20.0; for 18.0 only the repository `web`. Enterprise has not been checked at all.
- macOS, a cold disk and intermediate versions `saas~…`.

## 4. Layers

```mermaid
flowchart TD
    A["Sources of Odoo + directories of addons"] --> B["Project: manifests, version, order of modules"]
    B --> C["FileFacts: facts of one file"]
    C --> D["Snapshot: all definitions in one global order"]
    D --> E["View: a module with depends, order of inheritance, members"]
    E --> F["Rust crate"]
    E --> G["Python package"]
    F --> H["Program om-struct"]
```

| Layer | What it depends on | Time on Odoo 20 |
|---|---|---|
| `Project` | directories, manifests, the version of Odoo | 4 ms for 668 modules |
| `FileFacts` and `Snapshot` | contents of 5845 files, order, version | 110 ms in 8 threads, 510 ms on one processor |
| `View` | a snapshot and a set of modules | 0.7 ms for `sale`, 6 ms for all modules |

`refresh()` with a new snapshot takes 9 ms after a change in one file and 6 ms when nothing has changed. With all of
Odoo and OCA 19 (2401 modules) a new snapshot after a change takes about 20 ms. A process that has read all of Odoo 20
takes about 75 MB of memory.

Where this speed comes from:

- **Files are read while the loader follows imports.** Threads walk the directories of modules and parse files ahead,
  and the loader takes what is ready or parses itself what they have not reached yet. There are at most 8 of them: more
  only wait for memory. Manifests and the check whether files have changed use all processors.
- **What has not changed is not worked out again.** `refresh()` keeps the same list of modules when it is equal. A new
  snapshot first compares the size and time of all files that the last one read or looked for in vain. If everything is
  in place, both snapshots share their data. If only the contents of files of modules have changed, just these files and
  those that took something from them are parsed and run again (`snapshot/redo.rs`), and the classes of the others stay.
- **When that is not enough, everything is built.** This happens if a file appeared or disappeared, the order of imports
  changed, the change is in a file of Odoo itself or in one that replaces its classes or fields, there is a package whose
  `__init__.py` cannot be parsed, or a file that runs again would see something else than it saw the first time. It also
  happens after a change in a file that was the first to import a folder without `__init__.py`, and in a package whose
  names its own submodule takes with `from … import *`.
- **A project keeps the data of the last snapshot** to start the next one from it, even when no snapshot is left.

Borders between the layers:

- **Facts of a file hold nothing derived from other files or from the version of Odoo.** For example, `_inherit = ['x']`
  without `_name` extends `x` in 17-18 and creates a new model in 19-20. The fact keeps what is written, and `Snapshot`
  decides.
- **Differences between versions are gathered in `rules`.** The rest of the code does not check the version.
- **Types of ruff do not leave `syntax`.** This layer takes a text, not a path.
- **The library does not read bodies of methods.** Only the command `check` of the program `om-struct` parses them,
  because that needs a ready `View`. In the program only `cli/src/check/body/` and `cli/src/check/unloaded.rs` know
  ruff.

## 5. Rules of Odoo

Everything that the core reproduces.

### 5.1. Directories and modules

- `odoo` is the directory that holds the package `odoo/` with `release.py`. Both a clone (`/src/odoo`) and an installed
  package (`/usr/lib/python3/dist-packages`) look like that. The version is taken from `release.py`.
- The order of directories: `<odoo>/odoo/addons`, the directories of the user in their order, `<odoo>/addons` if it
  exists. Of modules with the same name the one in the first directory is taken, the rest go to `problems()`.
- A directory without a single module gives `Problem::NoModules`. Usually it is the path of a module itself or of a
  directory above the right one.
- A module is **unavailable** when it does not exist, its manifest cannot be read, `installable` is false, `version`
  belongs to another series (`18.0.1.0.0` in Odoo 19), it is in a cycle or depends on an unavailable one: Odoo does not
  load such a branch.
- When a **dependency** is unavailable, the view has `UnavailableModule`. When only the module itself is switched off,
  the view is complete and the reason is in `problems()`. Without a readable manifest there is no view: `view()` returns
  an error with the place.
- The order of loading: `(depth, name)`. In 19-20 `test_*` stands right after its last dependency, and an empty
  `depends` means `['base']`. In 17-18 an empty `depends` stays empty, but `base` is in every view.

### 5.2. Which classes exist and in which order

- The order of classes of a module is set by imports from `__init__.py`, depth first, not by names of files. A file that
  nobody imports is not read, so `tests/` and `migrations/` are not in the structure. A directory without `__init__.py`
  is a package too.
- `if TYPE_CHECKING` is skipped. Handlers of `except` count only when some name from the body of `try` is not found.
- Other `if`, `match`, `with` and loops at module level are read with all their branches, the body of a loop once. When
  a name means different classes in different branches or something unclear, it counts as unknown.
- `importlib.import_module` with a computed name and a relative import of a file that does not exist give
  `UnreadableFile`: nobody can tell which classes were there.
- A class inside a function does not get into the registry and is ignored.
- `_inherit = _name` is evaluated: a name set earlier in the body of the same class is substituted, inside a list and a
  key of a dictionary too. A `_name` set by a call or in a loop gives `DynamicModel`.

### 5.3. Building a model

- Bases are gathered in the order of loading, a new extension becomes the first, then the usual C3 order of Python
  applies; `base` is implicitly at the end.
- Plain classes of Python (mixins without a model) are read from addons and the sources of Odoo. Built-in ones, such as
  `object`, are known. A class from a pip package gives `UnresolvedBase`.
- Base classes of the ORM are `BaseModel`, `Model`, `AbstractModel`, `TransientModel` and, in 20.0, `CachedModel`. The
  usual parser finds and reads them; `rules` only tells where the base classes of models and fields are.

### 5.4. Fields that are not in the code of a model

**Service fields.** They are marked with `is_implicit()`, and their place is the class that Odoo added them to.

- `id` and `display_name`: in 19-20 they are written in `BaseModel`, and all models have them. In 17-18 a metaclass adds
  them, and only to models that are not abstract.
- `create_uid`, `create_date`, `write_uid`, `write_date` are added by a metaclass to the class that **declares** a model
  that is not abstract, if `_log_access` is on. `_log_access` is taken from the class itself, otherwise `_auto`: its
  own or, without one, that of Python bases. Values of the parent **model** do not count. A field that is already
  declared is not replaced.
- Service attributes (`env`, `pool`, `_ids`, `_fields` and about ten more) are in every model.

**Members added outside the body of a class.**

- `setattr(IrRule, 'global', …)` and `Class.name = …` at module level are read as an assignment in the class, also when
  the class is imported from another file.
- When the name is computed, the contents of the class cannot be seen statically: `RuntimeMembers`. The signs are: the
  class is passed to a call of a function at module level, a method has `setattr` on its own class, the class has a
  decorator, its body has `locals()`.
- A module that assigns an attribute to a class of the ORM or to the module `odoo.orm.model_classes` changes how models
  are built: `PatchedRegistry`. Functions `_check…` only check, so they do not count. `fields.Serialized = Serialized`
  adds a class of fields, which is known under this name from then on.
- An attribute whose value comes from code (`made = make()`) may be a field as well. `member()` finds it, while
  `field()` and `method()` answer `ComputedMember`. When a parent in `_inherits` has such an attribute, `member()`
  answers so too.

**Names.** Every name in `__slots__` is an attribute of the class. `__name` in the body of a class becomes
`_Class__name`, as in Python; in `setattr` a name stays as it is.

### 5.5. Delegation through `_inherits`

```text
inherits(model):                          # ordered dictionary: parent model -> field
    for base in model.bases from the last to the first:
        result.update(inherits(base) or _inherits of the class)   # the key keeps its place, the value is new
    17-18: for own fields in order: Many2one, not related, delegate=True -> result[comodel] = field
fields(model):
    own = own fields
    if the model is not abstract:
        for parent, through in inherits(model): candidate[name] = (through, parent) for fields(parent)   # the last wins
        add candidates that are not in own
```

Which parent gives a field depends on the view, so `View` computes the delegation. Only the nearest step is kept: the
parent model itself gives the rest of the chain. Fields are delegated, methods are not.

### 5.6. Merging definitions

**A method** is a chain, and the top one is called. A name may change its kind: `_check_company_domain` is a method in
the base and an assignment in models. That is why fields, methods and assignments share one chain.

**A field** gathers arguments of its definitions from the bottom up. When the **final** type of the field is not a
subclass of the type of some definition, this definition and everything gathered before it are dropped. Then these rules
apply:

- **`store`, `readonly`, `copy`** are derived by Odoo when they are not written: a computed field is not stored, not
  copied and is read-only without `inverse`; `related` is the same; `state` is not copied. In 17 `company_dependent` is
  not stored either. In 20 `related` cancels `compute`. The class of the field gives the rest, also a class from addons.
- **`related`** takes its label, help, groups, `comodel_name`, `selection`, `domain` and so on from the field at the end
  of the path unless it has its own; `selection` is always taken. A delegated field is `related` through the linking
  field, but its `readonly`, `copy` and `required` are those of the parent.
- **`selection_add`** puts new choices next to their neighbours by the rule of `merge_sequences`, and `ondelete` of a
  new choice is `set null` by default.
- **`sanitize='email_outgoing'`** unfolds into a set of `sanitize_*` parameters; in 18-19 `group_operator` is the old
  name of `aggregator`.
- **A foreign parameter** (`tracking` of the module `mail`) passes through `related` only one step and only to a model
  that accepts it. Code decides that (`_valid_field_parameter`), so when models have different functions of this kind,
  the value is marked as computed. When the field at the end of the path is not found, such a parameter is not in the
  answer, while those that `related` always takes are marked as computed.
- **A field with `sparse`** (the module `base_sparse_field`) is neither stored nor copied.

### 5.7. Constants in arguments of fields

- `fields.Selection(STATES)` gets the value of `STATES`, from another file too: through `from .const import STATES`,
  `const.STATES`, `import *` and a chain of such imports.
- A constant has a value only when its file sets it **once**, by a statement that always runs, and never changes it in
  place. A second assignment, `+=`, `STATES.append(…)`, `if`, `try` or a loop leave it `Computed`. This rule does not
  see bodies of functions.
- A list with a star, `[('a', 'A'), *MORE]` or `*MORE.items()`, is unfolded when `MORE` is a known list, tuple or
  dictionary of the same file. Otherwise the whole list stays `Computed`: nobody knows how many items it has.
- Constants of other files do not work for `_name` and `_inherit`: they give `DynamicModel`.
- A file with a syntax error gives no constants, and a file with several `import *` takes none from other files.

## 6. "Unknown" and what it affects

"Unknown" is useful only as long as it does not spread over everything. So every reason has its limits:

| `Gap` | When | Which answers "no" become "unknown" |
|---|---|---|
| `UnavailableModule` | a dependency is unavailable | all in this view |
| `UnreadableFile` | a syntax error, not UTF-8, cannot be read, an import that cannot be followed | models named in the text of the file and their heirs; for a broken `__init__.py` also models from files of its package; when there is no text at all, all in the view |
| `DynamicModel` | code computes `_name`, `_inherit` or `_inherits` | only `_name`: a question about a model that is not found; only `_inherit` or `_inherits`: this model and its heirs; `_name` together with `_inherit`: all in the view |
| `UnresolvedBase` | a base class of Python comes from nowhere known | this model and its heirs |
| `RuntimeMembers` | code with a computed name adds to the class | this model and its heirs |
| `ComputedMember` | code gives the value of an attribute | `field()` and `method()` about this name; `member()` when a parent in `_inherits` has the attribute |
| `PatchedRegistry` | a module changes how models are built | all in views that have this module |
| `MissingParent` | `_inherit` or `_inherits` names a model that the view does not have | this model and its heirs |
| `InheritanceConflict` | a cycle or no C3 order | this model and its heirs |
| `AbstractModelField` | a service field of an abstract model that does not have it | only this question |
| `DatabaseName` | a name `x_…` | only this question |

- **Heirs** are models that inherit this one through `_inherit` or `_inherits`, directly or through others: a broken
  file of `res.partner` affects `res.users` too.
- **"Named in the text"** means a string in quotes or the name of a class. By this rule one broken file affects 0.2 % of
  models (the median). A file with the string `'base'` affects all of them, because every model inherits `base`; about
  1 % of files are like that.
- **`MissingParent` is the most common mistake of an author:** a forgotten `depends`. The model is built of what there
  is, so `model()` finds it, but `declared_by()` is empty. A check of `depends` has to look at exactly that.
- **`Found` always stays `Found`.** Whether the chain is complete, `model.gaps()` tells.
- **"No" of an abstract model does not mean an error:** a mixin may count on fields of the models that will inherit it.
- **Where to look for the reason** is told by the text of every `Gap` and `Problem`. Only those that are about a module
  or a file have `module()`, `path()` and `line()`. The rest name a class or a model, and `definition_of()` gives the
  place of a class.
- **All reasons of a view** are in `view.gaps()`; `snapshot.problems()` also shows what does not harm the structure:
  modules with the same name, manifests, cycles.

## 7. Data structures

| Type | What it is | Where |
|---|---|---|
| `FileFacts` | imports, classes and assignments of one file as they are written; shared by all snapshots of a project | `syntax/facts.rs` |
| `MemberTable` | members of one class in the order of writing, found by name; shared by `FileFacts` and `Class` | `member_table.rs` |
| `Class` | one `class` after its imports are resolved: Python bases, model, `_inherit`, `_inherits`, members | `snapshot/class.rs` |
| `Loaded` | classes by module in the order of registration and by full name, broken files, patches, places of all imports | `snapshot/loader.rs` |
| `History` | what every run of a file gave, what it took from others, and the order | `snapshot/history.rs` |
| `Memory` | what a project keeps between snapshots: facts of files and the last `Loaded` | `snapshot/memory.rs` |
| `Registry` | all classes and models of a view; models refer to them by number | `view/mod.rs` |
| `Model` | a model in a certain view: order of classes, bases, parents of `_inherits`, reasons for "unknown" | `view/mod.rs` |

`Class` and `Model` are different things: `sale.order` has dozens of classes, and different ones in different views. A
model has no tables of members: a name is looked up in the classes in order, so a view is built in milliseconds. A model
keeps only what each class adds to its bases: full lists for every step would grow quadratically.

What is the same is kept once: short names and simple methods `def x(self)` within one parsing thread, tables of
members, which `FileFacts` and `Class` share, and the fields that Odoo adds to all models.

The C3 order is worked out in one pass: the next one is a name with nothing left before it, and of several such names
the one that appeared in an earlier list. Parameters of a field are also merged once for all names, and the target of
`related` is looked for only when it is needed.

Values of arguments are `Value`: literals of Python, and everything that needs running code is `Value::Computed` with
the text of the expression. Only constant names (5.7), `+` on strings and lists, and `**{…}` with a constant dictionary
are evaluated.

## 8. API for Rust

An example is in the [README](../README.en.md#the-rust-crate), larger ones are in [examples/](../examples): `show` prints a model,
`dump` prints everything that a module sees, and `changed_signatures` looks for methods whose signature differs from the
first definition.

| Type | Methods |
|---|---|
| `Project` | `open(odoo, addons)`, `open_as(odoo, addons, version)`, `version()`, `snapshot()`, `refresh()`, `fingerprint(module)` |
| `Snapshot` | `version()`, `view(name)`, `view_all()`, `modules()`, `module(name)`, `module_of(path)`, `definition_of("odoo.addons.sale.models.sale_order.SaleOrder")`, `problems()`, `has_changed_files()` |
| `View` | `snapshot()`, `model(name)`, `models()`, `modules()`, `gaps()`, `fingerprint()` |
| `ModuleRef` | `name()`, `path()`, `depends()`, `auto_install()`, `unavailability()`, `definitions()` |
| `DefinitionRef` | `module()` (`None` for classes of Odoo), `model()`, `inherit()`, `inherits()`, `class_name()`, `qualified_name()`, `location()`, `extent()`, `members()`, `member(name)`, `detach()` |
| `ModelRef` | `name()`, `kind()`, `declared_by()`, `linearization()`, `linearization_after(class)`, `inherits()`, `member(name)`, `field(name)`, `method(name)`, `fields()`, `methods()`, `gaps()` |
| `FieldRef` | `name()`, `model()`, `kind()`, `definitions()`, `delegation()`, `argument(name)`, `arguments()`, `comodel()`, `related_field()`, `has_unpack()` |
| `MethodRef` | `name()`, `model()`, `binding()`, `signature()`, `definitions()` |
| `AttributeRef` | `name()`, `model()`, `definitions()` |
| `MemberRef` | variants `Field`, `Method`, `Attribute`; `name()`, `model()`, `definitions()` |
| `MemberDefinitionRef` | `name()`, `owner()`, `location()`, `extent()` (`None` for those added by Odoo), `is_implicit()`, `is_computed()`, `content()` |
| `Extent` | `path()`, `start_line()`, `end_line()`, `text()` |
| `Gap`, `Problem` | variants with data; `kind()`, `module()`, `path()`, `line()`, the text through `Display` |

The names in Python are the same; methods without arguments are mostly properties there. Instead of `Lookup::Found(…)`
the methods `model`, `field`, `method` and `member` return an object or `None`, and the three answers come from
`lookup(name)` about any member, `lookup_field(name)` and `lookup_method(name)`.

**Ownership.** `Snapshot` and `View` are cheap to clone and may be used from several threads; a `View` holds its
snapshot. Types with `Ref` in the name are references into them. `detach()` gives a `Definition` that owns its snapshot,
so a class can be kept for longer. A `Snapshot` and a `View` are equal only to their own clones.

**Lookup.**

- A method is a `def` in the body of a class, while an assigned function (`_str_to_monetary = _str_to_float`) is an
  `Attribute`. `field()` and `method()` ask about the kind, `member()` about the name itself. The error "no such name"
  has to be built on `member()`.
- `method(name)` also finds a method that an assignment above hides.
- `member()` and `field()` find a delegated field; its `kind()` and `definitions()` come from the parent model.
- The last one in `definitions()` is who introduced the member first.
- `linearization_after(class)` is the order of classes right after Odoo has loaded this class: it comes first, and later
  extensions are not seen. Whoever checks a single class needs that, for example mypy.
- "Who defines a model or a member outside `depends`" is the same question to `view_all()`.
- `fields()`, `methods()`, `models()` go in alphabetical order.

**Modules and versions.**

- `modules()` gives only modules whose manifest was read, so `view()` succeeds for each of them.
- `module_of` accepts a relative path and a symbolic link. A file under `tests/` belongs to its module too, although its
  classes are not in the structure.
- `open_as` reads the sources by the rules of the named version. It is needed when `release.py` names an intermediate
  version (`saas~18.3`); `open` gives `Error::UnsupportedVersion` on such sources.

**Places and text.**

- `location()` is the place of the **name**, `extent()` is the **whole lines** of the definition: from the first
  decorator to the last statement. Comments above the definition are not included. A member that got its value outside
  the body of the class has the lines of that assignment.
- The library does not keep texts of files in memory: `text()` reads the file when it is asked. When the size or the
  time of the file is not what the snapshot saw, the answer is `Error::ChangedFile` rather than wrong lines.

**Repeated runs.**

- `Project::fingerprint` looks only at names, sizes and times of files; `View::fingerprint` changes only when the
  structure does. The version of the package is part of both.
- Therefore a change in the code that makes the library answer differently for the same sources has to raise the version
  in `Cargo.toml`: otherwise a consumer that has stored a fingerprint keeps its old answers.
- `has_changed_files()` compares the size and the time of files that the snapshot read or looked for in vain. It is much
  cheaper than a new snapshot; it does not see manifests, `refresh()` is for them.

## 9. Code and dependencies

```text
Cargo.toml         # the core package and [workspace]
src/
  text.rs          # places in a text, table of lines
  value.rs, signature.rs, member.rs, lookup.rs, gap.rs, problem.rs, error.rs   # public data
  member_table.rs  # all members of one class with a search by name
  file_cache.rs    # what was read from files, until they change
  threads.rs       # the same work in several threads
  python_files.rs  # walks directories with files of Python
  digest.rs        # folds parts into a fingerprint
  c3.rs            # the C3 order
  syntax/          # the only place in the library that knows ruff: text -> FileFacts, manifest, values
  project/         # directories, manifests, version, order of modules, fingerprint of files
  rules.rs         # all differences between Odoo 17-20
  snapshot/        # reading in threads, following imports, updates after changes, definitions, their lines and text
  view/            # building a model, delegation, merging arguments, Gap, fingerprint of the structure
examples/          # show, dump, changed_signatures
tests/
  rules/           # small modules written right in the tests
  oracle/          # dump.py takes the structure from the real Odoo
  oracle.rs        # the comparison, run separately
python/            # the binding: src/ (Rust), python/om_struct/ (the package), tests/
cli/               # the program om-struct: src/ (a file per command, check/ with the rules), tests/
```

| Dependency | What for |
|---|---|
| `ruff_python_parser`, `ruff_python_ast`, `ruff_text_size` | parsing Python and manifests |
| `rustc-hash` | fast dictionaries |
| `hashbrown` | the table of members, which keeps only numbers and no copies of names |
| `memchr` | search for ends of lines |
| `pyo3`, built by `maturin` | the binding, only in `python/` |
| `toml` | the file `om-struct.toml`, only in `cli/` |

What to mind when you change the code:

- **The API of ruff has no guarantees of stability,** so its types do not leave `syntax/`.
- **The version of Python has to be given to ruff explicitly.** The default one marks dozens of files of Odoo 20 as
  unsupported.
- **A file is broken only by `errors()`.** `has_syntax_errors()` counts unsupported syntax too.
- **`default-members` in the root `Cargo.toml` includes `python` and `cli`,** otherwise `cargo clippy` and `cargo test` silently
  skip them.
- **After a change of dependencies** update the licenses of third-party crates: in the directory `python` run
  `cargo about generate --locked --fail -c about.toml about.hbs -o LICENSE-THIRD-PARTY`, and in the directory `cli` the
  same with `-c ../python/about.toml`.
  The build of a release checks that the file is up to date.

## 10. Alternatives considered

| Option | Why not |
|---|---|
| A separate registry for every question, without a snapshot | the least code, but "which module to add to `depends`" needs all modules at once |
| salsa or another incremental engine | running the files that a change reaches again is enough: a new snapshot after a change takes less than 0.01 s, about 0.02 s with all of OCA |
| A cache of facts on disk | would save about 0.1 s but add rules for when it is stale. The API would not change, so it can be added later |
| Importing Odoo and reading ready classes | needs all its Python packages, runs code of modules, and one broken file stops everything. Good for the comparison |

These do not exist because nobody has asked for them yet. They can be added later without breaking the API:

- unsaved buffers of an editor;
- reading only one module with its dependencies;
- an arbitrary set of modules, such as that of a certain database;
- the reverse search "who uses the field";
- merged `_order` and other attributes;
- work without the sources of Odoo from a stored index.

## 11. Known limits

Models of Odoo 17-20 and OCA 19.0 do not have these forms or have only single cases, so there is no code for them.

**Classes**

| Form | What the library answers |
|---|---|
| A class is made in a function or by `type(…)` | the model is "absent" |
| A class in the `else` branch of a loop at module level | the class is "absent" |
| A function that imports files of the module itself | their classes are "absent" |
| A model is declared again without `_inherit` after something has inherited the first declaration | the heir gets the second declaration; in Odoo it stays with the first |

**Members**

| Form | What the library answers |
|---|---|
| A loop over classes that adds to them (`for item in (A, B): item.x = 1`), or a change through a computed name | the member is "absent" |
| A field in one branch of `if` in the body of a class, another value in the other | the last branch counts |
| One field under two names (`a = b = fields.Char()`) | both exist; Odoo keeps the last |
| `del name` in the body of a class | the member "exists" |
| A method sets an attribute on the class by `cls.x: type = …` or `cls.a, cls.b = …` | the member is "absent" |
| A method of a nested class sets an attribute on its own `cls` | the member "exists" in the outer model |
| A property with `@x.setter` | `extent()` covers only the getter (`@property`) |
| A setter of an inherited property, `@Class.x.setter` | a method, not a property |

**Constants**

| Form | What the library answers |
|---|---|
| Another file (`VIEW_TYPES.append(…)`), a function or a second name of the same list changes it | the value without this change. In OCA it is one field, `view_mode` of `ir.actions.act_window.view` |
| `from … import *` overrides a constant of the file or goes past `__all__` | the file's own value of the constant |
| A star with a constant of another file: `[*TYPES, …]` | the whole list is `Computed`. In Odoo it is one field, `l10n_kr_issuance_type` of `account.move` in 20.0 |
| A dictionary with two equal keys unfolded by `*MORE.items()` | both pairs; Python keeps the last value |

**Files**

| Form | What happens |
|---|---|
| A class from a module that is missing in `depends` but imported | it is read, but `Project.fingerprint` does not see changes in it |
| A file is changed without a new size or time | `refresh()`, `Project.fingerprint` and `Extent.text()` do not notice it |
| An expression with tens of thousands of terms | parsing may run out of stack |
