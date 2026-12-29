# om_struct

[Українська](README.md) | **English**

Shows what an Odoo model really consists of: which fields and methods it has, who added or overrides them, in which
order `super()` works and in which file it is written. It reads the sources alone: Odoo is not started and no database
is needed.

**Why.** A model in Odoo is spread over many modules: dozens of them extend `sale.order`. A text search finds all
matches, but does not tell which of them your module sees, what is called first and whether a field exists in this
version of Odoo. `om_struct` answers that by the rules of Odoo itself (`_inherit`, `_inherits`, `depends`, the order of
loading modules).

Odoo 17.0, 18.0, 19.0 and 20.0 are supported.

## What to choose

The project has three parts. They give the same answers, only the way of asking differs:

| Part | For whom | How to get it | Guide |
|---|---|---|---|
| **The program `om-struct`** | a developer in the terminal, an AI agent, a check in CI | one ready file for Linux | [cli/README.en.md](cli/README.en.md) |
| **The Python package `om_struct`** | your own script, linter or plugin in Python | a ready package for Linux, Python 3.10+ | [python/README.en.md](python/README.en.md) |
| **The Rust crate `om_struct`** | a tool in Rust | a dependency on this repository | [the section below](#the-rust-crate) |

If you are not sure, start with the program: it needs no programming.

## The program `om-struct`

One command in the terminal instead of a search through the sources. It needs no Python, Rust or installed Odoo, only
the sources of Odoo.

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/latest/download/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

**Who defines a method and what is called first**, as seen from the module `sale_stock`:

```bash
om-struct method sale.order _action_confirm -m sale_stock
```

```text
sale.order._action_confirm(self), seen from sale_stock
defined in, the first is called first:
  sale_stock  /src/odoo/addons/sale_stock/models/sale_order.py:219-221
  sale  /src/odoo/addons/sale/models/sale_order.py:1237-1241
```

**Whether a module uses names that do not exist.** Handy after writing code and when moving to a new version of Odoo:

```bash
om-struct check my_module
```

```text
my_module: 1 problem in 1 fields and methods
addons/my_module/models/sale.py:8  .product_uom: sale.order.line has no product_uom; similar: product_id, product_uom_id, product_type, product_uom_qty, product_uom_readonly
```

**For AI agents** there is a ready [skill](cli/README.en.md#for-ai-agents): the agent asks the program before it writes
code and checks the module after a change instead of guessing the names of fields.

Where the program looks for Odoo and your modules, all commands and settings are in the [guide for the
program](cli/README.en.md).

## The Python package

Python 3.10 or newer is required. The command takes the ready package for your processor, Intel/AMD or ARM:

```bash
pip install "https://github.com/TesaLazarenko/om_struct/releases/download/v0.4.0/om_struct-0.4.0-cp310-abi3-manylinux_2_17_$(uname -m).whl"
```

```python
from om_struct import Project

project = Project("/src/odoo", ["/src/my_addons"])
view = project.snapshot().view("sale_stock")
order = view.model("sale.order")

field = order.field("partner_id")
print(field.kind, field.comodel)  # many2one res.partner
print(field.argument("string"))  # Customer

for step in order.method("_prepare_invoice").definitions:
    print(step.owner.qualified_name, step.extent)  # the class, the file and the lines
```

All objects, ready examples and building for other systems are in the [guide for Python](python/README.en.md).

## The Rust crate

The crate is not published on crates.io, so the dependency points to the repository:

```toml
[dependencies]
om_struct = { git = "https://github.com/TesaLazarenko/om_struct.git" }
```

```rust,no_run
use om_struct::{Lookup, Project};

fn main() -> Result<(), om_struct::Error> {
    let snapshot = Project::open("/src/odoo", ["/src/my_addons"])?.snapshot();
    let view = snapshot.view("sale_stock")?;

    if let Lookup::Found(order) = view.model("sale.order") {
        match order.method("_prepare_invoice") {
            Lookup::Found(method) => {
                println!("{}", method.signature());
                for step in method.definitions() {
                    println!("{} {}", step.owner().qualified_name(), step.location());
                }
            }
            Lookup::Absent => println!("no such method"),
            Lookup::Unknown(gaps) => println!("cannot tell: {gaps:?}"),
        }
    }
    Ok(())
}
```

`cargo doc --open` shows the description of all types. Larger examples are in [examples/](examples).

## How the library is arranged

This is about both Python and Rust.

```mermaid
flowchart LR
    P["Project<br/>where the sources are"] --> S["Snapshot<br/>all modules at this moment"]
    S --> V["View<br/>what one module sees"]
    V --> M["Model"]
    M --> F["Field"]
    M --> D["Method"]
```

The same `sale.order` differs from module to module, so a model is always asked for through the `View` of a certain
module. `view_all()` shows all available modules together.

## Three answers instead of two

To the question "is there such a field, method or model" the library gives one of three answers:

| Rust | Python | Meaning | What to do |
|---|---|---|---|
| `Lookup::Found` | `Status.FOUND` | it exists | use it |
| `Lookup::Absent` | `Status.ABSENT` | it does not exist | an error may be reported |
| `Lookup::Unknown` | `Status.UNKNOWN` | nobody can tell, the reasons are attached | stay silent or show the reason |

The answer is "unknown" when a module from `depends` is missing, a file has a syntax error, code computes the name of a
model, or the field may have been created in the database (`x_…`).

## What `om_struct` does not do

- It does not infer types of data: that is the work of mypy and similar tools.
- It does not read XML, JavaScript and access rights.
- It does not know which modules a database has installed: the view of a module is the module and its dependencies.
- It does not see classes made inside functions or by `type(…)`.
- It shows a signature as it is written; a decorator may change it.

Rare forms of code that are read inexactly are listed in the
[architecture](docs/architecture.en.md#11-known-limits).

## Why you can trust it

The tests build the classes of the **real** Odoo 17-20 and compare them with the answers of the library: the order of
classes, fields, signatures of methods, parameters of fields and lines in files. The same was done with all modules of
OCA for 19.0. There are no differences apart from a few named exceptions; the numbers are in the
[architecture](docs/architecture.en.md#3-how-it-is-checked).

The comparison with the real Odoo and the tests of the Python package run on Linux. On macOS nothing is
checked, Windows is not supported.

## Documentation

| Document | What it covers |
|---|---|
| [Guide for Python](python/README.en.md) | objects of the package, examples, common mistakes |
| [The program `om-struct`](cli/README.en.md) | installation, commands, checking a module, AI agents |
| [Architecture](docs/architecture.en.md) | the rules of Odoo that the library follows, the API for Rust, known limits |
| [Comparison with the real Odoo](tests/oracle/README.en.md) | how to run the comparison yourself |

## Development

After every change, about a second of tests:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

After a change of the Python package or of what it returns (needs [uv](https://docs.astral.sh/uv/)):

```bash
cd python && uv run pytest
```

The package is rebuilt by itself after a change of the Rust code. The tests run in parallel; `-n 0` runs them one by
one, for debugging for example. The comparison with the `structure` command of Odoo is skipped until
`OM_STRUCT_ODOO_SOURCES` names a directory with clones of Odoo.

After a change of the rules by which the library reads code, and before a release, run the
[comparison with the real Odoo](tests/oracle/README.en.md).

### A new release

1. Raise `version` in `Cargo.toml`, write the same version into the commands `pip install` of `README` and `python/README`
   in both languages (a test reminds of it) and commit the change together with `Cargo.lock`.
2. Make a tag with the same version, for example `v0.3.3`, and push it.

GitHub Actions checks the code, builds the Python packages and the program `om-struct` for Linux, runs the tests on them
and adds them to a new release with the explanation from `.github/release-notes.md` which file is for whom. If anything
fails, there is no release. To try the build without a release, open the tab Actions: Release → Run workflow.

## License

[Apache-2.0](LICENSE). Licenses of third-party crates that are part of a ready package are gathered in
[LICENSE-THIRD-PARTY](python/LICENSE-THIRD-PARTY), and of those that are part of the program in
[a file of the same kind](cli/LICENSE-THIRD-PARTY) beside it.
