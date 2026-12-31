// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Groups as the public API shows them.

use std::collections::BTreeSet;
use std::fmt;

use super::{AccessRef, EXCLUSIVE, Group, Visibility};
use crate::gap::Gap;
use crate::snapshot::{Extent, GroupUse, RecordDefinitionRef, RecordPlace};
use crate::text::Name;
use crate::view::{FieldRef, ModelRef, ViewData};

/// A group as the view sees it: other modules may add implied groups to it.
#[derive(Clone, Copy)]
pub struct GroupRef<'v> {
    pub(super) view: &'v ViewData,
    pub(super) position: u32,
    group: &'v Group,
}

/// A direct link between two groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupLink<'v> {
    group: GroupRef<'v>,
    place: Option<&'v RecordPlace>,
}

/// A privilege or a category of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordName<'v> {
    xmlid: &'v str,
    name: &'v str,
}

/// What gives a group to users while Odoo runs.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum GroupSwitch<'v> {
    /// A field of `res.config.settings` with `implied_group`.
    Setting {
        /// The field.
        field: FieldRef<'v>,
        /// The groups that get the group.
        groups: Vec<Name>,
    },
    /// A function that writes links between groups and names the group, itself or in a call.
    Code {
        /// The name of the function.
        function: Name,
        /// The other groups that the function names.
        groups: Vec<Name>,
        /// Where it is.
        extent: Extent,
    },
}

/// A field that names a group in `groups`.
#[derive(Clone, Copy, Debug)]
pub struct GroupField<'v> {
    field: FieldRef<'v>,
    is_excluded: bool,
}

impl<'v> GroupLink<'v> {
    /// The other group.
    #[must_use]
    pub fn group(&self) -> GroupRef<'v> {
        self.group
    }

    /// The record that adds the link; `None` when Odoo adds it itself, which depends on all
    /// installed modules.
    #[must_use]
    pub fn definition(&self) -> Option<RecordDefinitionRef<'v>> {
        RecordDefinitionRef::at(&self.group.view.snapshot, self.place?)
    }
}

impl<'v> RecordName<'v> {
    /// The external id.
    #[must_use]
    pub fn xmlid(&self) -> &'v str {
        self.xmlid
    }

    /// The name that users see.
    #[must_use]
    pub fn name(&self) -> &'v str {
        self.name
    }
}

impl<'v> GroupField<'v> {
    /// The field in the model that declares it.
    #[must_use]
    pub fn field(&self) -> FieldRef<'v> {
        self.field
    }

    /// Whether the group is named with `!`, so it does not see the field.
    #[must_use]
    pub fn is_excluded(&self) -> bool {
        self.is_excluded
    }
}

impl<'v> GroupRef<'v> {
    pub(super) fn new(view: &'v ViewData, position: u32) -> Self {
        static MISSING: std::sync::LazyLock<Group> = std::sync::LazyLock::new(Group::default);
        let group = view.access().groups.get(position as usize);
        Self {
            view,
            position,
            group: group.unwrap_or(&MISSING),
        }
    }

    /// The external id.
    #[must_use]
    pub fn xmlid(&self) -> &'v str {
        &self.group.xmlid
    }

    /// The name that users see.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.group.name
    }

    /// The name with the one of its privilege, or of its category before Odoo 19: `Sales /
    /// Administrator`.
    #[must_use]
    pub fn full_name(&self) -> String {
        match self.privilege().or_else(|| self.category()) {
            Some(owner) => format!("{} / {}", owner.name, self.name()),
            None => self.name().into(),
        }
    }

    /// The privilege, since Odoo 19.
    #[must_use]
    pub fn privilege(&self) -> Option<RecordName<'v>> {
        self.record_name(self.group.privilege.as_ref())
    }

    /// The category, before Odoo 19.
    #[must_use]
    pub fn category(&self) -> Option<RecordName<'v>> {
        self.record_name(self.group.category.as_ref())
    }

    fn record_name(&self, xmlid: Option<&'v Name>) -> Option<RecordName<'v>> {
        let xmlid = xmlid?;
        let name = self.view.access().names.get(xmlid)?;
        Some(RecordName { xmlid, name })
    }

    /// The groups that it gives directly, by external id.
    #[must_use]
    pub fn implied(&self) -> Vec<GroupLink<'v>> {
        let links = self.group.implied.iter().map(|link| GroupLink {
            group: Self::new(self.view, link.group),
            place: link.place.as_ref(),
        });
        by_xmlid(links.collect(), |link| link.group)
    }

    /// The groups that give it directly, by external id.
    #[must_use]
    pub fn implied_by(&self) -> Vec<GroupLink<'v>> {
        let links = self.group.implied_by.iter().map(|position| {
            let group = Self::new(self.view, *position);
            let mut links = group.group.implied.iter();
            let link = links.find(|link| link.group == self.position);
            GroupLink {
                group,
                place: link.and_then(|link| link.place.as_ref()),
            }
        });
        by_xmlid(links.collect(), |link| link.group)
    }

    /// Everything that it gives, directly or not, by external id.
    #[must_use]
    pub fn all_implied(&self) -> Vec<Self> {
        self.reached(|group| group.implied.iter().map(|link| link.group).collect())
    }

    /// Everything that gives it, directly or not, by external id.
    #[must_use]
    pub fn all_implied_by(&self) -> Vec<Self> {
        self.reached(|group| group.implied_by.clone())
    }

    fn reached(&self, next: impl Fn(&Group) -> Vec<u32>) -> Vec<Self> {
        let mut found = BTreeSet::new();
        let mut waiting = next(self.group);
        while let Some(position) = waiting.pop() {
            if position != self.position && found.insert(position) {
                waiting.extend(next(Self::new(self.view, position).group));
            }
        }
        let groups = found
            .into_iter()
            .map(|position| Self::new(self.view, position));
        by_xmlid(groups.collect(), |group| *group)
    }

    /// `disjoint_ids` of Odoo: for `base.group_user`, `base.group_portal` and `base.group_public` the
    /// other two, because a user has exactly one of them.
    #[must_use]
    pub fn disjoint(&self) -> Vec<Self> {
        let is_exclusive = EXCLUSIVE.contains(&self.xmlid());
        let exclusive = EXCLUSIVE.iter().filter(|_| is_exclusive);
        let others = exclusive.filter(|xmlid| **xmlid != self.xmlid());
        let positions = others.filter_map(|xmlid| self.view.access().position(xmlid));
        let groups = positions.map(|position| Self::new(self.view, position));
        by_xmlid(groups.collect(), |group| *group)
    }

    /// The settings and the functions that give the group to users or take it away.
    #[must_use]
    pub fn switches(&self) -> Vec<GroupSwitch<'v>> {
        let model = self.view.model("res.config.settings");
        let model = model.map(|model| ModelRef::new(self.view, model));
        let fields = model.into_iter().flat_map(|model| model.fields());
        let settings = fields.filter_map(|field| {
            let setting = GroupSetting::of(&field)?;
            let is_own = setting.given.iter().any(|name| **name == *self.xmlid());
            is_own.then_some(GroupSwitch::Setting {
                field,
                groups: setting.receivers,
            })
        });
        let functions = self.view.switching_functions().iter();
        let functions = functions
            .filter(|function| {
                let is_group = |name: &str| self.view.access().position(name).is_some();
                function.switches(self.xmlid(), is_group)
            })
            .filter_map(|function| {
                let facts = function.facts()?;
                let is_other = |name: &&Name| {
                    ***name != *self.xmlid() && self.view.access().position(name).is_some()
                };
                let mut groups: Vec<_> = facts.strings.iter().filter(is_other).cloned().collect();
                groups.sort_unstable();
                Some(GroupSwitch::Code {
                    function: facts.name.clone(),
                    groups,
                    extent: function.function.extent()?,
                })
            });
        settings.chain(functions).collect()
    }

    /// The access records that name the group, in the order of creation.
    #[must_use]
    pub fn access(&self) -> Vec<AccessRef<'v>> {
        let records = (0..).zip(&self.view.access().records);
        records
            .filter(|(_, record)| record.groups.contains(&self.group.xmlid))
            .filter_map(|(position, _)| AccessRef::new(self.view, position))
            .collect()
    }

    /// The fields that name the group in `groups`, by model and name.
    #[must_use]
    pub fn fields(&self) -> Vec<GroupField<'v>> {
        let is_own = |names: &[Name]| names.iter().any(|name| **name == *self.xmlid());
        let fields = self.view.fields_with_groups().filter_map(|field| {
            let Visibility::Groups { any_of, none_of } = field.visibility() else {
                return None;
            };
            let is_excluded = is_own(&none_of);
            (is_excluded || is_own(&any_of)).then_some(GroupField { field, is_excluded })
        });
        fields.collect()
    }

    /// The places outside of access records and fields that name the group: menus, actions, views,
    /// users in files of data, Python and scripts.
    #[must_use]
    pub fn uses(&self) -> Vec<GroupUse> {
        self.view.uses_of_group(self.xmlid())
    }

    /// The places in files of data, the last change first. The last one creates the group.
    #[must_use]
    pub fn definitions(&self) -> Vec<RecordDefinitionRef<'v>> {
        RecordDefinitionRef::latest_first(&self.view.snapshot, &self.group.places)
    }

    /// Why the group or its access records may be others than the files say.
    #[must_use]
    pub fn gaps(&self) -> Vec<Gap> {
        let access = self.access();
        let mut touched = access
            .iter()
            .filter_map(AccessRef::xmlid)
            .collect::<Vec<_>>();
        touched.push(self.xmlid());
        let gaps = self.view.access().gaps.iter();
        let touching = gaps.filter(|gap| touched.iter().any(|id| gap.touches_record(id)));
        let scoped = touching.map(|gap| gap.gap.clone());
        let of_records = access.iter().flat_map(|access| &access.record().gaps);
        let own = self.group.gaps.iter().chain(of_records).cloned();
        super::sorted(own.chain(scoped))
    }
}

/// What a field of `res.config.settings` with `implied_group` does when it is on.
pub(super) struct GroupSetting {
    pub(super) given: Vec<Name>,
    /// The groups that imply the given ones from then on.
    pub(super) receivers: Vec<Name>,
}

impl GroupSetting {
    pub(super) fn of(field: &FieldRef<'_>) -> Option<Self> {
        let given = field.argument("implied_group")?;
        let receivers = field.argument("group");
        let receivers = receivers.as_ref().and_then(|groups| groups.as_str());
        Some(Self {
            given: names(given.as_str()?),
            receivers: names(receivers.unwrap_or("base.group_user")),
        })
    }
}

fn names(list: &str) -> Vec<Name> {
    let names = list.split(',').map(str::trim);
    names
        .filter(|name| !name.is_empty())
        .map(Name::from)
        .collect()
}

fn by_xmlid<'v, T>(mut found: Vec<T>, group: impl Fn(&T) -> GroupRef<'v>) -> Vec<T> {
    found.sort_by_key(|item| group(item).xmlid());
    found
}

impl PartialEq for GroupRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.view, other.view) && self.position == other.position
    }
}

impl Eq for GroupRef<'_> {}

impl fmt::Debug for GroupRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "GroupRef({})", self.xmlid())
    }
}
