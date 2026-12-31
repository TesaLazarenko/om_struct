// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Expressions in `eval` and domains.

use ruff_python_ast::{Expr, ExprAttribute, ExprCall, Mod, Operator};
use ruff_python_parser::{Mode, ParseOptions, parse_unchecked};

use super::{LINKS, full_id};
use crate::record::{LinkCommand, RecordValue};
use crate::syntax::evaluate::{Scope, evaluate};
use crate::syntax::followed::Variables;
use crate::syntax::shared::Shared;
use crate::syntax::source_text::SourceText;
use crate::text::Name;
use crate::value::Value;

/// A domain; what depends on the user is left as computed items. An empty text allows everything.
pub(crate) fn parse_domain(text: &str) -> Result<Value, Name> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Value::List(Vec::new()));
    }
    let expression = parsed(text)?;
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    Ok(evaluate(&source, &expression, Scope::default()))
}

/// The value of `eval` of a field.
pub(crate) fn field_value(field: &str, text: &str, module: &str) -> Result<RecordValue, Name> {
    with_expression(text, module, |reader, expression| {
        reader.value_of(field, expression)
    })
}

/// The arguments of `write`: external ids of records and new values of their fields.
pub(super) struct WriteCall {
    pub(super) records: Vec<Name>,
    pub(super) values: Vec<(Name, RecordValue)>,
}

/// `None` when the arguments are something else than a list of `ref` and a dictionary.
#[expect(
    clippy::redundant_closure_for_method_calls,
    reason = "a path to the method has one lifetime, the function needs any"
)]
pub(super) fn write_call(records: &str, values: &str, module: &str) -> Option<WriteCall> {
    let records = with_expression(records, module, |reader, list| reader.refs(list)).ok()??;
    let values =
        with_expression(values, module, |reader, dict| reader.named_values(dict)).ok()??;
    Some(WriteCall { records, values })
}

/// Records that code changes and the new values of their fields.
type Written = (Vec<Name>, Vec<(Name, RecordValue)>);

/// The records in `env.ref('id')`, a variable or a sum of these.
pub(crate) fn records_in_code(
    source: &SourceText<'_>,
    expression: &Expr,
    variables: &Variables,
) -> Option<Vec<Name>> {
    Reader::of_code(source, variables).refs(expression)
}

/// `records.write({…})`; `None` when something in it is computed.
pub(crate) fn write_in_code(
    source: &SourceText<'_>,
    expression: &Expr,
    variables: &Variables,
) -> Option<Written> {
    let call = expression.as_call_expr()?;
    let method = call.func.as_attribute_expr()?;
    if method.attr.as_str() != "write" {
        return None;
    }
    let reader = Reader::of_code(source, variables);
    let records = reader.refs(&method.value)?;
    let values = reader.named_values(only_argument(call)?)?;
    values.iter().all(is_plain).then_some((records, values))
}

/// `records.field = value`; `None` when something in it is computed.
pub(crate) fn values_in_code(
    source: &SourceText<'_>,
    field: &ExprAttribute,
    value: &Expr,
    variables: &Variables,
) -> Option<Written> {
    let reader = Reader::of_code(source, variables);
    let records = reader.refs(&field.value)?;
    let value = (
        source.name(&field.attr),
        reader.value_of(&field.attr, value),
    );
    is_plain(&value).then(|| (records, vec![value]))
}

/// Whether the value is known, for a domain as a text.
fn is_plain((field, value): &(Name, RecordValue)) -> bool {
    match value {
        RecordValue::Computed(_) => false,
        RecordValue::Text(_) => true,
        _ => !matches!(&**field, "domain_force" | "domain"),
    }
}

fn with_expression<T>(
    text: &str,
    module: &str,
    read: impl FnOnce(&Reader<'_, '_>, &Expr) -> T,
) -> Result<T, Name> {
    let text = text.trim();
    let expression = parsed(text)?;
    let shared = Shared::default();
    let source = SourceText::new(text, &shared);
    let reader = Reader {
        source: &source,
        ids: Ids::OfModule(module),
    };
    Ok(read(&reader, &expression))
}

fn parsed(text: &str) -> Result<Expr, Name> {
    let parsed = parse_unchecked(text, ParseOptions::from(Mode::Expression));
    if let Some(error) = parsed.errors().first() {
        return Err(error.error.to_string().into());
    }
    match parsed.into_syntax() {
        Mod::Expression(expression) => Ok(*expression.body),
        Mod::Module(_) => Err("not an expression".into()),
    }
}

struct Reader<'s, 't> {
    source: &'s SourceText<'t>,
    ids: Ids<'s>,
}

/// How records are named.
enum Ids<'s> {
    /// `ref('id')` in a file of data of the module.
    OfModule(&'s str),
    /// `env.ref('module.id')` or a variable.
    OfCode(&'s Variables),
}

impl<'s, 't> Reader<'s, 't> {
    fn of_code(source: &'s SourceText<'t>, variables: &'s Variables) -> Self {
        Self {
            source,
            ids: Ids::OfCode(variables),
        }
    }

    /// The new value of a field. Links are replaced by records themselves and cleared by `False`.
    fn value_of(&self, field: &str, expression: &Expr) -> RecordValue {
        if !LINKS.contains(&field) {
            return self.value(expression);
        }
        if let Ids::OfCode(variables) = self.ids
            && let Some(records) = self.code_records(expression, variables)
        {
            return RecordValue::Commands(vec![LinkCommand::Set(records)]);
        }
        match self.value(expression) {
            RecordValue::Value(Value::None | Value::Bool(false)) => {
                RecordValue::Commands(vec![LinkCommand::Clear])
            }
            value => value,
        }
    }

    fn value(&self, expression: &Expr) -> RecordValue {
        if let Some(id) = self.reference(expression) {
            return RecordValue::Ref(id);
        }
        if let Some(commands) = self.commands(expression) {
            return RecordValue::Commands(commands);
        }
        match evaluate(self.source, expression, Scope::default()) {
            Value::Str(text) => RecordValue::Text(text),
            value if value.is_literal() => RecordValue::Value(value),
            _ => RecordValue::Computed(self.source.expression(expression)),
        }
    }

    /// The id of a single record.
    fn reference(&self, expression: &Expr) -> Option<Name> {
        let module = match self.ids {
            Ids::OfModule(module) => module,
            Ids::OfCode(variables) => {
                let mut records = self.code_records(expression, variables)?;
                return records.pop().filter(|_| records.is_empty());
            }
        };
        let call = expression.as_call_expr()?;
        let is_ref = call.func.as_name_expr()?.id.as_str() == "ref";
        let id = only_argument(call)?.as_string_literal_expr()?;
        is_ref.then(|| full_id(module, id.value.to_str()))
    }

    fn code_records(&self, expression: &Expr, variables: &Variables) -> Option<Vec<Name>> {
        match expression {
            Expr::Name(name) => variables.get(&*name.id).cloned(),
            Expr::Attribute(attribute) if matches!(&*attribute.attr, "id" | "ids") => {
                self.code_records(&attribute.value, variables)
            }
            Expr::BinOp(sum) if matches!(sum.op, Operator::Add | Operator::BitOr) => {
                let mut records = self.code_records(&sum.left, variables)?;
                records.extend(self.code_records(&sum.right, variables)?);
                Some(records)
            }
            Expr::Call(call) => {
                let function = self.source.dotted_name(&call.func)?;
                let id = only_argument(call)?.as_string_literal_expr()?;
                let is_ref = matches!(&*function, "env.ref" | "self.env.ref");
                is_ref.then(|| vec![id.value.to_str().into()])
            }
            _ => None,
        }
    }

    /// The ids of a list of `ref`, or of a single one.
    fn refs(&self, expression: &Expr) -> Option<Vec<Name>> {
        match (items(expression), &self.ids) {
            (Some(items), _) => items.iter().map(|item| self.reference(item)).collect(),
            (None, Ids::OfCode(variables)) => self.code_records(expression, variables),
            (None, Ids::OfModule(_)) => Some(vec![self.reference(expression)?]),
        }
    }

    fn named_values(&self, expression: &Expr) -> Option<Vec<(Name, RecordValue)>> {
        let values = expression.as_dict_expr()?.items.iter().map(|item| {
            let name = item.key.as_ref()?.as_string_literal_expr()?.value.to_str();
            Some((name.into(), self.value_of(name, &item.value)))
        });
        values.collect()
    }

    /// The commands of a list that has nothing else.
    fn commands(&self, expression: &Expr) -> Option<Vec<LinkCommand>> {
        let items = items(expression).filter(|items| !items.is_empty())?;
        items.iter().map(|item| self.command(item)).collect()
    }

    fn command(&self, expression: &Expr) -> Option<LinkCommand> {
        if let Some(call) = expression.as_call_expr() {
            return self.named_command(call);
        }
        match (items(expression)?, self.command_number(expression)?) {
            ([_, id, ..], 4) => Some(LinkCommand::Link(self.reference(id)?)),
            ([_, id, ..], 3) => Some(LinkCommand::Unlink(self.reference(id)?)),
            (_, 5) => Some(LinkCommand::Clear),
            ([_, _, ids], 6) => Some(LinkCommand::Set(self.refs(ids)?)),
            _ => None,
        }
    }

    fn command_number(&self, expression: &Expr) -> Option<i64> {
        let number = items(expression)?.first()?;
        match evaluate(self.source, number, Scope::default()) {
            Value::Int(number) => Some(number),
            _ => None,
        }
    }

    /// `Command.link(ref('id'))` and the like.
    fn named_command(&self, call: &ExprCall) -> Option<LinkCommand> {
        let command = self.source.dotted_name(&call.func)?;
        match command.strip_prefix("Command.")? {
            "link" => Some(LinkCommand::Link(self.reference(only_argument(call)?)?)),
            "unlink" => Some(LinkCommand::Unlink(self.reference(only_argument(call)?)?)),
            "clear" => Some(LinkCommand::Clear),
            "set" => Some(LinkCommand::Set(self.refs(only_argument(call)?)?)),
            _ => None,
        }
    }
}

fn items(expression: &Expr) -> Option<&[Expr]> {
    match expression {
        Expr::List(list) => Some(&list.elts),
        Expr::Tuple(tuple) => Some(&tuple.elts),
        _ => None,
    }
}

fn only_argument(call: &ExprCall) -> Option<&Expr> {
    match (&*call.arguments.args, call.arguments.keywords.is_empty()) {
        ([argument], true) => Some(argument),
        _ => None,
    }
}
