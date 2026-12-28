// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which modules exist and in what order they are loaded.

use std::os::unix::fs::symlink;
use std::path::PathBuf;

use om_struct::{AutoInstall, Error, Problem, Project, Unavailability, Version};

use crate::sources::{Sources, answer};

fn order(sources: &Sources) -> Vec<String> {
    let snapshot = sources.snapshot();
    let names = snapshot.modules().map(|module| module.name().to_owned());
    names.collect()
}

fn reason(sources: &Sources, module: &str) -> Option<Unavailability> {
    let snapshot = sources.snapshot();
    snapshot.module(module).unwrap().unavailability().cloned()
}

#[test]
fn modules_are_sorted_by_depth_and_name() {
    let sources = Sources::new("18.0")
        .module("zebra", &["base"], "")
        .module("apple", &["zebra"], "")
        .module("berry", &["base"], "");
    assert_eq!(order(&sources), ["base", "berry", "zebra", "apple"]);
}

#[test]
fn test_modules_follow_their_last_dependency_since_19() {
    let write = |version| {
        Sources::new(version)
            .module("first", &["base"], "")
            .module("second", &["base"], "")
            .module("test_first", &["first"], "")
    };
    assert_eq!(
        order(&write("18.0")),
        ["base", "first", "second", "test_first"]
    );
    assert_eq!(
        order(&write("19.0")),
        ["base", "first", "test_first", "second"]
    );
}

#[test]
fn empty_depends_mean_base_since_19() {
    let depends = |version| {
        let snapshot = Sources::new(version).manifest("alone", "{}").snapshot();
        let alone = snapshot.module("alone").unwrap();
        let names: Vec<_> = alone.depends().map(str::to_owned).collect();
        let sees_base = snapshot.view("alone").unwrap().modules().count() == 2;
        (names, sees_base)
    };
    assert_eq!(depends("18.0"), (vec![], true));
    assert_eq!(depends("19.0"), (vec!["base".to_owned()], true));
}

#[test]
fn the_first_directory_wins() {
    let sources = Sources::new("18.0")
        .manifest("twin", "{'depends': ['base']}")
        .file("other/twin/__manifest__.py", "{}");
    let directories = [sources.path("other"), sources.path("addons")];
    let snapshot = Project::open(sources.odoo(), &directories)
        .unwrap()
        .snapshot();
    let used = sources.path("other/twin");
    assert_eq!(snapshot.module("twin").unwrap().path(), used);
    let ignored = sources.path("addons/twin");
    let name = "twin".into();
    let expected = Problem::DuplicateModule {
        name,
        used,
        ignored,
    };
    assert_eq!(snapshot.problems(), [expected]);
}

#[test]
fn modules_that_odoo_does_not_load() {
    let sources = Sources::new("18.0")
        .manifest("switched_off", "{'installable': False}")
        .manifest("foreign", "{'version': '17.0.1.0.0'}")
        .manifest("own", "{'version': '18.0.1.0.0'}")
        .manifest("short", "{'version': '1.0'}")
        .manifest("left", "{'depends': ['right']}")
        .manifest("right", "{'depends': ['left']}")
        .manifest("needs_left", "{'depends': ['left']}")
        .manifest("needs_nothing", "{'depends': ['nothing']}");
    let foreign = Unavailability::ForeignVersion("17.0.1.0.0".into());
    assert_eq!(
        reason(&sources, "switched_off"),
        Some(Unavailability::NotInstallable)
    );
    assert_eq!(reason(&sources, "foreign"), Some(foreign));
    assert_eq!(reason(&sources, "own"), None);
    assert_eq!(reason(&sources, "short"), None);
    assert_eq!(reason(&sources, "left"), Some(Unavailability::Cycle));
    assert_eq!(reason(&sources, "right"), Some(Unavailability::Cycle));
    let dependency = |name: &str| Some(Unavailability::Dependency(name.into()));
    assert_eq!(reason(&sources, "needs_left"), dependency("left"));
    assert_eq!(reason(&sources, "needs_nothing"), dependency("nothing"));
    assert_eq!(sources.snapshot().problems().len(), 6);
}

#[test]
fn a_manifest_that_cannot_be_read_gives_an_error_with_its_place() {
    let sources = Sources::new("18.0")
        .manifest("empty", "")
        .manifest("starred", "{'depends': [*['base'], 'order']}")
        .manifest("broken", "{\n    'depends': [,\n}");
    let snapshot = sources.snapshot();
    let error = |module| snapshot.view(module).unwrap_err().to_string();
    let empty = sources.path("addons/empty/__manifest__.py");
    let expected = format!(
        "{}:1: the file must hold one dictionary literal",
        empty.display()
    );
    assert_eq!(error("empty"), expected);
    assert!(
        error("broken").contains("__manifest__.py:2: "),
        "{}",
        error("broken")
    );
    assert!(error("starred").contains("`depends` must be a list of module names"));
    assert_eq!(snapshot.problems().len(), 3);
    assert_eq!(snapshot.modules().count(), 1);
    let unknown = Error::UnknownModule {
        name: "nothing".into(),
    };
    assert_eq!(snapshot.view("nothing").unwrap_err(), unknown);
}

#[test]
fn automatic_installation() {
    let snapshot = Sources::new("18.0")
        .manifest("never", "{'depends': ['base']}")
        .manifest(
            "after_all",
            "{'depends': ['base', 'never'], 'auto_install': True}",
        )
        .manifest(
            "after_one",
            "{'depends': ['base', 'never'], 'auto_install': ['never']}",
        )
        .snapshot();
    let auto_install = |name| snapshot.module(name).unwrap().auto_install().clone();
    let when = |names: &[&str]| AutoInstall::When(names.iter().map(|&name| name.into()).collect());
    assert_eq!(auto_install("never"), AutoInstall::No);
    assert_eq!(auto_install("after_all"), when(&["base", "never"]));
    assert_eq!(auto_install("after_one"), when(&["never"]));
}

#[test]
fn an_installed_package_has_all_modules_inside_the_package() {
    let sources = Sources::new("18.0").file("odoo/odoo/addons/sale/__manifest__.py", "{}");
    let project = Project::open(sources.odoo(), Vec::<String>::new()).unwrap();
    assert_eq!(project.snapshot().modules().count(), 2);
    let sources = sources.file("odoo/addons/crm/__manifest__.py", "{}");
    let project = Project::open(sources.odoo(), Vec::<String>::new()).unwrap();
    assert_eq!(project.snapshot().modules().count(), 3);
}

#[test]
fn directories_that_cannot_be_opened() {
    let sources = Sources::new("16.0");
    let open = |odoo: &str, addons: &str| {
        Project::open(sources.path(odoo), [sources.path(addons)]).unwrap_err()
    };
    assert!(
        matches!(open("odoo", "odoo"), Error::UnsupportedVersion { version, .. } if &*version == "16.0")
    );
    assert!(matches!(open("odoo/odoo", "odoo"), Error::NotOdoo { .. }));
    let sources = Sources::new("18.0");
    let error = Project::open(sources.odoo(), [sources.path("nowhere")]).unwrap_err();
    assert!(matches!(error, Error::UnreadableDirectory { .. }));
}

#[test]
fn sources_read_by_the_rules_of_a_named_version() {
    let release = "version_info = ('saas~18', 3, 0, 'final', 0, '')\n";
    let sources = Sources::new("18.0")
        .file("odoo/odoo/release.py", release)
        .module("sale", &["base"], "");
    let unsupported = Project::open(sources.odoo(), [sources.path("addons")]).unwrap_err();
    assert!(matches!(unsupported, Error::UnsupportedVersion { .. }));
    let named = Version::from_series("18.0").unwrap();
    let mut project = Project::open_as(sources.odoo(), [sources.path("addons")], named).unwrap();
    assert_eq!(project.version(), named);
    let view = project.snapshot().view("sale").unwrap();
    assert_eq!(answer(view.model("res.partner")), "found");
    let _with_crm = sources.module("crm", &["base"], "");
    project.refresh().unwrap();
    assert_eq!(project.version(), named);
    assert!(project.snapshot().module("crm").is_some());
}

#[test]
fn the_module_of_a_file() {
    let sources = Sources::new("18.0")
        .module("sale", &["base"], "")
        .module("sale_stock", &["sale"], "")
        .file("addons/sale/tests/test_sale.py", "");
    symlink(sources.path("addons/sale"), sources.path("link")).unwrap();
    let snapshot = sources.snapshot();
    let owner = |path: &str| {
        let module = snapshot.module_of(sources.path(path));
        module.map(|module| module.name().to_owned())
    };
    assert_eq!(owner("addons/sale/models.py").as_deref(), Some("sale"));
    assert_eq!(
        owner("addons/sale/tests/test_sale.py").as_deref(),
        Some("sale")
    );
    assert_eq!(owner("addons/sale_stock").as_deref(), Some("sale_stock"));
    assert_eq!(owner("link/models.py").as_deref(), Some("sale"));
    assert_eq!(
        owner("addons/sale/../sale_stock/models.py").as_deref(),
        Some("sale_stock")
    );
    assert_eq!(owner("addons"), None);
}

#[test]
fn a_module_with_two_names_owns_its_files_under_the_last_one() {
    let sources = Sources::new("18.0").module("sale", &["base"], "");
    for name in ["a_sale", "z_sale"] {
        symlink("sale", sources.path("addons").join(name)).unwrap();
    }
    let snapshot = sources.snapshot();
    for path in ["addons/a_sale/models.py", "addons/sale/models.py"] {
        let module = snapshot.module_of(sources.path(path)).unwrap();
        assert_eq!(module.name(), "z_sale");
    }
}

#[test]
fn the_module_of_a_removed_file() {
    let sources = Sources::new("18.0").module("sale", &["base"], "");
    symlink(sources.path("addons/sale"), sources.path("link")).unwrap();
    let current = std::env::current_dir().unwrap();
    let up: PathBuf = current.components().skip(1).map(|_| "..").collect();
    let absolute = sources.path("addons/sale/old/removed.py");
    let relative = up.join(absolute.strip_prefix("/").unwrap());
    let snapshot = sources.snapshot();
    for path in [absolute, relative, sources.path("link/removed.py")] {
        let module = snapshot.module_of(&path).map(|module| module.name());
        assert_eq!(module, Some("sale"), "{}", path.display());
    }
}

#[test]
fn a_directory_without_modules_is_a_problem() {
    let sources = Sources::new("18.0")
        .file("clones/sale/sale_extra/__manifest__.py", "{}")
        .file("clones/README.md", "");
    let problems = |path: &str| {
        let project = Project::open(sources.odoo(), [sources.path(path)]).unwrap();
        project.snapshot().problems()
    };
    assert_eq!(problems("clones/sale"), []);
    for path in ["clones", "clones/sale/sale_extra"] {
        let expected = Problem::NoModules {
            path: sources.path(path),
        };
        assert_eq!(problems(path), [expected]);
    }
}
