# Comparison with the real Odoo

[Українська](README.md) | **English**

`dump.py` imports the real Odoo, builds the classes of models without a database and writes the result to files.
`tests/oracle.rs` compares the answers of the library with them. `cli/tests/odoo.rs` checks the program `om-struct` over
the same sources: whether its lists are complete and whether `check` finds no more problems in Odoo itself. The files
are not kept in the repository: they are in `target/oracle/`. What is compared and with which result is described in the
[architecture](../../docs/architecture.en.md#3-how-it-is-checked).

## How to run it

You need Linux, [uv](https://docs.astral.sh/uv/) and a directory with clones of Odoo of four versions: `17.0`, `18.0`,
`19.0` and `20.0`. The commands are run from the root of the repository.

```bash
sh tests/oracle/run.sh /path/to/sources
```

The script creates environments of Python (one for 17-18, another for 19-20), runs `dump.py` for every version and then
the tests. The first run is longer because it installs packages. After that what `dump.py` wrote is kept until the
sources of Odoo, the packages of the environment or `dump.py` itself change: such a run takes seconds, and one that
writes the files anew about a minute.

The tests are built with the profile `quick` of the root `Cargo.toml`: optimised, but rebuilt in seconds after a change
of the code. Only the tests, when the files are already there:

```bash
OM_STRUCT_ODOO_SOURCES=/path/to/sources cargo test --profile quick --workspace --test oracle --test odoo odoo_ -- --ignored
```

A comparison also fails when noticeably less was compared than usual, or noticeably more was skipped: the limits are at
the beginning of `tests/oracle.rs`. So a change that makes the library skip a part of the models cannot pass.

### OCA

First download the repositories of OCA for 19.0. The script puts them into `.sources/oca/19.0`, about 1.2 GB:

```bash
sh tests/oracle/clone_oca.sh
```

Then run the comparison:

```bash
sh tests/oracle/oca.sh /path/to/sources .sources/oca/19.0
```

## Access rights

`access.sh` compares access rights with a database of the real Odoo. It needs Docker with the images `odoo` of the
version and `postgres:17`.

```bash
sh tests/oracle/access.sh /path/to/sources 19.0
```

The script installs applications into a database, `tests/access.rs` writes what the library says about the same modules,
and `access.py` adds demo data, creates a user for every group and compares:

- groups and access records;
- what `has_access` says about every operation on every model;
- which fields are visible;
- which records `_filtered_access` leaves;
- whether a record may be created together with its parent of `_inherits`.

The first run takes 5-10 minutes. The installed database is kept in `target/oracle/access/<name>/complete.dump`, so the
next runs only compare; to install it anew, delete this file. The script removes its containers itself.

The summary is beside it in `result.txt`: `compared` is how much was compared, `different` are differences, `uncertain`
are differences that the library itself warned about, `skipped` is where an error in the code of Odoo stopped the
comparison. The script fails if there is a `different` line, if noticeably less than usual was compared for the usual
set of applications, or if nothing was compared for another one.

For modules of OCA give a name of the run, a directory that holds **only** the chosen modules and their list with
commas:

```bash
sh tests/oracle/access.sh /path/to/sources 19.0 oca /path/to/modules dms,helpdesk_mgmt
```

## What `dump.py` writes

The files are in `target/oracle/<version>/`, their columns are separated by tabs.

| File | Contents |
|---|---|
| `modules.txt` | modules in the order of loading |
| `failed.txt` | modules that could not be imported; for Odoo itself this file must be empty |
| `classes.tsv` | `C` a class of a model, `F` its field with the kind, `M` its method with the signature, `B` attributes of `BaseModel` |
| `lines.tsv` | for every statement that may declare a class or a member: the file, the line of the name, the first and the last line by `ast` |
| `models.tsv` | a model, views, kind, order of classes, delegated fields; equal results are put into one line |
| `fields.tsv` | final parameters of every field when everything is installed |
| `errors.txt`, `field-errors.txt` | what could not be built without a database |
| `records.tsv` | groups and access records from files of data; written by `records.py`, a separate reader on `expat` and `csv` |

Marks in the files:

- The view `*` is all modules together.
- `?` instead of a signature means that a decorator without `functools.wraps` hides the method.
- `~` after a value means that the class of the field gives it, not an argument.
- `=` without a value means a default that is not `None`, a number or a `bool`.

Options of `dump.py`:

- `--addons DIRECTORY` adds a directory of modules.
- `--stub-missing` puts stubs in place of Python packages that the environment does not have.
- `--preload PACKAGE` imports a real package beforehand, so that a stub does not replace it.

OCA needs all three. The script stops when some part of `odoo` comes from anywhere but the given sources.
