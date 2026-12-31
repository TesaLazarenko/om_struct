// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records in files of data as the public API shows them.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use super::Snapshot;
use super::data::RecordPlace;
use super::extent::Extent;
use super::refs::ModuleRef;
use crate::file_cache::Stamp;
use crate::project::Module;
use crate::record::{RecordAction, RecordValue};
use crate::syntax::{LineProblem, RecordFacts, WrittenField};
use crate::text::Location;

/// One place in a file of data that creates or changes a group or an access right.
#[derive(Clone, Copy)]
pub struct RecordDefinitionRef<'v> {
    snapshot: &'v Snapshot,
    module: &'v Module,
    path: &'v Arc<Path>,
    stamp: Stamp,
    record: &'v RecordFacts,
    position: (usize, usize),
}

/// The same place without a borrow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordDefinition {
    snapshot: Snapshot,
    place: RecordPlace,
}

impl RecordDefinition {
    /// The place in its snapshot.
    #[must_use]
    pub fn get(&self) -> Option<RecordDefinitionRef<'_>> {
        RecordDefinitionRef::at(&self.snapshot, &self.place)
    }

    /// The snapshot that the place comes from.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
}

impl<'v> RecordDefinitionRef<'v> {
    pub(crate) fn at(snapshot: &'v Snapshot, place: &RecordPlace) -> Option<Self> {
        let module = snapshot.data.layout.modules.get(&place.module)?;
        let file = snapshot
            .data
            .records()
            .of_module(&module.name)
            .get(place.file)?;
        Some(Self {
            snapshot,
            module,
            path: &file.path,
            stamp: file.stamp?,
            record: file.facts.records.get(place.record)?,
            position: (place.file, place.record),
        })
    }

    /// The places, the last change first.
    pub(crate) fn latest_first(snapshot: &'v Snapshot, places: &[RecordPlace]) -> Vec<Self> {
        let places = places.iter().rev();
        places
            .filter_map(|place| Self::at(snapshot, place))
            .collect()
    }

    /// The same place without a borrow.
    #[must_use]
    pub fn detach(&self) -> RecordDefinition {
        let (file, record) = self.position;
        RecordDefinition {
            snapshot: self.snapshot.clone(),
            place: RecordPlace {
                module: self.module.name.clone(),
                file,
                record,
            },
        }
    }

    /// The model of the record: `res.groups`.
    #[must_use]
    pub fn model(&self) -> &'v str {
        &self.record.model
    }

    /// The external id with its module; `None` when the file gives none.
    #[must_use]
    pub fn xmlid(&self) -> Option<&'v str> {
        self.record.xmlid.as_deref()
    }

    /// How the record is written.
    #[must_use]
    pub fn action(&self) -> RecordAction {
        self.record.action
    }

    /// The module whose file it is.
    #[must_use]
    pub fn module(&self) -> ModuleRef<'v> {
        ModuleRef::of(self.snapshot, self.module)
    }

    /// Where the external id is written; in a CSV file this is the row.
    #[must_use]
    pub fn location(&self) -> Location<'v> {
        Location::new(self.path, self.record.place)
    }

    /// The lines of the record.
    #[must_use]
    pub fn extent(&self) -> Extent {
        Extent::new(Arc::clone(self.path), self.stamp, self.record.place)
    }

    /// A row of a CSV file with more or fewer cells than its header.
    #[must_use]
    pub fn problem(&self) -> Option<&'v LineProblem> {
        self.record.problem.as_ref()
    }

    /// The fields in source order.
    #[must_use]
    pub fn fields(&self) -> Vec<RecordField<'v>> {
        let fields = self.record.fields.iter();
        fields.map(|field| RecordField { field }).collect()
    }
}

/// A field of a record as it is written.
#[derive(Clone, Copy, Debug)]
pub struct RecordField<'v> {
    field: &'v WrittenField,
}

impl<'v> RecordField<'v> {
    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.field.name
    }

    /// The value.
    #[must_use]
    pub fn value(&self) -> &'v RecordValue {
        &self.field.value
    }

    /// The line, counted from 1.
    #[must_use]
    pub fn line(&self) -> u32 {
        self.field.line
    }

    /// A syntax error in the expression or the domain.
    #[must_use]
    pub fn problem(&self) -> Option<&'v LineProblem> {
        self.field.problem.as_ref()
    }
}

impl<'v> ModuleRef<'v> {
    /// The files that the manifest names in `data`, in the order of loading.
    pub fn data(&self) -> impl Iterator<Item = &'v str> + use<'v> {
        self.module.manifest.data.iter().map(|name| &**name)
    }

    /// The groups and access rights that files of the module create or change, in the order of
    /// loading.
    #[must_use]
    pub fn records(&self) -> Vec<RecordDefinitionRef<'v>> {
        let Self { snapshot, module } = *self;
        let files = snapshot.data.records().of_module(&module.name);
        let places = files.iter().enumerate().flat_map(|(file, facts)| {
            (0..facts.facts.records.len()).map(move |record| RecordPlace {
                module: module.name.clone(),
                file,
                record,
            })
        });
        places
            .filter_map(|place| RecordDefinitionRef::at(snapshot, &place))
            .collect()
    }
}

impl fmt::Debug for RecordDefinitionRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = self.xmlid().unwrap_or("?");
        write!(formatter, "RecordDefinitionRef({}, {id})", self.model())
    }
}
