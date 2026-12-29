// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The snapshot after a change of files runs only some of them again, and it must give what a
//! new project gives.

use om_struct::{Lookup, Project, View};

use crate::sources::{Sources, answer, classes, model};

const ORDER: &str = "\nclass Order(models.Model):\n    _name = 'order'\n";

/// The view of `order` in the next snapshot, which equals the one of a new project.
fn next(project: &Project, sources: &Sources) -> View {
    let snapshot = project.snapshot();
    let new = sources.snapshot();
    assert_eq!(
        snapshot.view_all().fingerprint(),
        new.view_all().fingerprint()
    );
    assert_eq!(snapshot.problems().len(), new.problems().len());
    snapshot.view("order").unwrap()
}

/// An argument of a field of `order` as a view shows it.
fn argument(view: &View, field: &str, name: &str) -> String {
    let Lookup::Found(field) = model(view, "order").field(field) else {
        panic!("no field");
    };
    field.argument(name).unwrap().to_string()
}

fn states(view: &View) -> String {
    argument(view, "state", "selection")
}

/// The names of files with classes of `res.partner` in the order of attribute lookup.
fn partner_files(view: &View) -> Vec<String> {
    let partner = model(view, "res.partner");
    let paths = partner
        .linearization()
        .map(|class| crate::sources::file_name(class.location().path()).to_owned());
    paths.collect()
}

#[test]
fn a_change_reaches_the_files_that_import_from_the_changed_one() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file(
            "addons/order/__init__.py",
            "from . import mixin, names, models\n",
        )
        .file("addons/order/mixin.py", "class Mixin:\n    pass\n")
        .file("addons/order/names.py", "STATES = ['draft']\n")
        .file(
            "addons/order/models.py",
            "from odoo import fields, models\nfrom .mixin import Mixin\nfrom .names import STATES\n\
             class Order(models.Model, Mixin):\n    _name = 'order'\n    \
             state = fields.Selection(STATES)\n",
        );
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.file(
        "addons/order/mixin.py",
        "class Mixin:\n    def confirm(self):\n        pass\n",
    );
    let view = next(&project, &sources);
    assert_eq!(answer(model(&view, "order").method("confirm")), "found");
    assert_eq!(states(&view), "['draft']");
    let sources = sources.file("addons/order/names.py", "STATES = ['draft', 'done']\n");
    assert_eq!(states(&next(&project, &sources)), "['draft', 'done']");
}

#[test]
fn a_change_of_what_a_submodule_takes_from_its_running_package() {
    let package = |states: &str| format!("STATES = {states}\nfrom . import models\n");
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", &package("['draft']"))
        .file(
            "addons/order/models.py",
            "from odoo import fields, models\nfrom . import STATES\n\
             class Order(models.Model):\n    _name = 'order'\n    \
             state = fields.Selection(STATES)\n",
        );
    let project = sources.project();
    assert_eq!(
        states(&project.snapshot().view("order").unwrap()),
        "['draft']"
    );
    let sources = sources.file("addons/order/__init__.py", &package("['draft', 'done']"));
    assert_eq!(states(&next(&project, &sources)), "['draft', 'done']");
}

#[test]
fn a_new_order_of_imports_changes_the_order_of_classes() {
    let part =
        "from odoo import models\nclass Order(models.Model):\n    _inherit = 'res.partner'\n";
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", "from . import first, second\n")
        .file("addons/order/first.py", part)
        .file("addons/order/second.py", part);
    let project = sources.project();
    let old = partner_files(&project.snapshot().view("order").unwrap());
    assert_eq!(old[..2], ["second.py", "first.py"]);
    let sources = sources.file(
        "addons/order/__init__.py",
        "from . import second\nfrom . import first\n",
    );
    assert_eq!(
        partner_files(&next(&project, &sources))[..2],
        ["first.py", "second.py"]
    );
}

#[test]
fn a_change_that_adds_and_removes_an_import() {
    let sources = Sources::new("18.0").module("order", &["base"], "").file(
        "addons/order/extra.py",
        &format!("from odoo import models\n{ORDER}"),
    );
    let project = sources.project();
    assert_eq!(
        answer(project.snapshot().view("order").unwrap().model("order")),
        "absent"
    );
    let sources = sources.file("addons/order/models.py", "from . import extra\n");
    assert_eq!(answer(next(&project, &sources).model("order")), "found");
    let sources = sources.file("addons/order/models.py", "");
    assert_eq!(answer(next(&project, &sources).model("order")), "absent");
}

#[test]
fn a_class_of_odoo_that_is_replaced_stays_as_it_was_for_earlier_files() {
    let order = |extra: &str| format!("{ORDER}    date = fields.Datetime()\n{extra}");
    let patch = "\nclass Stamp(fields.Datetime):\n    type = 'stamp'\n\nfields.Datetime = Stamp\n";
    let sources = Sources::new("19.0")
        .module("order", &["base"], &order(""))
        .module("patch", &["order"], patch);
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.module("order", &["base"], &order("    size = fields.Integer()\n"));
    let view = next(&project, &sources);
    let date = |view: &View| answer(model(view, "order").field("date"));
    assert_eq!(date(&view), "found");
}

#[test]
fn a_folder_that_its_package_imports() {
    let package = "from .folder import order\n";
    let order = |name: &str| {
        format!("from odoo import models\nclass Order(models.Model):\n    _name = '{name}'\n")
    };
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", package)
        .file("addons/order/folder/order.py", &order("order"))
        .module(
            "reader",
            &["order"],
            "\nfrom odoo.addons.order import folder\n\
             class Reader(folder.order.Order):\n    _name = 'reader'\n",
        );
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.file("addons/order/__init__.py", &format!("{package}SIZE = 1\n"));
    let _view = next(&project, &sources);
    let sources = sources.file("addons/order/folder/order.py", &order("sale.order"));
    let reader = next(&project, &sources);
    assert_eq!(answer(reader.model("sale.order")), "found");
    let view = project.snapshot().view("reader").unwrap();
    assert_eq!(
        classes(model(&view, "reader")).first().unwrap(),
        "reader.Reader"
    );
}

#[test]
fn a_change_reaches_the_files_that_import_through_a_file_of_odoo() {
    let names = |states: &str, body: &str| {
        format!("STATES = {states}\nclass Mixin:\n    def {body}(self):\n        pass\n")
    };
    let path = "odoo/odoo/addons/base/names.py";
    let sources = Sources::new("18.0")
        .file(
            "odoo/odoo/addons/base/__init__.py",
            "from . import names, models\n",
        )
        .file(path, &names("['draft']", "draft"))
        .file(
            "odoo/odoo/tools/identifiers.py",
            "from odoo.addons.base.names import STATES, Mixin\n",
        )
        .module(
            "order",
            &["base"],
            "from odoo.tools.identifiers import STATES, Mixin\n\
             class Order(models.Model, Mixin):\n    _name = 'order'\n    \
             state = fields.Selection(STATES)\n",
        );
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.file(path, &names("['draft', 'done']", "confirm"));
    let view = next(&project, &sources);
    assert_eq!(states(&view), "['draft', 'done']");
    assert_eq!(answer(model(&view, "order").method("confirm")), "found");
}

#[test]
fn a_file_of_odoo_that_is_the_first_to_import_a_file_of_a_module() {
    let part = |name: &str| {
        format!(
            "from odoo import models\nclass {name}(models.Model):\n    _inherit = 'res.partner'\n"
        )
    };
    let using = "from odoo.tools import late\nclass Other(late.Second):\n    pass\n";
    let sources = Sources::new("18.0")
        .file(
            "odoo/odoo/tools/late.py",
            "from odoo.addons.order.second import Second\n",
        )
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", "from . import first, second\n")
        .file(
            "addons/order/first.py",
            &format!("{using}{}", part("First")),
        )
        .file("addons/order/second.py", &part("Second"));
    let project = sources.project();
    let old = partner_files(&project.snapshot().view("order").unwrap());
    assert_eq!(old[..2], ["first.py", "second.py"]);
    let sources = sources.file("addons/order/first.py", &part("First"));
    assert_eq!(
        partner_files(&next(&project, &sources))[..2],
        ["second.py", "first.py"]
    );
}

#[test]
fn a_constant_of_odoo_with_two_values_stays_unknown() {
    let order = "class Order(models.Model):\n    _name = 'order'\n";
    let using = "from odoo.tools.limits import STATES\n";
    let state = "    state = fields.Selection(STATES)\n";
    let sources = Sources::new("18.0")
        .file(
            "odoo/odoo/tools/limits.py",
            "STATES = ['draft']\nSTATES = ['draft', 'done']\n",
        )
        .module("order", &["base"], order)
        .module("stock", &["order"], &format!("{using}{order}{state}"));
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.module("order", &["base"], &format!("{using}{order}{state}"));
    assert_eq!(states(&next(&project, &sources)), "STATES");
}

#[test]
fn a_new_name_that_a_star_takes_from_a_running_package() {
    let package = |names: &str| format!("{names}from . import models\n");
    let sources = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "from odoo.addons.order import *\nclass Order(models.Model):\n    \
             _name = 'order'\n    size = fields.Integer(default=SIZE)\n",
        )
        .file("addons/order/__init__.py", &package("STATES = 1\n"));
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.file(
        "addons/order/__init__.py",
        &package("STATES = 1\nSIZE = 2\n"),
    );
    assert_eq!(argument(&next(&project, &sources), "size", "default"), "2");
}

#[test]
fn a_star_does_not_take_submodules_that_were_imported_later() {
    let mixin = |name: &str| format!("class Mixin:\n    def {name}(self):\n        pass\n");
    let stock = "from . import tools\nfrom odoo.addons.shop import *\n";
    let sources = Sources::new("18.0")
        .module("shop", &["base"], "")
        .file("addons/shop/tools.py", &mixin("foreign"))
        .module("stock", &["shop"], stock)
        .file("addons/stock/tools.py", &mixin("own"))
        .module("other", &["stock"], "from odoo.addons.shop import tools\n")
        .module(
            "order",
            &["other"],
            "from odoo.addons.stock.models import tools\n\
             class Order(models.Model, tools.Mixin):\n    _name = 'order'\n",
        );
    let project = sources.project();
    let _old = project.snapshot();
    let sources = sources.module("stock", &["shop"], &format!("{stock}SIZE = 1\n"));
    let view = next(&project, &sources);
    assert_eq!(answer(model(&view, "order").method("own")), "found");
    assert_eq!(answer(model(&view, "order").method("foreign")), "absent");
}

#[test]
fn a_folder_that_a_star_takes_only_while_someone_imports_it() {
    let stock = |import: &str| format!("{import}SIZE = 1\n");
    let import = "from odoo.addons.shop import folder\n";
    let sources = Sources::new("18.0")
        .module("shop", &["base"], "")
        .file("addons/shop/folder/tools.py", "")
        .module("stock", &["shop"], &stock(import))
        .module(
            "order",
            &["stock"],
            "from odoo.addons.stock.models import SIZE\nfrom . import folder\n\
             from odoo.addons.shop import *\n\
             class Order(models.Model, folder.Mixin):\n    _name = 'order'\n",
        )
        .file(
            "addons/order/folder.py",
            "class Mixin:\n    def confirm(self):\n        pass\n",
        );
    let project = sources.project();
    let confirm = |view: &View| answer(model(view, "order").method("confirm"));
    let with = confirm(&project.snapshot().view("order").unwrap());
    let sources = sources.module("stock", &["shop"], &stock(""));
    assert_eq!(confirm(&next(&project, &sources)), "found");
    let sources = sources.module("stock", &["shop"], &stock(import));
    assert_eq!(confirm(&next(&project, &sources)), with);
    assert_ne!(with, "found");
}

#[test]
fn a_field_that_odoo_adds_keeps_the_class_it_had_before_a_replacement() {
    let init = "from odoo import models\n\nclass Before(models.Model):\n    _name = 'before'\n\n\
                from . import patch\nfrom . import after\n";
    let after = "from odoo import models\n\nclass After(models.Model):\n    _name = 'order'\n";
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", init)
        .file(
            "addons/order/patch.py",
            "from odoo import fields\n\nclass Label(fields.Char):\n    type = 'patched'\n\n\
             fields.Char = Label\n",
        )
        .file("addons/order/after.py", after);
    let project = sources.project();
    let kinds = |view: &View| {
        ["before", "order"].map(|name| {
            let Lookup::Found(field) = model(view, name).field("display_name") else {
                panic!("no field");
            };
            field.kind().to_owned()
        })
    };
    let expected = ["char", "patched"];
    assert_eq!(kinds(&project.snapshot().view("order").unwrap()), expected);
    let sources = sources
        .file("addons/order/__init__.py", &format!("{init}size = 1\n"))
        .file("addons/order/after.py", &format!("{after}    size = 1\n"));
    assert_eq!(kinds(&next(&project, &sources)), expected);
}
