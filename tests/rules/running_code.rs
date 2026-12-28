// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What only running code decides: branches, changed values, assignments from other files.

use om_struct::{Lookup, View};

use crate::sources::{Sources, answer, model};

fn order_view(text: &str) -> View {
    Sources::new("18.0")
        .module("order", &["base"], text)
        .view("order")
}

fn argument(view: &View, field: &str, name: &str) -> String {
    let field = model(view, "order").field(field).found().unwrap();
    let value = field.argument(name);
    value.map_or_else(|| "-".into(), |value| value.to_string())
}

#[test]
fn a_base_that_depends_on_the_version_of_odoo() {
    let view = order_view(
        "
try:
    Base = models.CachedModel
except AttributeError:
    Base = models.Model

if odoo_version >= 19:
    Newer = models.CachedModel
else:
    Newer = models.Model

class Order(Base):
    _name = 'order'
    size = fields.Integer()

class Line(Newer):
    _name = 'line'

class Partner(getattr(models, 'CachedModel', models.Model)):
    _inherit = 'res.partner'
    size = fields.Integer()

class Users(Wrong):
    _inherit = 'res.users'
",
    );
    let order = model(&view, "order");
    assert_eq!(answer(order.field("size")), "found");
    assert_eq!(answer(order.field("nothing")), "absent");
    assert_eq!(answer(model(&view, "line").field("nothing")), "absent");
    let partner = model(&view, "res.partner");
    assert_eq!(answer(partner.field("size")), "found");
    assert_eq!(answer(partner.field("nothing")), "UnresolvedBase");
}

#[test]
fn two_possible_bases() {
    let view = order_view(
        "
if odoo_version >= 19:
    Base = models.TransientModel
else:
    Base = models.Model

class Order(Base):
    _name = 'order'
",
    );
    let order = model(&view, "order");
    assert_eq!(answer(order.field("nothing")), "UnresolvedBase");
}

#[test]
fn a_class_outside_odoo_is_not_a_model() {
    let view = order_view(
        "
import enum
from threading import Thread

class Kind(enum.Enum):
    _name = 'kind'

class Worker(Thread):
    _name = 'worker'

class Problem(Exception):
    _name = 'problem'
",
    );
    for name in ["kind", "worker", "problem"] {
        assert_eq!(answer(view.model(name)), "absent");
    }
}

#[test]
fn members_that_may_be_fields_or_methods() {
    let view = order_view(
        "
from functools import partial

Short = partial(fields.Char, size=5)

def money(label):
    return fields.Integer(label)

def shared(self):
    pass

class Order(models.Model):
    _name = 'order'
    _table = 'orders'
    price = money('Price')
    code = Short()
    either = fields.Char() if CONDITION else fields.Integer()
    compute_price = shared
    kinds = [('a', 'A')]
    first, second = fields.Char(), fields.Integer()
    third, *fourth = parts()
",
    );
    let order = model(&view, "order");
    for name in ["price", "code", "either", "third", "fourth"] {
        assert_eq!(answer(order.field(name)), "ComputedMember", "{name}");
        assert_eq!(answer(order.member(name)), "found", "{name}");
    }
    assert_eq!(answer(order.method("compute_price")), "ComputedMember");
    assert_eq!(answer(order.field("kinds")), "absent");
    assert_eq!(answer(order.field("_table")), "absent");
    assert_eq!(answer(order.field("nothing")), "absent");
    let kind = |name| order.field(name).found().unwrap().kind();
    assert_eq!((kind("first"), kind("second")), ("char", "integer"));
}

#[test]
fn a_computed_field_of_a_parent() {
    let view = order_view(
        "
class Order(models.Model):
    _name = 'order'
    price = money('Price')

class Heir(models.Model):
    _name = 'heir'
    _inherits = {'order': 'order_id'}
",
    );
    let heir = model(&view, "heir");
    assert_eq!(answer(heir.field("price")), "ComputedMember");
    assert_eq!(answer(heir.field("nothing")), "absent");
}

#[test]
fn values_changed_in_place() {
    let view = order_view(
        "
KINDS = [('a', 'A')]
KINDS += [('b', 'B')]
APPENDED = [('a', 'A')]
APPENDED.append(('b', 'B'))
OPTIONS = {'string': 'Label'}
OPTIONS['required'] = True
if CONDITION:
    CHOICES = [('a', 'A')]
else:
    CHOICES = [('b', 'B')]
SAME = 'one'
if CONDITION:
    SAME = 'one'

class Order(models.Model):
    _name = 'order'
    kind = fields.Selection(KINDS)
    appended = fields.Selection(APPENDED)
    chosen = fields.Selection(CHOICES)
    label = fields.Char(**OPTIONS)
    same = fields.Char(help=SAME)

class Partner(models.Model):
    _name = 'big.partner'
    _inherit = ['order']
    _inherit += ['res.partner']
",
    );
    let kinds = "[('a', 'A'), ('b', 'B')]";
    assert_eq!(argument(&view, "kind", "selection"), kinds);
    assert_eq!(argument(&view, "appended", "selection"), "APPENDED");
    assert_eq!(argument(&view, "chosen", "selection"), "CHOICES");
    assert_eq!(argument(&view, "label", "required"), "-");
    assert_eq!(argument(&view, "same", "help"), "'one'");
    let label = model(&view, "order").field("label").found().unwrap();
    assert!(label.has_unpack());
    let partner = model(&view, "big.partner");
    assert_eq!(answer(partner.field("name")), "found");
    assert_eq!(answer(partner.field("kind")), "found");
}

#[test]
fn a_value_made_of_its_own_copies() {
    let doubled = "KINDS = KINDS + KINDS\n".repeat(60);
    let view = order_view(&format!(
        "
KINDS = ['a']
{doubled}
class Order(models.Model):
    _name = 'order'
    kind = fields.Selection(KINDS)
"
    ));
    assert_eq!(argument(&view, "kind", "selection"), "KINDS");
}

#[test]
fn a_class_body_that_runs_code() {
    let view = order_view(
        "
class Looped(models.Model):
    _name = 'looped'
    for name in NAMES:
        locals()[name] = fields.Char()

class Updated(models.Model):
    _name = 'updated'
    locals().update(extra())

class Decorated(models.Model):
    _name = 'plain'

@with_fields
class Changed(models.Model):
    _name = 'changed'

class Rebuilt(models.Model):
    _name = 'rebuilt'

Rebuilt = with_fields(Rebuilt)

class Conditional(models.Model):
    _name = 'conditional'
    try:
        import stdnum
        size = fields.Integer()
    except ImportError:
        length = fields.Integer()

class Checked(models.Model):
    _name = 'checked'
    if TYPE_CHECKING:
        only_for_checkers = fields.Char()
",
    );
    for name in ["looped", "updated", "changed", "rebuilt", "conditional"] {
        let nothing = model(&view, name).member("nothing");
        assert_eq!(answer(nothing), "RuntimeMembers", "{name}");
    }
    assert_eq!(answer(model(&view, "plain").member("nothing")), "absent");
    let conditional = model(&view, "conditional");
    assert_eq!(answer(conditional.field("size")), "found");
    assert_eq!(answer(conditional.field("length")), "found");
    let checked = model(&view, "checked");
    assert_eq!(answer(checked.member("only_for_checkers")), "absent");
}

#[test]
fn members_that_methods_set_on_their_class() {
    let view = order_view(
        "
class Order(models.Model):
    _name = 'order'

    @classmethod
    def _fill(cls):
        cls._cache = {}
        setattr(cls, 'late', 1)

    def write(self, vals):
        type(self)._writes = 1
        self.name = 'new'
",
    );
    let order = model(&view, "order");
    for name in ["_cache", "late", "_writes"] {
        assert_eq!(answer(order.member(name)), "found", "{name}");
        assert_eq!(answer(order.field(name)), "ComputedMember", "{name}");
    }
    assert_eq!(answer(order.member("name")), "absent");
}

#[test]
fn private_names_that_methods_set_on_their_class() {
    let view = order_view(
        "
class Order(models.Model):
    _name = 'order'

    def __check(self):
        pass

    @classmethod
    def _fill(cls):
        cls.__check = cls.__cache = None
        setattr(cls, '__raw', 1)
",
    );
    let order = model(&view, "order");
    assert_eq!(answer(order.method("_Order__check")), "found");
    assert_eq!(answer(order.member("_Order__cache")), "found");
    assert_eq!(answer(order.member("__raw")), "found");
    assert_eq!(answer(order.member("_Order__raw")), "absent");
}

#[test]
fn a_class_changed_from_another_file() {
    let sources = Sources::new("18.0")
        .module(
            "patch",
            &["base"],
            "
from odoo.addons.base.models import Partner

def greet(self):
    pass

Partner.greet = greet
",
        )
        .module(
            "patch_all",
            &["base"],
            "
setattr(models.BaseModel, 'greet', None)
",
        )
        .module("order", &["base"], "");
    let greet = |module| answer(model(&sources.view(module), "res.partner").member("greet"));
    assert_eq!(greet("patch"), "RuntimeMembers");
    assert_eq!(greet("patch_all"), "PatchedRegistry");
    assert_eq!(greet("order"), "absent");
    let users = answer(model(&sources.view("patch"), "res.users").member("greet"));
    assert_eq!(users, "absent");
}

#[test]
fn imports_that_nobody_can_follow() {
    let sources = Sources::new("18.0")
        .module("order", &["base"], "")
        .module("missing", &["order"], "")
        .file(
            "addons/missing/__init__.py",
            "from . import models\nfrom . import gone\n",
        )
        .module("dynamic", &["order"], "")
        .file(
            "addons/dynamic/__init__.py",
            "import importlib\nfor name in NAMES:\n    importlib.import_module('.' + name, __name__)\n",
        )
        .module(
            "optional",
            &["order"],
            "
try:
    from .gone import Something
except ImportError:
    from .stub import Something
try:
    stdnum = importlib.import_module('stdnum')
except ImportError:
    stdnum = None
",
        )
        .file(
            "addons/optional/stub.py",
            "from odoo import models\nclass Something(models.Model):\n    _name = 'something'\n",
        );
    let nothing = |module| answer(model(&sources.view(module), "res.partner").member("nothing"));
    assert_eq!(nothing("missing"), "UnreadableFile");
    assert_eq!(nothing("dynamic"), "UnreadableFile");
    assert_eq!(nothing("order"), "absent");
    assert_eq!(nothing("optional"), "absent");
    let view = sources.view("optional");
    assert!(matches!(view.model("something"), Lookup::Found(_)));
    let problems = sources.snapshot().problems();
    let lines: Vec<_> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.iter().any(|line| line.ends_with("missing/__init__.py:2: imports a module that is not found")));
}

#[test]
fn models_that_a_broken_file_hides() {
    let sources = Sources::new("19.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'
",
        )
        .module(
            "broken",
            &["order"],
            "
from .mixin import Mixin

class Order(Mixin, models.Model):
    _inherit = 'order'
",
        )
        .file(
            "addons/broken/mixin.py",
            "SIZE = 1\nclass Unfinished:\n    '''\n    text\nclass Mixin:\n    def lost(self): pass\nclass StockThing(models.Model):\n    pass\n",
        );
    let view = sources.view("broken");
    assert_eq!(
        answer(model(&view, "order").member("lost")),
        "UnresolvedBase"
    );
    assert_eq!(answer(view.model("stock.thing")), "UnreadableFile");
    let partner = model(&view, "res.partner");
    assert_eq!(answer(partner.member("nothing")), "absent");
}

#[test]
fn conditions_inside_conditions() {
    let mixin = |name: &str| {
        format!(
            "class {name}:\n    def {}(self):\n        pass\n",
            name.to_lowercase()
        )
    };
    let sources = |text: &str| {
        let sources = Sources::new("18.0")
            .module("order", &["base"], text)
            .file("addons/order/first.py", &mixin("First"))
            .file("addons/order/second.py", &mixin("Second"));
        sources.view("order")
    };
    let nested = sources(
        "
try:
    from .first import First as Mixin
except ImportError:
    try:
        from .second import Second as Mixin
    except ImportError:
        if CONDITION:
            class Never(models.Model):
                _name = 'never'

class Order(Mixin, models.Model):
    _name = 'order'
",
    );
    let order = model(&nested, "order");
    assert_eq!(answer(order.member("first")), "found");
    assert_eq!(answer(order.member("second")), "absent");
    assert_eq!(answer(nested.model("never")), "absent");
    let unclear = sources(
        "
from .first import First as Mixin
if CONDITION:
    try:
        from .second import Second as Mixin
    except ImportError:
        pass

class Order(Mixin, models.Model):
    _name = 'order'
",
    );
    assert_eq!(
        answer(model(&unclear, "order").member("first")),
        "UnresolvedBase"
    );
}

#[test]
fn a_class_that_a_branch_replaces_with_something_unknown() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from .first import First

Base = models.Model
Kept = models.Model
if CONDITION:
    Base = get_base()
    Kept = models.CachedModel
    from threading import Thread as First
    Early = get_base()
else:
    Early = models.Model

class Order(Base, models.Model):
    _name = 'order'

class Line(First, models.Model):
    _name = 'line'

class Page(Kept):
    _name = 'page'

class Note(Early, models.Model):
    _name = 'note'
",
        )
        .file("addons/order/first.py", "class First:\n    pass\n")
        .view("order");
    for (name, expected) in [
        ("order", "UnresolvedBase"),
        ("line", "UnresolvedBase"),
        ("page", "absent"),
        ("note", "UnresolvedBase"),
    ] {
        assert_eq!(
            answer(model(&view, name).member("nothing")),
            expected,
            "{name}"
        );
    }
}

#[test]
fn a_check_that_another_file_adds() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
from odoo.addons.base.models import Partner

Partner._check_size = check_size
",
        )
        .view("order");
    let partner = model(&view, "res.partner");
    assert_eq!(answer(partner.member("_check_size")), "RuntimeMembers");
}

#[test]
fn unpacking_into_nested_names() {
    let view = Sources::new("18.0")
        .module(
            "order",
            &["base"],
            "
class Order(models.Model):
    _name = 'order'

    (first, second), third = make()
",
        )
        .view("order");
    let order = model(&view, "order");
    for name in ["first", "second", "third"] {
        assert_eq!(answer(order.member(name)), "found");
        assert_eq!(answer(order.field(name)), "ComputedMember");
    }
}
