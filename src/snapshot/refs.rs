// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Modules, classes and their members as the public API shows them.

use std::fmt;
use std::path::Path;

use super::class::ClassHandle;
use super::extent::Extent;
use super::{GroupUse, Snapshot};
use crate::member::Member;
use crate::member::MemberContent;
use crate::member_table::Key;
use crate::model_name::ModelName;
use crate::project::{Module, Unavailability};
use crate::syntax::AutoInstall;
use crate::text::Location;

/// A module of addons.
#[derive(Clone, Copy)]
pub struct ModuleRef<'v> {
    pub(super) snapshot: &'v Snapshot,
    pub(super) module: &'v Module,
}

impl<'v> ModuleRef<'v> {
    pub(crate) fn new(snapshot: &'v Snapshot, name: &str) -> Option<Self> {
        Some(Self {
            snapshot,
            module: snapshot.data.layout.modules.get(name)?,
        })
    }

    pub(super) fn of(snapshot: &'v Snapshot, module: &'v Module) -> Self {
        Self { snapshot, module }
    }

    /// The technical name.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.module.name
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &'v Path {
        &self.module.path
    }

    /// The direct dependencies from the manifest.
    pub fn depends(&self) -> impl Iterator<Item = &'v str> + use<'v> {
        self.module.manifest.depends.iter().map(|name| &**name)
    }

    /// Whether Odoo installs the module by itself, and after which modules.
    ///
    /// Since 18.0 Odoo installs a module with `countries` in its manifest only for companies of
    /// these countries. That is not told here.
    #[must_use]
    pub fn auto_install(&self) -> &'v AutoInstall {
        &self.module.manifest.auto_install
    }

    /// Why Odoo would not load the module; `None` when it would.
    #[must_use]
    pub fn unavailability(&self) -> Option<&'v Unavailability> {
        self.module.unavailable.as_ref()
    }

    /// The classes that build or extend models, in the order in which Odoo registers them.
    pub fn definitions(&self) -> impl DoubleEndedIterator<Item = DefinitionRef<'v>> + use<'v> {
        let snapshot = self.snapshot;
        let classes = snapshot.data.definitions(&self.module.name).iter();
        classes.map(move |class| DefinitionRef { snapshot, class })
    }

    /// Where the module names groups outside of access records and fields: in files of data, by
    /// their order, in Python and in scripts.
    #[must_use]
    pub fn group_uses(&self) -> Vec<GroupUse> {
        let names = self.snapshot.data().names_of_groups(self.module);
        let uses = names.files.iter().flat_map(|file| {
            let names = file.names.iter().filter(|name| name.is_certain);
            names.map(|name| GroupUse::new(&self.module.name, file, name))
        });
        uses.collect()
    }
}

/// One `class` statement: a part of a model, a Python mixin or a class of the ORM.
#[derive(Clone, Copy)]
pub struct DefinitionRef<'v> {
    snapshot: &'v Snapshot,
    class: &'v ClassHandle,
}

impl<'v> DefinitionRef<'v> {
    pub(crate) fn new(snapshot: &'v Snapshot, class: &'v ClassHandle) -> Self {
        Self { snapshot, class }
    }

    pub(crate) fn snapshot(&self) -> &'v Snapshot {
        self.snapshot
    }

    pub(crate) fn handle(&self) -> &'v ClassHandle {
        self.class
    }

    /// The same class without a borrow, for places that cannot hold a lifetime.
    #[must_use]
    pub fn detach(&self) -> Definition {
        Definition {
            snapshot: self.snapshot.clone(),
            class: self.class.clone(),
        }
    }

    /// The module of the class; `None` for classes of Odoo itself.
    #[must_use]
    pub fn module(&self) -> Option<ModuleRef<'v>> {
        ModuleRef::new(self.snapshot, self.class.module.as_deref()?)
    }

    /// The model that the class builds or extends.
    #[must_use]
    pub fn model(&self) -> &'v ModelName {
        &self.class.model
    }

    /// `_inherit` of the class; `None` when it is computed.
    #[must_use]
    pub fn inherit(&self) -> Option<Vec<&'v str>> {
        let names = self.class.inherit.as_ref()?;
        Some(names.iter().map(|name| &**name).collect())
    }

    /// `_inherits` of the class as pairs of a model and a field; `None` when it is computed.
    #[must_use]
    pub fn inherits(&self) -> Option<Vec<(&'v str, &'v str)>> {
        let pairs = self.class.inherits.as_ref()?;
        Some(
            pairs
                .iter()
                .map(|(model, field)| (&**model, &**field))
                .collect(),
        )
    }

    /// The name of the class.
    #[must_use]
    pub fn class_name(&self) -> &'v str {
        &self.class.name
    }

    /// The dotted name: `odoo.addons.sale.models.sale_order.SaleOrder`.
    #[must_use]
    pub fn qualified_name(&self) -> &'v str {
        &self.class.qualified_name
    }

    /// Where the class is written.
    #[must_use]
    pub fn location(&self) -> Location<'v> {
        self.class.location()
    }

    /// The lines of the class, with its decorators.
    #[must_use]
    pub fn extent(&self) -> Extent {
        self.class.extent(self.class.place)
    }

    /// The members written in the class, in source order, and those that Odoo adds to it.
    pub fn members(&self) -> impl Iterator<Item = MemberDefinitionRef<'v>> + use<'v> {
        let owner = *self;
        owner
            .class
            .members
            .iter()
            .map(move |member| MemberDefinitionRef { owner, member })
    }

    /// The member written in this class under this name.
    #[must_use]
    pub fn member(&self, name: &str) -> Option<MemberDefinitionRef<'v>> {
        self.member_with(Key::new(name))
    }

    /// The same for a name that is looked for in many classes.
    pub(crate) fn member_with(&self, key: Key<'_>) -> Option<MemberDefinitionRef<'v>> {
        let member = self.class.members.find(key)?;
        Some(MemberDefinitionRef {
            owner: *self,
            member,
        })
    }
}

/// A class together with the snapshot that holds it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Definition {
    snapshot: Snapshot,
    class: ClassHandle,
}

impl Definition {
    /// The class for questions.
    #[must_use]
    pub fn get(&self) -> DefinitionRef<'_> {
        DefinitionRef::new(&self.snapshot, &self.class)
    }

    /// The snapshot that holds the class.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
}

/// One definition of a field, a method or an attribute.
#[derive(Clone, Copy)]
pub struct MemberDefinitionRef<'v> {
    owner: DefinitionRef<'v>,
    member: &'v Member,
}

impl<'v> MemberDefinitionRef<'v> {
    /// The name. `__name` is already changed to `_Class__name`, as Python does.
    #[must_use]
    pub fn name(&self) -> &'v str {
        &self.member.name
    }

    /// The class that holds the definition.
    #[must_use]
    pub fn owner(&self) -> DefinitionRef<'v> {
        self.owner
    }

    /// Where the name is written; for an implicit member this is the name of the class.
    #[must_use]
    pub fn location(&self) -> Location<'v> {
        Location::new(&self.owner.class.path, self.member.place)
    }

    /// The lines of the statement that defines the member, with decorators; `None` when Odoo adds
    /// the member itself.
    #[must_use]
    pub fn extent(&self) -> Option<Extent> {
        let is_written = !self.member.is_implicit;
        is_written.then(|| self.owner.class.extent(self.member.place))
    }

    /// Whether Odoo adds the member itself, so the file does not have it.
    #[must_use]
    pub fn is_implicit(&self) -> bool {
        self.member.is_implicit
    }

    /// Whether an attribute gets its value from code, so it may be a field or a method.
    #[must_use]
    pub fn is_computed(&self) -> bool {
        self.member.is_computed
    }

    /// What the definition is.
    #[must_use]
    pub fn content(&self) -> &'v MemberContent {
        &self.member.content
    }
}

impl fmt::Debug for ModuleRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ModuleRef({})", self.name())
    }
}

impl fmt::Debug for Definition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Definition({})", self.class.qualified_name)
    }
}

impl fmt::Debug for DefinitionRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "DefinitionRef({})", self.qualified_name())
    }
}

impl fmt::Debug for MemberDefinitionRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let owner = self.owner.qualified_name();
        write!(formatter, "MemberDefinitionRef({owner}.{})", self.name())
    }
}
