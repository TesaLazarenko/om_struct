// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! All definitions of all modules, before any view.

mod build_class;
mod class;
mod code;
mod data;
mod data_refs;
mod extent;
mod group_uses;
mod history;
mod loader;
mod memory;
mod prefetch;
mod read_facts;
mod record;
mod redo;
mod refs;
mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

pub(crate) use self::class::{Class, ClassHandle};
use self::code::CodeCache;
pub(crate) use self::code::Function;
use self::data::Records;
pub(crate) use self::data::{LazyRecords, RecordPlace};
pub use self::data_refs::{RecordDefinition, RecordDefinitionRef, RecordField};
pub use self::extent::Extent;
pub use self::group_uses::GroupUse;
use self::group_uses::LazyNames;
pub(crate) use self::group_uses::ModuleNames;
pub(crate) use self::loader::BrokenFile;
use self::loader::Loaded;
pub(crate) use self::memory::Memory;
pub use self::refs::{Definition, DefinitionRef, MemberDefinitionRef, ModuleRef};
use crate::error::Error;
use crate::problem::Problem;
use crate::project::{Layout, absolute, real_path};
use crate::rules::Version;
use crate::view::{AccessMemory, View};

/// The definitions of all modules at one moment. Cloning is cheap; a snapshot is equal only to its
/// clones.
///
/// Files with groups and access rights are read by the first question about them, so those answers
/// are of that moment.
#[derive(Clone, Debug)]
pub struct Snapshot {
    data: Arc<SnapshotData>,
}

#[derive(Clone, Debug)]
pub(crate) struct SnapshotData {
    pub(crate) layout: Arc<Layout>,
    /// Shared with the previous snapshot when nothing changed since it.
    pub(crate) loaded: Arc<Loaded>,
    /// New for every snapshot, because files of data change on their own.
    pub(crate) records: Arc<LazyRecords>,
    /// Functions of the files in which something looked for code.
    code: CodeCache,
    /// What views find out about code that decides about access.
    pub(crate) access: Arc<AccessMemory>,
    /// Names of groups, new for every snapshot like the records.
    group_names: Arc<LazyNames>,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
    }
}

impl Eq for Snapshot {}

impl Hash for Snapshot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.data).hash(state);
    }
}

impl Snapshot {
    pub(crate) fn read(layout: &Arc<Layout>, memory: &Memory) -> Self {
        Self {
            data: Arc::new(memory.snapshot(layout)),
        }
    }

    pub(crate) fn data(&self) -> &SnapshotData {
        &self.data
    }

    /// Whether a file that the snapshot read, or looked for in vain, is another one now: its size
    /// or time of change differs, it appeared or disappeared. Much cheaper than a new
    /// snapshot. New and changed manifests do not count.
    #[must_use]
    pub fn has_changed_files(&self) -> bool {
        self.data.records.has_changed_files()
            || self.data.group_names.has_changed_files(&self.data.layout)
            || !source::changed(&self.data.loaded.sources).is_empty()
    }

    /// The version of Odoo.
    #[must_use]
    pub fn version(&self) -> Version {
        self.data.layout.version
    }

    /// The models as one module sees them: with the module itself and all its dependencies.
    ///
    /// # Errors
    ///
    /// When the module does not exist or its manifest cannot be read.
    pub fn view(&self, module: &str) -> Result<View, Error> {
        let layout = &self.data.layout;
        let name = &layout.readable(module)?.name;
        Ok(View::new(self.clone(), &layout.closure(name), Some(name)))
    }

    /// The models with every module that Odoo can load. It answers which module declares
    /// something that a view does not have.
    #[must_use]
    pub fn view_all(&self) -> View {
        let modules = self.data.layout.modules.values();
        let available = modules.filter(|module| module.unavailable.is_none());
        let names: BTreeSet<_> = available.map(|module| module.name.clone()).collect();
        View::new(self.clone(), &names, None)
    }

    /// The modules with a readable manifest in the order of loading.
    pub fn modules(&self) -> impl Iterator<Item = ModuleRef<'_>> {
        self.data
            .layout
            .order
            .iter()
            .filter_map(|name| self.module(name))
    }

    /// The module with this name, if its manifest is readable.
    #[must_use]
    pub fn module(&self, name: &str) -> Option<ModuleRef<'_>> {
        ModuleRef::new(self, name)
    }

    /// The module that a file or a directory belongs to. The path may be relative or go through
    /// symbolic links.
    #[must_use]
    pub fn module_of(&self, path: impl AsRef<Path>) -> Option<ModuleRef<'_>> {
        let path = real_path(&absolute(path.as_ref()));
        self.module(self.data.layout.owner(&path)?)
    }

    /// The class with this dotted name: `odoo.addons.sale.models.sale_order.SaleOrder`.
    #[must_use]
    pub fn definition_of(&self, qualified_name: &str) -> Option<DefinitionRef<'_>> {
        let class = self.data.loaded.classes.get(qualified_name)?;
        Some(DefinitionRef::new(self, class))
    }

    /// What is wrong with the modules and the Python files.
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        let broken = self
            .data
            .loaded
            .broken
            .iter()
            .map(|file| Problem::UnreadableFile {
                path: file.path.to_path_buf(),
                line: file.breakage.line,
                message: file.breakage.message.clone(),
            });
        self.data
            .layout
            .problems
            .iter()
            .cloned()
            .chain(broken)
            .collect()
    }

    /// What is wrong with the files of data that manifests name.
    #[must_use]
    pub fn data_problems(&self) -> Vec<Problem> {
        let records = self.data.records();
        let modules = self.data.layout.order.iter();
        modules
            .flat_map(|module| {
                let files = records.of_module(module).iter();
                files.filter_map(move |file| file.problem(module))
            })
            .collect()
    }
}

impl SnapshotData {
    pub(crate) fn records(&self) -> &Records {
        self.records.get(self)
    }

    /// The classes of a module that build models, in the order of registration.
    pub(crate) fn definitions(&self, module: &str) -> &[ClassHandle] {
        let definitions: &BTreeMap<_, _> = &self.loaded.definitions;
        definitions.get(module).map_or(&[], Vec::as_slice)
    }
}
