// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Writes what the library says about access for `tests/oracle/access.py`, which compares it with
//! a database of the real Odoo.
//!
//! See `tests/oracle/README.en.md` for how to run it.

use std::fs;
use std::path::PathBuf;

use om_struct::{AccessRole, Denial, Lookup, Operation, Outcome, Project, RecordFilter, View};

/// A string that Python reads back.
fn quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{}'", escaped.replace('\n', "\\n").replace('\t', "\\t"))
}

fn filter(view: &View, found: &RecordFilter) -> String {
    let all = |name: &str, parts: &[RecordFilter]| {
        let parts: Vec<_> = parts.iter().map(|part| filter(view, part)).collect();
        format!("('{name}', [{}])", parts.join(", "))
    };
    match found {
        RecordFilter::All => "('all',)".into(),
        RecordFilter::Nothing => "('nothing',)".into(),
        RecordFilter::Domain(record) => {
            let domain = record.get(view).unwrap().domain().unwrap();
            format!("('domain', {})", quoted(domain))
        }
        RecordFilter::And(parts) => all("and", parts),
        RecordFilter::Or(parts) => all("or", parts),
        RecordFilter::Parent {
            field,
            model,
            filter: inner,
        } => format!("('parent', '{field}', '{model}', {})", filter(view, inner)),
        other => panic!("{other:?}"),
    }
}

fn outcome(view: &View, found: &Outcome) -> String {
    match found {
        Outcome::Allowed(allowed) => filter(view, allowed),
        Outcome::Denied(Denial::NoGrant) => "('denied',)".into(),
        Outcome::Denied(Denial::Parent(model)) => format!("('denied', '{model}')"),
        Outcome::Denied(Denial::Creation(model)) => format!("('creation', '{model}')"),
        Outcome::Unknown => "('unknown',)".into(),
        other => panic!("{other:?}"),
    }
}

fn groups(view: &View) -> Vec<String> {
    let groups = view.groups();
    let lines = groups.iter().map(|group| {
        let implied = group.all_implied();
        let implied: Vec<_> = implied.iter().map(om_struct::GroupRef::xmlid).collect();
        let direct = group.implied();
        let direct: Vec<_> = direct.iter().map(|link| link.group().xmlid()).collect();
        let mut whole = group.all_implied();
        whole.push(*group);
        format!(
            "{}\t{}\t{}\t{}\t{}",
            group.xmlid(),
            implied.join(","),
            direct.join(","),
            !group.switches().is_empty(),
            whole.iter().all(|one| one.gaps().is_empty())
        )
    });
    lines.collect()
}

fn records(view: &View) -> Vec<String> {
    let lines = view.access_records().map(|record| {
        let operations = record.operations().iter().map(|one| one.name());
        let role = match record.role() {
            AccessRole::Grant => "grant",
            _ => "rule",
        };
        let is_known = record.is_active().is_some()
            && record.computed_operations().is_empty()
            && record.gaps().is_empty();
        [
            record.xmlid().unwrap_or("?").into(),
            role.into(),
            record.model().unwrap_or("?").into(),
            record.groups().collect::<Vec<_>>().join(","),
            operations.collect::<Vec<_>>().join(","),
            record.is_active().unwrap_or(true).to_string(),
            quoted(record.domain().unwrap_or_default()),
            is_known.to_string(),
        ]
        .join("\t")
    });
    lines.collect()
}

fn decisions(view: &View) -> Vec<String> {
    let groups = view.groups();
    let mut lines = Vec::new();
    for model in view.models() {
        for operation in Operation::ALL {
            for group in &groups {
                let decision = model.decision(operation, &[group.xmlid()]).unwrap();
                let is_certain = decision.gaps().is_empty();
                let answer = outcome(view, decision.outcome());
                let group = group.xmlid();
                lines.push(format!(
                    "{group}\t{}\t{operation}\t{is_certain}\t{answer}",
                    model.name()
                ));
            }
        }
    }
    lines
}

fn fields(view: &View) -> Vec<String> {
    let groups = view.groups();
    let mut lines = Vec::new();
    for model in view.models() {
        for field in model.fields() {
            let is_open = field.visibility() == om_struct::Visibility::Everyone;
            let is_certain = field.visibility_gaps().is_empty();
            if is_open && is_certain {
                continue;
            }
            let seen = groups.iter().map(om_struct::GroupRef::xmlid);
            let seen = seen.filter(|group| field.is_visible_to(&[group]).unwrap() == Some(true));
            let seen: Vec<_> = seen.collect();
            let (model, field) = (model.name(), field.name());
            lines.push(format!(
                "{model}\t{field}\t{is_certain}\t{}",
                seen.join(",")
            ));
        }
    }
    lines
}

#[test]
#[ignore = "needs a database of Odoo, see tests/oracle/access.sh"]
fn write_answers() {
    let directory = PathBuf::from(std::env::var("OM_STRUCT_ACCESS").unwrap());
    let odoo = std::env::var("OM_STRUCT_ODOO").unwrap();
    let addons = std::env::var("OM_STRUCT_ADDONS").unwrap_or_default();
    let addons = addons.split(':').filter(|path| !path.is_empty());
    let mut addons: Vec<_> = addons.map(PathBuf::from).collect();
    let installed = fs::read_to_string(directory.join("modules.txt")).unwrap();
    let installed: Vec<_> = installed.lines().collect();
    let everything = directory.join("addons/om_struct_all");
    fs::create_dir_all(&everything).unwrap();
    let manifest = format!("{{'depends': {installed:?}}}");
    fs::write(everything.join("__manifest__.py"), manifest).unwrap();
    addons.push(directory.join("addons"));
    let view = Project::open(odoo, addons).unwrap().snapshot();
    let view = view.view("om_struct_all").unwrap();
    assert!(matches!(view.group("base.group_user"), Lookup::Found(_)));
    let files = [
        ("groups.tsv", groups(&view)),
        ("records.tsv", records(&view)),
        ("decisions.tsv", decisions(&view)),
        ("fields.tsv", fields(&view)),
    ];
    for (name, lines) in files {
        fs::write(directory.join(name), lines.join("\n")).unwrap();
        println!("{name}: {} lines", lines.len());
    }
    for gap in view.access_gaps() {
        println!("{gap}");
    }
}
