// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups, access records and what they allow, as one set of modules sees them.

mod access_record;
mod build;
mod code;
mod decision;
mod domain;
mod filter;
mod fingerprint;
mod gaps;
mod groups;
mod memory;
mod merge;
mod merged;
mod model;
mod naming;
mod openers;
mod overrides;
mod records;
mod regular;
mod scope;
mod users;
mod visibility;

use std::fmt;
use std::sync::RwLock;

use rustc_hash::{FxHashMap, FxHashSet};

pub(super) use self::code::SwitchingFunction;
pub use self::decision::{Decision, Denial, Outcome, ParentDecision};
pub use self::filter::RecordFilter;
pub use self::groups::{GroupField, GroupLink, GroupRef, GroupSwitch, RecordName};
pub(crate) use self::memory::AccessMemory;
pub(super) use self::naming::NamingPlaces;
pub use self::records::{AccessCondition, AccessRecord, AccessRef};
use self::scope::ScopedGap;
pub use self::visibility::Visibility;
use super::{View, ViewData};
use crate::gap::Gap;
use crate::lookup::Lookup;
use crate::snapshot::{Class, RecordPlace};
use crate::text::Name;
use crate::value::Value;

/// Groups of which a user has exactly one.
const EXCLUSIVE: [&str; 3] = ["base.group_user", "base.group_portal", "base.group_public"];

/// What can be done with records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Operation {
    /// Reading.
    Read,
    /// Changing.
    Write,
    /// Creating.
    Create,
    /// Deleting.
    Unlink,
}

/// What an access record does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessRole {
    /// Allows operations: `ir.model.access` and `ir.access` with a group.
    Grant,
    /// Narrows records for its groups: `ir.rule` with groups.
    GroupRule,
    /// Narrows records for everyone: `ir.rule` and `ir.access` without a group.
    GlobalRule,
}

/// Everything about access in one view.
#[derive(Debug, Default)]
pub(super) struct AccessData {
    /// The groups in the order of creation.
    groups: Vec<Group>,
    group_positions: FxHashMap<Name, u32>,
    /// The access records in the order of creation.
    records: Vec<Record>,
    by_model: FxHashMap<Name, Vec<u32>>,
    /// Names of privileges and categories.
    names: FxHashMap<Name, Name>,
    gaps: Vec<ScopedGap>,
    /// Pairs of a model and its parent with whether `create` of the model makes the parent as the
    /// superuser, found when asked for.
    superuser_creates: RwLock<FxHashMap<(Name, Name), bool>>,
}

#[derive(Debug, Default)]
struct Group {
    xmlid: Name,
    name: Name,
    privilege: Option<Name>,
    category: Option<Name>,
    implied: Vec<Implied>,
    implied_by: Vec<u32>,
    places: Vec<RecordPlace>,
    gaps: Vec<Gap>,
}

/// A direct link to an implied group.
#[derive(Debug)]
struct Implied {
    group: u32,
    /// `None` when Odoo adds the link itself.
    place: Option<RecordPlace>,
}

#[derive(Debug)]
struct Record {
    xmlid: Option<Name>,
    name: Name,
    role: AccessRole,
    /// `None` when the model is computed or not found.
    model: Option<Name>,
    /// Also the groups that no visible module has.
    groups: Vec<Name>,
    has_computed_groups: bool,
    operations: Vec<Operation>,
    /// Operations whose flags code computes.
    possible: Vec<Operation>,
    domain: Domain,
    is_active: Option<bool>,
    places: Vec<RecordPlace>,
    gaps: Vec<Gap>,
}

#[derive(Debug, Default)]
struct Domain {
    text: Option<Name>,
    conditions: Option<Value>,
    is_computed: bool,
}

impl Operation {
    /// All operations.
    pub const ALL: [Self; 4] = [Self::Read, Self::Write, Self::Create, Self::Unlink];

    /// The operation by the name that Odoo gives it: `read`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|operation| operation.name() == name)
    }

    /// The name that Odoo gives it: `read`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Create => "create",
            Self::Unlink => "unlink",
        }
    }

    /// The letter in `operation` of `ir.access`.
    fn letter(self) -> char {
        match self {
            Self::Read => 'r',
            Self::Write => 'u',
            Self::Create => 'c',
            Self::Unlink => 'd',
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl AccessData {
    fn add_record(&mut self, record: Record) {
        if let Some(model) = &record.model {
            let position = u32::try_from(self.records.len()).unwrap_or(u32::MAX);
            let positions = self.by_model.entry(model.clone()).or_default();
            positions.push(position);
        }
        self.records.push(record);
    }

    fn position(&self, xmlid: &str) -> Option<u32> {
        self.group_positions.get(xmlid).copied()
    }

    /// The groups with everything that they imply.
    fn closure(&self, groups: impl IntoIterator<Item = u32>) -> FxHashSet<u32> {
        let mut found = FxHashSet::default();
        let mut waiting: Vec<_> = groups.into_iter().collect();
        while let Some(position) = waiting.pop() {
            if found.insert(position) {
                let group = self.groups.get(position as usize);
                waiting.extend(
                    group
                        .iter()
                        .flat_map(|group| &group.implied)
                        .map(|link| link.group),
                );
            }
        }
        found
    }

    /// Names of privileges and categories by external id.
    fn by_name(&self) -> Vec<(&Name, &Name)> {
        let mut names: Vec<_> = self.names.iter().collect();
        names.sort();
        names
    }

    fn of_model(&self, model: &str) -> impl Iterator<Item = u32> {
        self.by_model.get(model).into_iter().flatten().copied()
    }
}

impl ViewData {
    fn access(&self) -> &AccessData {
        self.access.get_or_init(|| build::build(self))
    }

    fn group(&self, xmlid: &str) -> Lookup<u32> {
        let data = self.access();
        if let Some(position) = data.position(xmlid) {
            return Lookup::Found(position);
        }
        let gaps = data.gaps.iter().filter(|gap| {
            let is_creating = !matches!(gap.gap, Gap::RecordsChangedByCode { .. });
            let is_own = !matches!(
                gap.gap,
                Gap::MissingRecord { .. } | Gap::ChangeOfMissingRecord { .. }
            );
            is_creating && is_own && gap.touches_text(xmlid)
        });
        let gaps: Vec<_> = gaps.map(|gap| gap.gap.clone()).collect();
        if gaps.is_empty() {
            Lookup::Absent
        } else {
            Lookup::Unknown(gaps)
        }
    }

    /// External ids of models: `sale.model_sale_order` exists only in modules with a class of
    /// `sale.order`.
    fn model_ids(&self) -> FxHashMap<Name, Name> {
        let registry = &self.registry;
        let mut found = FxHashMap::default();
        for model in &registry.models {
            for step in &model.steps {
                let class = registry.classes.get(step.class as usize);
                if let Some(module) = class.and_then(|class| class.module.as_ref()) {
                    found.insert(external_id(module, &model.name), model.name.clone());
                }
            }
        }
        found
    }
}

/// Whether a module other than `base` has the class.
fn is_added(class: &Class) -> bool {
    class
        .module
        .as_deref()
        .is_some_and(|module| module != "base")
}

fn external_id(module: &str, model: &str) -> Name {
    format!("{module}.model_{}", model.replace('.', "_")).into()
}

impl View {
    /// The group with this external id: `sales_team.group_sale_manager`.
    #[must_use]
    pub fn group(&self, xmlid: &str) -> Lookup<GroupRef<'_>> {
        match self.data.group(xmlid) {
            Lookup::Found(position) => Lookup::Found(GroupRef::new(&self.data, position)),
            Lookup::Absent => Lookup::Absent,
            Lookup::Unknown(gaps) => Lookup::Unknown(gaps),
        }
    }

    /// All groups by external id.
    #[must_use]
    pub fn groups(&self) -> Vec<GroupRef<'_>> {
        let data = self.data.access();
        let mut positions: Vec<_> = data.group_positions.iter().collect();
        positions.sort();
        let positions = positions.into_iter();
        positions
            .map(|(_, position)| GroupRef::new(&self.data, *position))
            .collect()
    }

    /// All access records in the order of creation.
    pub fn access_records(&self) -> impl Iterator<Item = AccessRef<'_>> {
        let count = self.data.access().records.len();
        (0..)
            .take(count)
            .filter_map(|position| AccessRef::new(&self.data, position))
    }

    /// Everything that makes answers about groups and access uncertain. [`Self::gaps`] does not
    /// have these.
    #[must_use]
    pub fn access_gaps(&self) -> Vec<Gap> {
        let known = &self.data.access_gaps;
        known.get_or_init(|| self.find_access_gaps()).clone()
    }

    fn find_access_gaps(&self) -> Vec<Gap> {
        let data = self.data.access();
        let scoped = data.gaps.iter().map(|gap| gap.gap.clone());
        let of_groups = data.groups.iter().flat_map(|group| group.gaps.clone());
        let of_records = data.records.iter().flat_map(|record| record.gaps.clone());
        let of_code = overrides::all_gaps(&self.data);
        sorted(scoped.chain(of_groups).chain(of_records).chain(of_code))
    }
}

/// Each gap once, by file and line; those without a file are the last.
fn sorted(gaps: impl IntoIterator<Item = Gap>) -> Vec<Gap> {
    let mut found: Vec<Gap> = Vec::new();
    for gap in gaps {
        if !found.contains(&gap) {
            found.push(gap);
        }
    }
    found.sort_by(|gap, other| {
        let key = |gap: &Gap| {
            let path = gap.path().map(std::path::Path::to_path_buf);
            (path.is_none(), path, gap.line(), gap.to_string())
        };
        key(gap).cmp(&key(other))
    });
    found
}
