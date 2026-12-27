// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of fields after all definitions are merged, as Odoo sets fields up.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use super::refs::{FieldRef, ModelRef};
use super::selection::{merged_ondelete, merged_selection};
use crate::member::{FieldFacts, MemberContent};
use crate::rules::FLAGS;
use crate::snapshot::ModelName;
use crate::text::Name;
use crate::value::Value;

/// Parameters that have a value because of other parameters or fields.
const IMPLIED: [&str; 6] = [
    "aggregator",
    "currency_field",
    "sanitize_attributes",
    "sanitize_conditional_comments",
    "sanitize_output_method",
    "sanitize_tags",
];

/// More steps through related fields are taken for a loop.
const MAX_STEPS: u32 = 500;

/// Parameters that a related field takes from its target unless it has its own.
const TAKEN_FROM_TARGET: [&str; 20] = [
    "string",
    "help",
    "groups",
    "aggregator",
    "group_operator",
    "comodel_name",
    "selection",
    "context",
    "domain",
    "translate",
    "digits",
    "size",
    "trim",
    "sanitize",
    "sanitize_tags",
    "sanitize_attributes",
    "sanitize_style",
    "strip_style",
    "strip_classes",
    "model_field",
];

/// Parameters that a field always has: Odoo derives them when nobody passes them.
const DERIVED: [&str; 3] = ["related", "delegate", "ondelete"];

impl<'v> FieldRef<'v> {
    /// The parameter after all definitions are merged, with what Odoo adds to computed, related
    /// and delegated fields.
    ///
    /// `None` means that nobody passes it, so the default of the field class applies. The flags
    /// `store`, `readonly`, `required`, `copy` and `company_dependent` have a value also then,
    /// unless [`Self::has_unpack`]. [`Value::Computed`] is passed by code that the library does
    /// not run; it is also the answer when [`Self::related_field`] is not found and would give
    /// the value.
    ///
    /// Odoo ignores `compute`, `inverse` and `search` of a related field when it can follow the
    /// path itself; here they are given as written.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<Value> {
        self.argument_within(name, &Cell::new(MAX_STEPS))
    }

    /// All parameters for which [`Self::argument`] has a value.
    #[must_use]
    pub fn arguments(&self) -> BTreeMap<Name, Value> {
        let mut names: BTreeSet<Name> = FLAGS
            .iter()
            .chain(&DERIVED)
            .chain(&IMPLIED)
            .copied()
            .map(Name::from)
            .collect();
        let steps = Cell::new(MAX_STEPS);
        let mut current = Some(*self);
        while let Some(field) = current {
            for argument in field.effective().iter().flat_map(|facts| facts.arguments()) {
                names.extend(argument.name.clone());
            }
            current = field.target(&steps);
        }
        let known = names
            .into_iter()
            .filter_map(|name| Some((name.clone(), self.argument(&name)?)));
        known.collect()
    }

    /// The model that a relational field leads to: `comodel_name` after merging. `None` where
    /// nobody passes it, see [`Self::has_unpack`]. A few fields of other kinds pass a name that
    /// Odoo ignores.
    #[must_use]
    pub fn comodel(&self) -> Option<Value> {
        self.argument("comodel_name")
    }

    /// Whether some definition passes `*args` or `**kwargs` or uses a class of fields with its own
    /// `__init__`, so a parameter that nobody passes by name may still be set.
    #[must_use]
    pub fn has_unpack(&self) -> bool {
        self.effective().iter().any(|facts| facts.has_unpack())
    }

    /// The field at the end of the path in `related`. For a field of `_inherits` this is the
    /// field of the parent model.
    #[must_use]
    pub fn related_field(&self) -> Option<Self> {
        self.target(&Cell::new(MAX_STEPS))
    }

    fn argument_within(&self, name: &str, steps: &Cell<u32>) -> Option<Value> {
        if let Some(delegation) = self.delegation() {
            return match name {
                "related" => Some(Value::Str(
                    format!("{}.{}", delegation.field, self.name()).into(),
                )),
                "store" | "company_dependent" => Some(Value::Bool(false)),
                "readonly" | "copy" | "required" => {
                    self.without_delegation().argument_within(name, steps)
                }
                "currency_field" => {
                    let source = self.without_delegation();
                    source
                        .argument_within(name, steps)
                        .or_else(|| source.usual_currency())
                }
                _ if self.is_taken(name) => {
                    self.taken_argument(name, &self.without_delegation(), steps)
                }
                _ => None,
            };
        }
        let own = self.own_argument(name);
        let is_free = own.is_none() || name == "selection";
        if is_free && self.is_related() && self.is_taken(name) {
            return match self.target(steps) {
                Some(target) => self.taken_argument(name, &target, steps),
                None => own.or_else(|| self.own_argument("related").as_ref().map(as_computed)),
            };
        }
        if name == "currency_field" && self.repeats_parent_field() {
            let target = self.target(steps)?;
            return target
                .argument_within(name, steps)
                .or_else(|| target.usual_currency());
        }
        if name == "required" && self.repeats_parent_field() {
            let Some(target) = self.target(steps) else {
                return own;
            };
            return own
                .filter(|own| own.truth() != Some(false))
                .or_else(|| target.argument_within(name, steps));
        }
        own
    }

    /// Whether a related field takes the parameter from its target: those that Odoo lists and those
    /// that classes of fields do not know, such as `tracking`.
    fn is_taken(&self, name: &str) -> bool {
        let class = &self.facts().class;
        let mut classes = std::iter::once(class).chain(&class.ancestry);
        TAKEN_FROM_TARGET.contains(&name) || classes.all(|class| class.members.get(name).is_none())
    }

    /// The value that a related field takes from its target. A parameter that classes of fields do
    /// not know is taken only from the definitions of the target and only when the model accepts
    /// it, which `_valid_field_parameter` decides by running code. It surely does when it has the
    /// same functions as the model of the target and some of them are not common to all models.
    fn taken_argument(&self, name: &str, target: &Self, steps: &Cell<u32>) -> Option<Value> {
        const DECIDES: &str = "_valid_field_parameter";
        if TAKEN_FROM_TARGET.contains(&name) {
            return target.argument_within(name, steps);
        }
        if target.delegation().is_some() {
            return None;
        }
        let value = target.own_argument(name)?;
        let common = ModelName::Literal("base".into());
        let deciding = |model: ModelRef<'v>| -> BTreeSet<&str> {
            let own = model
                .linearization()
                .filter(|class| class.module().is_some() && *class.model() != common)
                .filter(|class| class.member(DECIDES).is_some());
            own.map(|class| class.qualified_name()).collect()
        };
        let needed = deciding(target.source());
        let is_accepted = !needed.is_empty() && deciding(self.model()).is_superset(&needed);
        Some(if is_accepted {
            value
        } else {
            as_computed(&value)
        })
    }

    /// The field with the currency that Odoo takes for a delegated amount without its own one.
    fn usual_currency(&self) -> Option<Value> {
        let names = ["currency_id", "x_currency_id"];
        let has_field = |name: &&str| self.source().field(name).found().is_some();
        let found = names.into_iter().find(has_field);
        found
            .filter(|_| self.kind() == "monetary")
            .map(|name| Value::Str(name.into()))
    }

    /// A delegated field that a model writes itself, with `related` and `inherited=True`.
    fn repeats_parent_field(&self) -> bool {
        let is_inherited = self
            .own_argument("inherited")
            .as_ref()
            .and_then(Value::truth);
        is_inherited == Some(true) && self.is_related()
    }

    fn own_argument(&self, name: &str) -> Option<Value> {
        let facts = self.effective();
        let version = self.source().version();
        let passed = |name: &str| facts.iter().find_map(|facts| facts.argument(name));
        let written = |name: &str| {
            let renamed = version.old_argument(name).and_then(passed);
            renamed.or_else(|| passed(name))
        };
        let has_choices = || written("selection").or(written("selection_add")).is_some();
        match name {
            "selection" => return merged_selection(&facts),
            "ondelete" if has_choices() => return merged_ondelete(&facts),
            "delegate" if self.leads_to_parent() => return Some(Value::Bool(true)),
            _ => {}
        }
        let class = &facts.first()?.class;
        version
            .field_argument(self.name(), name, &written)
            .or_else(|| {
                let is_flag = FLAGS.contains(&name) && !self.has_unpack();
                is_flag.then(|| class.attribute(name).cloned())?
            })
    }

    /// The definitions that take part in the merging, the one that wins first. A definition whose
    /// class is not a base of the final one is dropped together with everything below it.
    fn effective(&self) -> Vec<&'v FieldFacts> {
        let class = &self.facts().class;
        let fields = self
            .definitions()
            .filter_map(|definition| match definition.content() {
                MemberContent::Field(facts) => Some(facts),
                _ => None,
            });
        fields
            .take_while(|facts| class.is_or_inherits(&facts.class.qualified_name))
            .collect()
    }

    fn is_related(&self) -> bool {
        self.own_argument("related")
            .is_some_and(|path| path.truth() != Some(false))
    }

    fn leads_to_parent(&self) -> bool {
        let mut parents = self.source().inherits();
        parents.any(|parent| parent.field == self.name())
    }

    fn target(&self, steps: &Cell<u32>) -> Option<Self> {
        steps.set(steps.get().checked_sub(1)?);
        if let Some(delegation) = self.delegation() {
            let parent = self.model().sibling(delegation.model)?;
            return parent.field(self.name()).found();
        }
        let path = self.own_argument("related")?;
        let names: Vec<&str> = match &path {
            Value::Str(path) => path.split('.').collect(),
            Value::List(names) | Value::Tuple(names) => {
                names.iter().map(Value::as_str).collect::<Option<_>>()?
            }
            _ => return None,
        };
        let (last, passed) = names.split_last()?;
        let mut model = self.source();
        for name in passed {
            let field = model.field(name).found()?;
            let comodel = field.argument_within("comodel_name", steps)?;
            model = model.sibling(comodel.as_str()?)?;
        }
        model.field(last).found()
    }
}

/// The text of a value in place of the answer that only code can give.
fn as_computed(value: &Value) -> Value {
    Value::Computed(value.to_string().into())
}
