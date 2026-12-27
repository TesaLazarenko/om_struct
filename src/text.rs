//! Names, byte spans and places in source files.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

/// A shared string: names of models, fields, modules and pieces of source text.
pub type Name = Arc<str>;

/// A range of UTF-8 bytes from the beginning of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// Offset of the first byte.
    pub start: u32,
    /// Offset after the last byte.
    pub end: u32,
}

/// A span together with the line and the column where it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) span: Span,
    pub(crate) line: u32,
    pub(crate) column: u32,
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
        let mut starts = vec![0];
        for (offset, byte) in (1_u32..).zip(bytes) {
            let is_lone_return =
                *byte == b'\r' && bytes.get(offset as usize).is_none_or(|next| *next != b'\n');
            if *byte == b'\n' || is_lone_return {
                starts.push(offset);
            }
        }
        Self { starts }
    }

    pub(crate) fn place(&self, span: Span) -> Place {
        let line = self.starts.partition_point(|start| *start <= span.start);
        let line_start = self
            .starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0);
        Place {
            span,
            line: u32::try_from(line).unwrap_or(u32::MAX),
            column: span.start.saturating_sub(line_start),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_and_column(text: &str, needle: &str) -> (u32, u32) {
        let start = u32::try_from(text.find(needle).unwrap()).unwrap();
        let place = LineIndex::new(text).place(Span {
            start,
            end: start + 1,
        });
        (place.line, place.column)
    }

    #[test]
    fn lines_count_from_one_and_columns_from_zero() {
        assert_eq!(line_and_column("x\ny", "x"), (1, 0));
        assert_eq!(line_and_column("x\n  y", "y"), (2, 2));
    }

    #[test]
    fn every_line_ending_of_python_is_one_line() {
        assert_eq!(line_and_column("a\r\nb\rc\nd", "d"), (4, 0));
    }

    #[test]
    fn column_is_counted_in_bytes() {
        assert_eq!(line_and_column("'є'; y", "y"), (1, 6));
    }
}
