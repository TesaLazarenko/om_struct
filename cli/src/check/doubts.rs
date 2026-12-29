// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Uses of names that could not be checked, because the model is not evident.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::Check;
use crate::perspective::Perspective;

/// One such use.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Doubt {
    path: PathBuf,
    line: u32,
    /// The code: `user.groups_id`.
    text: String,
    name: String,
}

impl Check<'_> {
    pub(super) fn doubt(&self, path: &Path, line: u32, text: String, name: &str) {
        self.doubts.borrow_mut().push(Doubt {
            path: path.to_owned(),
            line,
            text,
            name: name.to_owned(),
        });
    }
}

/// The doubts of a module: names that nothing in sight has, and all others.
pub(super) struct Doubts {
    strange: Vec<Doubt>,
    usual: Vec<Doubt>,
}

impl Doubts {
    pub(super) fn new(seen: &Perspective<'_>, mut all: Vec<Doubt>) -> Self {
        all.sort_unstable();
        all.dedup();
        let (usual, strange) = all
            .into_iter()
            .partition(|doubt| seen.is_known_name(&doubt.name));
        Self { strange, usual }
    }

    /// `, 1 name to check by hand` for the first line of the report.
    pub(super) fn summary(&self) -> String {
        match self.strange.len() {
            0 => String::new(),
            1 => ", 1 name to check by hand".to_owned(),
            count => format!(", {count} names to check by hand"),
        }
    }

    pub(super) fn text(&self, seen: &Perspective<'_>, module: &str, with_all: bool) -> String {
        let mut text = String::new();
        if !self.strange.is_empty() {
            text += "check by hand, the model is not evident and nothing in sight has the name:\n";
        }
        for doubt in &self.strange {
            let hint = seen.hint_for_name(&doubt.name).tail();
            let _ = writeln!(text, "{}{hint}", doubt.place(seen));
        }
        let count = self.usual.len();
        if count == 0 {
            return text;
        }
        let what = "not checked, the model is not evident but the name exists elsewhere:";
        if with_all {
            let _ = writeln!(text, "{what}");
            for doubt in &self.usual {
                let _ = writeln!(text, "{}", doubt.place(seen));
            }
        } else {
            let _ = writeln!(
                text,
                "{what} {count}, listed by om-struct check {module} --unchecked"
            );
        }
        text
    }
}

impl Doubt {
    fn place(&self, seen: &Perspective<'_>) -> String {
        format!("{}:{}  {}", seen.path(&self.path), self.line, self.text)
    }
}
