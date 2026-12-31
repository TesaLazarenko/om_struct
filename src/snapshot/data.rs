// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Records of groups and access rights in the files of data of all modules.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use rustc_hash::FxHashMap;

use super::SnapshotData;
use super::code::Function;
use crate::file_cache::{FileCache, Stamp};
use crate::problem::Problem;
use crate::syntax::{Breakage, DataFacts, is_data_file, parse_data, record_in_code};
use crate::text::Name;
use crate::threads;

/// A file that a manifest names in `data`, or the code of an install hook.
#[derive(Debug)]
pub(crate) struct DataFile {
    pub(crate) path: Arc<Path>,
    /// `None` when there is no such file.
    pub(crate) stamp: Option<Stamp>,
    pub(crate) facts: Arc<DataFacts>,
}

/// The files of every module in the order of loading.
#[derive(Debug, Default)]
pub(crate) struct Records {
    modules: FxHashMap<Name, Vec<DataFile>>,
}

/// The records of one snapshot, read when something asks for them first.
#[derive(Debug)]
pub(crate) struct LazyRecords {
    cache: Arc<FileCache<DataFacts>>,
    found: OnceLock<Records>,
}

impl LazyRecords {
    pub(super) fn new(cache: &Arc<FileCache<DataFacts>>) -> Self {
        Self {
            cache: Arc::clone(cache),
            found: OnceLock::new(),
        }
    }

    pub(crate) fn get(&self, snapshot: &SnapshotData) -> &Records {
        self.found
            .get_or_init(|| Records::read(snapshot, &self.cache))
    }

    /// Whether a file that was already read, or looked for in vain, is another one now.
    pub(super) fn has_changed_files(&self) -> bool {
        let Some(records) = self.found.get() else {
            return false;
        };
        let files: Vec<_> = records.modules.values().flatten().collect();
        threads::map(&files, |file| Stamp::of(&file.path) != file.stamp).contains(&true)
    }
}

/// One record in the files of data of a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecordPlace {
    pub(crate) module: Name,
    pub(crate) file: usize,
    pub(crate) record: usize,
}

impl Records {
    fn read(snapshot: &SnapshotData, cache: &FileCache<DataFacts>) -> Self {
        let layout = &snapshot.layout;
        let listed: Vec<_> = layout
            .modules
            .values()
            .flat_map(|module| module.data_files().map(move |path| (&module.name, path)))
            .collect();
        let files = threads::map(&listed, |(module, path)| read_file(module, path, cache));
        let mut modules: FxHashMap<Name, Vec<DataFile>> = FxHashMap::default();
        for ((module, _), file) in listed.iter().zip(files) {
            modules.entry((*module).clone()).or_default().push(file);
        }
        let mut records = Self { modules };
        records.add_hooks(snapshot);
        records
    }

    /// Adds the plain changes that code makes before and after the files of a module.
    fn add_hooks(&mut self, snapshot: &SnapshotData) {
        let listed: Vec<_> = snapshot.layout.modules.values().collect();
        let hooks = threads::map(&listed, |module| {
            let package = format!("odoo.addons.{}", module.name);
            let manifest = &module.manifest;
            [&manifest.pre_init_hook, &manifest.post_init_hook].map(|hook| {
                let hook = snapshot.function(&package, hook.as_deref()?)?;
                hook.facts()?.followed.is_some().then_some(hook)
            })
        });
        if hooks.iter().flatten().all(Option::is_none) {
            return;
        }
        let models = self.models();
        for (module, [before, after]) in listed.iter().zip(hooks) {
            let files = self.modules.entry(module.name.clone()).or_default();
            files.splice(0..0, before.map(|hook| hook_file(&hook, &models)));
            files.extend(after.map(|hook| hook_file(&hook, &models)));
        }
    }

    /// The model of every record by its external id.
    fn models(&self) -> FxHashMap<Name, Name> {
        let files = self.modules.values().flatten();
        let records = files.flat_map(|file| &file.facts.records);
        records
            .filter_map(|record| Some((record.xmlid.clone()?, record.model.clone())))
            .collect()
    }

    pub(crate) fn of_module(&self, module: &str) -> &[DataFile] {
        self.modules.get(module).map_or(&[], Vec::as_slice)
    }
}

impl SnapshotData {
    /// The file and the first line of a record.
    pub(crate) fn record_line(&self, place: &RecordPlace) -> Option<(PathBuf, u32)> {
        let file = self.records().of_module(&place.module).get(place.file)?;
        let record = file.facts.records.get(place.record)?;
        Some((file.path.to_path_buf(), record.place.first_line))
    }
}

/// The records of groups and access rights that a function changes.
fn hook_file(hook: &Function, models: &FxHashMap<Name, Name>) -> DataFile {
    let followed = hook.facts().and_then(|facts| facts.followed.as_ref());
    let writes = followed.into_iter().flat_map(|followed| &followed.writes);
    let records = writes.filter_map(|write| Some(record_in_code(write, models.get(&write.xmlid)?)));
    DataFile {
        path: Arc::clone(hook.path()),
        stamp: Some(hook.stamp()),
        facts: Arc::new(DataFacts {
            records: records.collect(),
            ..DataFacts::default()
        }),
    }
}

impl DataFile {
    pub(super) fn problem(&self, module: &Name) -> Option<Problem> {
        if self.stamp.is_none() {
            return Some(Problem::MissingDataFile {
                module: module.clone(),
                path: self.path.to_path_buf(),
            });
        }
        let breakage = self.facts.breakage.as_ref()?;
        Some(Problem::UnreadableFile {
            path: self.path.to_path_buf(),
            line: breakage.line,
            message: breakage.message.clone(),
        })
    }
}

fn read_file(module: &str, path: &Arc<Path>, cache: &FileCache<DataFacts>) -> DataFile {
    let stamp = Stamp::of(path);
    let facts = stamp
        .filter(|_| is_data_file(path))
        .map(|stamp| cache.read(path, stamp, |bytes| parse_data(path, module, bytes)));
    let facts = match facts {
        Some(Ok(facts)) => facts,
        Some(Err(error)) => Arc::new(DataFacts {
            breakage: Some(Breakage {
                line: 1,
                message: error.to_string().into(),
                mentioned: None,
            }),
            ..DataFacts::default()
        }),
        None => Arc::default(),
    };
    DataFile {
        path: Arc::clone(path),
        stamp,
        facts,
    }
}
