// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which merged access record each record in a file is a part of.

use std::collections::HashMap;
use std::path::Path;

use om_struct::{AccessRef, Location, RecordDefinitionRef, View};

/// The steps of all access records of a view by file and line.
pub(in crate::check) struct MergedRecords<'v> {
    steps: HashMap<(&'v Path, u32), Vec<Step<'v>>>,
}

struct Step<'v> {
    place: Location<'v>,
    record: AccessRef<'v>,
    is_last: bool,
}

impl<'v> MergedRecords<'v> {
    pub(in crate::check) fn of(view: &'v View) -> Self {
        let mut steps: HashMap<_, Vec<_>> = HashMap::new();
        for record in view.access_records() {
            for (position, step) in record.definitions().iter().enumerate() {
                let place = step.location();
                let steps = steps.entry((place.path(), place.line())).or_default();
                steps.push(Step {
                    place,
                    record,
                    is_last: position == 0,
                });
            }
        }
        Self { steps }
    }

    /// The first record that the one in the file creates or changes.
    pub(super) fn with(&self, written: &RecordDefinitionRef<'v>) -> Option<AccessRef<'v>> {
        self.steps(written).next().map(|step| step.record)
    }

    /// The same when nothing changes the record later.
    pub(super) fn ending_with(&self, written: &RecordDefinitionRef<'v>) -> Option<AccessRef<'v>> {
        let mut steps = self.steps(written);
        steps.find(|step| step.is_last).map(|step| step.record)
    }

    fn steps(&self, written: &RecordDefinitionRef<'v>) -> impl Iterator<Item = &Step<'v>> {
        let place = written.location();
        let steps = self.steps.get(&(place.path(), place.line()));
        steps
            .into_iter()
            .flatten()
            .filter(move |step| step.place == place)
    }
}
