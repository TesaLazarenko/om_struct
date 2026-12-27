// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! A fingerprint of files that does not need to read them.

use std::collections::BTreeSet;
use std::path::Path;

use super::Layout;
use crate::files::python_files;
use crate::fingerprint::Digest;
use crate::snapshot::Stamp;
use crate::text::Name;

impl Layout {
    /// Paths, sizes and times of change of all Python files of the modules and of Odoo itself.
    pub(super) fn files_fingerprint(&self, modules: &BTreeSet<Name>) -> u64 {
        let mut digest = Digest::new();
        let core = self.odoo.join("odoo");
        add_folder(&mut digest, &core, &core.join("addons"));
        for name in modules {
            digest.add(name);
            if let Some(module) = self.modules.get(name) {
                digest.add(module.unavailable.is_some());
                add_folder(&mut digest, &module.path, &module.path.join("static"));
            }
        }
        digest.finish()
    }
}

fn add_folder(digest: &mut Digest, folder: &Path, skipped: &Path) {
    for path in python_files(folder, |folder| folder == skipped) {
        digest.add((&path, Stamp::of(&path)));
    }
}
