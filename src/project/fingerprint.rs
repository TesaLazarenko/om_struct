// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A fingerprint of files that does not need to read them.

use std::collections::BTreeSet;
use std::path::Path;

use super::{Layout, Module};
use crate::digest::Digest;
use crate::file_cache::Stamp;
use crate::python_files::python_files;
use crate::text::Name;
use crate::threads;

impl Layout {
    /// Paths, sizes and times of change of all Python files of the modules and of Odoo itself.
    pub(super) fn files_fingerprint(&self, modules: &BTreeSet<Name>) -> u64 {
        let core = self.odoo.join("odoo");
        let mut folders = vec![(&*core, core.join("addons"))];
        let known = modules.iter().filter_map(|name| self.modules.get(name));
        folders.extend(known.map(|module| (&*module.path, module.path.join("static"))));
        let files = threads::map(&folders, |(folder, skipped)| folder_digest(folder, skipped));

        let mut digest = Digest::new();
        for name in modules {
            let module = self.modules.get(name);
            digest.add((name, module.map(|module| module.unavailable.is_some())));
        }
        digest.add(files);
        digest.finish()
    }

    /// Paths, sizes and times of change of the files of data of the modules, missing ones too.
    pub(super) fn data_fingerprint(&self, modules: &BTreeSet<Name>) -> u64 {
        let known = modules.iter().filter_map(|name| self.modules.get(name));
        let known: Vec<_> = known.collect();
        let mut digest = Digest::new();
        digest.add(threads::map(&known, |module| data_digest(module)));
        digest.finish()
    }
}

fn data_digest(module: &Module) -> u64 {
    let mut digest = Digest::new();
    for path in module.data_files() {
        digest.add((path.as_os_str(), Stamp::of(&path)));
    }
    digest.finish()
}

fn folder_digest(folder: &Path, skipped: &Path) -> u64 {
    let mut digest = Digest::new();
    for path in python_files(folder, |folder| folder == skipped) {
        digest.add((path.as_os_str(), Stamp::of(&path)));
    }
    digest.finish()
}
