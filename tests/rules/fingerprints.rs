// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Fingerprints of files and of the structure.

use std::fs;

use crate::sources::Sources;

const ORDER: &str = "
class Order(models.Model):
    _name = 'order'

    size = fields.Integer(help='Size')

    def confirm(self, force=False):
        return 1
";

fn sources() -> Sources {
    Sources::new("18.0")
        .module("order", &["base"], ORDER)
        .module("lone", &["base"], "")
}

/// The fingerprint of the structure after the models are written anew.
fn structure(models: &str) -> u64 {
    sources()
        .module("order", &["base"], models)
        .view("order")
        .fingerprint()
}

#[test]
fn structure_ignores_what_does_not_change_answers() {
    let same = structure(ORDER);
    assert_eq!(structure(ORDER), same);
    assert_eq!(structure(&format!("# Comment\n\n{ORDER}")), same);
    assert_eq!(structure(&ORDER.replace("return 1", "return 2")), same);
    assert_eq!(
        structure(&ORDER.replace("help='Size'", "\n        help='Size',\n    ")),
        same
    );
}

#[test]
fn structure_notices_every_visible_change() {
    let edits = [
        ("size = ", "count = "),
        ("Integer", "Char"),
        ("help='Size'", "help='Count'"),
        ("help='Size'", "string='Size'"),
        ("help='Size'", "help='Size', **OPTIONS"),
        ("force=False", "forced=False"),
        ("force=False):", "force=False) -> int:"),
        ("force=False", "force=True"),
        ("force=False", "force: bool = False"),
        ("(self, force=False)", "(self, *, force=False)"),
        ("    def confirm", "    @api.model\n    def confirm"),
        ("    def confirm", "    @api.depends()\n    def confirm"),
        (
            "    def confirm",
            "    @api.depends('size')\n    def confirm",
        ),
        (
            "    def confirm",
            "    @api.depends(*DAYS)\n    def confirm",
        ),
        ("'order'\n", "'order'\n    _inherit = 'res.partner'\n"),
        ("models.Model", "models.AbstractModel"),
        ("models.Model", "models.Model, Unknown"),
    ];
    let mut seen = vec![structure(ORDER)];
    for (old, new) in edits {
        assert!(ORDER.contains(old), "{old}");
        let changed = structure(&ORDER.replacen(old, new, 1));
        assert!(!seen.contains(&changed), "{old} -> {new}");
        seen.push(changed);
    }
}

#[test]
fn structure_notices_every_kind_of_value() {
    let values = [
        "None", "False", "True", "0", "1", "1.0", "1.5", "'1'", "[]", "()", "{}", "[1]", "[2]",
        "(1,)", "{1: 1}", "{1: 2}", "{2: 1}",
    ];
    let mut seen = Vec::new();
    for value in values {
        let found = structure(&ORDER.replace("'Size'", value));
        assert!(!seen.contains(&found), "{value}");
        seen.push(found);
    }
}

#[test]
fn structure_notices_an_attribute_that_may_be_a_field() {
    let attribute = format!("{ORDER}\n    made = 1\n");
    let computed = attribute.replace("made = 1", "made = make()");
    assert_ne!(structure(&attribute), structure(&computed));
}

#[test]
fn structure_notices_the_kind_of_a_class_of_fields() {
    let text = "
class Price(fields.Field):
    type = 'integer'

class Order(models.Model):
    _name = 'order'
    price = Price()
";
    let changed = text.replace("'integer'", "'char'");
    assert_ne!(structure(text), structure(&changed));
}

#[test]
fn structure_notices_defaults_of_a_class_of_fields() {
    let text = "
class Price(fields.Integer):
    readonly = True

class Order(models.Model):
    _name = 'order'
    price = Price()
";
    let changed = text.replace("readonly = True", "readonly = False");
    assert_ne!(structure(text), structure(&changed));
}

#[test]
fn structure_notices_what_a_class_of_fields_accepts() {
    let text = "
class Amount(fields.Field):
    type = 'integer'

class Price(fields.Integer):
    pass

class Order(models.Model):
    _name = 'order'
    price = Price(tracking=True)
";
    let base = text.replace("Price(fields.Integer)", "Price(Amount)");
    let attribute = text.replace("    pass", "    tracking = None");
    let other = text.replace("    pass", "    trackers = None");
    assert_ne!(structure(text), structure(&base));
    assert_ne!(structure(text), structure(&attribute));
    assert_ne!(structure(&other), structure(&attribute));
}

#[test]
fn structure_notices_dependencies() {
    // Both times the view has the same modules in the same order; only an edge differs.
    let fingerprint = |depends: &str| {
        sources()
            .module("order", &[depends], ORDER)
            .module("top", &["lone", "order"], "")
            .view("top")
            .fingerprint()
    };
    assert_ne!(fingerprint("base"), fingerprint("lone"));
}

#[test]
fn structure_notices_that_a_module_installs_itself() {
    let fingerprint = |manifest: &str| {
        let sources = sources().manifest("lone", manifest);
        sources.view("lone").fingerprint()
    };
    assert_ne!(
        fingerprint("{'depends': ['base']}"),
        fingerprint("{'depends': ['base'], 'auto_install': True}")
    );
}

#[test]
fn files_of_the_module_and_its_dependencies_count() {
    let sources = sources();
    let mut project = sources.project();
    let mut last = project.fingerprint("order").unwrap();
    assert_eq!(sources.project().fingerprint("order").unwrap(), last);

    let sources = sources
        .file("addons/lone/models.py", "# other\n")
        .file("addons/order/readme.txt", "text");
    assert_eq!(project.fingerprint("order").unwrap(), last);

    let changes = [
        ("addons/order/models.py", "# changed\n"),
        ("addons/order/deep/new.py", ""),
        ("odoo/odoo/addons/base/models.py", "# changed\n"),
        ("odoo/odoo/models.py", "# changed\n"),
        ("addons/order/__manifest__.py", "{'depends': ['lone']}"),
    ];
    let mut sources = sources;
    for (path, text) in changes {
        sources = sources.file(path, text);
        project.refresh().unwrap();
        let next = project.fingerprint("order").unwrap();
        assert_ne!(next, last, "{path}");
        last = next;
    }
    fs::remove_file(sources.path("addons/order/deep/new.py")).unwrap();
    assert_ne!(project.fingerprint("order").unwrap(), last);
    assert!(project.fingerprint("nope").is_err());
}

#[test]
fn a_refreshed_project_equals_a_new_one() {
    let sources = sources();
    let mut project = sources.project();
    let before = project.snapshot().view_all().fingerprint();
    let sources = sources
        .module("order", &["lone"], &ORDER.replace("Integer", "Char"))
        .module("new", &["order"], "")
        .manifest("lone", "{'installable': False}");
    project.refresh().unwrap();
    let after = project.snapshot().view_all().fingerprint();
    assert_ne!(after, before);
    assert_eq!(after, sources.snapshot().view_all().fingerprint());
}
