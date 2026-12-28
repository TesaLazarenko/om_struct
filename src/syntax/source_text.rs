// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The text of a file and the places in it.

use ruff_python_ast::Expr;
use ruff_text_size::{Ranged, TextRange};

use super::shared::Shared;
use crate::text::{LineIndex, Name, Place, Span};

/// The text of a file with its line index.
pub(super) struct SourceText<'t> {
    text: &'t str,
    lines: LineIndex,
    pub(super) shared: &'t Shared,
}

impl<'t> SourceText<'t> {
    pub(super) fn new(text: &'t str, shared: &'t Shared) -> Self {
        Self {
            text,
            lines: LineIndex::new(text),
            shared,
        }
    }

    /// The shared string with this text.
    pub(super) fn name(&self, text: &str) -> Name {
        self.shared.name(text)
    }

    /// The place of a name that the statement `whole` declares.
    pub(super) fn place(&self, name: TextRange, whole: TextRange) -> Place {
        self.lines.place(span(name), span(whole))
    }

    /// The line where a range starts, counted from 1.
    pub(super) fn line(&self, range: TextRange) -> u32 {
        self.lines.line(range.start().to_u32())
    }

    pub(super) fn slice(&self, range: TextRange) -> &'t str {
        self.text
            .get(range.start().to_usize()..range.end().to_usize())
            .unwrap_or_default()
    }

    /// `a.b.c` as a string, if the expression is a dotted name.
    pub(super) fn dotted_name(&self, expression: &Expr) -> Option<Name> {
        let mut parts = Vec::new();
        let mut current = expression;
        while let Expr::Attribute(attribute) = current {
            parts.push(attribute.attr.as_str());
            current = &attribute.value;
        }
        parts.push(current.as_name_expr()?.id.as_str());
        parts.reverse();
        Some(self.name(&parts.join(".")))
    }

    /// The source of an expression on one line.
    pub(super) fn expression(&self, expression: &Expr) -> Name {
        let text = self.slice(expression.range());
        if text.contains('\n') {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            self.name(&line)
        } else {
            self.name(text)
        }
    }
}

fn span(range: TextRange) -> Span {
    Span {
        start: range.start().to_u32(),
        end: range.end().to_u32(),
    }
}
