# om-struct

[Українська](README.md) | **English**

A program for the terminal that tells what Odoo models consist of: which fields and methods a model has, who added or
overrides them, in which order `super()` works and where it is written. It reads the sources alone, so Odoo, a database
and Python are not needed. Odoo 17.0, 18.0, 19.0 and 20.0 are supported.

It suits both people and AI agents that write modules. The command `check` finds names of fields, methods and models in
a module that this version of Odoo does not have.

When it helps:

- **You override a method** and want to know who else changes it, in which order and with which arguments.
- **You write `depends`, `related` or a domain** and are not sure that the field exists and that your module sees it.
- **You move a module to a new version of Odoo** and look for names that are gone or have changed.
- **An AI agent writes the code**, and you do not want it to guess the names of fields.

A text search does not answer that: it does not know what your module depends on, which classes make up a model and in
which order they are called.

The [library](../README.en.md) gives the same answers to your own code in Python or Rust.

- [Installation](#installation)
- [Where Odoo and the modules are](#where-odoo-and-the-modules-are)
- [Commands](#commands)
- [Checking a module](#checking-a-module)
- [For AI agents](#for-ai-agents)

## Installation

The program is one file for Linux that works in any distribution.

The command itself takes the file for your processor, Intel/AMD (`x86_64`) or ARM (`aarch64`):

```bash
curl -fL --create-dirs -o ~/.local/bin/om-struct "https://github.com/TesaLazarenko/om_struct/releases/latest/download/om-struct-linux-$(uname -m)" && chmod +x ~/.local/bin/om-struct
```

If the terminal says `command not found`, the directory `~/.local/bin` is not in `PATH` yet: log in again or run
`export PATH="$HOME/.local/bin:$PATH"`.

To update the program, run the same command again; to remove it, delete the file. The checksums are in the release, in
the file `om-struct-SHA256SUMS`.

You can build it yourself with [Rust](https://rustup.rs):

```bash
cargo install --locked --git https://github.com/TesaLazarenko/om_struct.git om_struct_cli
```

## Where Odoo and the modules are

Create a file `om-struct.toml` in the root of your project:

```toml
odoo = "../odoo"
addons = ["addons"]
```

| Key | What to write |
|---|---|
| `odoo` | the directory that has `odoo/release.py`: a clone of the Odoo repository or `site-packages` |
| `addons` | a list of directories that **hold** your modules, not the modules themselves. The modules of Odoo are added without it |

Check that both Odoo and your module are found; the answer has its dependencies and models:

```bash
om-struct module my_module
```

Relative paths start from this file, `~` is the home directory. The program looks for the file in the current directory
and above.

The same can be given in a command: `--odoo DIR` and `--addons DIR`. The option acts instead of the entry in the file,
so for several directories repeat `--addons` for each of them.

## Commands

Name a model to get a list, or a field or a method to get everything about it.

| Command | What it shows |
|---|---|
| `om-struct model sale.order` | the classes of the model in the order of `super()`, with files |
| `om-struct field sale.order` | all fields, one per line |
| `om-struct field sale.order partner_id` | the type, the final parameters and all definitions of a field |
| `om-struct field sale.order partner_id.country_id.code` | the same at the end of a path; names the wrong step |
| `om-struct method sale.order` | all methods, one per line |
| `om-struct method sale.order write` | arguments, decorators and all definitions in the order of `super()` |
| `om-struct module sale_stock` | what the module depends on and which models it adds or extends |
| `om-struct field --from sale_stock` | all fields that the module writes, in every model |
| `om-struct find warehouse` | models, fields and methods with this text in the name |
| `om-struct check my_module` | names that do not exist and overrides that do not fit |
| `om-struct check` | the same for all your modules under the current directory, for example in CI |

| Option | What it does |
|---|---|
| `-m MODULE` | the name of a module or the path of its directory; answers as this module sees the model: only the module and its dependencies. Without it that is the module of the current directory, or all modules when the directory is not in one |
| `--from MODULE` | only what is written in this module |
| `--code` | adds the code of the named fields and methods |
| `--unchecked` | in `check`: shows also the other places that could not be checked |

An example for Odoo 19:

```bash
om-struct method sale.order _action_confirm -m sale_stock
```

```text
sale.order._action_confirm(self), seen from sale_stock
defined in, the first is called first:
  sale_stock  /src/odoo/addons/sale_stock/models/sale_order.py:219-221
  sale  /src/odoo/addons/sale/models/sale_order.py:1237-1241
```

In lists `[sale_stock > sale]` means that `sale_stock` changes what is written in `sale`. An answer is never cut. If the
terminal cuts it, add `--from`, use `grep` or write it to a file.

| Exit code | Meaning |
|---|---|
| 0 | there is an answer, also "there is no such name" |
| 1 | `check` found problems or could not check the module in full |
| 2 | a wrong command or wrong settings, the explanation goes to stderr |

The full help: `om-struct help`.

## Checking a module

```bash
om-struct check my_module
```

```text
my_module: 1 problem in 30 fields and methods, 1 name to check by hand
addons/my_module/models/sale.py:38  .rounding: uom.uom has no rounding; similar: round
check by hand, the model is not evident and nothing in sight has the name:
addons/my_module/models/zone.py:21  user.groups_id; similar: group_id, group_ids
not checked, the model is not evident but the name exists elsewhere: 2, listed by om-struct check my_module --unchecked
never checked: tests, names of arguments in overrides, views and data files
```

- **Problems** are names that really do not exist: in arguments of fields, decorators, code of methods, controllers and
  functions, in domains, lists of fields and keys of `create` and `write` that are written right in the call, and in
  `_order`, `_rec_name` and `_inherits`. Overrides that do not take the arguments of the previous method and wrong calls
  of `super()` are here too. If another module adds the name, the answer says which.
- **To check by hand** are places where the code does not show the model, for example when `user` is a parameter of a
  method, and nothing has such a name. Often these are objects of third-party libraries, but names from an old version of
  Odoo hide here too. They do not change the exit code. In controllers and functions outside of models such places are
  not shown.
- If a dependency is missing or a file could not be parsed, the answer starts with `not fully checked` and the reason. A
  part of the problems is not visible then, so remove the reason first, for example add the directory with the missing
  module to `addons`.

When a method itself asks whether a name exists or a module is installed (`hasattr`, `'x' in self._fields`,
`_get('stock').state`), `check` trusts it.

`check` reads the Python code of a module; run the tests of the module along with it. In Odoo 17-20 itself it finds from
97 to 133 problems per version: mostly that is code that relies on a module outside of `depends`, but there are real
mistakes too.

## For AI agents

There is a ready [skill](skills/om-struct/SKILL.md): it tells the agent that the program exists, when to ask it and how
to read the answers. For Claude Code install it like this:

```bash
curl -fL --create-dirs -o ~/.claude/skills/om-struct/SKILL.md https://raw.githubusercontent.com/TesaLazarenko/om_struct/main/cli/skills/om-struct/SKILL.md
```

To give the skill to the whole team, put the file into `.claude/skills/om-struct/` of your project. For agents without
skills two lines in `AGENTS.md` or `CLAUDE.md` are enough:

```text
- `om-struct` shows what Odoo models consist of, as a module sees them through its depends. Ask it before you use or
  override a field or a method, instead of searching the sources; start with `om-struct help`.
- After every change of Python code run `om-struct check MODULE`. Look also at the names to check by hand.
```

The agent reads the whole instruction from `om-struct help`. In Claude Code add `Bash(om-struct *)` to
`permissions.allow`, so that it does not ask for permission every time.

In small experiments with Claude models on Odoo 20 a weaker model (Haiku) answered exact questions about models twice as
fast with the program, and a stronger one (Sonnet) about as fast as without it. The answers were equally correct.

Another experiment: Haiku, a small module for Odoo 19 with two deliberate mistakes, 40 tasks in Python. Without the
skill the agent did 14 of them in full, with the skill 36. The difference was the largest where it was asked about one
thing: it noticed the second mistake nearby only when it ran the program.

## License

[Apache-2.0](../LICENSE). `om-struct --licenses` prints the licenses of the code that is part of the ready file; they
are also in [LICENSE-THIRD-PARTY](LICENSE-THIRD-PARTY).
