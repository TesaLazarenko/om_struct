// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Domains of access records: the names in them, their operators and their form.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use om_struct::{Lookup, Version, View};
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_keyword};
use ruff_python_ast::{Expr, ExprName, Keyword, Operator};

use super::bindings::string;
use super::kinds::Kind;
use super::parsed;
use super::walker::{Walker, is_of_python};
use crate::perspective::Hint;
use crate::similar::similar;

/// What the domains of rules may name besides the functions below.
const GIVEN: [&str; 3] = ["user", "company_id", "company_ids"];
/// What Odoo lets an evaluated text call.
const FUNCTIONS: [&str; 32] = [
    "abs",
    "all",
    "any",
    "bool",
    "bytes",
    "chr",
    "dict",
    "divmod",
    "enumerate",
    "Exception",
    "filter",
    "float",
    "int",
    "isinstance",
    "len",
    "list",
    "map",
    "max",
    "min",
    "ord",
    "range",
    "reduce",
    "repr",
    "round",
    "set",
    "sorted",
    "str",
    "sum",
    "tuple",
    "unicode",
    "xrange",
    "zip",
];
const OPERATORS: [&str; 19] = [
    "=",
    "!=",
    "<",
    ">",
    "<=",
    ">=",
    "=?",
    "in",
    "not in",
    "like",
    "not like",
    "ilike",
    "not ilike",
    "=like",
    "=ilike",
    "child_of",
    "parent_of",
    "any",
    "not any",
];

/// The names of a text and the attributes that it reads.
#[derive(Default)]
struct Names<'a> {
    used: Vec<&'a ExprName>,
    /// Variables of comprehensions and parameters of lambdas.
    own: BTreeSet<&'a str>,
    attributes: Vec<&'a ruff_python_ast::ExprAttribute>,
    /// The groups in `user.has_group('…')`.
    groups: Vec<&'a str>,
}

impl<'a> Visitor<'a> for Names<'a> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        match expression {
            Expr::Name(name) if name.ctx.is_store() => {
                self.own.insert(&name.id);
            }
            Expr::Name(name) => self.used.push(name),
            Expr::Attribute(attribute) => self.attributes.push(attribute),
            Expr::Call(call) => {
                let method = call.func.as_attribute_expr();
                let is_question = method.is_some_and(|method| {
                    matches!(
                        &*method.attr,
                        "has_group" | "has_groups" | "user_has_groups"
                    )
                });
                let list = call.arguments.args.first().and_then(string);
                let groups = list.filter(|_| is_question).into_iter();
                let groups = groups.flat_map(|list| list.split(','));
                let groups = groups.map(|group| group.trim().trim_start_matches('!'));
                self.groups
                    .extend(groups.filter(|group| !matches!(*group, "" | ".")));
            }
            Expr::Lambda(lambda) => {
                let parameters = lambda.parameters.iter().flat_map(|all| all.iter());
                self.own
                    .extend(parameters.map(|parameter| parameter.name().as_str()));
            }
            _ => {}
        }
        walk_expr(self, expression);
    }
}

/// The names in an expression that nothing defines.
pub(super) fn unknown_names(expression: &Expr, is_known: impl Fn(&str) -> bool) -> Vec<String> {
    let mut names = Names::default();
    names.visit_expr(expression);
    let unknown = names.used.iter().map(|name| name.id.as_str());
    let unknown: BTreeSet<_> = unknown
        .filter(|name| !names.own.contains(name) && !FUNCTIONS.contains(name) && !is_known(name))
        .collect();
    unknown.into_iter().map(str::to_owned).collect()
}

impl<'a> Walker<'_, 'a, '_> {
    /// Why Odoo cannot use the domain of an access record, apart from names of fields.
    pub(super) fn problems_of_rule(&mut self, domain: &'a Expr) -> Vec<String> {
        let view = &self.check.seen.view;
        let version = view.snapshot().version();
        let has_time = version != Version::V19;
        let unknown = unknown_names(domain, |name| {
            GIVEN.contains(&name) || name == "time" && has_time || is_added(view, name)
        });
        let mut problems: Vec<_> = unknown
            .iter()
            .map(|name| {
                let instead = if name == "uid" {
                    "; write user.id"
                } else {
                    "; a domain may use user, company_id and company_ids"
                };
                format!("no name {name}{instead}")
            })
            .collect();
        let user = view.model("res.users").found();
        let user = user.map(|model| Kind::Records {
            model,
            is_self: false,
        });
        self.scope.layers.push(BTreeMap::from([("user", user)]));
        let mut names = Names::default();
        names.visit_expr(domain);
        for group in names.groups {
            let everywhere = self.check.seen.everything();
            if matches!(everywhere.group(group), Lookup::Absent) {
                problems.extend(self.check.missing_group(group));
            }
        }
        for attribute in names.attributes {
            let name = attribute.attr.as_str();
            if let Some(Kind::Records { model, .. }) = self.scope.kind(&attribute.value)
                && !is_of_python(name)
            {
                problems.extend(self.check.missing_member(&model, name));
            }
        }
        self.scope.layers.pop();
        form(domain, version, &mut problems);
        problems
    }
}

/// Whether a module adds the name by an override of `_eval_context`.
fn is_added(view: &View, name: &str) -> bool {
    let models = ["ir.rule", "ir.access"].into_iter();
    let methods =
        models.filter_map(|model| view.model(model).found()?.method("_eval_context").found());
    let mut overrides = methods.flat_map(|method| method.definitions());
    overrides.any(|step| {
        let path = step.location().path();
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut mention = Mention {
            name,
            is_found: false,
        };
        mention.visit_body(parsed(&text).suite());
        mention.is_found
    })
}

/// Looks for a name among strings and names of arguments.
struct Mention<'n> {
    name: &'n str,
    is_found: bool,
}

impl<'a> Visitor<'a> for Mention<'_> {
    fn visit_expr(&mut self, expression: &'a Expr) {
        self.is_found |= string(expression) == Some(self.name);
        walk_expr(self, expression);
    }

    fn visit_keyword(&mut self, keyword: &'a Keyword) {
        self.is_found |= keyword.arg.as_deref() == Some(self.name);
        walk_keyword(self, keyword);
    }
}

/// Checks the conditions of a domain and the signs between them.
fn form(domain: &Expr, version: Version, problems: &mut Vec<String>) {
    let choices: Vec<_> = match domain {
        Expr::If(choice) => vec![&*choice.body, &*choice.orelse],
        Expr::BoolOp(choice) => choice.values.iter().collect(),
        _ => {
            if let Some(missing @ 1..) = waiting_after(domain, Some(0), version, problems) {
                let noun = if missing == 1 {
                    "condition"
                } else {
                    "conditions"
                };
                problems.push(format!("{missing} more {noun} must follow the signs & | !"));
            }
            return;
        }
    };
    for choice in choices {
        form(choice, version, problems);
    }
}

fn is_sign(text: &str) -> bool {
    matches!(text, "&" | "|" | "!")
}

/// How many conditions the signs still wait for after this part of a domain, when so many were
/// expected before it; `None` when an item is not evident.
fn waiting_after(
    part: &Expr,
    before: Option<usize>,
    version: Version,
    problems: &mut Vec<String>,
) -> Option<usize> {
    let list = match part {
        Expr::List(list) => &list.elts,
        Expr::Tuple(list) => &list.elts,
        Expr::BinOp(sum) if sum.op == Operator::Add => {
            let between = waiting_after(&sum.left, before, version, problems);
            return waiting_after(&sum.right, between, version, problems);
        }
        Expr::If(choice) => {
            let first = waiting_after(&choice.body, before, version, problems);
            let second = waiting_after(&choice.orelse, before, version, problems);
            return first.filter(|_| first == second);
        }
        _ => return None,
    };
    let is_condition = match &**list {
        [field, operator, _] => {
            string(field).is_some_and(|name| !is_sign(name)) && string(operator).is_some()
        }
        _ => false,
    };
    if is_condition {
        problems.push("one condition is not a domain: write a list of them, [(…)]".to_owned());
        return None;
    }
    let mut waiting = before;
    for item in list {
        let condition = match item {
            Expr::Tuple(condition) => &condition.elts,
            Expr::List(condition) => &condition.elts,
            _ => {
                waiting = match string(item) {
                    Some("&" | "|") => waiting.map(|count| count.max(1) + 1),
                    Some("!") => waiting.map(|count| count.max(1)),
                    Some(other) => {
                        problems.push(format!("'{other}' is not a condition nor one of & | !"));
                        None
                    }
                    None => None,
                };
                continue;
            }
        };
        waiting = waiting.map(|count| count.saturating_sub(1));
        condition_of(condition, version, problems);
    }
    waiting
}

fn condition_of(condition: &[Expr], version: Version, problems: &mut Vec<String>) {
    if condition.iter().any(Expr::is_starred_expr) {
        return;
    }
    let [_, operator, value] = condition else {
        let parts = condition.len();
        problems.push(format!(
            "a condition has 3 parts, a field, an operator and a value, but here is {parts}"
        ));
        return;
    };
    let Some(operator) = string(operator) else {
        return;
    };
    if matches!(operator, "any" | "not any") {
        form(value, version, problems);
    }
    if !is_operator(operator, version) {
        let hint = Hint::similar(&similar(operator, OPERATORS.into_iter()));
        problems.push(format!("no operator '{operator}'{}", hint.tail()));
    }
    if operator == "access"
        && let Some(letter) = string(value)
        && !matches!(letter, "read" | "write" | "create" | "unlink")
    {
        problems.push(format!(
            "'access' needs read, write, create or unlink, not '{letter}'"
        ));
    }
}

fn is_operator(written: &str, version: Version) -> bool {
    // Capital letters are right until Odoo 20.
    let lower = written.to_lowercase();
    match if version < Version::V20 {
        &lower
    } else {
        written
    } {
        "<>" => version < Version::V20,
        "==" => version == Version::V19,
        "not =like" | "not =ilike" => version >= Version::V19,
        "access" => version >= Version::V20,
        operator => OPERATORS.contains(&operator),
    }
}
