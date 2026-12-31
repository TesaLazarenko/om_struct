// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a model has to do with access: its records, parents and reasons of uncertainty.

use std::collections::BTreeSet;

use super::overrides::{Override, Subject, central_overrides, own_overrides};
use super::{AccessRef, GroupRef, Operation, external_id};
use crate::gap::Gap;
use crate::rules::Version;
use crate::snapshot::DefinitionRef;
use crate::text::Name;
use crate::value::Value;
use crate::view::ModelRef;

impl<'v> ModelRef<'v> {
    /// The access records of the model in the order of creation.
    #[must_use]
    pub fn access(&self) -> Vec<AccessRef<'v>> {
        let records = self.view.access().of_model(self.name());
        records
            .filter_map(|position| AccessRef::new(self.view, position))
            .collect()
    }

    /// External ids of the model, the module that declared it first: `sale.model_sale_order`. A
    /// module has one only when it has a class of the model.
    #[must_use]
    pub fn external_ids(&self) -> Vec<Name> {
        let mut found: Vec<Name> = Vec::new();
        for step in &self.model.steps {
            let class = self.view.registry.classes.get(step.class as usize);
            let module = class.and_then(|class| class.module.as_ref());
            let xmlid = module.map(|module| external_id(module, self.name()));
            found.extend(xmlid.filter(|xmlid| !found.contains(xmlid)));
        }
        found
    }

    /// Whether an operation needs to be allowed on the parents of `_inherits` too. Before Odoo 20
    /// only their rules apply.
    #[must_use]
    pub fn checks_inherits_access(&self) -> bool {
        let classes = self.linearization();
        let mut values =
            classes.filter_map(|class| class.handle().attributes.get("_check_inherits_access"));
        self.version().asks_access_to_parents()
            && values.next().and_then(Value::truth) != Some(false)
    }

    /// Whether access to a parent of `_inherits` takes part in access to this model, for the parent
    /// to which this field leads. Before Odoo 20 only the rules of the parent do, in Odoo 19 when
    /// the field is stored.
    #[must_use]
    pub fn checks_parent(&self, field: &str) -> bool {
        match self.version() {
            Version::V17 | Version::V18 => true,
            Version::V19 => {
                let field = self.field(field).found();
                field.and_then(|field| field.argument("store")) != Some(Value::Bool(false))
            }
            Version::V20 => self.checks_inherits_access(),
        }
    }

    /// Why access to the model may differ from what the files say.
    #[must_use]
    pub fn access_gaps(&self) -> Vec<Gap> {
        let access = self.access();
        let of_records = access
            .iter()
            .flat_map(|access| access.record().gaps.clone());
        super::sorted(
            self.common_access_gaps(&Operation::ALL, false)
                .into_iter()
                .chain(of_records),
        )
    }

    /// Odoo asks a parent of `_inherits` only for its domain, not for its other methods.
    pub(super) fn common_access_gaps(&self, operations: &[Operation], is_parent: bool) -> Vec<Gap> {
        let gaps = self.view.access().gaps.iter();
        let touching = gaps.filter(|gap| gap.touches_model(self.name()));
        let scoped = touching.map(|gap| gap.gap.clone());
        let is_relevant = |gap: &Gap| {
            matches!(
                gap,
                Gap::UnavailableModule { .. }
                    | Gap::UnreadableFile { .. }
                    | Gap::DynamicModel { .. }
                    | Gap::MissingParent { .. }
            )
        };
        let own = self.gaps().into_iter().filter(is_relevant);
        let mut code = own_overrides(self.view, self.model, Subject::Records).to_vec();
        code.retain(|method| {
            let is_asked = method.operations.iter().any(|one| operations.contains(one));
            is_asked && (!is_parent || &*method.method == "_access_domain")
        });
        code.extend(central_overrides(self.view, Some(self.name())));
        scoped
            .chain(own)
            .chain(code.iter().map(Override::gap))
            .collect()
    }

    /// The parents that the ORM creates together with a record as the same user.
    pub(super) fn creates_parents(&self) -> Vec<Name> {
        if self.checks_inherits_access() {
            return Vec::new();
        }
        let parents = self.inherits().filter(|parent| {
            self.sibling(parent.model).is_some() && !self.creates_by_superuser(parent.model)
        });
        parents.map(|parent| parent.model.into()).collect()
    }

    /// Whether some `create` of the model makes the parent with `sudo` itself.
    pub(super) fn creates_by_superuser(&self, parent: &str) -> bool {
        let known = &self.view.access().superuser_creates;
        let key = (Name::from(self.name()), Name::from(parent));
        if let Some(answer) = known.read().ok().and_then(|known| known.get(&key).copied()) {
            return answer;
        }
        let call = format!("env['{parent}'].sudo().create(");
        let answer = self.linearization().any(|class| has_call(&class, &call));
        if let Ok(mut known) = known.write() {
            known.insert(key, answer);
        }
        answer
    }

    /// The parents of `_inherits` with their own ones.
    pub(super) fn ancestors(&self) -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        let mut waiting = vec![*self];
        while let Some(model) = waiting.pop() {
            for parent in model.inherits() {
                let Some(parent) = self.sibling(parent.model) else {
                    continue;
                };
                if found.iter().all(|known| known.name() != parent.name()) {
                    found.push(parent);
                    waiting.push(parent);
                }
            }
        }
        found
    }

    /// The groups that records name, by external id.
    pub(super) fn groups_of(
        &self,
        records: impl Iterator<Item = AccessRef<'v>>,
    ) -> Vec<GroupRef<'v>> {
        let data = self.view.access();
        let names: BTreeSet<_> = records.flat_map(|access| access.groups()).collect();
        let positions = names.into_iter().filter_map(|name| data.position(name));
        positions
            .map(|position| GroupRef::new(self.view, position))
            .collect()
    }
}

fn has_call(class: &DefinitionRef<'_>, call: &str) -> bool {
    let create = class.member("create").filter(|_| class.module().is_some());
    let extent = create.and_then(|create| create.extent());
    let text = extent.and_then(|extent| extent.text().ok());
    text.is_some_and(|text| {
        let joined: String = text.split_whitespace().collect();
        joined.replace('"', "'").contains(call)
    })
}
