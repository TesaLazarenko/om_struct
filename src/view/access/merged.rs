// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A record after all its changes and what is read from its fields.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use crate::gap::Gap;
use crate::record::RecordValue;
use crate::snapshot::RecordPlace;
use crate::syntax::WrittenField;
use crate::text::Name;
use crate::view::ViewData;

/// A record after all its changes.
#[derive(Debug, Default)]
pub(super) struct Merged {
    pub(super) model: Name,
    pub(super) xmlid: Option<Name>,
    /// Where it is created and changed, in the order of loading.
    pub(super) places: Vec<RecordPlace>,
    pub(super) fields: BTreeMap<Name, Written>,
    /// The groups that a group implies or that a rule names.
    pub(super) links: Vec<Link>,
}

/// The last value of a field.
#[derive(Debug)]
pub(super) struct Written {
    pub(super) field: WrittenField,
    pub(super) path: Arc<Path>,
    /// The line of the record that gives the value.
    pub(super) line: u32,
}

/// A link to a group.
#[derive(Clone, Debug)]
pub(super) struct Link {
    pub(super) group: Name,
    /// The record that adds the link; `None` when Odoo adds it itself.
    pub(super) place: Option<RecordPlace>,
}

impl Merged {
    pub(super) fn value(&self, field: &str) -> Option<&RecordValue> {
        self.fields.get(field).map(|written| &written.field.value)
    }

    pub(super) fn text(&self, field: &str) -> Name {
        match self.value(field) {
            Some(RecordValue::Text(text)) => text.trim().into(),
            _ => Name::default(),
        }
    }

    pub(super) fn reference(&self, field: &str) -> Option<Name> {
        match self.value(field)? {
            RecordValue::Ref(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub(super) fn is_computed(&self, field: &str) -> bool {
        matches!(self.value(field), Some(RecordValue::Computed(_)))
    }

    /// The name of the record in messages.
    pub(super) fn title(&self) -> Name {
        self.xmlid.clone().unwrap_or_else(|| self.text("name"))
    }

    /// The gaps of those of the fields that code computes.
    pub(super) fn computed_gaps(&self, fields: &[&str]) -> Vec<Gap> {
        fields
            .iter()
            .filter(|field| self.is_computed(field))
            .filter_map(|field| self.fields.get(*field))
            .map(|written| Gap::ComputedRecord {
                record: self.title(),
                field: written.field.name.clone(),
                path: written.path.to_path_buf(),
                line: written.line,
            })
            .collect()
    }

    /// The gap about an id that a field names and no visible module has.
    pub(super) fn missing(&self, view: &ViewData, id: &Name, field: &str) -> Option<Gap> {
        let known = self.links.iter().find(|link| link.group == *id);
        let place = known.and_then(|link| link.place.as_ref());
        let (path, line) = if let Some(place) = place {
            view.snapshot.data().record_line(place)?
        } else {
            let written = self.fields.get(field)?;
            (written.path.to_path_buf(), written.line)
        };
        Some(Gap::MissingRecord {
            record: self.title(),
            missing: id.clone(),
            path,
            line,
        })
    }
}
