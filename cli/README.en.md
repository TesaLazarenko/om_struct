# om-struct

[Українська](README.md) | **English**

A program for the terminal that tells what Odoo models consist of: which fields and methods a model has, who added or
overrides them, in which order `super()` works, who has access to the model and its records, and where it is written. It
reads the sources alone, so Odoo, a database and Python are not needed. Odoo 17.0, 18.0, 19.0 and 20.0 are supported.

It suits both people and AI agents that write modules. The command `check` finds names of fields, methods, models and
groups in a module that this version of Odoo does not have, and mistakes in files of access rights.

When it helps:

- **You override a method** and want to know who else changes it, in which order and with which arguments.
- **You write `depends`, `related` or a domain** and are not sure that the field exists and that your module sees it.
- **You set up access rights** or look for the origin of an `AccessError`: what a group may do and by which record.
- **You move a module to a new version of Odoo** and look for names that are gone or have changed.
- **An AI agent writes the code**, and you do not want it to guess the names of fields.

A text search does not answer that: it does not know what your module depends on, which classes make up a model and in
which order they are called.

The [library](../README.en.md) gives the same answers to your own code in Python or Rust.

- [Installation](#installation)
- [Where Odoo and the modules are](#where-odoo-and-the-modules-are)
- [Commands](#commands)
- [Groups and access rights](#groups-and-access-rights)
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
| `threads` | optional: how many threads may work at once, from 1. Without this key there are half as many as processors, but at least one |

Check that both Odoo and your module are found; the answer has its dependencies and models:

```bash
om-struct module my_module
```

Relative paths start from this file, `~` is the home directory. The program looks for the file in the current directory
and above.

The same can be given in a command: `--odoo DIR`, `--addons DIR` and `--threads 4`. The option acts instead of the entry
in the file, so for several directories repeat `--addons` for each of them.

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
| `om-struct access sale.order` | who may read, write, create and delete records of the model, and which ones |
| `om-struct access sale.order --group GROUP` | what a user with this group may do; for several groups repeat `--group` |
| `om-struct access sale.order margin` | who sees the field |
| `om-struct access --from sale_stock` | all access rights that the module writes |
| `om-struct group` | all groups, one per line |
| `om-struct group base.group_user` | what the group implies, grants and shows, who implies it |
| `om-struct module sale_stock` | what the module depends on, which models and groups it adds or extends |
| `om-struct field --from sale_stock` | all fields that the module writes, in every model |
| `om-struct find warehouse` | models, fields, methods and groups with this text in the name |
| `om-struct check my_module` | names that do not exist, overrides that do not fit and mistakes in access rights |
| `om-struct check` | the same for all your modules under the current directory, for example in CI |

| Option | What it does |
|---|---|
| `-m MODULE` | the name of a module or the path of its directory; answers as this module sees the model: only the module and its dependencies. Without it that is the module of the current directory, or all modules when the directory is not in one |
| `--from MODULE` | only what is written in this module |
| `--group GROUP` | in `access`: the external id of a group that the user has; may be repeated |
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

## Groups and access rights

```bash
om-struct access crm.lead -m crm
```

The answer lists everything that decides the access to a model: grants, rules of groups, restrictions for everyone and
fields that only some groups see. Every line has the external id and the place in the file. The `model_id` for your CSV
is there too, ready to copy.

With `--group` you get the conclusion: what a user may do who has exactly these groups and all that they imply.

```bash
om-struct access crm.lead --group sales_team.group_sale_salesman -m crm
```

```text
crm.lead  access of sales_team.group_sale_salesman, seen from crm
with the implied base.group_no_one, base.group_user

read write create  yes, only some records
  grants, one is enough:
    read write create  sales_team.group_sale_salesman  crm.access_crm_lead  /src/odoo/addons/crm/security/ir.model.access.csv:3-3
  rules of groups, a record needs one of them:
    read write create unlink  sales_team.group_sale_salesman  only ['|',('user_id','=',user.id),('user_id','=',False)]  crm.crm_rule_personal_lead  /src/odoo/addons/crm/security/crm_security.xml:19-24
  restrictions for everyone, a record needs all of them:
    read write create unlink  only [('company_id', 'in', company_ids + [False])]  crm.crm_lead_company_rule  /src/odoo/addons/crm/security/crm_security.xml:26-30

unlink  no, granted to sales_team.group_sale_manager
```

- **`yes, only some records`** means that the model is open, and the domains below say which records are visible.
- **`no, granted to …`** names the groups that open this operation, alone or together with the named ones. When one
  group is not enough, the answer lists models with the groups for each: `a user needs a group for each`.
- Every user of Odoo is in one of the groups `base.group_user`, `base.group_portal` and `base.group_public`. If your
  group implies none of them, the program asks to add the right one with another `--group`.
- **Fields.** Ask about a certain field by its name: `om-struct access sale.order margin --group …`. The answer also
  shows the views where `groups` hides the field from some users: it is absent there, although it can be read.
- **`decided in code too`** and **`not certain`** show places where code has a say as well: an override of
  `_check_access`, a `create` or `write` that raises `AccessError` itself or in a method that it calls, a `_search` that
  finds more for the superuser, a computed domain, an installation hook. Look at these lines yourself. When an
  operation is allowed but code decides about it as well, the conclusion ends with `but code decides too`.
- **`switched by code`** are records that a function turns on or off at run time.

`om-struct group base.group_user` shows a group from the other side: what it implies, who implies it, which grants,
rules and fields it has. Then come the places that name the group: menus, server actions, views, users from files of
data and code. A line of a view has its element beside it, for example `40 button action_lock`, `hides` means that the
group does not see it, and `takes it from` that an heir of the view removes the group from `groups` of the element. They
show what else changes when a user gets the group. The answers describe the modules right after installation, without
changes made in the settings of a database.

## Checking a module

```bash
om-struct check my_module
```

```text
my_module: 2 problems in 30 fields and methods and 4 access records, 1 name to check by hand
addons/my_module/models/sale.py:38  .rounding: uom.uom has no rounding; similar: round
addons/my_module/security/ir.model.access.csv:3  group_id:id: no group sales_team.group_sale_salesmen; similar: sales_team.group_sale_salesman, sales_team.group_sale_manager, sales_team.group_sale_salesman_all_leads
check by hand, the model is not evident and nothing in sight has the name:
addons/my_module/models/zone.py:21  user.groups_id; similar: group_id, group_ids
not checked, the model is not evident but the name exists elsewhere: 2, listed by om-struct check my_module --unchecked
never checked: tests, names of arguments in overrides, views and files of data except names of groups and access rights
```

- **Problems** are names that really do not exist: in arguments of fields, decorators, code of methods, controllers and
  functions, in domains, lists of fields and keys of `create` and `write` that are written right in the call, and in
  `_order`, `_rec_name` and `_inherits`. Overrides that do not take the arguments of the previous method and wrong calls
  of `super()` are here too. If another module adds the name, the answer says which.
- **In files of access rights** `check` finds models without any grant, groups and fields in domains that do not exist,
  wrong `model_id` and operations, a group that is named before it is created, a grant to everyone with visitors of the
  website, a group that implies two groups excluding each other, a file forgotten in `data` of the manifest, a change of
  a group or a rule that another module does not have, and records of models of another version of Odoo. Empty required
  fields, a repeated id, a row of CSV with more or fewer cells than the header, columns `group_id` and `model_id`
  without `:id` and values that Odoo does not take are here too.
- **In domains of access rights** it checks the names (there is no `uid`, write `user.id`), fields of the user,
  operators, the number of conditions after `&`, `|` and `!` and the parts of every condition.
- **Groups that do not exist** are also looked for in menus, actions, views and calls of `has_group` in Python and
  JavaScript: Odoo says nothing about such a mistake, the button or the condition just does not work. The same goes for
  `has_group` in domains of access rights and for a group without its module: `group_user` in the place of
  `base.group_user`.
- **The model of a value** is found from the code itself: `self`, `cls`, `env['res.partner']`, fields, loops, also
  through `enumerate` and `zip`, variables and type annotations of parameters, results and variables:
  `order: SaleOrder`, `-> Self`, `list[SaleOrder]`, `env: Environment`. In `env[name]`, where the model is known only
  when the code runs, it knows what every model has. Objects of other packages and of ordinary classes are recognized by
  the import and the annotation and are not taken for records.
- **To check by hand** are places where the code does not show the model, for example when `user` is a parameter of a
  method, and nothing has such a name. Often these are objects of third-party libraries, but names from an old version
  of Odoo hide here too. They do not change the exit code. A type annotation removes the doubt. In controllers and functions outside of models such places
  are not shown.
- If a dependency is missing or a file could not be parsed, the answer starts with `not fully checked` and the reason. A
  part of the problems is not visible then, so remove the reason first, for example add the directory with the missing
  module to `addons`.

When a method itself asks whether a name exists or a module is installed (`hasattr`, `'x' in self._fields`,
`_get('stock').state`), `check` trusts it.

`check` reads the Python code and the access rights of a module; run its tests as well. In Odoo 17-20 itself it finds
about 100 to 140 problems per version: mostly that is code that relies on a module outside of `depends`, but there are
real mistakes too.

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
  override a field or a method, or write access rights, instead of searching the sources; start with `om-struct help`.
- After every change of Python code or access rights run `om-struct check MODULE`. Look also at the names to check by hand.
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
