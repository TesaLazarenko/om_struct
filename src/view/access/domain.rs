// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Domains of access records.

use super::Operation;
use crate::text::Name;
use crate::value::Value;

/// `[]` and `[(1, '=', 1)]`.
pub(super) fn is_everything(domain: &Value) -> bool {
    items(domain).is_some_and(<[Value]>::is_empty) || is_number_equality(domain, 1)
}

/// `[(0, '=', 1)]`.
pub(super) fn is_nothing(domain: &Value) -> bool {
    is_number_equality(domain, 0)
}

fn is_number_equality(domain: &Value, number: i64) -> bool {
    let Some([condition]) = items(domain) else {
        return false;
    };
    let expected = [Value::Int(number), Value::Str("=".into()), Value::Int(1)];
    items(condition).is_some_and(|parts| *parts == expected)
}

fn items(value: &Value) -> Option<&[Value]> {
    match value {
        Value::List(items) | Value::Tuple(items) => Some(items),
        _ => None,
    }
}

/// `('field', 'access', 'read')` conditions of a domain.
pub(super) fn access_conditions(domain: &Value) -> Vec<(Name, Operation)> {
    let conditions = items(domain).into_iter().flatten();
    let mut found = Vec::new();
    for condition in conditions.filter_map(access_condition) {
        if !found.contains(&condition) {
            found.push(condition);
        }
    }
    found
}

fn access_condition(condition: &Value) -> Option<(Name, Operation)> {
    match items(condition)? {
        [
            Value::Str(field),
            Value::Str(operator),
            Value::Str(operation),
        ] if &**operator == "access" => Some((field.clone(), Operation::from_name(operation)?)),
        _ => None,
    }
}

/// Whether a domain allows nothing when some `access` conditions are false, whatever the others
/// are. `is_closed` tells it about one condition.
pub(super) fn is_closed(domain: &Value, is_closed: &impl Fn(&str, Operation) -> bool) -> bool {
    let Some(items) = items(domain) else {
        return false;
    };
    // The domain is a prefix form, so it is read from the end.
    let mut values: Vec<Option<bool>> = Vec::new();
    for item in items.iter().rev() {
        let value = match item.as_str() {
            Some("!") => values.pop().flatten().map(|value| !value),
            Some("&") => and(values.pop().flatten(), values.pop().flatten()),
            Some("|") => {
                let [first, second] = [values.pop().flatten(), values.pop().flatten()];
                let not = |value: Option<bool>| value.map(|value| !value);
                not(and(not(first), not(second)))
            }
            _ => match access_condition(item) {
                Some((field, operation)) if is_closed(&field, operation) => Some(false),
                _ if is_nothing(&Value::List(vec![item.clone()])) => Some(false),
                _ if is_everything(&Value::List(vec![item.clone()])) => Some(true),
                _ => None,
            },
        };
        values.push(value);
    }
    values.contains(&Some(false))
}

fn and(first: Option<bool>, second: Option<bool>) -> Option<bool> {
    match (first, second) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}
