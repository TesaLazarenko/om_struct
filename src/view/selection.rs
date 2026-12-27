// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Merging of `selection`, `selection_add` and `ondelete`.

use crate::member::FieldFacts;
use crate::value::Value;

/// Keys with labels.
type Choices = Vec<(Value, Value)>;

/// The choices after all extensions; the definition that wins stands first.
///
/// The result is computed as soon as one of its parts is.
pub(super) fn merged_selection(definitions: &[&FieldFacts]) -> Option<Value> {
    let mut merged: Option<Value> = None;
    for (position, facts) in definitions.iter().rev().enumerate() {
        if let Some(selection) = facts.argument("selection") {
            merged = Some(selection.clone());
        }
        let Some(added) = facts.argument("selection_add").filter(|_| position > 0) else {
            continue;
        };
        merged = merged.map(|merged| extended(&merged, added));
    }
    let merged = merged?;
    match choices(&merged) {
        Some(choices) => {
            let pairs = choices
                .into_iter()
                .map(|(key, label)| Value::Tuple(vec![key, label]));
            Some(Value::List(pairs.collect()))
        }
        None => Some(merged),
    }
}

/// What happens to records when a module with added choices is removed: `set null` unless a
/// definition says otherwise.
pub(super) fn merged_ondelete(definitions: &[&FieldFacts]) -> Option<Value> {
    let mut merged = Choices::new();
    let mut known: Vec<Value> = Vec::new();
    for facts in definitions.iter().rev() {
        if let Some(selection) = facts.argument("selection") {
            merged.clear();
            known = keys(&choices(selection).unwrap_or_default());
        }
        match facts.argument("ondelete") {
            Some(Value::Dict(items)) => items
                .iter()
                .for_each(|(key, action)| set(&mut merged, key, action)),
            Some(computed @ Value::Computed(_)) => return Some(computed.clone()),
            _ => {}
        }
        let added = facts.argument("selection_add").and_then(choices);
        for key in keys(&added.unwrap_or_default()) {
            let is_new = !known.contains(&key);
            if is_new && !merged.iter().any(|(other, _)| *other == key) {
                merged.push((key.clone(), Value::Str("set null".into())));
            }
            known.push(key);
        }
    }
    (!merged.is_empty()).then_some(Value::Dict(merged))
}

fn keys(choices: &Choices) -> Vec<Value> {
    choices.iter().map(|(key, _)| key.clone()).collect()
}

fn set(choices: &mut Choices, key: &Value, value: &Value) {
    match choices.iter_mut().find(|(known, _)| known == key) {
        Some(known) => known.1 = value.clone(),
        None => choices.push((key.clone(), value.clone())),
    }
}

fn extended(merged: &Value, added: &Value) -> Value {
    let (Some(old), Some(new)) = (choices(merged), choices(added)) else {
        return Value::Computed(format!("{merged} + {added}").into());
    };
    let label = |key: &Value| {
        let find = |choices: &Choices| {
            let found = choices.iter().find(|(known, _)| known == key);
            found
                .map(|(_, label)| label.clone())
                .filter(|label| *label != Value::None)
        };
        find(&new).or_else(|| find(&old)).unwrap_or(Value::None)
    };
    let pairs = merged_keys(&keys(&old), &keys(&new))
        .into_iter()
        .map(|key| {
            let label = label(&key);
            Value::Tuple(vec![key, label])
        });
    Value::List(pairs.collect())
}

/// `[('key', 'Label'), ('key',)]` as pairs; a choice without a label has `None`, a repeated key
/// keeps its place and takes the last label.
fn choices(value: &Value) -> Option<Choices> {
    let (Value::List(items) | Value::Tuple(items)) = value else {
        return None;
    };
    let mut found = Choices::new();
    for item in items {
        let (Value::Tuple(pair) | Value::List(pair)) = item else {
            return None;
        };
        match &pair[..] {
            [key, label] => set(&mut found, key, label),
            [key] => set(&mut found, key, &Value::None),
            _ => return None,
        }
    }
    Some(found)
}

/// The union of both lists in the order that `merge_sequences` of Odoo gives.
fn merged_keys(old: &[Value], new: &[Value]) -> Vec<Value> {
    let mut before: Vec<(&Value, Vec<&Value>)> = Vec::new();
    for keys in [old, new] {
        let previous = std::iter::once(None).chain(keys.iter().map(Some));
        for (key, previous) in keys.iter().zip(previous) {
            match before.iter_mut().find(|(known, _)| *known == key) {
                Some((_, needed)) => needed.extend(previous),
                None => before.push((key, previous.into_iter().collect())),
            }
        }
    }
    let mut seen = Vec::new();
    let mut result = Vec::new();
    for (key, _) in &before {
        visit(key, &before, &mut seen, &mut result);
    }
    result
}

fn visit<'k>(
    key: &'k Value,
    before: &[(&'k Value, Vec<&'k Value>)],
    seen: &mut Vec<&'k Value>,
    result: &mut Vec<Value>,
) {
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    let needed = before.iter().find(|(known, _)| *known == key);
    for other in needed.map_or(&[][..], |(_, needed)| needed) {
        visit(other, before, seen, result);
    }
    result.push(key.clone());
}

#[cfg(test)]
mod tests {
    use super::merged_keys;
    use crate::value::Value;

    fn merged(old: &str, new: &str) -> String {
        let keys = |text: &str| -> Vec<Value> {
            let keys = text.chars().map(|key| Value::Str(key.to_string().into()));
            keys.collect()
        };
        let merged = merged_keys(&keys(old), &keys(new));
        merged.iter().filter_map(Value::as_str).collect()
    }

    #[test]
    fn new_keys_keep_their_neighbours() {
        assert_eq!(merged("abc", "z"), "abcz");
        assert_eq!(merged("abc", "yc"), "abyc");
        assert_eq!(merged("abc", "axb"), "axbc");
        assert_eq!(merged("abc", "cxa"), "bcxa");
    }
}
