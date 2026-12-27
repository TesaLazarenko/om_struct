//! Parameters of fields after all definitions are merged, as Odoo sets fields up.

use super::refs::FieldRef;
use super::selection::{merged_ondelete, merged_selection};
use crate::member::{FieldFacts, MemberContent};
use crate::rules::FLAGS;
use crate::value::Value;

/// Longer chains of related fields are taken for a loop.
const MAX_RELATED: u32 = 32;

/// Parameters that a related field takes from its target unless it has its own.
const TAKEN_FROM_TARGET: [&str; 13] = [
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
];

impl<'v> FieldRef<'v> {
    /// The parameter after all definitions are merged, with what Odoo adds to computed, related
    /// and delegated fields.
    ///
    /// `None` means that nobody passes it, so the default of the field class applies. The flags
    /// `store`, `readonly`, `required`, `copy` and `company_dependent` have a value also then,
    /// unless [`Self::has_unpack`]. [`Value::Computed`] is passed by code that the library does
    /// not run.
    ///
    /// Odoo ignores `compute`, `inverse` and `search` of a related field when it can follow the
    /// path itself; here they are given as written.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<Value> {
        self.argument_within(name, MAX_RELATED)
    }

    /// The model that a relational field leads to: `comodel_name` after merging.
    #[must_use]
    pub fn comodel(&self) -> Option<Value> {
        self.argument("comodel_name")
    }

    /// Whether some definition passes `*args` or `**kwargs`, so a parameter that nobody passes by
    /// name may still be set.
    #[must_use]
    pub fn has_unpack(&self) -> bool {
        self.effective().iter().any(|facts| facts.has_unpack())
    }

    /// The field at the end of the path in `related`. For a field of `_inherits` this is the
    /// field of the parent model.
    #[must_use]
    pub fn related_field(&self) -> Option<Self> {
        self.target(MAX_RELATED)
    }

    fn argument_within(&self, name: &str, steps: u32) -> Option<Value> {
        if let Some(delegation) = self.delegation() {
            return match name {
                "related" => Some(Value::Str(
                    format!("{}.{}", delegation.field, self.name()).into(),
                )),
                "store" | "company_dependent" => Some(Value::Bool(false)),
                "readonly" | "copy" | "required" => {
                    self.without_delegation().argument_within(name, steps)
                }
                _ if TAKEN_FROM_TARGET.contains(&name) => {
                    self.without_delegation().argument_within(name, steps)
                }
                _ => None,
            };
        }
        let own = self.own_argument(name);
        let is_taken = TAKEN_FROM_TARGET.contains(&name) && (own.is_none() || name == "selection");
        if is_taken && self.is_related() {
            return self.target(steps)?.argument_within(name, steps - 1);
        }
        if name == "required" && self.repeats_parent_field() {
            let is_required = self.target(steps)?.argument_within(name, steps - 1)?;
            return own
                .filter(|own| own.truth() == Some(true))
                .or(Some(is_required));
        }
        own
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
        let written = |name: &str| facts.iter().find_map(|facts| facts.argument(name));
        let has_choices = || written("selection").or(written("selection_add")).is_some();
        match name {
            "selection" => return merged_selection(&facts),
            "ondelete" if has_choices() => return merged_ondelete(&facts),
            "delegate" if self.leads_to_parent() => return Some(Value::Bool(true)),
            _ => {}
        }
        let version = self.source().version();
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

    fn target(&self, steps: u32) -> Option<Self> {
        if let Some(delegation) = self.delegation() {
            let parent = self.model().sibling(delegation.model)?;
            return parent.field(self.name()).found();
        }
        let steps = steps.checked_sub(1)?;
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
