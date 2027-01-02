---
name: om-struct
description: For Python code and access rights of Odoo 17-20. Use BEFORE you write, fix, review or port Python code of a module, however small the change, and again after it - om-struct check MODULE finds every field, method, model and group that does not exist, which grep misses. Use it also INSTEAD of grep and reading files to show, explain or override the code of a method or field of a model - om-struct method MODEL NAME --code -m MODULE prints all its parts in the order of super(), from mixins too, as MODULE sees them through its depends. Also for any question about models - fields, methods, signatures, who overrides them - and about access - which groups, which rules, who sees a field. Typical signs - _inherit, super(), depends, compute, related, AttributeError, Invalid field, an upgrade, ir.model.access.csv, ir.access.csv, ir.rule, res.groups, groups=, AccessError. Do NOT use it, not even check or a look-up of a field, when you change only XML views, JavaScript, CSS or other data files - it does not read them.
---

# om-struct

`om-struct` reads the sources of Odoo and of the modules and tells what each model really consists of after all
`_inherit`. It runs no Odoo, needs no database and changes nothing.

## Before the first question

Run `om-struct help`: it is the full and current instruction.

- **No such command.** Try `~/.local/bin/om-struct`, the usual place, which may be missing from `PATH`. If it is not
  there either, tell the user and give them the link to the installation:
  https://github.com/TesaLazarenko/om_struct/blob/main/cli/README.en.md. Do not install it without their consent. Until
  then search the sources as usual.
- **It cannot find Odoo.** It needs `om-struct.toml` in the root of the project. Look for the directories, or ask the
  user, create the file and say that you did:

  ```toml
  odoo = "../odoo"      # has odoo/release.py
  addons = ["addons"]   # directories that hold modules, not the modules themselves
  ```

  For a single question `--odoo DIR` and `--addons DIR` do the same.

## Which command

| Question | Command |
|---|---|
| Show or explain the code of a method, all parts in the order of `super()` | `om-struct method sale.order _action_confirm --code -m my_module` |
| The code of a field and where its value comes from | `om-struct field sale.order amount_total --code -m my_module`, then the same for the method in its `compute` |
| What is this field, who changes it? | `om-struct field sale.order partner_id` |
| Where does this path lead? | `om-struct field sale.order partner_id.country_id.code` |
| What do I override, what does `super()` call, with which arguments? | `om-struct method sale.order _action_confirm` |
| The code of only one module | add `--from sale_stock` to `--code` |
| All fields or methods of a model | `om-struct field sale.order`, `om-struct method sale.order` |
| Which classes make the model? | `om-struct model sale.order` |
| Who may do what with a model, which records, which fields? | `om-struct access sale.order` |
| What may a user with this group do? Where does this `AccessError` come from? | `om-struct access sale.order --group sales_team.group_sale_salesman` |
| What does a group imply and grant, which menus, views and code name it? | `om-struct group base.group_user` |
| What does a module depend on and add? | `om-struct module sale_stock` |
| I know only a part of the name | `om-struct find warehouse` |
| Does my module use names that do not exist? Are its access rights right? | `om-struct check my_module` |

Always add `-m MODULE` with the module you are writing or asking about: the answer then has only what its `depends`
really give. Without it, outside of the directory of a module, the answer has the code of all modules of Odoo, also of
those that yours does not depend on.

## How to work

1. Before you use or override a field or a method, ask about it. Do not rely on memory: names and signatures differ
   between versions of Odoo.
2. If the answer says `put it into depends`, the name exists but the module does not see it. Add the dependency only if
   the task allows it, otherwise find another way.
3. A new model needs a grant, or only the superuser can use it. First ask `om-struct access` about a similar model to
   see which groups fit; the answer also has the `model_id` for the file. The file is `security/ir.model.access.csv`, in
   Odoo 20 `security/ir.access.csv`, and `data` of the manifest names it after the file that creates its groups. The
   headers:

   ```text
   id,name,model_id:id,group_id:id,perm_read,perm_write,perm_create,perm_unlink
   id,name,model_id,group_id/id,operation,domain
   ```

   The second is of Odoo 20: `operation` has letters of `crud`, `u` is write, and a line without a group is a
   restriction for everyone, not a grant.
4. After every change of Python code or access rights run `om-struct check my_module` and read all of the report:
   - **problems** are names that do not exist and overrides that do not fit: open the line, make sure, then correct it;
   - **check by hand** are names that nothing in sight has, but the model is not evident: look at each one, names from
     an old version of Odoo hide here; a type annotation (`order: SaleOrder`) makes the model evident;
   - **not fully checked** means that a part was not read: remove the reason first.
5. If your terminal cuts a long answer, narrow it with `--from` or `grep`. The program itself never cuts.

## What it does not tell

`0 problems` does not mean that the module works. In views, menus, actions and JavaScript the program reads only names
of groups. It does not read tests, does not check types and does not know which modules a database has. Check these in
other ways, and run the tests of the module.
