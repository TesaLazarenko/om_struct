// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Expressions to values and texts.

use ruff_python_ast::{Expr, ExprCall, ExprDict, Number, Operator, UnaryOp};
use rustc_hash::FxHashMap;

use super::facts::CallFacts;
use super::source_text::SourceText;
use crate::text::Name;
use crate::value::{Argument, Value};

/// Deeper expressions are left as text, so that no source can exhaust the stack.
pub(super) const MAX_DEPTH: u32 = 100;

/// Names with known values: those of a class body, then those of its module.
#[derive(Clone, Copy, Default)]
pub(super) struct Scope<'s> {
    pub(super) body: Option<&'s FxHashMap<Name, Value>>,
    pub(super) module: Option<&'s FxHashMap<Name, Value>>,
}

impl<'s> Scope<'s> {
    fn value(self, name: &str) -> Option<&'s Value> {
        let own = self.body.and_then(|names| names.get(name));
        own.or_else(|| self.module.and_then(|names| names.get(name)))
            .filter(|value| !matches!(value, Value::Computed(_)))
    }
}

pub(super) fn evaluate(source: &SourceText<'_>, expression: &Expr, scope: Scope<'_>) -> Value {
    let evaluator = Evaluator {
        source,
        scope,
        unpacks: true,
    };
    evaluator.value(expression, 0)
}

/// The value in a file that is not run but read by `ast.literal_eval`: it refuses `*`.
pub(super) fn evaluate_literal(source: &SourceText<'_>, expression: &Expr) -> Value {
    let evaluator = Evaluator {
        source,
        scope: Scope::default(),
        unpacks: false,
    };
    evaluator.value(expression, 0)
}

/// The facts of a call of a dotted name; `None` for calls of anything else.
pub(super) fn call_facts(
    source: &SourceText<'_>,
    call: &ExprCall,
    scope: Scope<'_>,
) -> Option<CallFacts> {
    let callee = source.dotted_name(&call.func)?;
    let (arguments, has_unpack) = arguments(source, call, scope);
    let names = arguments
        .iter()
        .flat_map(|argument| argument.value.computed_names());
    Some(CallFacts {
        callee,
        outer: names.collect(),
        arguments: arguments.into(),
        has_unpack,
    })
}

/// The arguments of a call and whether `*` or `**` hides some more.
pub(super) fn arguments(
    source: &SourceText<'_>,
    call: &ExprCall,
    scope: Scope<'_>,
) -> (Vec<Argument>, bool) {
    let positional = call.arguments.args.iter();
    let mut has_unpack = positional.clone().any(Expr::is_starred_expr);
    let positional = positional
        .take_while(|argument| !argument.is_starred_expr())
        .map(|argument| Argument {
            name: None,
            value: evaluate(source, argument, scope),
        });
    let mut arguments: Vec<_> = positional.collect();
    for keyword in &call.arguments.keywords {
        let value = evaluate(source, &keyword.value, scope);
        if let Some(name) = &keyword.arg {
            let name = Some(source.name(name.as_str()));
            arguments.push(Argument { name, value });
        } else if let Some(unpacked) = named_arguments(value) {
            arguments.extend(unpacked);
        } else {
            has_unpack = true;
        }
    }
    (arguments, has_unpack)
}

/// The arguments that `**{'name': value}` passes, if the dictionary is known.
fn named_arguments(value: Value) -> Option<Vec<Argument>> {
    let Value::Dict(items) = value else {
        return None;
    };
    let arguments = items.into_iter().map(|(key, value)| {
        let name = Some(key.as_str()?.into());
        Some(Argument { name, value })
    });
    arguments.collect()
}

struct Evaluator<'s, 't> {
    source: &'s SourceText<'t>,
    scope: Scope<'s>,
    /// Whether `*` in a list is followed.
    unpacks: bool,
}

impl Evaluator<'_, '_> {
    fn value(&self, expression: &Expr, depth: u32) -> Value {
        if depth > MAX_DEPTH {
            return self.computed(expression);
        }
        match expression {
            Expr::NoneLiteral(_) => Value::None,
            Expr::BooleanLiteral(literal) => Value::Bool(literal.value),
            Expr::StringLiteral(literal) => Value::Str(self.source.name(literal.value.to_str())),
            Expr::NumberLiteral(literal) => self.number(&literal.value, expression),
            Expr::Name(name) => match self.scope.value(name.id.as_str()) {
                Some(value) => value.clone(),
                None => self.computed(expression),
            },
            Expr::List(list) => self
                .items(&list.elts, depth)
                .map_or_else(|| self.computed(expression), Value::List),
            Expr::Tuple(tuple) => self
                .items(&tuple.elts, depth)
                .map_or_else(|| self.computed(expression), Value::Tuple),
            Expr::Dict(dict) => self.dict(dict, expression, depth),
            Expr::UnaryOp(operation) if operation.op == UnaryOp::USub => {
                match self.value(&operation.operand, depth + 1) {
                    Value::Int(number) => Value::Int(-number),
                    Value::Float(number) => Value::Float(-number),
                    _ => self.computed(expression),
                }
            }
            Expr::BinOp(operation) if operation.op == Operator::Add => {
                let left = self.value(&operation.left, depth + 1);
                let right = self.value(&operation.right, depth + 1);
                sum(left, right).unwrap_or_else(|| self.computed(expression))
            }
            _ => self.computed(expression),
        }
    }

    fn computed(&self, expression: &Expr) -> Value {
        Value::Computed(self.source.expression(expression))
    }

    fn number(&self, number: &Number, expression: &Expr) -> Value {
        match number {
            Number::Int(integer) => integer
                .as_i64()
                .map_or_else(|| self.computed(expression), Value::Int),
            Number::Float(number) => Value::Float(*number),
            Number::Complex { .. } => self.computed(expression),
        }
    }

    /// The values of the items, or `None` when a starred item hides how many there are.
    fn items(&self, items: &[Expr], depth: u32) -> Option<Vec<Value>> {
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Expr::Starred(_) if !self.unpacks => return None,
                Expr::Starred(starred) => values.extend(self.unpacked(&starred.value, depth + 1)?),
                _ => values.push(self.value(item, depth + 1)),
            }
        }
        Some(values)
    }

    /// What `*expression` adds to a list: the items of a known list, or the pairs of a known
    /// dictionary for `*expression.items()`.
    fn unpacked(&self, expression: &Expr, depth: u32) -> Option<Vec<Value>> {
        if let Some(owner) = owner_of_items(expression) {
            let Value::Dict(pairs) = self.value(owner, depth) else {
                return None;
            };
            let pairs = pairs.into_iter();
            return Some(
                pairs
                    .map(|(key, value)| Value::Tuple(vec![key, value]))
                    .collect(),
            );
        }
        match self.value(expression, depth) {
            Value::List(items) | Value::Tuple(items) => Some(items),
            _ => None,
        }
    }

    fn dict(&self, dict: &ExprDict, expression: &Expr, depth: u32) -> Value {
        let items = dict.items.iter().map(|item| {
            let key = item.key.as_ref()?;
            Some((
                self.value(key, depth + 1),
                self.value(&item.value, depth + 1),
            ))
        });
        items
            .collect::<Option<Vec<_>>>()
            .map_or_else(|| self.computed(expression), Value::Dict)
    }
}

/// The `owner` of a call `owner.items()`.
fn owner_of_items(expression: &Expr) -> Option<&Expr> {
    let call = expression.as_call_expr()?;
    let method = call.func.as_attribute_expr()?;
    (method.attr.as_str() == "items" && call.arguments.is_empty()).then_some(&*method.value)
}

/// `left + right` of texts, lists and tuples.
pub(super) fn sum(left: Value, right: Value) -> Option<Value> {
    match (left, right) {
        (Value::Str(left), Value::Str(right)) => Some(Value::Str(format!("{left}{right}").into())),
        (Value::List(left), Value::List(right)) => {
            Some(Value::List(left.into_iter().chain(right).collect()))
        }
        (Value::Tuple(left), Value::Tuple(right)) => {
            Some(Value::Tuple(left.into_iter().chain(right).collect()))
        }
        _ => None,
    }
}
