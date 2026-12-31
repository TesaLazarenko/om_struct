// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! CSV files with records of one model.

use std::ops::Range;

use csv_core::{ReadRecordResult, Reader};

use super::{DataFacts, LINKS, RecordFacts, WhenAbsent, WrittenField, full_id, span, text_field};
use crate::record::{LinkCommand, RecordAction, RecordValue};
use crate::syntax::LineProblem;
use crate::text::{LineIndex, Name};
use crate::value::Value;

pub(super) fn parse(text: &str, model: &str, module: &str) -> DataFacts {
    let lines = LineIndex::new(text);
    let mut rows = rows(text).into_iter();
    let header = rows.next().map_or_else(Vec::new, |row| row.cells);
    let columns: Vec<_> = header.iter().map(|name| Column::new(name)).collect();
    let records = rows
        .filter(|row| row.cells.iter().any(|cell| !cell.is_empty()))
        .map(|row| {
            let whole = span(&row.range);
            let place = lines.place(whole, whole);
            let mut record = RecordFacts {
                model: model.into(),
                xmlid: None,
                action: RecordAction::Record,
                when_absent: WhenAbsent::Create,
                fields: Vec::new(),
                place,
                problem: uneven(&columns, &row.cells, place.line),
            };
            for (column, cell) in columns.iter().zip(&row.cells) {
                match column.name {
                    "id" if !cell.trim().is_empty() => {
                        record.xmlid = Some(full_id(module, cell.trim()));
                    }
                    "id" => {}
                    // Translations.
                    name if name.contains('@') => {}
                    _ => record
                        .fields
                        .push(column.field(model, module, cell, place.line)),
                }
            }
            record
        });
    DataFacts {
        records: records.collect(),
        ..DataFacts::default()
    }
}

/// What is wrong when the row has more or fewer cells than the header. Odoo ignores the difference.
fn uneven(columns: &[Column<'_>], cells: &[Name], line: u32) -> Option<LineProblem> {
    let left = columns.iter().skip(cells.len());
    let left: Vec<_> = left.map(|column| column.name).collect();
    let spare = cells.iter().skip(columns.len());
    let has_spare = spare.into_iter().any(|cell| !cell.trim().is_empty());
    // An empty domain at the end is often left out.
    let is_short = left.iter().any(|name| *name != "domain");
    if !is_short && !has_spare {
        return None;
    }
    let counts = format!("{} cells, the header has {}", cells.len(), columns.len());
    let message = if is_short {
        format!("{counts}: nothing is left for {}", left.join(", "))
    } else {
        format!("{counts}: values are in wrong columns or lost")
    };
    Some(LineProblem {
        line,
        message: message.into(),
    })
}

struct Column<'h> {
    name: &'h str,
    /// Whether the cells are external ids.
    is_reference: bool,
}

impl<'h> Column<'h> {
    fn new(header: &'h str) -> Self {
        let (name, part) = header
            .split_once([':', '/'])
            .map_or((header, ""), |(name, part)| (name, part.trim()));
        Self {
            name: name.trim(),
            is_reference: part == "id",
        }
    }

    fn field(&self, model: &str, module: &str, cell: &str, line: u32) -> WrittenField {
        if !self.is_reference {
            return text_field(model, self.name, cell.into(), line);
        }
        let mut ids = cell
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| full_id(module, id));
        let value = if LINKS.contains(&self.name) {
            RecordValue::Commands(vec![LinkCommand::Set(ids.collect())])
        } else {
            ids.next()
                .map_or(RecordValue::Value(Value::None), RecordValue::Ref)
        };
        WrittenField {
            name: self.name.into(),
            value,
            domain: None,
            line,
            problem: None,
        }
    }
}

struct Row {
    cells: Vec<Name>,
    /// The bytes of the row without the line break after it.
    range: Range<usize>,
}

fn rows(text: &str) -> Vec<Row> {
    let bytes = text.as_bytes();
    let mut reader = Reader::new();
    let mut output = vec![0; bytes.len()];
    let mut ends = vec![0; bytes.len() + 1];
    let mut rows = Vec::new();
    let mut start = 0;
    loop {
        let (mut read, mut written, mut count) = (0, 0, 0);
        // An empty rest tells the reader that the last row has no line break.
        let result = loop {
            let (result, more_read, more_written, more_ends) = reader.read_record(
                bytes.get(start + read..).unwrap_or_default(),
                output.get_mut(written..).unwrap_or_default(),
                ends.get_mut(count..).unwrap_or_default(),
            );
            read += more_read;
            written += more_written;
            count += more_ends;
            if !matches!(result, ReadRecordResult::InputEmpty) {
                break result;
            }
        };
        if !matches!(result, ReadRecordResult::Record) {
            return rows;
        }
        rows.push(Row {
            cells: cells(&output, ends.get(..count).unwrap_or_default()),
            range: without_breaks(bytes, start..start + read),
        });
        start += read;
    }
}

fn cells(output: &[u8], ends: &[usize]) -> Vec<Name> {
    let mut start = 0;
    let cells = ends.iter().map(|end| {
        let cell = output.get(start..*end).unwrap_or_default();
        start = *end;
        String::from_utf8_lossy(cell).into()
    });
    cells.collect()
}

fn without_breaks(bytes: &[u8], range: Range<usize>) -> Range<usize> {
    let row = bytes.get(range.clone()).unwrap_or_default();
    let is_text = |byte: &u8| !matches!(byte, b'\r' | b'\n');
    let first = row.iter().position(is_text).unwrap_or(0);
    let last = row.iter().rposition(is_text).unwrap_or(0);
    range.start + first..range.start + last + 1
}
