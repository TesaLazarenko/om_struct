// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Values written in the source: arguments of fields, defaults of parameters.

use std::fmt;
use std::sync::Arc;

use crate::text::Name;

/// Longer values are left as text: a value made of its own copies grows without limit.
pub(crate) const MAX_WEIGHT: usize = 200_000;

/// A value as it is written in the source. Only literals and the names that stand for them are
/// evaluated.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `None`.
    None,
    /// `True` or `False`.
    Bool(bool),
    /// An integer that fits into 64 bits.
    Int(i64),
    /// A floating point number.
    Float(f64),
    /// A string.
    Str(Name),
    /// A list.
    List(Vec<Value>),
    /// A tuple.
    Tuple(Vec<Value>),
    /// A dictionary in source order.
    Dict(Vec<(Value, Value)>),
    /// Anything that needs running code: the text of the expression.
    Computed(Name),
}

/// Values of names; a class has too few of them for a map.
#[derive(Clone, Debug)]
pub(crate) struct Attributes(Arc<[(Name, Value)]>);

impl Attributes {
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        let found = self.0.iter().find(|(known, _)| **known == *name);
        found.map(|(_, value)| value)
    }
}

impl FromIterator<(Name, Value)> for Attributes {
    fn from_iter<Items: IntoIterator<Item = (Name, Value)>>(items: Items) -> Self {
        Self(items.into_iter().collect())
    }
}

impl Value {
    /// The names in a list, tuple or single string; `None` when some of them are computed.
    pub(crate) fn names(&self) -> Option<Vec<Name>> {
        match self {
            Self::Str(name) if name.is_empty() => Some(Vec::new()),
            Self::Str(name) => Some(vec![name.clone()]),
            Self::List(items) | Self::Tuple(items) => items
                .iter()
                .map(|item| item.as_str().map(Name::from))
                .collect(),
            Self::Computed(_) => None,
            _ => Some(Vec::new()),
        }
    }

    /// The string, if the value is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    /// Whether the whole value is known, nested values included.
    #[must_use]
    pub fn is_literal(&self) -> bool {
        match self {
            Self::Computed(_) => false,
            Self::List(items) | Self::Tuple(items) => items.iter().all(Self::is_literal),
            Self::Dict(items) => items
                .iter()
                .all(|(key, value)| key.is_literal() && value.is_literal()),
            _ => true,
        }
    }

    /// Takes the characters and the items of the value from the budget; false when it is too small.
    pub(crate) fn fits(&self, budget: &mut usize) -> bool {
        let own = match self {
            Self::Str(text) | Self::Computed(text) => text.len(),
            _ => 1,
        };
        let Some(rest) = budget.checked_sub(own) else {
            return false;
        };
        *budget = rest;
        match self {
            Self::List(items) | Self::Tuple(items) => items.iter().all(|item| item.fits(budget)),
            Self::Dict(items) => items
                .iter()
                .all(|(key, value)| key.fits(budget) && value.fits(budget)),
            _ => true,
        }
    }

    /// The computed parts that are dotted names.
    pub(crate) fn computed_names(&self) -> Vec<Name> {
        let is_name =
            |character: char| character.is_alphanumeric() || matches!(character, '_' | '.');
        match self {
            Self::Computed(text) if text.chars().all(is_name) => vec![text.clone()],
            Self::List(items) | Self::Tuple(items) => {
                items.iter().flat_map(Self::computed_names).collect()
            }
            Self::Dict(items) => {
                let parts = items.iter().flat_map(|(key, value)| [key, value]);
                parts.flat_map(Self::computed_names).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Replaces computed parts by their values, as long as the budget allows.
    pub(crate) fn fill(&mut self, known: &[(Name, Arc<Self>)], budget: &mut usize) {
        match self {
            Self::Computed(text) => {
                let found = known.iter().find(|(name, _)| name == text);
                if let Some((_, value)) = found.filter(|(_, value)| value.fits(budget)) {
                    *self = (**value).clone();
                }
            }
            Self::List(items) | Self::Tuple(items) => {
                for item in items {
                    item.fill(known, budget);
                }
            }
            Self::Dict(items) => {
                for (key, value) in items {
                    key.fill(known, budget);
                    value.fill(known, budget);
                }
            }
            _ => {}
        }
    }

    /// Python truth of a known value.
    pub(crate) fn truth(&self) -> Option<bool> {
        match self {
            Self::None => Some(false),
            Self::Bool(flag) => Some(*flag),
            Self::Int(number) => Some(*number != 0),
            Self::Float(number) => Some(*number != 0.0),
            Self::Str(text) => Some(!text.is_empty()),
            Self::List(items) | Self::Tuple(items) => Some(!items.is_empty()),
            Self::Dict(items) => Some(!items.is_empty()),
            Self::Computed(_) => None,
        }
    }
}

/// Prints the value as Python source.
impl fmt::Display for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("None"),
            Self::Bool(true) => formatter.write_str("True"),
            Self::Bool(false) => formatter.write_str("False"),
            Self::Int(number) => write!(formatter, "{number}"),
            Self::Float(number) => write!(formatter, "{number:?}"),
            Self::Str(text) => write_string(formatter, text),
            Self::List(items) => {
                formatter.write_str("[")?;
                write_items(formatter, items)?;
                formatter.write_str("]")
            }
            Self::Tuple(items) => {
                formatter.write_str("(")?;
                write_items(formatter, items)?;
                formatter.write_str(if items.len() == 1 { ",)" } else { ")" })
            }
            Self::Dict(items) => write_dict(formatter, items),
            Self::Computed(text) => formatter.write_str(text),
        }
    }
}

fn write_items(formatter: &mut fmt::Formatter<'_>, items: &[Value]) -> fmt::Result {
    for (position, item) in items.iter().enumerate() {
        let separator = if position == 0 { "" } else { ", " };
        write!(formatter, "{separator}{item}")?;
    }
    Ok(())
}

fn write_dict(formatter: &mut fmt::Formatter<'_>, items: &[(Value, Value)]) -> fmt::Result {
    formatter.write_str("{")?;
    for (position, (key, value)) in items.iter().enumerate() {
        let separator = if position == 0 { "" } else { ", " };
        write!(formatter, "{separator}{key}: {value}")?;
    }
    formatter.write_str("}")
}

/// Quotes a string the way Python's `repr` chooses quotes.
fn write_string(formatter: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    write!(formatter, "{quote}")?;
    for character in text.chars() {
        match character {
            '\\' => formatter.write_str("\\\\")?,
            '\n' => formatter.write_str("\\n")?,
            '\r' => formatter.write_str("\\r")?,
            '\t' => formatter.write_str("\\t")?,
            other if other == quote => write!(formatter, "\\{quote}")?,
            other => write!(formatter, "{other}")?,
        }
    }
    write!(formatter, "{quote}")
}

/// One argument of a call.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Argument {
    /// The keyword, or the parameter that a positional argument fills. `None` when it is unknown.
    pub name: Option<Name>,
    /// The value.
    pub value: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_print_as_python() {
        let value = Value::Dict(vec![(
            Value::Str("it's".into()),
            Value::Tuple(vec![Value::Float(1.0), Value::None, Value::Bool(true)]),
        )]);
        assert_eq!(value.to_string(), r#"{"it's": (1.0, None, True)}"#);
        assert_eq!(Value::Tuple(vec![Value::Int(-1)]).to_string(), "(-1,)");
        assert_eq!(Value::Str("a'\"\n".into()).to_string(), r#"'a\'"\n'"#);
    }

    #[test]
    fn a_container_with_a_computed_item_is_not_a_literal() {
        let value = Value::List(vec![Value::Int(1), Value::Computed("_('x')".into())]);
        assert!(!value.is_literal());
        assert_eq!(value.truth(), Some(true));
    }
}
