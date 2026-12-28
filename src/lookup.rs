// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The answer to "does it exist".

use crate::gap::Gap;

/// Three answers to "does it exist".
#[derive(Clone, Debug, PartialEq)]
pub enum Lookup<T> {
    /// It exists.
    Found(T),
    /// It does not exist.
    Absent,
    /// It is not found, but something that could define it was not understood.
    Unknown(Vec<Gap>),
}

impl<T> Lookup<T> {
    /// The value, if it is found.
    pub fn found(self) -> Option<T> {
        match self {
            Self::Found(value) => Some(value),
            _ => None,
        }
    }
}
