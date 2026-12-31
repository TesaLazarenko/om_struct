// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! XML files.

use roxmltree::{Document, Node, ParsingOptions};

use super::expression::{field_value, parse_domain, write_call};
use super::{
    DataCall, DataFacts, RecordFacts, WhenAbsent, WrittenField, broken, full_id, known_model,
    mentioned_records, span, text_field, written_field,
};
use crate::record::{RecordAction, RecordValue};
use crate::syntax::LineProblem;
use crate::text::LineIndex;
use crate::value::Value;

pub(super) fn parse(text: &str, module: &str) -> DataFacts {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = match Document::parse_with_options(text, options) {
        Ok(document) => document,
        Err(error) => return broken(error.pos().row, &error.to_string(), text),
    };
    let mut reader = Reader {
        text,
        module,
        lines: LineIndex::new(text),
        facts: DataFacts::default(),
    };
    reader.container(document.root_element());
    reader.facts
}

struct Reader<'t> {
    text: &'t str,
    module: &'t str,
    lines: LineIndex,
    facts: DataFacts,
}

impl Reader<'_> {
    /// Reads `odoo`, `openerp` or `data`, which hold each other.
    fn container(&mut self, root: Node<'_, '_>) {
        let mut waiting = vec![root];
        while let Some(node) = waiting.pop() {
            match (node.tag_name().name(), access_model(node)) {
                ("odoo" | "openerp" | "data", _) => {
                    waiting.extend(node.children().filter(Node::is_element).rev());
                }
                ("record", _) => self.record(node, None),
                ("function", Some(model)) => self.function(node, model),
                ("delete", Some(_)) => self.call(node),
                _ => {}
            }
        }
    }

    /// Reads a record and those that its fields hold. `holder` is the field that leads to the
    /// record in which this one is written.
    fn record(&mut self, node: Node<'_, '_>, holder: Option<WrittenField>) {
        if let Some(model) = access_model(node) {
            self.access_record(node, model, holder);
        }
        let fields = node.children().filter(|child| child.has_tag_name("field"));
        let held = fields.flat_map(|field| field.children());
        for held in held.filter(|child| child.has_tag_name("record")) {
            match self.holder(node, self.line(held)) {
                None if access_model(held).is_some() => self.call(held),
                holder => self.record(held, holder),
            }
        }
    }

    /// The field of the records in a one2many field of this one.
    fn holder(&self, node: Node<'_, '_>, line: u32) -> Option<WrittenField> {
        let name = match node.attribute("model")? {
            "ir.model" => "model_id",
            "res.groups" => "group_id",
            "res.groups.privilege" => "privilege_id",
            "ir.module.category" => "category_id",
            _ => return None,
        };
        let id = full_id(self.module, node.attribute("id")?);
        Some(WrittenField {
            name: name.into(),
            value: RecordValue::Ref(id),
            domain: None,
            line,
            problem: None,
        })
    }

    fn access_record(&mut self, node: Node<'_, '_>, model: &str, holder: Option<WrittenField>) {
        let fields = node.children().filter(|child| child.has_tag_name("field"));
        let fields = fields.filter_map(|field| self.field(field, model));
        let is_other = |field: &WrittenField| {
            let holder = holder.as_ref();
            holder.is_none_or(|holder| holder.name != field.name)
        };
        let mut fields: Vec<_> = fields.filter(is_other).collect();
        fields.extend(holder);
        let id = node.attribute_node("id");
        self.facts.records.push(RecordFacts {
            model: model.into(),
            xmlid: id.map(|id| full_id(self.module, id.value())),
            action: RecordAction::Record,
            when_absent: when_absent(node),
            fields,
            place: self.lines.place(
                span(&id.map_or(node.range(), |id| id.range_value())),
                span(&node.range()),
            ),
            problem: None,
        });
    }

    fn field(&self, node: Node<'_, '_>, model: &str) -> Option<WrittenField> {
        let name = node.attribute("name")?;
        let line = self.line(node);
        let (value, problem) = if let Some(search) = node.attribute("search") {
            (searched_model(search), None)
        } else if let Some(id) = node.attribute("ref") {
            (RecordValue::Ref(full_id(self.module, id)), None)
        } else if let Some(text) = node.attribute("eval") {
            match field_value(name, text, self.module) {
                Ok(value) => (value, None),
                Err(message) => (
                    RecordValue::Computed(text.trim().into()),
                    Some(LineProblem { line, message }),
                ),
            }
        } else {
            let text = node.text().unwrap_or_default();
            return Some(text_field(model, name, text.into(), line));
        };
        if let RecordValue::Text(text) = value {
            return Some(text_field(model, name, text, line));
        }
        Some(WrittenField {
            name: name.into(),
            value,
            domain: None,
            line,
            problem,
        })
    }

    fn function(&mut self, node: Node<'_, '_>, model: &str) {
        let line = self.line(node);
        let arguments: Vec<_> = node.children().filter(Node::is_element).collect();
        let written = match &arguments[..] {
            [records, values] if node.attribute("name") == Some("write") => records
                .attribute("eval")
                .zip(values.attribute("eval"))
                .and_then(|(records, values)| write_call(records, values, self.module)),
            _ => None,
        };
        let Some(call) = written else {
            self.call(node);
            return;
        };
        let whole = span(&node.range());
        for id in call.records {
            let fields = call.values.iter();
            self.facts.records.push(RecordFacts {
                model: model.into(),
                xmlid: Some(id),
                action: RecordAction::Write,
                when_absent: WhenAbsent::Refuse,
                fields: fields
                    .map(|(name, value)| written_field(model, name, value, line))
                    .collect(),
                place: self.lines.place(whole, whole),
                problem: None,
            });
        }
    }

    fn call(&mut self, node: Node<'_, '_>) {
        let text = self.text.get(node.range()).unwrap_or_default();
        self.facts.calls.push(DataCall {
            line: self.line(node),
            mentioned: mentioned_records(text),
        });
    }

    fn line(&self, node: Node<'_, '_>) -> u32 {
        self.lines.line(span(&node.range()).start)
    }
}

/// The model of a tag when it is about groups and access rights.
fn access_model(node: Node<'_, '_>) -> Option<&'static str> {
    node.attribute("model").and_then(known_model)
}

fn when_absent(record: Node<'_, '_>) -> WhenAbsent {
    let mut holders = record.ancestors().skip(1);
    let is_kept = holders.find_map(|holder| flag(holder, "noupdate"));
    match flag(record, "forcecreate") {
        Some(true) => WhenAbsent::Create,
        Some(false) if is_kept == Some(true) => WhenAbsent::Skip,
        _ => WhenAbsent::Refuse,
    }
}

fn flag(node: Node<'_, '_>, name: &str) -> Option<bool> {
    let text = node.attribute(name)?.trim().to_lowercase();
    (!text.is_empty()).then(|| !matches!(&*text, "0" | "false" | "off"))
}

/// The model in `[('model', '=', 'sale.order')]`.
fn searched_model(search: &str) -> RecordValue {
    let computed = || RecordValue::Computed(search.trim().into());
    let Ok(Value::List(conditions)) = parse_domain(search) else {
        return computed();
    };
    let [Value::Tuple(condition) | Value::List(condition)] = &conditions[..] else {
        return computed();
    };
    match &condition[..] {
        [field, operator, Value::Str(model)]
            if field.as_str() == Some("model") && operator.as_str() == Some("=") =>
        {
            RecordValue::ModelSearch(model.clone())
        }
        _ => computed(),
    }
}
