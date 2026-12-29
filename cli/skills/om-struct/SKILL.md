---
name: om-struct
description: Answers what Odoo models consist of and checks modules with the command line program om-struct. Use when writing, changing, reviewing or porting Odoo 17-20 modules - to find which fields and methods a model has, who defines or overrides them, the order of super(), signatures, file and lines, what a module depends on - and after every change of a module, to find names that do not exist. Use it before searching the Odoo sources with grep.
---

# om-struct

`om-struct` reads the sources of Odoo and of the modules and tells what each model really consists of after all
`_inherit`. It runs no Odoo, needs no database and changes nothing.

## Before the first question

Run `om-struct help`: it is the full and current instruction.

- **No such command.** Tell the user and give them the link to the installation:
  https://github.com/TesaLazarenko/om_struct/blob/main/cli/README.en.md. Do not install it without their consent. Until
  then search the sources as usual.
- **It cannot find Odoo.** It needs `om-struct.toml` in the root of the project. Look for the directories, or ask the user,
  and create the file:

  ```toml
  odoo = "../odoo"      # has odoo/release.py
  addons = ["addons"]   # directories that hold modules, not the modules themselves
  ```

  For a single question `--odoo DIR` and `--addons DIR` do the same.

## Which command

| Question | Command |
|---|---|
| What is this field, who changes it? | `om-struct field sale.order partner_id` |
| Where does this path lead? | `om-struct field sale.order partner_id.country_id.code` |
| What do I override, what does `super()` call, with which arguments? | `om-struct method sale.order _action_confirm` |
| The same with the code | add `--code`; only of one module: `--from sale_stock` |
| All fields or methods of a model | `om-struct field sale.order`, `om-struct method sale.order` |
| Which classes make the model? | `om-struct model sale.order` |
| What does a module depend on and add? | `om-struct module sale_stock` |
| I know only a part of the name | `om-struct find warehouse` |
| Is my module right? | `om-struct check my_module` |

Add `-m MODULE` with the module you are writing: the answer then has only what its `depends` really give. In the directory
of a module that is the default.

## How to work

1. Before you use or override a field or a method, ask about it. Do not rely on memory: names and signatures differ
   between versions of Odoo.
2. If the answer says `put it into depends`, the name exists but the module does not see it. Add the dependency only if the
   task allows it, otherwise find another way.
3. After every change run `om-struct check my_module` and read all of the report:
   - **problems** are names that do not exist and overrides that do not fit: correct them;
   - **check by hand** are names that nothing in sight has, but the model is not evident: look at each one, names from an old
     version of Odoo hide here;
   - **not fully checked** means that a part was not read: remove the reason first.
4. If your terminal cuts a long answer, narrow it with `--from` or `grep`. The program itself never cuts.

## What it does not tell

`0 problems` does not mean that the module works. The program does not read XML, JavaScript, access rights, data files and
tests, does not check types and does not know which modules a database has. Check these in other ways, and run the tests of
the module.
