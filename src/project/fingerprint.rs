//! A fingerprint of files that does not need to read them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::Layout;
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
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.extension().is_some_and(|extension| extension == "py") {
            digest.add((&path, Stamp::of(&path)));
        } else if path != skipped && path.is_dir() {
            add_folder(digest, &path, skipped);
        }
    }
}
