// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What users with some groups may do with the records of a model.

use super::domain::{is_closed, is_nothing};
use super::users::Users;
use super::{AccessRef, AccessRole, Operation, RecordFilter};
use crate::error::Error;
use crate::gap::Gap;
use crate::text::Name;
use crate::value::Value;
use crate::view::{Delegation, ModelRef};

/// Whether an operation is allowed and for which records.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// No record.
    Denied(Denial),
    /// The records that pass the filter.
    Allowed(RecordFilter),
    /// No known record allows the operation, but one that code computes might.
    Unknown,
}

/// What is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Denial {
    /// No access record allows the operation, or a restriction closes everything.
    NoGrant,
    /// The operation is not allowed on the parent model of `_inherits`.
    Parent(Name),
    /// Creating a record also creates its parent of `_inherits`, which is not allowed.
    Creation(Name),
}

/// The answer about one operation with everything that it is made of.
#[derive(Clone, Debug)]
pub struct Decision<'v> {
    pub(super) model: ModelRef<'v>,
    pub(super) operation: Operation,
    pub(super) users: Users,
    pub(super) outcome: Outcome,
    grants: Vec<AccessRef<'v>>,
    possible_grants: Vec<AccessRef<'v>>,
    group_rules: Vec<AccessRef<'v>>,
    restrictions: Vec<AccessRef<'v>>,
    parents: Vec<ParentDecision<'v>>,
    creates_parents: Vec<Name>,
    gaps: Vec<Gap>,
}

/// The answer about a parent model of `_inherits`.
#[derive(Clone, Debug)]
pub struct ParentDecision<'v> {
    delegation: Delegation<'v>,
    decision: Decision<'v>,
}

/// One question about models that lead to each other.
#[derive(Clone, Copy)]
struct Question<'q> {
    users: &'q Users,
    operation: Operation,
    /// Whether the model is asked about as a parent of another one.
    is_parent: bool,
    /// Whether conditions with the operator `access` are followed to other models.
    follows_conditions: bool,
}

/// The records of a model that matter for a question.
#[derive(Default)]
struct Relevant<'v> {
    grants: Vec<AccessRef<'v>>,
    possible_grants: Vec<AccessRef<'v>>,
    group_rules: Vec<AccessRef<'v>>,
    restrictions: Vec<AccessRef<'v>>,
    /// Records of rules with something that code computes.
    unclear_rules: Vec<AccessRef<'v>>,
}

impl<'v> ModelRef<'v> {
    /// Whether users with these groups, and with what those imply, may do the operation. Nothing
    /// is added to the groups: a real user also has one of `base.group_user`, `base.group_portal`
    /// and `base.group_public`.
    ///
    /// # Errors
    ///
    /// When a group does not exist or two of them exclude each other.
    pub fn decision(&self, operation: Operation, groups: &[&str]) -> Result<Decision<'v>, Error> {
        let users = Users::with(self.view, groups)?;
        Ok(self.decided_for(users, operation))
    }

    pub(super) fn decided_for(&self, users: Users, operation: Operation) -> Decision<'v> {
        let question = Question {
            users: &users,
            operation,
            is_parent: false,
            follows_conditions: true,
        };
        let mut decision = self.decide(question, &mut Vec::new());
        if !users.gaps.is_empty() {
            decision.outcome = Outcome::Unknown;
        }
        let of_users = users.computed_groups(self.view.access());
        let gaps = decision.gaps.into_iter().chain(of_users);
        decision.gaps = super::sorted(gaps.chain(users.gaps));
        decision
    }

    fn decide(&self, question: Question<'_>, passed: &mut Vec<&'v str>) -> Decision<'v> {
        passed.push(self.name());
        let relevant = self.relevant(question);
        let mut decision = Decision {
            model: *self,
            operation: question.operation,
            users: question.users.clone(),
            outcome: Outcome::Unknown,
            grants: relevant.grants,
            possible_grants: relevant.possible_grants,
            group_rules: relevant.group_rules,
            restrictions: relevant.restrictions,
            parents: Vec::new(),
            creates_parents: Vec::new(),
            gaps: self.common_access_gaps(&[question.operation], question.is_parent),
        };
        let needs_grant = !question.is_parent || self.version().asks_access_to_parents();
        let mut unclear = Vec::new();
        if needs_grant && decision.grants.is_empty() {
            if decision.possible_grants.is_empty() {
                decision.outcome = Outcome::Denied(Denial::NoGrant);
                return decision.with_gaps(&[]);
            }
        } else {
            unclear = relevant.unclear_rules;
        }
        if question.operation == Operation::Create && !question.is_parent {
            decision.creates_parents = self.creates_parents();
        }
        let outcome = decision.combine(question, passed);
        let is_open = !needs_grant || !decision.grants.is_empty();
        decision.outcome = match outcome {
            Outcome::Allowed(_) if !is_open => Outcome::Unknown,
            outcome => outcome,
        };
        unclear.extend(decision.possible_grants.iter().copied());
        decision.with_gaps(&unclear)
    }

    /// Sorts the access records by what they do for the question.
    fn relevant(&self, question: Question<'_>) -> Relevant<'v> {
        let mut found = Relevant::default();
        for access in self.access() {
            let record = access.record();
            let is_certain = record.operations.contains(&question.operation);
            let is_possible = is_certain || record.possible.contains(&question.operation);
            let may_apply = record.has_computed_groups || question.users.may_use(&access);
            if record.is_active == Some(false) || !is_possible || !may_apply {
                continue;
            }
            let is_known = is_certain
                && record.is_active == Some(true)
                && !record.has_computed_groups
                && !record.domain.is_computed;
            match record.role {
                AccessRole::Grant if self.is_closed(&access, question) => {}
                AccessRole::Grant if is_known => found.grants.push(access),
                AccessRole::Grant => found.possible_grants.push(access),
                _ if !is_known => found.unclear_rules.push(access),
                AccessRole::GroupRule => found.group_rules.push(access),
                AccessRole::GlobalRule => found.restrictions.push(access),
            }
        }
        found
    }

    /// Whether the domain of a record lets nothing through, together with the access to other
    /// models that it asks for.
    fn is_closed(&self, access: &AccessRef<'v>, question: Question<'_>) -> bool {
        let Some(domain) = access.conditions() else {
            return false;
        };
        let is_condition_closed = |field: &str, operation: Operation| {
            if !question.follows_conditions {
                return false;
            }
            let value = self.field(field).found().and_then(|field| field.comodel());
            let name = value.as_ref().and_then(Value::as_str);
            let Some(comodel) = name.and_then(|comodel| self.sibling(comodel)) else {
                return false;
            };
            let question = Question {
                operation,
                is_parent: false,
                follows_conditions: false,
                ..question
            };
            let decision = comodel.decide(question, &mut Vec::new());
            matches!(decision.outcome, Outcome::Denied(_))
        };
        is_nothing(domain) || is_closed(domain, &is_condition_closed)
    }
}

impl<'v> Decision<'v> {
    /// Joins the filters of the records with the answers about the parents.
    fn combine(&mut self, question: Question<'_>, passed: &mut Vec<&'v str>) -> Outcome {
        let passed_before = passed.clone();
        let answer = self.own_filters(question).and_then(|own| {
            let of_parents = self.ask_parents(question, passed)?;
            let are_created = self.ask_created_parents(question, &passed_before)?;
            Ok(of_parents
                .filter(|_| are_created)
                .map(|of_parents| [own, of_parents].concat()))
        });
        match answer {
            Ok(Some(filters)) => Outcome::Allowed(RecordFilter::all(filters)),
            Ok(None) => Outcome::Unknown,
            Err(denial) => Outcome::Denied(denial),
        }
    }

    /// What the access records of the model itself let through.
    fn own_filters(&self, question: Question<'_>) -> Result<Vec<RecordFilter>, Denial> {
        let is_joint = self.model.version().has_joint_access_model();
        let is_closed = |access: &AccessRef<'v>| self.model.is_closed(access, question);
        if is_joint && self.restrictions.iter().any(is_closed) {
            return Err(Denial::NoGrant);
        }
        let mut filters: Vec<_> = self.restrictions.iter().map(AccessRef::filter).collect();
        let choices = if is_joint {
            &self.grants
        } else {
            &self.group_rules
        };
        if !choices.is_empty() {
            let choices = choices.iter().map(AccessRef::filter);
            filters.push(RecordFilter::any(choices.collect()));
        }
        Ok(filters)
    }

    /// The filters of the parents of `_inherits`; `None` when an answer about one is not certain.
    fn ask_parents(
        &mut self,
        question: Question<'_>,
        passed: &mut Vec<&'v str>,
    ) -> Result<Option<Vec<RecordFilter>>, Denial> {
        let model = self.model;
        let mut filters = Some(Vec::new());
        for delegation in model.inherits() {
            let parent = model.sibling(delegation.model);
            let Some(parent) = parent.filter(|parent| {
                model.checks_parent(delegation.field) && !passed.contains(&parent.name())
            }) else {
                continue;
            };
            let question = Question {
                is_parent: true,
                ..question
            };
            let decision = parent.decide(question, passed);
            let outcome = decision.outcome.clone();
            self.add_parent(delegation, decision);
            match outcome {
                Outcome::Denied(_) => return Err(Denial::Parent(delegation.model.into())),
                Outcome::Unknown => filters = None,
                Outcome::Allowed(filter) => {
                    if let Some(filters) = &mut filters {
                        filters.push(RecordFilter::of_parent(delegation, &filter));
                    }
                }
            }
        }
        Ok(filters)
    }

    /// Whether the parents that are created together with the record surely can be.
    fn ask_created_parents(
        &mut self,
        question: Question<'_>,
        passed: &[&'v str],
    ) -> Result<bool, Denial> {
        let mut is_certain = true;
        for name in &self.creates_parents {
            let parent = self.model.sibling(name);
            let Some(parent) = parent.filter(|parent| !passed.contains(&parent.name())) else {
                continue;
            };
            let decision = parent.decide(question, &mut passed.to_vec());
            self.gaps.extend(decision.gaps);
            match decision.outcome {
                Outcome::Denied(_) => return Err(Denial::Creation(name.clone())),
                Outcome::Unknown => is_certain = false,
                Outcome::Allowed(_) => {}
            }
        }
        Ok(is_certain)
    }

    fn add_parent(&mut self, delegation: Delegation<'v>, decision: Self) {
        self.gaps.extend(decision.gaps.iter().cloned());
        self.parents.push(ParentDecision {
            delegation,
            decision,
        });
    }

    fn with_gaps(mut self, unclear: &[AccessRef<'v>]) -> Self {
        let own = unclear
            .iter()
            .flat_map(|access| access.record().gaps.clone());
        self.gaps = super::sorted(std::mem::take(&mut self.gaps).into_iter().chain(own));
        self
    }

    /// The answer.
    #[must_use]
    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    /// The operation that was asked about.
    #[must_use]
    pub fn operation(&self) -> Operation {
        self.operation
    }

    /// The access records that allow the operation to these groups.
    #[must_use]
    pub fn grants(&self) -> &[AccessRef<'v>] {
        &self.grants
    }

    /// The rules of these groups; a record needs one of them.
    #[must_use]
    pub fn group_rules(&self) -> &[AccessRef<'v>] {
        &self.group_rules
    }

    /// The rules without a group; a record needs all of them.
    #[must_use]
    pub fn restrictions(&self) -> &[AccessRef<'v>] {
        &self.restrictions
    }

    /// The parents of `_inherits` whose access or rules take part.
    #[must_use]
    pub fn parents(&self) -> &[ParentDecision<'v>] {
        &self.parents
    }

    /// For [`Operation::Create`]: the parents that are created together with the record as the
    /// same user.
    #[must_use]
    pub fn creates_parents(&self) -> &[Name] {
        &self.creates_parents
    }

    /// Why the answer may be another one.
    #[must_use]
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }
}

impl<'v> ParentDecision<'v> {
    /// The field that leads to the parent.
    #[must_use]
    pub fn field(&self) -> &'v str {
        self.delegation.field
    }

    /// The parent model.
    #[must_use]
    pub fn model(&self) -> &'v str {
        self.delegation.model
    }

    /// The answer about the parent. Before Odoo 20 it has only rules, because access to the parent
    /// itself is not asked about.
    #[must_use]
    pub fn decision(&self) -> &Decision<'v> {
        &self.decision
    }
}
