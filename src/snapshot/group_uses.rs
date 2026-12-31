// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Names of groups in the files of modules, read only when something asks for them.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustc_hash::FxHashMap;

use super::SnapshotData;
use super::extent::Extent;
use crate::file_cache::{FileCache, Stamp};
use crate::project::{Layout, Module};
use crate::syntax::{
    GroupName, GroupUseKind, ViewPart, parse_questions, parse_script, parse_views,
};
use crate::text::Name;
use crate::threads;

pub(super) type GroupNameCache = Arc<FileCache<Vec<GroupName>>>;

/// A place that names a group outside of access records and `groups` of fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupUse {
    group: Name,
    kind: GroupUseKind,
    module: Name,
    model: Option<Name>,
    owner: Option<Name>,
    used_by: Name,
    is_excluded: bool,
    is_removed: bool,
    part: Option<Arc<ViewPart>>,
    extent: Extent,
}

/// The names of groups of one snapshot, read for a module when something asks for it first.
#[derive(Debug)]
pub(crate) struct LazyNames {
    cache: GroupNameCache,
    modules: Mutex<FxHashMap<Name, Arc<ModuleNames>>>,
}

/// The files of a module that name groups.
#[derive(Debug, Default)]
pub(crate) struct ModuleNames {
    /// Files of data in their order, Python and scripts.
    pub(crate) files: Vec<NamingFile>,
    others: OtherFiles,
}

/// The files of a module besides Python that were read or looked for in vain; those that do not
/// exist have no stamp.
#[derive(Debug, Default, PartialEq, Eq)]
struct OtherFiles {
    views: Vec<(Arc<Path>, Option<Stamp>)>,
    scripts: Vec<(Arc<Path>, Option<Stamp>)>,
}

/// A file with the names of groups in it.
#[derive(Debug)]
pub(crate) struct NamingFile {
    path: Arc<Path>,
    stamp: Stamp,
    pub(crate) names: Arc<Vec<GroupName>>,
}

impl GroupUse {
    pub(crate) fn new(module: &Name, file: &NamingFile, name: &GroupName) -> Self {
        Self {
            group: name.group.clone(),
            kind: name.kind,
            module: module.clone(),
            model: name.model.clone(),
            owner: name.owner.clone(),
            used_by: name.used_by.clone(),
            is_excluded: name.is_excluded,
            is_removed: name.is_removed,
            part: name.part.clone(),
            extent: Extent::new(Arc::clone(&file.path), file.stamp, name.place),
        }
    }

    /// The external id of the group, as the file gives it.
    #[must_use]
    pub fn group(&self) -> &str {
        &self.group
    }

    /// What names the group.
    #[must_use]
    pub fn kind(&self) -> GroupUseKind {
        self.kind
    }

    /// The module of the file.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The model of the record: `ir.ui.menu`, `ir.ui.view`, `ir.actions.server`; `None` in code.
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// The external id of the record or the name of the function.
    #[must_use]
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// The field, the attribute or the method that takes the name: `group_ids`, `groups`,
    /// `has_group`.
    #[must_use]
    pub fn used_by(&self) -> &str {
        &self.used_by
    }

    /// Whether the name follows `!`, so the users of the group are left out.
    #[must_use]
    pub fn is_excluded(&self) -> bool {
        self.is_excluded
    }

    /// Whether the record or the view takes the group away: `(3, ref('…'))` in `group_ids`, `-`
    /// before the name in a menu or `remove` of an attribute in an heir of a view.
    #[must_use]
    pub fn is_removed(&self) -> bool {
        self.is_removed
    }

    /// The element of a view with the attribute `groups` and its name: `field partner_id`,
    /// `button action_confirm`, `page`.
    #[must_use]
    pub fn element(&self) -> Option<&str> {
        self.part.as_deref().map(|part| &*part.element)
    }

    /// The lines of the element or of the call.
    #[must_use]
    pub fn extent(&self) -> &Extent {
        &self.extent
    }
}

impl LazyNames {
    pub(super) fn new(cache: &GroupNameCache) -> Self {
        Self {
            cache: Arc::clone(cache),
            modules: Mutex::default(),
        }
    }

    /// Whether a file that was already read, or looked for in vain, is another one now. Python
    /// files are among the sources of the snapshot.
    pub(super) fn has_changed_files(&self, layout: &Layout) -> bool {
        let known: Vec<_> = self
            .modules()
            .iter()
            .map(|(name, names)| (name.clone(), Arc::clone(names)))
            .collect();
        let has_changed = |(name, names): &(Name, Arc<ModuleNames>)| {
            let module = layout.modules.get(name);
            module.is_some_and(|module| OtherFiles::of(module) != names.others)
        };
        threads::map(&known, has_changed).contains(&true)
    }

    fn modules(&self) -> MutexGuard<'_, FxHashMap<Name, Arc<ModuleNames>>> {
        self.modules.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SnapshotData {
    /// The files of a module that name groups.
    pub(crate) fn names_of_groups(&self, module: &Module) -> Arc<ModuleNames> {
        let known = self.group_names.modules().get(&module.name).cloned();
        known.unwrap_or_else(|| {
            let names = Arc::new(self.read_names(module));
            let mut modules = self.group_names.modules();
            Arc::clone(modules.entry(module.name.clone()).or_insert(names))
        })
    }

    fn read_names(&self, module: &Module) -> ModuleNames {
        let mut files = Vec::new();
        let mut add = |path: &Arc<Path>, stamp, parse: &dyn Fn(&str) -> Vec<GroupName>| {
            let Some(stamp) = stamp else {
                return;
            };
            let parse = |bytes: Vec<u8>| parse(&String::from_utf8_lossy(&bytes));
            let names = self.group_names.cache.read(path, stamp, parse);
            let names = names.unwrap_or_default();
            if !names.is_empty() {
                files.push(NamingFile {
                    path: Arc::clone(path),
                    stamp,
                    names,
                });
            }
        };
        let others = OtherFiles::of(module);
        for (path, stamp) in &others.views {
            add(path, *stamp, &|text| parse_views(text, &module.name));
        }
        for source in self.python_files(&module.name) {
            add(&source.path, Stamp::of(&source.path), &parse_questions);
        }
        for (path, stamp) in &others.scripts {
            add(path, *stamp, &parse_script);
        }
        ModuleNames { files, others }
    }
}

impl OtherFiles {
    /// The files as they are now.
    fn of(module: &Module) -> Self {
        let is_xml = |path: &Arc<Path>| path.extension().is_some_and(|found| found == "xml");
        let with_stamp = |path: Arc<Path>| {
            let stamp = Stamp::of(&path);
            (path, stamp)
        };
        let scripts = scripts(&module.path.join("static/src")).into_iter();
        Self {
            views: module.data_files().filter(is_xml).map(with_stamp).collect(),
            scripts: scripts.map(with_stamp).collect(),
        }
    }
}

/// The JavaScript files and templates of components under a directory, by path.
fn scripts(root: &Path) -> Vec<Arc<Path>> {
    let mut found = Vec::new();
    let mut waiting = vec![root.to_path_buf()];
    while let Some(directory) = waiting.pop() {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                waiting.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "js" || extension == "xml")
            {
                found.push(path.into());
            }
        }
    }
    found.sort_unstable();
    found
}
