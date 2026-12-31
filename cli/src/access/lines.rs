// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! One line about an access record, a group or a field for some users only.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use om_struct::{
    AccessRef, AccessRole, FieldRef, Gap, GroupRef, MemberContent, MemberDefinitionRef, Operation,
    RecordDefinitionRef, RecordFilter, Visibility,
};

use crate::listing::lines_of;
use crate::perspective::Perspective;

const DEVELOPERS: &str = "base.group_no_one";

/// The columns that an answer does not need, because it is about one model or one group.
#[derive(Clone, Copy)]
pub(crate) struct Columns {
    pub(crate) has_model: bool,
    pub(crate) has_groups: bool,
}

/// `read write  sales_team.group_sale_salesman  only [...]  sale.rule  file:5-9`.
pub(crate) fn record_line(
    seen: &Perspective<'_>,
    record: &AccessRef<'_>,
    columns: Columns,
) -> String {
    let mut line = Vec::new();
    if columns.has_model {
        line.push(record.model().unwrap_or("not certain").to_owned());
    }
    line.push(operations(record));
    if columns.has_groups && record.role() != AccessRole::GlobalRule {
        let groups: Vec<_> = record.groups().collect();
        line.push(if groups.is_empty() {
            "everyone".to_owned()
        } else {
            groups.join(", ")
        });
    }
    let chooses_records = record.role() != AccessRole::Grant
        || seen.view.snapshot().version().has_joint_access_model();
    if chooses_records {
        line.push(records(record));
    }
    match record.is_active() {
        Some(true) => {}
        Some(false) => line.push("inactive".to_owned()),
        None => line.push("active is computed, not certain".to_owned()),
    }
    line.push(record.xmlid().unwrap_or("without an id").to_owned());
    let definitions = record.definitions();
    let modules = modules(&definitions);
    if modules.len() > 1 {
        line.push(format!("[{}]", modules.join(" > ")));
    }
    let places = definitions.iter().map(|step| seen.lines(&step.extent()));
    line.extend(places);
    line.join("  ")
}

/// `read write (create not certain)`, or `nothing`.
fn operations(record: &AccessRef<'_>) -> String {
    let names = |operations: &[Operation]| {
        let names = operations.iter().map(ToString::to_string);
        names.collect::<Vec<_>>().join(" ")
    };
    let (known, computed) = (record.operations(), record.computed_operations());
    match (known.is_empty(), computed.is_empty()) {
        (true, true) => "nothing".to_owned(),
        (false, true) => names(known),
        (true, false) => format!("({} not certain)", names(computed)),
        (false, false) => format!("{} ({} not certain)", names(known), names(computed)),
    }
}

/// `all records`, `no records` or `only DOMAIN`.
fn records(record: &AccessRef<'_>) -> String {
    match record.filter() {
        RecordFilter::All => "all records".to_owned(),
        RecordFilter::Nothing => "no records".to_owned(),
        _ => format!("only {}", on_one_line(record.domain().unwrap_or_default())),
    }
}

/// The domain without comments and line breaks; texts in it stay as they are.
fn on_one_line(domain: &str) -> String {
    let mut line = String::new();
    let mut quote = None;
    let mut letters = domain.chars();
    while let Some(letter) = letters.next() {
        match quote {
            Some(end) => {
                line.push(letter);
                if letter == '\\' {
                    line.extend(letters.next());
                } else if letter == end {
                    quote = None;
                }
            }
            None if letter == '#' => {
                letters.by_ref().find(|letter| *letter == '\n');
                line.push(' ');
            }
            None if letter.is_whitespace() => line.push(' '),
            None => {
                line.push(letter);
                quote = matches!(letter, '\'' | '"').then_some(letter);
            }
        }
        if quote.is_none() && line.ends_with("  ") {
            line.pop();
        }
    }
    line.trim().to_owned()
}

/// The modules that change a record, the last one first.
pub(crate) fn modules<'v>(definitions: &[RecordDefinitionRef<'v>]) -> Vec<&'v str> {
    let mut found = Vec::new();
    for step in definitions {
        let module = step.module().name();
        if !found.contains(&module) {
            found.push(module);
        }
    }
    found
}

/// `"Sales / Administrator"`.
pub(crate) fn quoted_name(group: &GroupRef<'_>) -> String {
    format!("\"{}\"", group.full_name())
}

/// The modules of a group and its place, the last one or the last one in a module.
pub(crate) fn group_place(
    seen: &Perspective<'_>,
    group: &GroupRef<'_>,
    from: Option<&str>,
) -> Option<String> {
    let definitions = group.definitions();
    let mut steps = definitions.iter();
    let step = steps.find(|step| from.is_none_or(|from| step.module().name() == from))?;
    let modules = modules(&definitions).join(" > ");
    Some(format!("[{modules}]  {}", seen.lines(&step.extent())))
}

/// `base.group_user except base.group_portal`.
pub(crate) fn who(visibility: &Visibility) -> String {
    match visibility {
        Visibility::Everyone => "everyone who can read the model".to_owned(),
        Visibility::Nobody => "nobody, only the superuser".to_owned(),
        Visibility::Groups { any_of, none_of } => {
            let mut text = if any_of.is_empty() {
                "everyone".to_owned()
            } else {
                any_of.join(", ")
            };
            if !none_of.is_empty() {
                let _ = write!(text, " except {}", none_of.join(", "));
            }
            if any_of.iter().any(|group| &**group == DEVELOPERS) {
                let _ = write!(text, "; {DEVELOPERS} only in developer mode");
            }
            text
        }
        _ => "not certain".to_owned(),
    }
}

/// The definitions that write `groups` of a field, the one that wins first.
pub(crate) fn writers<'v>(field: &FieldRef<'v>) -> Vec<MemberDefinitionRef<'v>> {
    let mut field = *field;
    let mut passed = Vec::new();
    loop {
        let found: Vec<_> = field.definitions().filter(writes_groups).collect();
        if !found.is_empty() {
            return found;
        }
        passed.push((field.model().name().to_owned(), field.name().to_owned()));
        // A related field takes the groups of the field that it leads to.
        let related = field.related_field();
        let is_passed = |related: &FieldRef<'_>| {
            let mut passed = passed.iter();
            passed.any(|(model, name)| model == related.model().name() && name == related.name())
        };
        match related.filter(|related| !is_passed(related)) {
            Some(related) => field = related,
            None => return field.definitions().last().into_iter().collect(),
        }
    }
}

/// Whether the definition itself passes `groups`.
pub(crate) fn writes_groups(step: &MemberDefinitionRef<'_>) -> bool {
    match step.content() {
        MemberContent::Field(facts) => {
            let mut arguments = facts.arguments().iter();
            arguments.any(|argument| argument.name.as_deref() == Some("groups"))
        }
        _ => false,
    }
}

/// `margin  base.group_user  file:10-10`.
pub(crate) fn field_line(seen: &Perspective<'_>, field: &FieldRef<'_>) -> String {
    let place = writers(field)
        .first()
        .map_or_else(String::new, |step| lines_of(seen, step));
    format!("{}  {}  {place}", field.name(), who(&field.visibility()))
}

fn is_in_code(gap: &Gap) -> bool {
    matches!(gap, Gap::AccessInCode { .. })
}

/// `, but code decides too` for an answer that such methods may change.
pub(crate) fn but_code(gaps: &[Gap]) -> &'static str {
    if gaps.iter().any(is_in_code) {
        ", but code decides too"
    } else {
        ""
    }
}

/// The part about the methods that decide about access.
pub(crate) fn decided_in_code(seen: &Perspective<'_>, gaps: &[Gap]) -> String {
    let methods = gaps.iter().filter(|gap| is_in_code(gap));
    let sorted: BTreeSet<_> = methods.filter_map(|gap| method_line(seen, gap)).collect();
    let lines: Vec<_> = sorted.into_iter().collect();
    part("decided in code too, look at it:", &lines)
}

/// The part about all other reasons, by file and line.
pub(crate) fn not_certain(seen: &Perspective<'_>, gaps: &[Gap]) -> String {
    let others = gaps.iter().filter(|gap| !is_in_code(gap));
    let sorted: BTreeSet<_> = others
        .map(|gap| {
            let path = gap.path().map(|path| seen.path(path));
            (path, gap.line(), seen.reason(gap))
        })
        .collect();
    let lines: Vec<_> = sorted.into_iter().map(|(_, _, reason)| reason).collect();
    part("not certain:", &lines)
}

/// `_check_access  hr  file:1162-1170`.
fn method_line(seen: &Perspective<'_>, gap: &Gap) -> Option<String> {
    let (class, method) = (gap.class()?, gap.method()?);
    let class = seen.view.snapshot().definition_of(class)?;
    let module = class.module().map_or("odoo", |module| module.name());
    let place = lines_of(seen, &class.member(method)?);
    Some(format!("{method}  {module}  {place}"))
}

/// A part of an answer with an empty line before it; nothing when it has no lines.
pub(crate) fn part(title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let lines: Vec<_> = lines.iter().map(|line| format!("  {line}\n")).collect();
    format!("\n{title}\n{}", lines.concat())
}
