// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Short values that change together with what they are made from.

use std::fmt::Display;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Collects the parts of a fingerprint. Equal parts give an equal value in every process that
/// uses the same version of the library.
pub(crate) struct Digest(DefaultHasher);

impl Digest {
    pub(crate) fn new() -> Self {
        let mut digest = Self(DefaultHasher::new());
        digest.add(env!("CARGO_PKG_VERSION"));
        digest
    }

    pub(crate) fn add(&mut self, part: impl Hash) {
        part.hash(&mut self.0);
    }

    /// Adds a value as it is printed.
    pub(crate) fn add_text(&mut self, part: &impl Display) {
        self.add(part.to_string());
    }

    pub(crate) fn finish(&self) -> u64 {
        self.0.finish()
    }
}
