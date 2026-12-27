// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Models and their members as the public API shows them.

use std::collections::BTreeSet;
use std::fmt;

use super::{Model, ModelKind, ViewData};
use crate::gap::{Gap, Lookup};
use crate::member::{Binding, FieldFacts, MemberContent, MethodFacts, Signature};
use crate::rules::Version;
use crate::snapshot::{Definition, DefinitionRef, MemberDefinitionRef, ModelName, ModuleRef};

/// A model as the view sees it.
#[derive(Clone, Copy)]
pub struct ModelRef<'v> {
    view: &'v ViewData,
    model: &'v Model,
}

/// The parent model that gives a field through `_inherits`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Delegation<'v> {
    /// The field that leads to the parent.
    pub field: &'v str,
    /// The parent model. It may itself get the field from another model.
    pub model: &'v str,
}

/// The classes of a model in the order in which Python looks attributes up.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Linearization {
    /// The classes, the nearest first.
    pub classes: Vec<Definition>,
    /// Whether Python refuses to order the classes, so that `classes` only lists them.
    pub has_conflict: bool,
}

impl<'v> ModelRef<'v> {
    pub(super) fn new(view: &'v ViewData, model: &'v Model) -> Self {
        Self { view, model }
    }

    pub(super) fn version(&self) -> Version {
        self.view.snapshot.version()
    }

    /// Another model of the same view.
    pub(super) fn sibling(&self, name: &str) -> Option<Self> {
        Some(Self::new(self.view, self.view.model(name)?))
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.model.name
    }

    /// Regular, abstract or transient.
    #[must_use]
    pub fn kind(&self) -> ModelKind {
        self.model.kind
    }

    /// The modules that declare the model rather than extend it. Empty when no visible module
    /// does, mostly because of a forgotten `depends`; then [`Self::gaps`] has
    /// [`Gap::MissingParent`].
    pub fn declared_by(&self) -> impl Iterator<Item = ModuleRef<'v>> + use<'v> {
        let snapshot = &self.view.snapshot;
        let name = &self.model.name;
        let own = self.model.linearization.iter().rev().filter(
            move |class| matches!(&class.model, ModelName::Literal(model) if model == name),
        );
        let mut is_known = false;
        let declaring = own.filter(move |class| {
            let extends = class.extends_itself().unwrap_or(is_known);
            is_known = true;
            !extends
        });
        declaring.filter_map(|class| DefinitionRef::new(snapshot, class).module())
    }

    /// The classes of the model in the order in which Python looks attributes up: extensions,
    /// inherited models, Python mixins and the classes of the ORM.
    pub fn linearization(&self) -> impl DoubleEndedIterator<Item = DefinitionRef<'v>> + use<'v> {
        let snapshot = &self.view.snapshot;
        let classes = self.model.linearization.iter();
        classes.map(move |class| DefinitionRef::new(snapshot, class))
    }

    /// The classes that `super()` reaches from one class of the model, that class first: the model
    /// as it is right after the class is loaded. `None` when the class is not one of the model.
    #[must_use]
    pub fn linearization_after(&self, class: &DefinitionRef<'_>) -> Option<Linearization> {
        let registry = &self.view.registry;
        let (classes, is_exact) = registry.linearization_after(self.model, class.handle())?;
        let snapshot = &self.view.snapshot;
        let classes = classes
            .iter()
            .map(|class| DefinitionRef::new(snapshot, class).detach());
        Some(Linearization {
            classes: classes.collect(),
            has_conflict: !is_exact,
        })
    }

    /// The parent models of `_inherits` with the fields that lead to them.
    pub fn inherits(&self) -> impl Iterator<Item = Delegation<'v>> + use<'v> {
        self.model
            .inherits
            .iter()
            .map(|(model, field)| Delegation { field, model })
    }

    /// Whatever stands under this name. "Absent" means that using the name is an error.
    #[must_use]
    pub fn member(&self, name: &str) -> Lookup<MemberRef<'v>> {
        if let Some(field) = self.find_field(name) {
            return Lookup::Found(MemberRef::Field(field));
        }
        let Some(definition) = self.definitions(name).next() else {
            return self.missing(name);
        };
        let member = match definition.content() {
            MemberContent::Method(facts) => MemberRef::Method(MethodRef {
                model: *self,
                definition,
                facts,
            }),
            _ => MemberRef::Attribute(AttributeRef {
                model: *self,
                definition,
            }),
        };
        Lookup::Found(member)
    }

    /// The field with this name, own or delegated.
    #[must_use]
    pub fn field(&self, name: &str) -> Lookup<FieldRef<'v>> {
        self.find_field(name)
            .map_or_else(|| self.missing(name), Lookup::Found)
    }

    /// The method with this name, also when an assignment above hides it.
    #[must_use]
    pub fn method(&self, name: &str) -> Lookup<MethodRef<'v>> {
        let method = self.definitions(name).find_map(|definition| {
            let MemberContent::Method(facts) = definition.content() else {
                return None;
            };
            Some(MethodRef {
                model: *self,
                definition,
                facts,
            })
        });
        method.map_or_else(|| self.missing(name), Lookup::Found)
    }

    /// All fields by name, delegated ones included.
    pub fn fields(&self) -> impl Iterator<Item = FieldRef<'v>> + use<'v> {
        let mut names = BTreeSet::new();
        self.collect_fields(&mut names, &mut Vec::new());
        let model = *self;
        names
            .into_iter()
            .filter_map(move |name| model.find_field(name))
    }

    /// All methods by name.
    pub fn methods(&self) -> impl Iterator<Item = MethodRef<'v>> + use<'v> {
        let is_method =
            |member: &MemberDefinitionRef<'v>| matches!(member.content(), MemberContent::Method(_));
        let members = self
            .linearization()
            .flat_map(|definition| definition.members());
        let names: BTreeSet<_> = members
            .filter(is_method)
            .map(|member| member.name())
            .collect();
        let model = *self;
        names
            .into_iter()
            .filter_map(move |name| model.method(name).found())
    }

    /// Why the model may have more members than the view shows.
    #[must_use]
    pub fn gaps(&self) -> Vec<Gap> {
        [&self.view.registry.everywhere[..], &self.model.gaps].concat()
    }

    fn definitions<'n>(
        &self,
        name: &'n str,
    ) -> impl DoubleEndedIterator<Item = MemberDefinitionRef<'v>> + use<'v, 'n> {
        self.linearization()
            .filter_map(move |definition| definition.member(name))
    }

    /// An attribute with this name that may turn out to be a field or a method.
    fn computed_member(
        &self,
        name: &str,
        passed: &mut Vec<&'v str>,
    ) -> Option<MemberDefinitionRef<'v>> {
        let own = self
            .definitions(name)
            .find(MemberDefinitionRef::is_computed);
        own.or_else(|| {
            let mut parents = self.parents(passed)?.into_iter();
            parents.find_map(|(_, parent)| parent.computed_member(name, passed))
        })
    }

    fn missing<T>(&self, name: &str) -> Lookup<T> {
        let mut gaps = self.gaps();
        let version = self.view.snapshot.version();
        if let Some(member) = self.computed_member(name, &mut Vec::new()) {
            gaps.push(Gap::ComputedMember {
                class: member.owner().qualified_name().into(),
                name: name.into(),
            });
        }
        if self.model.kind == ModelKind::Abstract && version.is_implicit_field(name) {
            gaps.push(Gap::AbstractModelField { field: name.into() });
        }
        if name.starts_with("x_") {
            gaps.push(Gap::DatabaseName { name: name.into() });
        }
        if gaps.is_empty() {
            Lookup::Absent
        } else {
            Lookup::Unknown(gaps)
        }
    }

    fn find_field(&self, name: &str) -> Option<FieldRef<'v>> {
        self.find_field_from(name, &mut Vec::new())
    }

    fn find_field_from(&self, name: &str, passed: &mut Vec<&'v str>) -> Option<FieldRef<'v>> {
        let own = self.definitions(name).find_map(|definition| {
            let MemberContent::Field(facts) = definition.content() else {
                return None;
            };
            Some(FieldRef {
                model: *self,
                source: *self,
                definition,
                facts,
                delegation: None,
            })
        });
        own.or_else(|| {
            self.parents(passed)?
                .into_iter()
                .rev()
                .find_map(|(delegation, parent)| {
                    let field = parent.find_field_from(name, passed)?;
                    Some(FieldRef {
                        model: *self,
                        delegation: Some(delegation),
                        ..field
                    })
                })
        })
    }

    fn collect_fields(&self, names: &mut BTreeSet<&'v str>, passed: &mut Vec<&'v str>) {
        let members = self
            .linearization()
            .flat_map(|definition| definition.members());
        let fields = members.filter(|member| matches!(member.content(), MemberContent::Field(_)));
        names.extend(fields.map(|member| member.name()));
        for (_, parent) in self.parents(passed).into_iter().flatten() {
            parent.collect_fields(names, passed);
        }
    }

    /// The models whose fields the model shows as its own. `None` for abstract models, which
    /// do not delegate, and for a model that delegates to itself.
    fn parents(&self, passed: &mut Vec<&'v str>) -> Option<Vec<(Delegation<'v>, Self)>> {
        if self.model.kind == ModelKind::Abstract || passed.contains(&self.name()) {
            return None;
        }
        passed.push(self.name());
        let parents = self
            .inherits()
            .filter_map(|delegation| Some((delegation, self.sibling(delegation.model)?)));
        Some(parents.collect())
    }
}

/// A field of a model.
#[derive(Clone, Copy)]
pub struct FieldRef<'v> {
    /// The model that was asked for the field.
    model: ModelRef<'v>,
    /// The model whose classes define the field.
    source: ModelRef<'v>,
    definition: MemberDefinitionRef<'v>,
    facts: &'v FieldFacts,
    delegation: Option<Delegation<'v>>,
}

impl<'v> FieldRef<'v> {
    /// The model that has the field, also when the field is delegated.
    #[must_use]
    pub fn model(&self) -> ModelRef<'v> {
        self.model
    }

    /// The model whose classes define the field.
    pub(super) fn source(&self) -> ModelRef<'v> {
        self.source
    }

    pub(super) fn facts(&self) -> &'v FieldFacts {
        self.facts
    }

    /// The same field as its own model sees it.
    pub(super) fn without_delegation(&self) -> Self {
        Self {
            model: self.source,
            delegation: None,
            ..*self
        }
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        self.definition.name()
    }

    /// The type as Odoo names it: `char`, `many2one`.
    #[must_use]
    pub fn kind(&self) -> &'v str {
        self.facts.kind()
    }

    /// All definitions, the one that wins first. The last is the one that introduced the field.
    pub fn definitions(
        &self,
    ) -> impl DoubleEndedIterator<Item = MemberDefinitionRef<'v>> + use<'v> {
        self.source.definitions(self.name())
    }

    /// The parent model of `_inherits` that gives the field; `None` for own fields.
    #[must_use]
    pub fn delegation(&self) -> Option<Delegation<'v>> {
        self.delegation
    }
}

/// A method of a model.
#[derive(Clone, Copy)]
pub struct MethodRef<'v> {
    model: ModelRef<'v>,
    definition: MemberDefinitionRef<'v>,
    facts: &'v MethodFacts,
}

impl<'v> MethodRef<'v> {
    /// The model that has the method.
    #[must_use]
    pub fn model(&self) -> ModelRef<'v> {
        self.model
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        self.definition.name()
    }

    /// How the method is bound.
    #[must_use]
    pub fn binding(&self) -> Binding {
        self.facts.binding()
    }

    /// The parameters of the definition that is called first.
    #[must_use]
    pub fn signature(&self) -> &'v Signature {
        self.facts.signature()
    }

    /// All definitions in the order of `super()`.
    pub fn definitions(
        &self,
    ) -> impl DoubleEndedIterator<Item = MemberDefinitionRef<'v>> + use<'v> {
        self.model.definitions(self.name())
    }
}

/// An attribute of a model that is neither a field nor a method.
#[derive(Clone, Copy)]
pub struct AttributeRef<'v> {
    model: ModelRef<'v>,
    definition: MemberDefinitionRef<'v>,
}

impl<'v> AttributeRef<'v> {
    /// The model that has the attribute.
    #[must_use]
    pub fn model(&self) -> ModelRef<'v> {
        self.model
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        self.definition.name()
    }

    /// All definitions, the one that wins first.
    pub fn definitions(
        &self,
    ) -> impl DoubleEndedIterator<Item = MemberDefinitionRef<'v>> + use<'v> {
        self.model.definitions(self.name())
    }
}

/// Whatever stands under a name in a model.
#[derive(Clone, Copy, Debug)]
pub enum MemberRef<'v> {
    /// A field.
    Field(FieldRef<'v>),
    /// A method.
    Method(MethodRef<'v>),
    /// Anything else.
    Attribute(AttributeRef<'v>),
}

impl<'v> MemberRef<'v> {
    /// The name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        match self {
            Self::Field(field) => field.name(),
            Self::Method(method) => method.name(),
            Self::Attribute(attribute) => attribute.name(),
        }
    }

    /// The model that has the member.
    #[must_use]
    pub fn model(&self) -> ModelRef<'v> {
        match self {
            Self::Field(field) => field.model(),
            Self::Method(method) => method.model(),
            Self::Attribute(attribute) => attribute.model(),
        }
    }

    /// All definitions, the one that wins first.
    pub fn definitions(
        &self,
    ) -> impl DoubleEndedIterator<Item = MemberDefinitionRef<'v>> + use<'v> {
        let model = match self {
            Self::Field(field) => field.source,
            Self::Method(method) => method.model,
            Self::Attribute(attribute) => attribute.model,
        };
        model.definitions(self.name())
    }
}

impl fmt::Debug for ModelRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ModelRef({})", self.name())
    }
}

impl fmt::Debug for FieldRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "FieldRef({}.{})", self.model.name(), self.name())
    }
}

impl fmt::Debug for MethodRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "MethodRef({}.{})",
            self.model.name(),
            self.name()
        )
    }
}

impl fmt::Debug for AttributeRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "AttributeRef({}.{})",
            self.model.name(),
            self.name()
        )
    }
}
