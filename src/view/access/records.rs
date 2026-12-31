// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Access records as the public API shows them.

use std::fmt;

use super::domain::access_conditions;
use super::{AccessRole, Operation, Record, RecordFilter};
use crate::gap::Gap;
use crate::snapshot::{Extent, RecordDefinitionRef};
use crate::syntax::Effect;
use crate::value::Value;
use crate::view::{ModelRef, View, ViewData};

/// A record of `ir.model.access`, `ir.rule` or `ir.access` after all its changes.
#[derive(Clone, Copy)]
pub struct AccessRef<'v> {
    pub(super) view: &'v ViewData,
    position: u32,
    record: &'v Record,
}

/// An access record without a borrow. It belongs to the view that gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AccessRecord {
    position: u32,
}

/// `('order_id', 'access', 'read')`: the record is allowed when its other record is.
#[derive(Clone, Copy, Debug)]
pub struct AccessCondition<'v> {
    field: &'v str,
    model: Option<&'v str>,
    operation: Operation,
}

impl AccessRecord {
    /// The record in the view that gave it.
    #[must_use]
    pub fn get<'v>(&self, view: &'v View) -> Option<AccessRef<'v>> {
        AccessRef::new(&view.data, self.position)
    }
}

impl<'v> AccessCondition<'v> {
    /// The field that leads to the other record.
    #[must_use]
    pub fn field(&self) -> &'v str {
        self.field
    }

    /// The model of the other record; `None` when the field is not found.
    #[must_use]
    pub fn model(&self) -> Option<&'v str> {
        self.model
    }

    /// The operation that must be allowed on it.
    #[must_use]
    pub fn operation(&self) -> Operation {
        self.operation
    }
}

impl<'v> AccessRef<'v> {
    pub(super) fn new(view: &'v ViewData, position: u32) -> Option<Self> {
        Some(Self {
            view,
            position,
            record: view.access().records.get(position as usize)?,
        })
    }

    pub(super) fn record(&self) -> &'v Record {
        self.record
    }

    /// The same record without a borrow.
    #[must_use]
    pub fn detach(&self) -> AccessRecord {
        AccessRecord {
            position: self.position,
        }
    }

    /// The external id; `None` when the file gives none.
    #[must_use]
    pub fn xmlid(&self) -> Option<&'v str> {
        self.record.xmlid.as_deref()
    }

    /// The name that describes the record.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.record.name
    }

    /// Whether it allows or narrows.
    #[must_use]
    pub fn role(&self) -> AccessRole {
        self.record.role
    }

    /// The model; `None` when it is computed or no visible module has it, see [`Self::gaps`].
    #[must_use]
    pub fn model(&self) -> Option<&'v str> {
        self.record.model.as_deref()
    }

    /// External ids of its groups, also of those that no visible module has.
    pub fn groups(&self) -> impl ExactSizeIterator<Item = &'v str> + use<'v> {
        self.record.groups.iter().map(|group| &**group)
    }

    /// The operations that it is about. A flag that code computes is among [`Self::gaps`].
    #[must_use]
    pub fn operations(&self) -> &'v [Operation] {
        &self.record.operations
    }

    /// The operations whose flags code computes.
    #[must_use]
    pub fn computed_operations(&self) -> &'v [Operation] {
        &self.record.possible
    }

    /// The domain as it is written, without spaces around it; `None` when there is none.
    #[must_use]
    pub fn domain(&self) -> Option<&'v str> {
        self.record.domain.text.as_deref()
    }

    /// The parsed domain. What depends on the user is [`Value::Computed`] in it.
    #[must_use]
    pub fn conditions(&self) -> Option<&'v Value> {
        self.record.domain.conditions.as_ref()
    }

    /// Which records the domain lets through: all, none or those of [`RecordFilter::Domain`].
    #[must_use]
    pub fn filter(&self) -> RecordFilter {
        match self.conditions() {
            Some(domain) if super::domain::is_nothing(domain) => RecordFilter::Nothing,
            Some(domain) if super::domain::is_everything(domain) => RecordFilter::All,
            None if self.domain().is_none() => RecordFilter::All,
            _ => RecordFilter::Domain(self.detach()),
        }
    }

    /// The conditions on access to other records, since Odoo 20.
    #[must_use]
    pub fn asks(&self) -> Vec<AccessCondition<'v>> {
        let domain = self.record.domain.conditions.as_ref();
        let own = self.model().and_then(|model| self.view.model(model));
        let own = own.map(|model| ModelRef::new(self.view, model));
        let asked = domain.map_or_else(Vec::new, access_conditions);
        let conditions = asked.into_iter().filter_map(|(field, operation)| {
            let field = own?.field(&field).found()?;
            let comodel = field.comodel();
            let model = comodel.as_ref().and_then(Value::as_str);
            Some(AccessCondition {
                field: field.name(),
                model: model
                    .and_then(|model| self.view.model(model))
                    .map(|model| &*model.name),
                operation,
            })
        });
        conditions.collect()
    }

    /// Whether it is switched on; `None` when code decides that.
    #[must_use]
    pub fn is_active(&self) -> Option<bool> {
        self.record.is_active
    }

    /// The functions that name the record and write `active`.
    #[must_use]
    pub fn switches(&self) -> Vec<Extent> {
        let Some(xmlid) = self.xmlid() else {
            return Vec::new();
        };
        let functions = self.view.switching_functions().iter();
        functions
            .filter(|function| function.names(xmlid))
            .filter(|function| {
                function
                    .facts()
                    .is_some_and(|facts| facts.has_effect(Effect::WritesActive))
            })
            .filter_map(|function| function.function.extent())
            .collect()
    }

    /// The places in files of data, the last change first. The last one creates the record.
    #[must_use]
    pub fn definitions(&self) -> Vec<RecordDefinitionRef<'v>> {
        RecordDefinitionRef::latest_first(&self.view.snapshot, &self.record.places)
    }

    /// Why the record may be another one than the files say.
    #[must_use]
    pub fn gaps(&self) -> Vec<Gap> {
        let data = self.view.access();
        let scoped = data.gaps.iter().filter(|gap| {
            let is_named = |xmlid| gap.touches_record(xmlid);
            self.xmlid().is_some_and(is_named)
        });
        let scoped = scoped.map(|gap| gap.gap.clone());
        super::sorted(self.record.gaps.iter().cloned().chain(scoped))
    }
}

impl PartialEq for AccessRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.view, other.view) && self.position == other.position
    }
}

impl Eq for AccessRef<'_> {}

impl fmt::Debug for AccessRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "AccessRef({})", self.xmlid().unwrap_or("?"))
    }
}
