// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which groups, access records and models a reason of uncertainty touches.

use std::collections::BTreeSet;

use crate::gap::Gap;
use crate::text::Name;

/// A gap with what it may change.
#[derive(Debug)]
pub(super) struct ScopedGap {
    pub(super) gap: Gap,
    pub(super) scope: Scope,
    /// The words of an unreadable file, which may name records that are not known.
    pub(super) words: Option<Words>,
}

#[derive(Debug, Hash)]
pub(super) enum Scope {
    Everything,
    /// Any model, but no known group or access record.
    AnyModel,
    Named(Named),
}

/// External ids of groups and access records and names of models.
#[derive(Debug, Default, Hash)]
pub(super) struct Named {
    pub(super) records: BTreeSet<Name>,
    pub(super) models: BTreeSet<Name>,
}

/// Words of a text or of a function that may name records.
#[derive(Debug, Hash)]
pub(super) struct Words {
    found: BTreeSet<Name>,
    /// The module whose ids are written without its name.
    module: Name,
    /// Whether nothing named means everything.
    pub(super) is_call: bool,
}

impl ScopedGap {
    pub(super) fn everywhere(gap: Gap) -> Self {
        Self {
            gap,
            scope: Scope::Everything,
            words: None,
        }
    }

    pub(super) fn any_model(gap: Gap) -> Self {
        Self {
            gap,
            scope: Scope::AnyModel,
            words: None,
        }
    }

    pub(super) fn record(xmlid: Name, gap: Gap) -> Self {
        let named = Named {
            records: BTreeSet::from([xmlid]),
            ..Named::default()
        };
        Self {
            gap,
            scope: Scope::Named(named),
            words: None,
        }
    }

    pub(super) fn touches_model(&self, name: &str) -> bool {
        match &self.scope {
            Scope::Everything | Scope::AnyModel => true,
            Scope::Named(named) => named.models.contains(name),
        }
    }

    /// Whether the gap may hide a record that is not found.
    pub(super) fn touches_text(&self, xmlid: &str) -> bool {
        let words = self.words.as_ref();
        self.touches_record(xmlid) || words.is_some_and(|words| words.has_record(xmlid))
    }

    pub(super) fn touches_record(&self, xmlid: &str) -> bool {
        match &self.scope {
            Scope::Everything => true,
            Scope::AnyModel => false,
            Scope::Named(named) => named.records.contains(xmlid),
        }
    }
}

impl Words {
    pub(super) fn of_text(found: BTreeSet<Name>, module: &Name) -> Self {
        Self {
            found,
            module: module.clone(),
            is_call: false,
        }
    }

    pub(super) fn of_call(found: BTreeSet<Name>, module: &Name) -> Self {
        Self {
            found,
            module: module.clone(),
            is_call: true,
        }
    }

    pub(super) fn has_record(&self, xmlid: &str) -> bool {
        let own = xmlid.split_once('.');
        self.found.contains(xmlid)
            || own.is_some_and(|(module, id)| *module == *self.module && self.found.contains(id))
    }

    pub(super) fn has_model(&self, name: &str) -> bool {
        self.found.contains(name) || {
            let id = format!("model_{}", name.replace('.', "_"));
            let is_id = |word: &Name| word.rsplit('.').next() == Some(&*id);
            self.found.iter().any(is_id)
        }
    }
}
