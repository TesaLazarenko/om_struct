// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What views of one snapshot find out about code and share. A view is a part of the key only by
//! the classes that it gives to a model or to a hook, so views with the same classes get the same
//! answer.

use std::collections::BTreeSet;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustc_hash::FxHashMap;

use super::overrides::{Override, Refuser, Subject};
use crate::snapshot::{ClassHandle, Extent};
use crate::text::Name;

/// The words of a hook and of the functions that it may call.
#[derive(Debug, Default)]
pub(super) struct Reached {
    pub(super) strings: BTreeSet<Name>,
    pub(super) names: BTreeSet<Name>,
    pub(super) changes_groups: bool,
}

#[derive(Debug, Default)]
pub(crate) struct AccessMemory {
    /// By the name of the model and its classes in the order of attribute lookup.
    overrides: Answers<(Name, Subject, Vec<ClassHandle>), [Override]>,
    refusers: Answers<ClassHandle, [Refuser]>,
    refusing: Answers<ClassHandle, [Name]>,
    /// By the place of the hook and the classes whose methods it may call.
    hooks: Answers<(Extent, Vec<ClassHandle>), Reached>,
}

/// Answers by everything that they depend on.
#[derive(Debug)]
struct Answers<Key, Answer: ?Sized> {
    known: Mutex<FxHashMap<Key, Arc<Answer>>>,
}

impl AccessMemory {
    pub(super) fn overrides(
        &self,
        key: (Name, Subject, Vec<ClassHandle>),
        find: impl FnOnce() -> Vec<Override>,
    ) -> Arc<[Override]> {
        self.overrides.get(key, || find().into())
    }

    pub(super) fn refusers(
        &self,
        class: &ClassHandle,
        find: impl FnOnce() -> Vec<Refuser>,
    ) -> Arc<[Refuser]> {
        self.refusers.get(class.clone(), || find().into())
    }

    pub(super) fn refusing(
        &self,
        class: &ClassHandle,
        find: impl FnOnce() -> Vec<Name>,
    ) -> Arc<[Name]> {
        self.refusing.get(class.clone(), || find().into())
    }

    pub(super) fn hook(
        &self,
        key: (Extent, Vec<ClassHandle>),
        find: impl FnOnce() -> Reached,
    ) -> Arc<Reached> {
        self.hooks.get(key, || find().into())
    }
}

impl<Key, Answer: ?Sized> Default for Answers<Key, Answer> {
    fn default() -> Self {
        Self {
            known: Mutex::default(),
        }
    }
}

impl<Key: Eq + Hash, Answer: ?Sized> Answers<Key, Answer> {
    /// Nothing is locked while the answer is found, so two threads may find it both.
    fn get(&self, key: Key, find: impl FnOnce() -> Arc<Answer>) -> Arc<Answer> {
        let known = self.lock().get(&key).map(Arc::clone);
        known.unwrap_or_else(|| {
            let found = find();
            self.lock().insert(key, Arc::clone(&found));
            found
        })
    }

    fn lock(&self) -> MutexGuard<'_, FxHashMap<Key, Arc<Answer>>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
