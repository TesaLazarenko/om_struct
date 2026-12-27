// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The lines of definitions and their text.

use std::fs;

use om_struct::{Error, Extent, ModelRef, View};

use crate::sources::{Sources, model};

const ORDER: &str = "
@decorated
class Order(models.Model):
    _name = 'order'

    # Above the field.
    size = fields.Integer(
        help='''Size

        of the order''',
    )  # after the field
    first = second = fields.Char()

    @api.depends('size')
    @api.model
    def confirm(
        self,
    ):
        if self:
            return '''
end'''
        # The last comment.

    if True:
        def nested(self): return 1

    class Inner:
        pass

    @classmethod
    def _fill(cls):
        cls.late = (
            1
        )
        setattr(
            cls, 'later', 2)

setattr(Order, 'global', fields.Char(
    'Global',
))
Order.other = \\
    fields.Char()
";

fn order(models: &str) -> View {
    Sources::new("18.0")
        .module("order", &["base"], models)
        .view("order")
}

/// The extent of the definition that wins.
fn extent(model: ModelRef<'_>, name: &str) -> Extent {
    let member = model.member(name).found().unwrap();
    member.definitions().next().unwrap().extent().unwrap()
}

/// The texts of members, read while the files exist.
fn texts(models: &str, names: &[&str]) -> Vec<String> {
    let sources = Sources::new("18.0").module("order", &["base"], models);
    let view = sources.view("order");
    let order = model(&view, "order");
    let read = |name: &&str| extent(order, name).text().unwrap();
    names.iter().map(read).collect()
}

#[test]
fn a_member_is_its_whole_statement() {
    let field = "    size = fields.Integer(\n        help='''Size\n\n        of the order''',\n    )  # after the field";
    let double = "    first = second = fields.Char()";
    let names = ["size", "first", "second", "nested", "Inner"];
    let expected = [
        field,
        double,
        double,
        "        def nested(self): return 1",
        "    class Inner:\n        pass",
    ];
    assert_eq!(texts(ORDER, &names), expected);
}

#[test]
fn a_method_starts_with_its_decorators_and_ends_with_its_last_statement() {
    let method = "    @api.depends('size')\n    @api.model\n    def confirm(\n        self,\n    ):\n        if self:\n            return '''\nend'''";
    assert_eq!(texts(ORDER, &["confirm"]), [method]);
}

#[test]
fn a_member_set_from_outside_the_body() {
    let names = ["late", "later", "global", "other"];
    let expected = [
        "        cls.late = (\n            1\n        )",
        "        setattr(\n            cls, 'later', 2)",
        "setattr(Order, 'global', fields.Char(\n    'Global',\n))",
        "Order.other = \\\n    fields.Char()",
    ];
    assert_eq!(texts(ORDER, &names), expected);
}

#[test]
fn a_class_with_its_decorators() {
    let sources = Sources::new("18.0").module("order", &["base"], ORDER);
    let snapshot = sources.snapshot();
    let class = snapshot.definition_of("odoo.addons.order.models.Order");
    let class = class.unwrap();
    let extent = class.extent();
    assert_eq!((extent.start_line(), extent.end_line()), (3, 37));
    assert_eq!(class.location().line(), 4);
    assert_eq!(extent.path(), class.location().path());
    assert!(extent.to_string().ends_with("models.py:3-37"));
    let text = extent.text().unwrap();
    assert!(text.starts_with("@decorated\nclass Order"));
    assert!(text.ends_with("cls, 'later', 2)"));
}

#[test]
fn a_member_that_odoo_adds_has_no_lines() {
    let view = order(ORDER);
    let field = model(&view, "order").field("create_uid").found().unwrap();
    let definition = field.definitions().next().unwrap();
    assert!(definition.is_implicit());
    assert_eq!(definition.extent(), None);
}

#[test]
fn line_endings_and_the_end_of_the_file() {
    let models = "class Order(models.Model):\n    _name = 'order'\n    size = (\n        1)";
    let expected = "    size = (\n        1)";
    assert_eq!(texts(models, &["size"]), [expected]);
    for ending in ["\r\n", "\r"] {
        let changed = models.replace('\n', ending);
        let found = texts(&changed, &["size"]);
        assert_eq!(found, [expected.replace('\n', ending)]);
    }
}

#[test]
fn a_file_that_is_not_utf_8() {
    let text = b"from odoo import models\n# \xe9\xe9\nclass Order(models.Model):\n    _name = 'order'\n    size = '\xe9'\n    last = 1\n";
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .bytes("addons/order/models.py", text);
    let view = sources.view("order");
    let order = model(&view, "order");
    let read = |name| extent(order, name).text().unwrap();
    assert_eq!(read("size"), "    size = '\u{fffd}'");
    assert_eq!(read("last"), "    last = 1");
}

#[test]
fn a_file_that_changed_after_it_was_read() {
    let sources = Sources::new("18.0").module("order", &["base"], ORDER);
    let project = sources.project();
    let read = |view: &View| extent(model(view, "order"), "size").text();
    let old = project.snapshot().view("order").unwrap();
    let text = read(&old).unwrap();

    let sources = sources.module("order", &["base"], &format!("\n\n{ORDER}"));
    let path = sources.path("addons/order/models.py");
    let changed = Err(Error::ChangedFile { path: path.clone() });
    assert_eq!(read(&old), changed);
    let new = project.snapshot().view("order").unwrap();
    assert_eq!(read(&new), Ok(text));
    assert_eq!(new.fingerprint(), old.fingerprint());

    fs::remove_file(path).unwrap();
    assert_eq!(read(&new), changed);
}

#[cfg(unix)]
#[test]
fn a_file_that_the_system_does_not_let_read() {
    use std::os::unix::fs::PermissionsExt;

    let sources = Sources::new("18.0").module("order", &["base"], ORDER);
    let view = sources.view("order");
    let path = sources.path("addons/order/models.py");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&path).is_ok() {
        return; // The superuser reads everything.
    }
    let answer = extent(model(&view, "order"), "size").text();
    assert!(matches!(answer, Err(Error::UnreadableFile { path: found, .. }) if found == path));
}

#[test]
fn a_field_with_an_annotation() {
    let models = "class Order(models.Model):\n    _name = 'order'\n    size: int = fields.Integer(\n        'Size',\n    )\n";
    let expected = "    size: int = fields.Integer(\n        'Size',\n    )";
    assert_eq!(texts(models, &["size"]), [expected]);
}

#[test]
fn a_statement_that_never_ends_takes_the_rest_of_the_file() {
    let models =
        "class Order(models.Model):\n    _name = 'order'\n    text = '''abc\n    y = 1\n\n";
    let expected = "    text = '''abc\n    y = 1\n";
    assert_eq!(texts(models, &["text"]), [expected]);
}
