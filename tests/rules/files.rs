// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Reading of files: broken, unusual and changed ones.

use std::fs;
use std::path::{Path, PathBuf};

use crate::sources::{Sources, answer, model};

#[test]
fn deep_brackets_do_not_exhaust_the_stack() {
    let deep = format!(
        "\nclass Order(models.Model):\n    _name = 'order'\n    size = fields.Integer({}1{})\n",
        "(".repeat(10_000),
        ")".repeat(10_000)
    );
    let sum = format!("\nTOTAL = 1{}\n", " + 1".repeat(10_000));
    let view = Sources::new("18.0")
        .module("order", &["base"], &format!("{sum}{deep}"))
        .view("order");
    assert_eq!(answer(model(&view, "order").field("size")), "found");
}

#[test]
fn a_loop_of_imports() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from .other import helper

class Order(models.Model):
    _name = 'order'
",
        )
        .file(
            "addons/order/other.py",
            "from .models import Order, helper\n",
        )
        .view("order");
    assert_eq!(answer(view.model("order")), "found");
}

#[test]
fn the_next_snapshot_sees_changes() {
    let sources = Sources::new("18.0").module(
        "order",
        &["base"],
        "
class Order(models.Model):
    _name = 'order'
",
    );
    let mut project = sources.project();
    let old = project.snapshot();
    let sources = sources
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    size = fields.Integer()
",
        )
        .module("another", &["order"], "");
    let field = |snapshot: &om_struct::Snapshot| {
        let view = snapshot.view("order").unwrap();
        answer(model(&view, "order").field("size"))
    };
    assert_eq!(field(&project.snapshot()), "found");
    assert_eq!(field(&old), "absent");
    assert!(project.snapshot().view("another").is_err());
    project.refresh().unwrap();
    assert!(project.snapshot().view("another").is_ok());
    drop(sources);
}

#[test]
fn a_new_folder_without_init_is_a_change() {
    let sources = Sources::new("18.0").module(
        "order",
        &["base"],
        "
try:
    from .extra.order import Order
except ImportError:
    pass
",
    );
    let project = sources.project();
    let old = project.snapshot();
    assert_eq!(answer(old.view("order").unwrap().model("order")), "absent");
    let _sources = sources.file(
        "addons/order/extra/order.py",
        "from odoo import models\n\nclass Order(models.Model):\n    _name = 'order'\n",
    );
    assert!(old.has_changed_files());
    let new = project.snapshot();
    assert_eq!(answer(new.view("order").unwrap().model("order")), "found");
}

#[test]
fn files_of_a_broken_package_are_read_every_time() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", "from . import (\n")
        .file("addons/order/other.py", "")
        .file(
            "addons/order/migrations/1.0/post.py",
            "NAME = 'res.partner'\n",
        );
    let project = sources.project();
    let pack = |snapshot: &om_struct::Snapshot| {
        let view = snapshot.view("order").unwrap();
        answer(view.model("stock.pack"))
    };
    let old = project.snapshot();
    assert_eq!(pack(&old), "absent");
    // Migrations are never imported, so a broken `__init__` does not involve them.
    let view = old.view("order").unwrap();
    let partner = model(&view, "res.partner");
    assert_eq!(answer(partner.member("nothing")), "absent");
    let _sources = sources.file("addons/order/other.py", "name = 'stock.pack'\n");
    assert_eq!(pack(&project.snapshot()), "UnreadableFile");
}

#[test]
fn a_snapshot_knows_whether_its_files_changed() {
    let sources = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "try:\n    from . import later\nexcept ImportError:\n    pass\n",
        )
        .file("addons/order/unused.py", "");
    let snapshot = sources.snapshot();
    assert!(!snapshot.has_changed_files());
    let sources = sources.file("addons/order/unused.py", "size = 1\n");
    assert!(!snapshot.has_changed_files());
    let sources = sources.file("addons/order/later.py", "");
    assert!(snapshot.has_changed_files());
    let snapshot = sources.snapshot();
    assert!(!snapshot.has_changed_files());
    fs::remove_file(sources.path("addons/order/later.py")).unwrap();
    assert!(snapshot.has_changed_files());
    let snapshot = sources.snapshot();
    let sources = sources.file("addons/order/models/__init__.py", "");
    assert!(snapshot.has_changed_files());
    let snapshot = sources.snapshot();
    let _sources = sources.file("addons/order/models/__init__.py", "size = 1\n");
    assert!(snapshot.has_changed_files());
}

fn rust_files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else {
            found.push(path);
        }
    }
}

#[test]
fn only_the_syntax_layer_knows_the_parser() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let others = files
        .iter()
        .filter(|path| !path.starts_with(root.join("syntax")));
    for path in others {
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("ruff_"), "{}", path.display());
    }
}

#[test]
fn a_file_in_utf_16() {
    let text: Vec<u8> = "class Order(models.Model):\n    _name = 'order'\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let view = Sources::new("18.0")
        .module("order", &["base"], "")
        .bytes("addons/order/models.py", &text)
        .view("order");
    assert_eq!(answer(view.model("order")), "UnreadableFile");
}

#[cfg(unix)]
#[test]
fn folders_that_link_to_themselves() {
    let sources = Sources::new("18.0").module("order", &["base"], "");
    for name in ["first", "second", "third"] {
        let link = sources.path(&format!("addons/order/{name}"));
        std::os::unix::fs::symlink(".", link).unwrap();
    }
    let project = sources.project();
    assert!(project.fingerprint("order").is_ok());
    assert!(project.snapshot().view("order").is_ok());
}

#[test]
fn a_folder_that_python_cannot_import() {
    let snapshot = Sources::new("18.0")
        .module("order", &["base"], "")
        .module("order.bak", &["base"], "")
        .snapshot();
    assert!(snapshot.module("order").is_some());
    assert!(snapshot.module("order.bak").is_none());
}

#[test]
fn a_refreshed_project_forgets_a_removed_file() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .file("addons/order/__init__.py", "from . import models, extra\n")
        .file(
            "addons/order/extra.py",
            "from odoo import models\nclass Extra(models.Model):\n    _name = 'extra'\n",
        );
    let mut project = sources.project();
    let extra = |project: &om_struct::Project| {
        let view = project.snapshot().view("order").unwrap();
        answer(view.model("extra"))
    };
    assert_eq!(extra(&project), "found");
    fs::remove_file(sources.path("addons/order/extra.py")).unwrap();
    project.refresh().unwrap();
    assert_eq!(extra(&project), "UnreadableFile");
    let _sources = sources.file("addons/order/__init__.py", "from . import models\n");
    project.refresh().unwrap();
    assert_eq!(extra(&project), "absent");
}
