// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Parameters of fields after all definitions are merged, as Odoo sets fields up.

use std::cell::{Cell, OnceCell};
use std::collections::BTreeMap;
use std::iter::{once, successors};
use std::sync::LazyLock;

use super::refs::{FieldRef, ModelRef};
use super::selection::{merged_ondelete, merged_selection};
use crate::member::FieldFacts;
use crate::snapshot::ModelName;
use crate::text::Name;
use crate::value::Value;

/// Parameters that may have a value although no definition passes them.
static ALWAYS_ASKED: LazyLock<Vec<Name>> = LazyLock::new(|| {
    let names = FLAGS.iter().chain(&DERIVED).chain(&IMPLIED);
    names.copied().map(Name::from).collect()
});

/// Parameters that have a value because of other parameters or fields.
const IMPLIED: [&str; 6] = [
    "aggregator",
    "currency_field",
    "sanitize_attributes",
    "sanitize_conditional_comments",
    "sanitize_output_method",
    "sanitize_tags",
];

/// Parameters of a field that always have a value, at least the one of the field class.
pub(super) const FLAGS: [&str; 5] = ["store", "readonly", "required", "copy", "company_dependent"];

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
        Merged::new(*self, self.model(), &Cell::new(MAX_STEPS)).argument(name)
    }

    /// All parameters for which [`Self::argument`] has a value.
    #[must_use]
    pub fn arguments(&self) -> BTreeMap<Name, Value> {
        let steps = Cell::new(MAX_STEPS);
        let merged = Merged::new(*self, self.model(), &steps);
        let mut names: Vec<&Name> = ALWAYS_ASKED.iter().collect();
        for field in successors(Some(&merged), |field| field.target()) {
            let arguments = field.facts.iter().flat_map(|facts| facts.arguments());
            names.extend(arguments.filter_map(|argument| argument.name.as_ref()));
        }
        names.sort_unstable();
        names.dedup();
        let known = names
            .into_iter()
            .filter_map(|name| Some((name.clone(), merged.argument(name)?)));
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
        self.effective().any(FieldFacts::has_unpack)
    }

    /// The field at the end of the path in `related`. For a field of `_inherits` this is the
    /// field of the parent model.
    #[must_use]
    pub fn related_field(&self) -> Option<Self> {
        if let Some(delegation) = self.delegation() {
            let parent = self.model().sibling(delegation.model)?;
            return parent.field(self.name()).found();
        }
        let steps = Cell::new(MAX_STEPS);
        let merged = Merged::new(*self, self.model(), &steps);
        merged.target().map(|target| target.field)
    }

    /// The definitions that take part in the merging, the one that wins first. A definition whose
    /// class is not a base of the final one is dropped together with everything below it.
    fn effective(&self) -> impl Iterator<Item = &'v FieldFacts> + use<'v> {
        let class = self.facts().class();
        self.field_definitions()
            .take_while(|facts| class.is_or_inherits(&facts.class().qualified_name))
    }
}

/// A field with everything that its parameters are merged from.
struct Merged<'v, 's> {
    field: FieldRef<'v>,
    /// The model that takes parameters from the field: its heir or the one with a related field.
    taker: ModelRef<'v>,
    /// The definitions that take part in the merging, the one that wins first.
    facts: Vec<&'v FieldFacts>,
    /// `related` as it is written.
    related: Option<Value>,
    target: OnceCell<Option<Box<Self>>>,
    is_taker_alike: OnceCell<bool>,
    /// How many related fields may still be followed.
    steps: &'s Cell<u32>,
}

impl<'v, 's> Merged<'v, 's> {
    fn new(field: FieldRef<'v>, taker: ModelRef<'v>, steps: &'s Cell<u32>) -> Self {
        let mut merged = Self {
            field,
            taker,
            facts: field.effective().collect(),
            related: None,
            target: OnceCell::new(),
            is_taker_alike: OnceCell::new(),
            steps,
        };
        merged.related = merged.written("related");
        merged
    }

    /// The parameter as the model that was asked for the field has it.
    fn argument(&self, name: &str) -> Option<Value> {
        let Some(delegation) = self.field.delegation() else {
            return self.source_argument(name);
        };
        match name {
            "related" => {
                let path = format!("{}.{}", delegation.field, self.field.name());
                Some(Value::Str(path.into()))
            }
            "store" | "company_dependent" => Some(Value::Bool(false)),
            "readonly" | "copy" | "required" => self.source_argument(name),
            "currency_field" => self.source_argument(name).or_else(|| self.usual_currency()),
            _ if TAKEN_FROM_TARGET.contains(&name) => self.source_argument(name),
            _ if self.is_unknown(name) => self.argument_for_taker(name),
            _ => None,
        }
    }

    /// The parameter as the model that defines the field has it.
    fn source_argument(&self, name: &str) -> Option<Value> {
        let own = self.written(name);
        let is_free = own.is_none() || name == "selection";
        if is_free && self.is_related() {
            let is_listed = TAKEN_FROM_TARGET.contains(&name);
            if is_listed || self.is_unknown(name) {
                return match self.target() {
                    Some(target) if is_listed => target.argument(name),
                    Some(target) if target.field.delegation().is_some() => None,
                    Some(target) => target.argument_for_taker(name),
                    None => own.or_else(|| self.related.as_ref().map(as_computed)),
                };
            }
        }
        if name == "currency_field" && self.repeats_parent_field() {
            let target = self.target()?;
            return target.argument(name).or_else(|| target.usual_currency());
        }
        if name == "required" && self.repeats_parent_field() {
            let Some(target) = self.target() else {
                return own;
            };
            return own
                .filter(|own| own.truth() != Some(false))
                .or_else(|| target.argument(name));
        }
        own
    }

    /// Whether classes of fields do not know the parameter, such as `tracking`. A related field
    /// takes such parameters from its target.
    fn is_unknown(&self, name: &str) -> bool {
        let class = self.field.facts().class();
        let mut classes = once(class).chain(&class.ancestry);
        classes.all(|class| class.members.get(name).is_none())
    }

    /// A parameter that classes of fields do not know, for the model that takes it. It is taken
    /// only from the definitions of the field and only when the model accepts it, which
    /// `_valid_field_parameter` decides by running code.
    fn argument_for_taker(&self, name: &str) -> Option<Value> {
        let value = self.written(name)?;
        let is_accepted = *self
            .is_taker_alike
            .get_or_init(|| accepts_the_same(self.taker, self.field.source()));
        Some(if is_accepted {
            value
        } else {
            as_computed(&value)
        })
    }

    /// The field with the currency that Odoo takes for a delegated amount without its own one.
    fn usual_currency(&self) -> Option<Value> {
        if self.field.kind() != "monetary" {
            return None;
        }
        let names = ["currency_id", "x_currency_id"];
        let has_field = |name: &&str| self.field.source().field(name).found().is_some();
        let found = names.into_iter().find(has_field);
        found.map(|name| Value::Str(name.into()))
    }

    /// A delegated field that a model writes itself, with `related` and `inherited=True`.
    fn repeats_parent_field(&self) -> bool {
        let inherited = self.written("inherited");
        inherited.as_ref().and_then(Value::truth) == Some(true) && self.is_related()
    }

    /// The parameter after merging the definitions, without looking at other fields.
    fn written(&self, name: &str) -> Option<Value> {
        let facts = &self.facts;
        let version = self.field.source().version();
        let passed = |name: &str| facts.iter().find_map(|facts| facts.argument(name));
        let written = |name: &str| {
            let renamed = version.old_argument(name).and_then(passed);
            renamed.or_else(|| passed(name))
        };
        let has_choices = || written("selection").or(written("selection_add")).is_some();
        match name {
            "selection" => return merged_selection(facts),
            "ondelete" if has_choices() => return merged_ondelete(facts),
            "delegate" if self.leads_to_parent() => return Some(Value::Bool(true)),
            _ => {}
        }
        let class = facts.first()?.class();
        version
            .field_argument(self.field.name(), name, &written)
            .or_else(|| {
                let is_flag =
                    FLAGS.contains(&name) && !facts.iter().any(|facts| facts.has_unpack());
                is_flag.then(|| class.attribute(name).cloned())?
            })
    }

    fn is_related(&self) -> bool {
        let path = self.related.as_ref();
        path.is_some_and(|path| path.truth() != Some(false))
    }

    fn leads_to_parent(&self) -> bool {
        let mut parents = self.field.source().inherits();
        parents.any(|parent| parent.field == self.field.name())
    }

    /// The field at the end of the path in `related`.
    fn target(&self) -> Option<&Self> {
        let target = self.target.get_or_init(|| self.find_target().map(Box::new));
        target.as_deref()
    }

    fn find_target(&self) -> Option<Self> {
        let path = self.related.as_ref()?;
        self.steps.set(self.steps.get().checked_sub(1)?);
        let names: Vec<&str> = match path {
            Value::Str(path) => path.split('.').collect(),
            Value::List(names) | Value::Tuple(names) => {
                names.iter().map(Value::as_str).collect::<Option<_>>()?
            }
            _ => return None,
        };
        let (last, passed) = names.split_last()?;
        let source = self.field.source();
        let mut model = source;
        for name in passed {
            let field = model.field(name).found()?;
            let comodel = Self::new(field, model, self.steps).argument("comodel_name")?;
            model = model.sibling(comodel.as_str()?)?;
        }
        let field = model.field(last).found()?;
        Some(Self::new(field, source, self.steps))
    }
}

/// Whether a model surely accepts the parameters that another one does: it has the same functions
/// that decide that, and some of them are not common to all models.
fn accepts_the_same(model: ModelRef<'_>, other: ModelRef<'_>) -> bool {
    let needed = deciding_classes(other);
    let own = deciding_classes(model);
    !needed.is_empty() && needed.iter().all(|class| own.contains(class))
}

fn deciding_classes(model: ModelRef<'_>) -> Vec<&str> {
    let is_common =
        |name: &ModelName| matches!(name, ModelName::Literal(name) if &**name == "base");
    let deciding = model
        .linearization()
        .filter(|class| class.handle().module.is_some() && !is_common(class.model()))
        .filter(|class| class.member("_valid_field_parameter").is_some());
    deciding.map(|class| class.qualified_name()).collect()
}

/// The text of a value in place of the answer that only code can give.
fn as_computed(value: &Value) -> Value {
    Value::Computed(value.to_string().into())
}
