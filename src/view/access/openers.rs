// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which groups open an operation.

use super::users::Users;
use super::{AccessRef, AccessRole, Decision, Denial, GroupRef, Operation, Outcome, Record};
use crate::view::ModelRef;

/// Models with the groups that open each of them.
type Needs<'v> = Vec<(ModelRef<'v>, Vec<GroupRef<'v>>)>;

impl<'v> ModelRef<'v> {
    /// The groups that grants of these models name for the operation.
    fn granted_groups(&self, operation: Operation, models: &[Self]) -> Vec<GroupRef<'v>> {
        let records = models.iter().flat_map(Self::access);
        self.groups_of(records.filter(|access| {
            access.role() == AccessRole::Grant
                && access.is_active() != Some(false)
                && access.operations().contains(&operation)
        }))
    }

    /// The groups in the grants of `named` whose users, alone or with the groups of `users`, get
    /// such an outcome for this model.
    fn openers(
        &self,
        operation: Operation,
        named: &[Self],
        users: &Users,
        is_open: impl Fn(&Outcome) -> bool,
    ) -> Vec<GroupRef<'v>> {
        let opens = |users: Users| is_open(&self.decided_for(users, operation).outcome);
        let groups = self.granted_groups(operation, named).into_iter();
        groups
            .filter(|group| opens(Users::of_group(group)) || users.joined(group).is_some_and(opens))
            .collect()
    }

    /// The model whose own access records refuse the operation: this one, a parent of `_inherits`
    /// or a parent of that parent.
    fn refused_by(self, users: &Users, operation: Operation) -> Option<Self> {
        let mut model = self;
        let mut passed = vec![model.name()];
        loop {
            match model.decided_for(users.clone(), operation).outcome {
                Outcome::Denied(Denial::Parent(name) | Denial::Creation(name)) => {
                    model = model.sibling(&name)?;
                    if passed.contains(&model.name()) {
                        return None;
                    }
                    passed.push(model.name());
                }
                Outcome::Denied(Denial::NoGrant) => return Some(model),
                _ => return None,
            }
        }
    }
}

impl<'v> Decision<'v> {
    /// The groups that open the operation, alone or together with the groups that were asked
    /// about. Groups that exclude those are left out if there are others. When a parent is closed
    /// or cannot be created, these are the groups that open it.
    #[must_use]
    pub fn granted_to(&self) -> Vec<GroupRef<'v>> {
        let asked = match &self.outcome {
            Outcome::Denied(Denial::Parent(name) | Denial::Creation(name)) => {
                self.model.sibling(name).unwrap_or(self.model)
            }
            _ => self.model,
        };
        let is_open = |outcome: &Outcome| matches!(outcome, Outcome::Allowed(_));
        let mut groups = asked.openers(self.operation, &[asked], &self.users, is_open);
        if groups.is_empty() && !asked.granted_groups(self.operation, &[asked]).is_empty() {
            // The groups of the model open only a part, those that open the parents may open all.
            groups = asked.openers(self.operation, &asked.ancestors(), &self.users, is_open);
        }
        self.users.keep_possible(&mut groups);
        groups
    }

    /// What a refused operation needs when no single group opens it: models with the groups that
    /// open each of them. A user needs one group for every model.
    #[must_use]
    pub fn needs(&self) -> Vec<(ModelRef<'v>, Vec<GroupRef<'v>>)> {
        // The groups that were asked about may exclude those that are needed.
        let needs = self.needs_of(&self.users, &[]);
        needs
            .or_else(|| self.needs_of(&Users::default(), &[]))
            .unwrap_or_default()
    }

    /// `opened` has the names of the models that groups in `users` were already added for.
    fn needs_of(&self, users: &Users, opened: &[&str]) -> Option<Needs<'v>> {
        let is_open = |outcome: &Outcome| {
            !matches!(outcome, Outcome::Unknown | Outcome::Denied(Denial::NoGrant))
        };
        let Some(model) = self.model.refused_by(users, self.operation) else {
            return Some(Vec::new());
        };
        if opened.contains(&model.name()) {
            return None;
        }
        let mut groups = model.openers(self.operation, &[model], users, is_open);
        users.keep_possible(&mut groups);
        let opened = [opened, &[model.name()]].concat();
        let mut rest = groups
            .iter()
            .find_map(|group| self.needs_of(&users.joined(group)?, &opened))?;
        rest.insert(0, (model, groups));
        Some(rest)
    }

    /// The groups of access records whose flag for this operation or `active` code computes, by
    /// external id.
    #[must_use]
    pub fn possibly_granted_to(&self) -> Vec<GroupRef<'v>> {
        let is_possible = |access: &AccessRef<'v>| {
            let is_certain = access.operations().contains(&self.operation);
            let may_be = access.computed_operations().contains(&self.operation);
            access.role() == AccessRole::Grant
                && match access.is_active() {
                    Some(true) => may_be,
                    Some(false) => false,
                    None => may_be || is_certain,
                }
        };
        let records = self.model.access().into_iter().filter(is_possible);
        self.model.groups_of(records)
    }

    /// The access records of these groups that are not active in the files but that some function
    /// switches.
    #[must_use]
    pub fn switched(&self) -> Vec<AccessRef<'v>> {
        let records = self.model.access().into_iter();
        records
            .filter(|access| access.is_active() != Some(true) && self.users.may_use(access))
            .filter(|access| access.record().is_about(self.operation))
            .filter(|access| !access.switches().is_empty())
            .collect()
    }
}

impl Record {
    fn is_about(&self, operation: Operation) -> bool {
        self.operations.contains(&operation) || self.possible.contains(&operation)
    }
}
