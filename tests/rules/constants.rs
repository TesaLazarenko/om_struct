// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values that a file takes from other files.

use crate::sources::{Sources, model};

/// The value of `selection` of `order.state` in a module whose file of models has this text; the
/// package also has the files `first.py` and `second.py`.
fn state(models: &str) -> String {
    let view = Sources::new("18.0")
        .file("addons/order/first.py", "STATES = [('a', 'A')]\n")
        .file("addons/order/second.py", "STATES = [('b', 'B')]\n")
        .module("order", &["base"], models)
        .view("order");
    selection(&view)
}

fn selection(view: &om_struct::View) -> String {
    let field = model(view, "order").field("state").found().unwrap();
    field.argument("selection").unwrap().to_string()
}

const ORDER: &str = "
class Order(models.Model):
    _name = 'order'

    state = fields.Selection(STATES)
";

#[test]
fn an_imported_constant_is_known() {
    let first = "[('a', 'A')]";
    let import = "from .first import STATES";
    assert_eq!(state(&format!("{import}{ORDER}")), first);
    let renamed = format!("from .first import STATES as OTHER\nSTATES = OTHER{ORDER}");
    assert_eq!(state(&renamed), first);
    let star = format!("from .first import *{ORDER}");
    assert_eq!(state(&star), first);
    let local = format!("from .first import STATES\ndef one():\n    STATES = 1{ORDER}");
    assert_eq!(state(&local), first);
    let module = ORDER.replace("STATES", "first.STATES");
    assert_eq!(state(&format!("from . import first{module}")), first);
}

#[test]
fn a_constant_that_the_file_changes_is_computed() {
    let changes = [
        "STATES.append(('x', 'X'))",
        "STATES += [('x', 'X')]",
        "STATES[0] = ('x', 'X')",
        "del STATES[0]",
        "STATES[0] += ('x',)",
        "STATES[0][1] = 'X'",
        "STATES[:], other = [], 1",
        "last = STATES.pop()",
        "STATES.__setitem__(0, ('x', 'X'))",
        "match [1]:\n    case [STATES]:\n        pass",
        "match [1]:\n    case [*STATES]:\n        pass",
        "match {}:\n    case {**STATES}:\n        pass",
        "try:\n    pass\nexcept ValueError as STATES:\n    pass",
        "class Other(models.Model):\n    STATES.append(('x', 'X'))",
        "from .second import STATES",
        "from .second import *",
        "if STATES:\n    STATES.append(('x', 'X'))",
        "for STATES in []:\n    pass",
        "def STATES(self):\n    pass",
        "STATES = sorted(STATES)",
    ];
    for change in changes {
        let text = format!("from .first import STATES\n{change}\n{ORDER}");
        assert_eq!(state(&text), "STATES", "{change}");
    }
}

#[test]
fn a_constant_that_depends_on_a_branch_is_computed() {
    let branches = [
        "if fields:\n    from .first import STATES\nelse:\n    from .second import STATES",
        "STATES = [('own', 'Own')]\nif fields:\n    from .first import STATES",
        "from .first import STATES\nif fields:\n    STATES = [('own', 'Own')]",
        "from lib import STATES\nif fields:\n    STATES = [('own', 'Own')]",
        "if fields:\n    from .first import STATES",
        "if fields:\n    from .first import *\nelse:\n    from .second import *",
        "try:\n    import lib\n    STATES = [('a', 'A')]\nexcept ImportError:\n    STATES = []",
        "try:\n    import lib\n    from .first import STATES\nexcept ImportError:\n    pass",
        "from .first import STATES\ntry:\n    import lib\nexcept ImportError:\n    STATES = []",
        "STATES = []\ntry:\n    import lib\nexcept ImportError:\n    STATES += [('x', 'X')]",
    ];
    for branch in branches {
        assert_eq!(state(&format!("{branch}\n{ORDER}")), "STATES", "{branch}");
    }
}

#[test]
fn a_name_of_the_class_body_hides_a_constant() {
    let bodies = [
        "STATES = [(key, key) for key in 'ab']",
        "from .second import STATES",
        "STATES += [('x', 'X')]",
        "STATES.append(('x', 'X'))",
        "for STATES in []:\n        pass",
        "class STATES:\n        pass",
    ];
    for body in bodies {
        let text = format!(
            "from .first import STATES
class Order(models.Model):
    _name = 'order'

    {body}
    state = fields.Selection(STATES)
"
        );
        assert_eq!(state(&text), "STATES", "{body}");
    }
}

#[test]
fn parts_of_a_constant_come_from_their_own_file() {
    let view = Sources::new("18.0")
        .file("addons/order/keys.py", "KEY = 'k'\nPAIR = ('p', 'Pair')\n")
        .file(
            "addons/order/states.py",
            "from .keys import KEY, PAIR\nSTATES = [(KEY, 'Key'), PAIR, (UNKNOWN, 'Text')]\n",
        )
        .module(
            "order",
            &["base"],
            &format!("from .states import STATES\nUNKNOWN = 'not this'\n{ORDER}"),
        )
        .view("order");
    assert_eq!(
        selection(&view),
        "[('k', 'Key'), ('p', 'Pair'), (UNKNOWN, 'Text')]"
    );
}

#[test]
fn other_files_see_only_constants_that_never_change() {
    let view = |states: &str| {
        let view = Sources::new("18.0")
            .file("addons/order/first.py", "STATES = [('a', 'A')]\n")
            .file("addons/order/states.py", states)
            .module(
                "order",
                &["base"],
                &format!("from .states import STATES{ORDER}"),
            )
            .file("addons/order/__init__.py", "from . import states, models\n")
            .view("order");
        selection(&view)
    };
    assert_eq!(view("STATES = [('a', 'A')]\n"), "[('a', 'A')]");
    assert_eq!(
        view("STATES = [('a', 'A')]\nSTATES.append(('b', 'B'))\n"),
        "STATES"
    );
    assert_eq!(
        view("STATES = [('a', 'A')]\nfrom . import models\nSTATES = [('b', 'B')]\n"),
        "STATES"
    );
    assert_eq!(
        view("import lib\ntry:\n    STATES = [lib]\nexcept ImportError:\n    STATES = []\n"),
        "STATES"
    );
    assert_eq!(
        view("from .first import STATES\nSTATES.append(('b', 'B'))\n"),
        "STATES"
    );
}

#[test]
fn parts_that_the_file_sets_again_are_computed() {
    let twice = "from .first import STATES as KEY\nSTATES = [(KEY, 'A')]\nfrom .second import STATES as KEY";
    assert_eq!(state(&format!("{twice}{ORDER}")), "[(KEY, 'A')]");
    let label = "LABEL = make()\nSTATES = [('a', LABEL)]\nLABEL = 'other'";
    assert_eq!(state(&format!("{label}{ORDER}")), "[('a', LABEL)]");
}

#[test]
fn a_second_name_is_as_unclear_as_the_first() {
    let choice = "if fields:\n    from . import first as c\nelse:\n    from . import second as c\n";
    let own = [
        "from . import first\nfirst.STATES.append(('x', 'X'))\nSTATES = first.STATES".to_owned(),
        format!("{choice}STATES = c.STATES"),
        format!("{choice}d = c\nSTATES = d.STATES"),
    ];
    for text in own {
        assert_eq!(state(&format!("{text}{ORDER}")), "STATES", "{text}");
    }
    for (import, value) in [
        ("from .mid import c", "c.STATES"),
        ("from .mid import *", "c.STATES"),
        ("from . import mid", "mid.c.STATES"),
    ] {
        let models = format!("{import}{}", ORDER.replace("STATES", value));
        let view = Sources::new("18.0")
            .file("addons/order/first.py", "STATES = [('a', 'A')]\n")
            .file("addons/order/second.py", "STATES = [('b', 'B')]\n")
            .file("addons/order/mid.py", choice)
            .module("order", &["base"], &models)
            .view("order");
        assert_eq!(selection(&view), value, "{import}");
    }
}

#[test]
fn several_star_imports_give_no_constants() {
    let first = "from .first import *";
    let second = "from .second import *";
    let between = format!("{first}\nSTATES = [(STATES, 'A')]\n{second}{ORDER}");
    assert_eq!(state(&between), "[(STATES, 'A')]");
    let after = format!(
        "{first}{}{second}\nOrder.state = fields.Selection(STATES)\n",
        ORDER.replace("STATES", "[]")
    );
    assert_eq!(state(&after), "STATES");
}

#[test]
fn a_broken_file_gives_no_constants() {
    let read = |text: &str| {
        let view = Sources::new("18.0")
            .file("addons/order/broken.py", text)
            .module(
                "order",
                &["base"],
                &format!("from .broken import STATES{ORDER}"),
            )
            .view("order");
        selection(&view)
    };
    assert_eq!(read("STATES = [('a', 'A')]\n"), "[('a', 'A')]");
    for text in [
        "STATES = [\n    ('a', 'A'),\n    ('b', \n\nOTHER = 1\n",
        "STATES = [\n    ('a', 'A'),\n<<<<<<< HEAD\n    ('b', 'B'),\n=======\n]\n",
        "STATES = [('a', 'A')]\nif True\n    pass\n",
    ] {
        assert_eq!(read(text), "STATES", "{text}");
    }
}

#[test]
fn every_parameter_of_a_field_may_be_a_constant() {
    let view = Sources::new("18.0")
        .file(
            "addons/order/const.py",
            "MODEL = 'res.partner'\nHELP = 'Who'\n",
        )
        .module(
            "order",
            &["base"],
            "
from .const import HELP, MODEL

class Order(models.Model):
    _name = 'order'

    partner_id = fields.Many2one(MODEL, help=HELP, required=True)
",
        )
        .view("order");
    let field = model(&view, "order").field("partner_id").found().unwrap();
    let text = |name| field.argument(name).unwrap().to_string();
    assert_eq!(text("comodel_name"), "'res.partner'");
    assert_eq!(text("help"), "'Who'");
}

#[test]
fn starred_items_are_read_when_what_they_unpack_is_known() {
    let read = |constants: &str, item: &str| {
        let list = format!("[('n', 'New'), {item}, ('z', 'Last')]");
        state(&format!("{constants}{}", ORDER.replace("STATES", &list)))
    };
    let whole = "[('n', 'New'), ('a', 'A'), ('b', B), ('z', 'Last')]";
    assert_eq!(read("MORE = [('a', 'A'), ('b', B)]", "*MORE"), whole);
    assert_eq!(read("MORE = ('a', 'A'), ('b', B)", "*MORE"), whole);
    assert_eq!(read("MORE = {'a': 'A', 'b': B}", "*MORE.items()"), whole);
    assert_eq!(read("", "*[('a', 'A'), ('b', B)]"), whole);
    assert_eq!(read("MORE = []", "*MORE"), "[('n', 'New'), ('z', 'Last')]");
    for (constants, item) in [
        ("", "*MORE"),
        ("from .first import STATES as MORE", "*MORE"),
        ("MORE = [('a', 'A')]\nMORE.append(('b', 'B'))", "*MORE"),
        ("MORE = {'a': 'A'}\nMORE['b'] = 'B'", "*MORE.items()"),
        ("MORE = {'a': 'A', **OTHER}", "*MORE.items()"),
        ("MORE = {'a': 'A'}", "*MORE"),
        ("MORE = {'a': 'A'}", "*MORE.values()"),
        ("MORE = {'a': 'A'}", "*MORE.items(1)"),
        ("MORE = {'a': 'A'}", "*[(key, key) for key in MORE]"),
        ("MORE = [('a', 'A')]", "*MORE, *OTHER"),
    ] {
        let computed = format!("[('n', 'New'), {item}, ('z', 'Last')]");
        assert_eq!(read(constants, item), computed, "{constants}");
    }
}

/// The choices `[*MORE]` of a model whose class body starts with `body`.
fn unpacked(module: &str, body: &str) -> String {
    let order = ORDER.replace("STATES", "[*MORE]");
    let order = order.replace("    state", &format!("    {body}\n    state"));
    state(&format!("MORE = [('m', 'M')]\n{module}{order}"))
}

#[test]
fn a_class_body_that_may_set_a_name_hides_the_value_of_the_module() {
    assert_eq!(unpacked("", "MORE = [('o', 'O')]"), "[('o', 'O')]");
    assert_eq!(
        unpacked("", "MORE = [*MORE, ('o', 'O')]"),
        "[('m', 'M'), ('o', 'O')]"
    );
    assert_eq!(
        unpacked("", "for key in 'ab':\n        pass"),
        "[('m', 'M')]"
    );
    for body in [
        "from .first import STATES as MORE",
        "for key in 'ab':\n        MORE = [(key, key)]",
        "for MORE in []:\n        pass",
        "with open('x') as MORE:\n        pass",
        "while fields:\n        MORE += [('o', 'O')]",
        "if fields:\n        MORE = [('o', 'O')]",
        "try:\n        MORE = [('o', 'O')]\n    except ValueError:\n        pass",
    ] {
        assert_eq!(unpacked("", body), "[*MORE]", "{body}");
    }
}

#[test]
fn a_name_that_the_module_may_set_again_is_computed() {
    for module in [
        "for key in 'ab':\n    pass\nelse:\n    MORE = [('o', 'O')]",
        "while fields:\n    pass\nelse:\n    MORE = [('o', 'O')]",
        "if (MORE := [('o', 'O')]):\n    pass",
        "match [1]:\n    case [*MORE]:\n        pass",
        "class Other:\n    MORE += [('o', 'O')]",
        "class Other:\n    MORE = []\nclass Another:\n    MORE += [('o', 'O')]",
        "OLD = MORE\nfor key in 'ab':\n    MORE = [*OLD]\n    OLD = [('o', 'O')]",
    ] {
        assert_eq!(unpacked(module, "pass"), "[*MORE]", "{module}");
    }
    let own = "class Other:\n    MORE = []\n    MORE += [('o', 'O')]";
    assert_eq!(unpacked(own, "pass"), "[('m', 'M')]");
}

#[test]
fn the_right_side_is_read_before_any_name_is_set() {
    let swap = "OTHER = [('o', 'O')]\nMORE, OTHER = [*OTHER], [*MORE]\nMORE = OTHER";
    assert_eq!(unpacked(swap, "pass"), "[('m', 'M')]");
    let whole = "[('m', 'M'), ('o', 'O')]";
    let chain = "OTHER = MORE = [*MORE, ('o', 'O')]\nMORE = OTHER";
    assert_eq!(unpacked(chain, "pass"), whole);
    let chain = "MORE = OTHER = [*MORE, ('o', 'O')]\nMORE = OTHER";
    assert_eq!(unpacked(chain, "pass"), whole);
    assert_eq!(
        unpacked("", "MORE = OTHER = [*MORE, ('o', 'O')]; MORE = OTHER"),
        whole
    );
    assert_eq!(unpacked("", "OTHER, MORE = [], [*MORE]"), "[('m', 'M')]");
    assert_eq!(
        unpacked("", "MORE, OTHER = [], [*MORE]; MORE = OTHER"),
        "[('m', 'M')]"
    );
}

#[test]
fn values_made_of_values_do_not_grow_without_limit() {
    let mut sources = Sources::new("18.0").file("addons/order/c1.py", "STATES = ['long text']\n");
    for number in 2..40 {
        let text = format!(
            "from .c{} import STATES as S\nSTATES = [S, S, S, S]\n",
            number - 1
        );
        sources = sources.file(&format!("addons/order/c{number}.py"), &text);
    }
    let models = format!("from .c39 import STATES{ORDER}");
    let view = sources.module("order", &["base"], &models).view("order");
    let shown = selection(&view);
    assert!(shown.starts_with("[["), "{shown:.80}");
    assert!(shown.len() < 1_000_000);
}
