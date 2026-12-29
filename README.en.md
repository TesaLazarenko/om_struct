# om_struct

[Українська](README.md) | **English**

The structure of Odoo models from the sources alone: Odoo is not started and no database is needed.

A model in Odoo consists of classes spread over many modules. `om_struct` reads the sources of Odoo and your modules
and tells what comes out of them:

- which fields and methods a model has, as seen from a chosen module;
- which arguments a method takes and which parameters a field is declared with;
- who added them, who overrides them and in which order `super()` works;
- in which file and on which lines that is written.

Inheritance follows the rules of Odoo (`_inherit`, `_inherits`, the order of loading modules). The library suits
linters, mypy plugins, editors, checks in CI and documentation generators.

Odoo 17.0, 18.0, 19.0 and 20.0 are supported. There is a crate for Rust, a package for Python and a program for the
terminal, [`om-struct`](cli/README.en.md).

## Quick start

You need [Rust](https://rustup.rs) (`rustup` downloads the right version itself) and the sources of Odoo.

```bash
git clone https://github.com/TesaLazarenko/om_struct.git
```

```bash
cd om_struct
```

Who defines the method `_prepare_invoice` of `sale.order`, as seen from the module `sale_stock`:

```bash
cargo run --release --example show -- --odoo /src/odoo --module sale_stock sale.order _prepare_invoice
```

```text
      odoo.addons.sale_stock.models.sale_order.SaleOrder (self)  /src/odoo/addons/sale_stock/models/sale_order.py:304
      odoo.addons.sale.models.sale_order.SaleOrder (self)  /src/odoo/addons/sale/models/sale_order.py:1417
```

The first line is the definition that is called. Each next one is reached through `super()`.

| Argument | What to give |
|---|---|
| `--odoo` | the directory that holds the package `odoo`: a clone of the Odoo repository or `site-packages`. The standard modules are added automatically |
| `--addons` | the directory that **holds** your modules, not a module itself. May be repeated |
| `--module` | the module to answer for: itself and everything it depends on |
| `--source` | also print the code of every definition |
| model | for example `sale.order`. Without it the models are listed |
| field or method | without it all classes, fields and methods of the model are printed |

## The program `om-struct`

It answers the same questions in the terminal and checks whether a module uses names that do not exist. It is one file
for Linux, handy both for people and for AI agents:

```bash
om-struct check my_module
```

How to install and use it is described in the [guide for the program](cli/README.en.md).

## Python

Python 3.10 or newer is required. [Releases](https://github.com/TesaLazarenko/om_struct/releases) after `v0.3.2` have ready packages
for Linux; you can also build the package from a clone, which needs Rust:

```bash
pip install ./python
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

Next: the [guide for Python](python/README.en.md) describes all objects and has ready examples.

## Rust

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

## What you work with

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

## What the library does not do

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

The package is rebuilt by itself after a change of the Rust code. The tests run in parallel; `-n 0` runs them one by one,
for debugging for example. The comparison with the `structure` command of Odoo is skipped until
`OM_STRUCT_ODOO_SOURCES` names a directory with clones of Odoo.

After a change of the rules by which the library reads code, and before a release, run the
[comparison with the real Odoo](tests/oracle/README.en.md).

### A new release

1. Raise `version` in `Cargo.toml` and commit it together with `Cargo.lock`.
2. Make a tag with the same version, for example `v0.3.3`, and push it.

GitHub Actions checks the code, builds the Python packages and the program `om-struct` for Linux, runs the tests on
them and adds them to a new release. If anything fails, there is no release. To try the build without a release, open
the tab Actions: Release → Run workflow.

## License

[Apache-2.0](LICENSE). Licenses of third-party crates that are part of a ready package are gathered in
[LICENSE-THIRD-PARTY](python/LICENSE-THIRD-PARTY), and of those that are part of the program in
[a file of the same kind](cli/LICENSE-THIRD-PARTY) beside it.
