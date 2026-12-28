// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! The members of one class with a search by name.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use hashbrown::HashTable;
use rustc_hash::FxHasher;

use crate::member::Member;

/// Members in source order. The facts of a file and the class made from them share each member
/// that looks the same in both.
#[derive(Clone, Debug, Default)]
pub(crate) struct MemberTable {
    items: Vec<Arc<Member>>,
    positions: HashTable<u32>,
}

/// A name to look for in many classes: its hash is found once.
#[derive(Clone, Copy)]
pub(crate) struct Key<'n> {
    name: &'n str,
    hash: u64,
}

impl<'n> Key<'n> {
    pub(crate) fn new(name: &'n str) -> Self {
        let mut hasher = FxHasher::default();
        name.hash(&mut hasher);
        Self {
            name,
            hash: hasher.finish(),
        }
    }
}

impl MemberTable {
    /// Adds a member, or replaces the one with the same name, and tells its position.
    pub(crate) fn set(&mut self, member: Member) -> u32 {
        let key = Key::new(&member.name);
        if let Some(position) = self.position(key) {
            self.replace(position, member);
            return position;
        }
        let position = u32::try_from(self.items.len()).unwrap_or(u32::MAX);
        let items = &self.items;
        self.positions
            .insert_unique(key.hash, position, |other| hash_at(items, *other));
        self.items.push(Arc::new(member));
        position
    }

    /// Puts another member with the same name in a position.
    pub(crate) fn replace(&mut self, position: u32, member: Member) {
        if let Some(item) = self.items.get_mut(position as usize) {
            *item = Arc::new(member);
        }
    }

    pub(crate) fn at(&self, position: u32) -> Option<&Member> {
        self.items.get(position as usize).map(|member| &**member)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Member> {
        self.find(Key::new(name))
    }

    pub(crate) fn find(&self, key: Key<'_>) -> Option<&Member> {
        self.at(self.position(key)?)
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = &Member> {
        self.items.iter().map(|member| &**member)
    }

    pub(crate) fn shrink_to_fit(&mut self) {
        self.items.shrink_to_fit();
        let items = &self.items;
        self.positions
            .shrink_to_fit(|position| hash_at(items, *position));
    }

    fn position(&self, key: Key<'_>) -> Option<u32> {
        let is_same = |position: &u32| {
            self.at(*position)
                .is_some_and(|member| *member.name == *key.name)
        };
        self.positions.find(key.hash, is_same).copied()
    }
}

fn hash_at(items: &[Arc<Member>], position: u32) -> u64 {
    let member = items.get(position as usize);
    member.map_or(0, |member| Key::new(&member.name).hash)
}
