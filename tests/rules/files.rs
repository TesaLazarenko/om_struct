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
