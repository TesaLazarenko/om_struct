// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What many files repeat.

use std::cell::{OnceCell, RefCell};
use std::sync::Arc;

use rustc_hash::FxHashSet;

use crate::member::MethodFacts;
use crate::text::Name;

/// Longer texts hardly ever repeat.
const MAX_LENGTH: usize = 48;

/// Strings and signatures that files read by one thread keep once.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    names: RefCell<FxHashSet<Name>>,
    /// `def method(self):` without decorators, a third of all methods.
    pub(super) plain_method: OnceCell<MethodFacts>,
}

impl Shared {
    /// The shared string with this text.
    pub(super) fn name(&self, text: &str) -> Name {
        if text.len() > MAX_LENGTH {
            return text.into();
        }
        let mut names = self.names.borrow_mut();
        if let Some(known) = names.get(text) {
            return Arc::clone(known);
        }
        let name = Name::from(text);
        names.insert(Arc::clone(&name));
        name
    }
}
