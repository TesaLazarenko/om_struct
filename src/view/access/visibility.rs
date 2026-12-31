// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Who sees a field.

use std::collections::BTreeSet;

use super::overrides::{Override, Subject, overrides_of_users, own_overrides};
use super::users::Users;
use crate::error::Error;
use crate::gap::Gap;
use crate::member::{FieldFacts, MemberContent};
use crate::model_name::ModelName;
use crate::snapshot::{GroupUse, MemberDefinitionRef};
use crate::syntax::{GroupName, Unpacked, ViewPart, unpacked_values};
use crate::text::Name;
use crate::value::Value;
use crate::view::{FieldRef, ModelRef, ViewData};

/// The group that a user has only in developer mode, as far as fields are concerned.
const DEVELOPER: &str = "base.group_no_one";

/// Which users see a field and may write it. Until Odoo 18 `create` does not ask about groups of
/// fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Visibility {
    /// Everyone who may read the record.
    Everyone,
    /// Only the superuser: `groups='.'`.
    Nobody,
    /// Some users.
    Groups {
        /// The user needs one of these; when there is none, everyone is let in.
        any_of: Vec<Name>,
        /// A user with one of these does not see the field, whatever else they have.
        none_of: Vec<Name>,
    },
    /// Code computes the groups.
    Unknown,
}

/// The groups of a list that let in and those that are written with `!`.
fn written_groups(list: &str) -> (Vec<Name>, Vec<Name>) {
    let names = list.split(',').map(str::trim);
    let names = names.filter(|name| !name.is_empty());
    let (excluded, allowed): (Vec<&str>, Vec<&str>) = names.partition(|name| name.starts_with('!'));
    let excluded = excluded.iter().map(|name| name.trim_start_matches('!'));
    (
        allowed.into_iter().map(Name::from).collect(),
        excluded.map(Name::from).collect(),
    )
}

impl ViewData {
    /// The fields with a definition that passes `groups` or arguments with `**`, by model and
    /// name.
    pub(super) fn fields_with_groups(&self) -> impl Iterator<Item = FieldRef<'_>> {
        let mut candidates: BTreeSet<(&Name, &Name)> = BTreeSet::new();
        for class in &self.registry.classes {
            let ModelName::Literal(model) = &class.model else {
                continue;
            };
            let members = class.members.iter().filter(|member| {
                let MemberContent::Field(facts) = &member.content else {
                    return false;
                };
                facts.argument("groups").is_some() || facts.has_unpack()
            });
            candidates.extend(members.map(|member| (model, &member.name)));
        }
        candidates.into_iter().filter_map(|(model, name)| {
            let model = ModelRef::new(self, self.model(model)?);
            model.field(name).found()
        })
    }
}

impl FieldRef<'_> {
    /// Which groups of users the field is for. Whether they may read the model at all is told by
    /// [`ModelRef::decision`](crate::ModelRef::decision).
    #[must_use]
    pub fn visibility(&self) -> Visibility {
        match self.groups_argument() {
            Ok(Some(list)) if list.trim() == "." => Visibility::Nobody,
            Ok(Some(list)) => {
                let (any_of, none_of) = written_groups(&list);
                if any_of.is_empty() && none_of.is_empty() {
                    Visibility::Everyone
                } else {
                    Visibility::Groups { any_of, none_of }
                }
            }
            Ok(None) => Visibility::Everyone,
            Err(Computed) => Visibility::Unknown,
        }
    }

    /// Whether users with these groups, and with what those imply, see the field outside
    /// developer mode; `None` when code decides that.
    ///
    /// # Errors
    ///
    /// When a group does not exist or two of them exclude each other.
    pub fn is_visible_to(&self, groups: &[&str]) -> Result<Option<bool>, Error> {
        let users = Users::with(self.model().view, groups)?;
        let answer = self.lets_in(&users).filter(|_| users.gaps.is_empty());
        Ok(answer.and_then(|(is_let_in, others)| {
            let gains = users.gains(self.model().view.access(), &others);
            gains.is_empty().then_some(is_let_in)
        }))
    }

    /// Whether the groups of the users let them in, and the groups that would change that; `None`
    /// when code computes the groups of the field.
    fn lets_in(&self, users: &Users) -> Option<(bool, Vec<Name>)> {
        let data = self.model().view.access();
        let has_any = |names: &[Name]| {
            let mut names = names.iter().filter(|name| &***name != DEVELOPER);
            names.any(|name| users.has(data, name))
        };
        match self.visibility() {
            Visibility::Everyone => Some((true, Vec::new())),
            Visibility::Nobody => Some((false, Vec::new())),
            Visibility::Groups { none_of, .. } if has_any(&none_of) => Some((false, Vec::new())),
            Visibility::Groups { any_of, none_of } if any_of.is_empty() || has_any(&any_of) => {
                Some((true, none_of))
            }
            Visibility::Groups { mut any_of, .. } => {
                any_of.retain(|name| &**name != DEVELOPER);
                Some((false, any_of))
            }
            Visibility::Unknown => None,
        }
    }

    /// Why other users may see the field than [`Self::visibility`] tells.
    #[must_use]
    pub fn visibility_gaps(&self) -> Vec<Gap> {
        let mut gaps = Vec::new();
        if self.visibility() == Visibility::Unknown {
            gaps.extend(self.computed_groups_gap());
        }
        let model = self.model();
        let own = own_overrides(model.view, model.model, Subject::Fields);
        gaps.extend(own.iter().map(Override::gap));
        if matches!(self.visibility(), Visibility::Groups { .. }) {
            gaps.extend(overrides_of_users(model.view).iter().map(Override::gap));
        }
        super::sorted(gaps)
    }

    /// Why the answer of [`Self::is_visible_to`] may be another one: [`Self::visibility_gaps`] and
    /// the places where code may give these users a group that changes it.
    ///
    /// # Errors
    ///
    /// The same as for [`Self::is_visible_to`].
    pub fn visibility_gaps_for(&self, groups: &[&str]) -> Result<Vec<Gap>, Error> {
        let view = self.model().view;
        let users = Users::with(view, groups)?;
        let (_, others) = self.lets_in(&users).unwrap_or_default();
        let gains = users.gains(view.access(), &others);
        let gaps = self.visibility_gaps().into_iter();
        Ok(super::sorted(gaps.chain(users.gaps).chain(gains)))
    }

    /// The attributes `groups` in views of the model that show or hide the field there, also those
    /// of the elements around it. The field itself stays readable.
    #[must_use]
    pub fn groups_in_views(&self) -> Vec<GroupUse> {
        let is_shown = |name: &GroupName| name.part.as_ref().is_some_and(|part| self.is_in(part));
        let view = self.model().view;
        view.uses_around_field(self.name(), is_shown)
    }

    /// Whether a part of a view covers the field.
    fn is_in(&self, part: &ViewPart) -> bool {
        let Some(shown) = &part.model else {
            return false;
        };
        let paths = part.fields.iter().filter_map(|path| path.split_last());
        paths
            .filter(|(last, _)| ***last == *self.name())
            .any(|(_, outer)| {
                self.shown_model(shown, outer).as_deref() == Some(self.model().name())
            })
    }

    /// The model of a list inside of the fields of a view.
    fn shown_model(&self, shown: &str, outer: &[Name]) -> Option<Name> {
        let mut name = Name::from(shown);
        for field in outer {
            let model = self.model().sibling(&name)?;
            let comodel = model.field(field).found()?.comodel();
            // An heir may name a field that only stands beside.
            if let Some(Value::Str(comodel)) = comodel {
                name = comodel;
            }
        }
        Some(name)
    }

    fn computed_groups_gap(&self) -> Option<Gap> {
        let is_deciding = |definition: &MemberDefinitionRef<'_>| {
            let facts = field_facts(definition);
            facts.is_some_and(|facts| facts.argument("groups").is_some() || facts.has_unpack())
        };
        let deciding = self.definitions().find(is_deciding);
        let definition = deciding.or_else(|| self.definitions().next())?;
        let location = definition.location();
        Some(Gap::ComputedRecord {
            record: format!("{}.{}", self.model().name(), self.name()).into(),
            field: "groups".into(),
            path: location.path().to_path_buf(),
            line: location.line(),
        })
    }

    /// The value of `groups`.
    fn groups_argument(&self) -> Result<Option<Name>, Computed> {
        match self.argument("groups") {
            Some(Value::Str(list)) => return Ok(Some(list)),
            Some(Value::Computed(_)) => return Err(Computed),
            Some(_) => return Ok(None),
            None => {}
        }
        for definition in self.definitions() {
            let facts = field_facts(&definition);
            if facts.is_some_and(FieldFacts::has_unpack)
                && let Some(list) = unpacked_groups(&definition)?
            {
                return Ok(Some(list));
            }
        }
        Ok(None)
    }
}

/// Code decides, and it is not followed.
struct Computed;

fn field_facts<'v>(definition: &MemberDefinitionRef<'v>) -> Option<&'v FieldFacts> {
    match definition.content() {
        MemberContent::Field(facts) => Some(facts),
        _ => None,
    }
}

/// `groups` that a definition takes with `**`: from a constant dictionary or from a function of
/// the project, which has nothing to do with it unless its body has this word. The same goes for
/// a class of fields with its own `__init__`.
fn unpacked_groups(definition: &MemberDefinitionRef<'_>) -> Result<Option<Name>, Computed> {
    let owner = definition.owner();
    let snapshot = owner.snapshot().data();
    let text = definition.extent().and_then(|extent| extent.text().ok());
    let values = unpacked_values(text.ok_or(Computed)?.trim_start()).ok_or(Computed)?;
    let mut found = None;
    for value in &values {
        match value {
            Unpacked::Call(function) => {
                let function = snapshot.function_near(owner.handle(), function);
                let function = function.ok_or(Computed)?;
                if function.facts().ok_or(Computed)?.mentions("groups") {
                    return Err(Computed);
                }
            }
            Unpacked::Name(name) => {
                let value = snapshot.constant_near(owner.handle(), name);
                let Some(Value::Dict(items)) = value.as_deref() else {
                    return Err(Computed);
                };
                let mut items = items.iter();
                match items.find(|(key, _)| key.as_str() == Some("groups")) {
                    Some((_, Value::Str(list))) => found = Some(list.clone()),
                    Some((_, Value::Computed(_))) => return Err(Computed),
                    _ => {}
                }
            }
        }
    }
    if values.is_empty() && found.is_none() {
        let class = field_facts(definition).ok_or(Computed)?.class();
        let classes = std::iter::once(class).chain(&class.ancestry);
        for class in classes.filter(|class| class.module.is_some()) {
            let init = snapshot.method(class, "__init__");
            let facts = init.as_ref().and_then(|init| init.facts());
            if facts.is_some_and(|facts| facts.mentions("groups")) {
                return Err(Computed);
            }
        }
    }
    Ok(found)
}
