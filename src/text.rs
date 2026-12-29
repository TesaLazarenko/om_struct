// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names, byte spans and places in source files.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use memchr::memchr2_iter;

/// A shared string: names of models, fields, modules and pieces of source text.
pub type Name = Arc<str>;

/// Whether a dotted name is in the package `odoo`.
pub(crate) fn is_odoo(dotted: &str) -> bool {
    dotted == "odoo" || dotted.starts_with("odoo.")
}

/// The part of a dotted name before the first dot.
pub(crate) fn first_part(dotted: &str) -> &str {
    dotted.split_once('.').map_or(dotted, |(first, _)| first)
}

/// A range of UTF-8 bytes from the beginning of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// Offset of the first byte.
    pub start: u32,
    /// Offset after the last byte.
    pub end: u32,
}

/// The span of a name, the line and the column where it starts, and the lines of what it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) span: Span,
    pub(crate) line: u32,
    pub(crate) column: u32,
    pub(crate) first_line: u32,
    pub(crate) last_line: u32,
}

/// Where a class or a member is written: the span covers its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location<'v> {
    path: &'v Path,
    place: Place,
}

impl<'v> Location<'v> {
    pub(crate) fn new(path: &'v Path, place: Place) -> Self {
        Self { path, place }
    }

    /// The file.
    #[must_use]
    pub fn path(&self) -> &'v Path {
        self.path
    }

    /// The bytes of the name.
    #[must_use]
    pub fn span(&self) -> Span {
        self.place.span
    }

    /// The line, counted from 1.
    #[must_use]
    pub fn line(&self) -> u32 {
        self.place.line
    }

    /// The column in UTF-8 bytes, counted from 0 as Python's `ast` does.
    #[must_use]
    pub fn column(&self) -> u32 {
        self.place.column
    }
}

impl fmt::Display for Location<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.path.display(), self.place.line)
    }
}

/// Offsets of line starts, to turn a span into a place.
pub(crate) struct LineIndex {
    starts: Vec<u32>,
}

impl LineIndex {
    pub(crate) fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let after_break = memchr2_iter(b'\n', b'\r', bytes).filter_map(|position| {
            let is_pair = bytes.get(position..position + 2) == Some(b"\r\n");
            let has_next = position + 1 < bytes.len();
            (has_next && !is_pair).then(|| u32::try_from(position + 1).ok())?
        });
        Self {
            starts: std::iter::once(0).chain(after_break).collect(),
        }
    }

    /// The place of a name that `whole` declares.
    pub(crate) fn place(&self, name: Span, whole: Span) -> Place {
        let line = self.line(name.start);
        Place {
            span: name,
            line,
            column: name.start.saturating_sub(self.start(line)),
            first_line: self.line(whole.start),
            last_line: self.line(whole.end),
        }
    }

    /// The line that holds an offset, counted from 1.
    pub(crate) fn line(&self, offset: u32) -> u32 {
        let line = self.starts.partition_point(|start| *start <= offset);
        u32::try_from(line).unwrap_or(u32::MAX)
    }

    /// The whole lines of `text` from `first` to `last`, without the last line break.
    pub(crate) fn lines<'t>(&self, text: &'t str, first: u32, last: u32) -> &'t str {
        let start = self.start(first) as usize;
        let next = self.starts.get(last as usize);
        let end = next.map_or(text.len(), |offset| *offset as usize);
        let lines = text.get(start..end).unwrap_or_default();
        let lines = lines.strip_suffix('\n').unwrap_or(lines);
        lines.strip_suffix('\r').unwrap_or(lines)
    }

    /// The offset of the first byte of a line.
    fn start(&self, line: u32) -> u32 {
        let position = (line as usize).saturating_sub(1);
        self.starts.get(position).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_and_column(text: &str, needle: &str) -> (u32, u32) {
        let start = u32::try_from(text.find(needle).unwrap()).unwrap();
        let name = Span {
            start,
            end: start + 1,
        };
        let place = LineIndex::new(text).place(name, name);
        (place.line, place.column)
    }

    #[test]
    fn every_line_ending_of_python_is_one_line() {
        assert_eq!(line_and_column("a\r\nb\rc\nd", "d"), (4, 0));
    }
}
