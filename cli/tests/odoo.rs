// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The program over the sources of the real Odoo.
//!
//! See `tests/oracle/README.en.md` for how to run these tests.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::thread;

use om_struct::{Project, View};
use om_struct_cli::run;

/// Every such model is asked about.
const STEP: usize = 40;
/// At most this many problems: about a tenth more than when this was written and all were read.
const PROBLEMS_AT_MOST: [(&str, usize); 4] =
    [("17.0", 115), ("18.0", 150), ("19.0", 125), ("20.0", 105)];

#[cfg(test)]
fn sources(version: &str) -> PathBuf {
    let folder = std::env::var_os("OM_STRUCT_ODOO_SOURCES");
    PathBuf::from(folder.expect("OM_STRUCT_ODOO_SOURCES")).join(version)
}

fn ask(odoo: &Path, words: &[&str]) -> String {
    let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
    let output = run(&[words, vec!["--odoo=.".to_owned()]].concat(), odoo, None);
    assert!(output.code < 2, "{}", output.text);
    output.text
}

/// The names that a list has.
fn listed(odoo: &Path, command: &str, model: &str) -> BTreeSet<String> {
    let text = ask(odoo, &[command, model]);
    let names = text.lines().filter_map(|line| {
        let line = line.split_once("  ").map_or(line, |(name, _)| name);
        let name = line.split('(').next()?;
        Some(name.rsplit(' ').next()?.to_owned())
    });
    names.collect()
}

#[cfg(test)]
fn members(view: &View, command: &str, model: &str) -> BTreeSet<String> {
    let model = view.model(model).found().unwrap();
    if command == "field" {
        let fields = model.fields();
        fields.map(|field| field.name().to_owned()).collect()
    } else {
        let methods = model.methods();
        methods.map(|method| method.name().to_owned()).collect()
    }
}

#[cfg(test)]
fn lists_are_complete(version: &str) {
    let odoo = sources(version);
    let none: [&Path; 0] = [];
    let view = Project::open(&odoo, none).unwrap().snapshot().view_all();
    let models: Vec<_> = view.models().map(|model| model.name()).collect();
    let asked: Vec<_> = models.into_iter().step_by(STEP).collect();
    assert!(asked.len() > 20, "{}", asked.len());
    for command in ["field", "method"] {
        let common = listed(&odoo, command, "base");
        let check = |model: &&str| {
            let mut shown = listed(&odoo, command, model);
            shown.extend(common.iter().cloned());
            let all = members(&view, command, model);
            let lost: Vec<_> = all.difference(&shown).collect();
            assert!(lost.is_empty(), "{version} {command} {model}: {lost:?}");
        };
        let check = &check;
        thread::scope(|scope| {
            for part in asked.chunks(asked.len().div_ceil(4)) {
                scope.spawn(move || part.iter().for_each(check));
            }
        });
    }
}

#[test]
#[ignore = "needs the sources of Odoo"]
fn odoo_lists_have_every_field_and_method() {
    for (version, _) in PROBLEMS_AT_MOST {
        lists_are_complete(version);
    }
}

#[test]
#[ignore = "needs the sources of Odoo"]
fn odoo_itself_has_few_problems() {
    for (version, most) in PROBLEMS_AT_MOST {
        let text = ask(&sources(version), &["check"]);
        let counts = text.lines().filter_map(|line| {
            let (count, _) = line.split_once(" problem")?;
            count.rsplit(' ').next()?.parse::<usize>().ok()
        });
        let found: usize = counts.sum();
        assert!((most / 2..=most).contains(&found), "{version}: {found}");
    }
}
