// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Runs again only the files that a change of contents reaches. Whatever it cannot repeat
//! exactly, such as another order of imports, makes it give up, and all files run anew.

use std::sync::Arc;

use rustc_hash::FxHashSet;

use super::history::{Run, Segment, Trace};
use super::loader::{Frame, Loaded, Loader, Redo, is_addon, module_of};
use super::record::Progress;
use super::source::{Source, Sources};
use crate::file_cache::FileCache;
use crate::project::Layout;
use crate::syntax::FileFacts;
use crate::text::Name;

/// The result of loading anew after the sources of `changed` became other ones, when it is
/// enough to run some files again.
pub(super) fn load_again(
    layout: &Layout,
    files: &FileCache<FileFacts>,
    last: &Loaded,
    changed: &[(Name, Source)],
) -> Option<Loaded> {
    let mut edited = FxHashSet::default();
    for (dotted, now) in changed {
        // A file that appears or disappears may change which files run and in which order.
        if !last.sources.get(dotted)?.is_same_file(now) {
            return None;
        }
        if last.history.run_of(dotted).is_some() {
            // Files of Odoo itself decide how all other files are read.
            module_of(dotted)?;
            edited.insert(dotted.clone());
        }
    }
    let mut loader = Loader::after(layout, files, last, changed);
    for id in last.history.reached_by(&edited) {
        loader.run_again(id)?;
    }
    Some(loader.finish())
}

impl<'l> Loader<'l> {
    /// A loader that has all that `last` has read.
    fn after(
        layout: &'l Layout,
        files: &'l FileCache<FileFacts>,
        last: &Loaded,
        changed: &[(Name, Source)],
    ) -> Self {
        let mut loader = Self::new(layout, files, Sources::default());
        loader.namespaces.clone_from(&last.namespaces);
        loader.unclear.clone_from(&last.unclear);
        loader.implicit.clone_from(&last.implicit);
        loader.loaded.sources.clone_from(&last.sources);
        loader.loaded.sources.extend(changed.iter().cloned());
        loader.loaded.history.clone_from(&last.history);
        loader
    }

    /// `None` when the run cannot be replaced alone.
    fn run_again(&mut self, id: usize) -> Option<()> {
        let before = Arc::clone(self.loaded.history.run(id)?);
        if before.trace.is_fixed {
            return None;
        }
        let file = match self.loaded.sources.get(&before.dotted)? {
            Source::Package(path, stamp) => (Arc::clone(path), *stamp, true),
            Source::File(path, stamp) => (Arc::clone(path), *stamp, false),
            Source::Folder(_) | Source::Missing(_) => return None,
        };
        self.namespaces.remove(&before.dotted);
        self.unclear.remove(&before.dotted);
        // They are found again through the files of Odoo that the file may see.
        self.implicit = None;
        self.redo = Some(Redo {
            id,
            now: before.started,
            child: 0,
            has_failed: false,
        });
        self.running.push(Frame {
            id,
            trace: Trace::default(),
        });
        self.execute(&before.dotted, file);
        self.add_attached(&before, usize::MAX);
        let trace = self.running.pop()?.trace;
        let redo = self.redo.take()?;
        let is_same_order = trace.children == before.trace.children;
        if redo.has_failed || !is_same_order || trace.is_fixed || self.loaded.has_other_sources {
            return None;
        }
        let run = Run {
            dotted: before.dotted.clone(),
            module: before.module.clone(),
            trace,
            ..*before
        };
        *self.loaded.history.runs.get_mut(id)? = Some(Arc::new(run));
        Some(())
    }

    /// What `run` does while a file runs again: nothing runs, and it is only checked that each
    /// module had run by this point or is the next child of the file.
    pub(super) fn meet(&mut self, dotted: &Name) -> bool {
        let Some((id, other)) = self.loaded.history.run_of(dotted) else {
            return self.meet_without_run(dotted);
        };
        let other = Arc::clone(other);
        let next = self.redo.as_ref().and_then(|redo| {
            let own = self.loaded.history.run(redo.id)?;
            (own.trace.children.get(redo.child)? == dotted).then(|| Arc::clone(own))
        });
        if let Some(own) = next {
            self.take_child(&own, id, &other);
        } else if matches!(self.progress(dotted), Some(Progress::Later)) {
            self.give_up();
        }
        true
    }

    /// Folders have no code; a file without a run would run for the first time.
    fn meet_without_run(&mut self, dotted: &Name) -> bool {
        match self.source(dotted) {
            None | Some(Source::Missing(_)) => false,
            Some(Source::Folder(_)) => {
                let is_later = dotted.rsplit_once('.').is_some_and(|(package, part)| {
                    self.attached_later(&package.into()).contains(part)
                });
                let is_new = !self.namespaces.contains_key(dotted);
                if is_addon(dotted) && (is_new || is_later) {
                    self.give_up();
                }
                self.namespaces.entry(dotted.clone()).or_default();
                true
            }
            Some(Source::Package(..) | Source::File(..)) => {
                self.give_up();
                false
            }
        }
    }

    /// Goes past a child as if it ran now: its package gets its name and those of submodules
    /// that it added, and what was read from the file while the child ran is checked.
    fn take_child(&mut self, before: &Run, id: usize, child: &Run) {
        let Some(redo) = &mut self.redo else { return };
        redo.child += 1;
        redo.now = child.ended + 1;
        let met = redo.child;
        if let Some((package, part)) = child.dotted.rsplit_once('.')
            && package == &*before.dotted
        {
            self.attach(&before.dotted, part, &child.dotted);
        }
        self.add_attached(before, met);
        self.check_reads_of(&before.dotted, id..id + child.size as usize);
        if let Some(frame) = self.running.last_mut() {
            frame.trace.children.push(child.dotted.clone());
            frame.trace.segments.push(Segment::default());
        }
    }

    fn add_attached(&mut self, before: &Run, after: usize) {
        let order = Arc::clone(&self.loaded.history.order);
        let attached = order.attachments.get(&before.dotted).into_iter().flatten();
        for attachment in attached.filter(|attachment| attachment.after == after) {
            let module: Name = format!("{}.{}", before.dotted, attachment.part).into();
            self.attach(&before.dotted, &attachment.part, &module);
        }
    }

    /// Whether the files of `runs` still see in the file that runs again what they saw then.
    fn check_reads_of(&mut self, file: &Name, runs: std::ops::Range<usize>) {
        let unclear = self.unclear.get(file);
        let is_as_before = runs
            .filter_map(|id| self.loaded.history.run(id))
            .all(|run| {
                let seen = run.trace.partial.iter();
                seen.filter(|((module, _), _)| module == file)
                    .all(|((module, name), answer)| {
                        answer.target == self.meaning(module, name)
                            && answer.is_unclear
                                == unclear.is_some_and(|names| names.contains(name))
                    })
            });
        if !is_as_before {
            self.give_up();
        }
    }

    pub(super) fn give_up(&mut self) {
        if let Some(redo) = &mut self.redo {
            redo.has_failed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use super::load_again;
    use crate::file_cache::FileCache;
    use crate::project::Project;
    use crate::snapshot::loader::Loaded;
    use crate::snapshot::source::changed;

    /// Its package gets the name `third` between the two imports.
    const SECOND: &str = "from . import third\nfrom . import third\n\nclass Second:\n    pass\n";

    const FILES: [(&str, &str); 10] = [
        (
            "odoo/odoo/release.py",
            "version_info = (18, 0, 0, 'final', 0, '')\n",
        ),
        (
            "odoo/odoo/models.py",
            "class BaseModel:\n    pass\n\nclass Model(BaseModel):\n    pass\n",
        ),
        ("odoo/odoo/fields.py", "class Field:\n    type = None\n"),
        ("odoo/odoo/addons/base/__manifest__.py", "{}"),
        ("odoo/odoo/addons/base/__init__.py", ""),
        ("addons/order/__manifest__.py", "{}"),
        ("addons/order/__init__.py", "from . import first, second\n"),
        (
            "addons/order/first.py",
            "from odoo import fields\n\nclass First(fields.Field):\n    pass\n",
        ),
        ("addons/order/second.py", SECOND),
        ("addons/order/third.py", ""),
    ];

    fn write(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// What comes of writing `text` to `path`, before and after.
    fn edit(path: &str, text: &str) -> (Arc<Loaded>, Option<Loaded>) {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        for (path, text) in FILES {
            write(root, path, text);
        }
        let project = Project::open(root.join("odoo"), [root.join("addons")]).unwrap();
        let snapshot = project.snapshot();
        let last = Arc::clone(&snapshot.data.loaded);
        write(root, path, text);
        let changed = changed(&last.sources);
        let next = load_again(
            &snapshot.data.layout,
            &FileCache::default(),
            &last,
            &changed,
        );
        (last, next)
    }

    #[test]
    fn only_the_changed_file_runs_again() {
        let (last, next) = edit("addons/order/second.py", &format!("{SECOND}    size = 1\n"));
        let next = next.unwrap();
        let class = |loaded: &Loaded, name: &str| loaded.classes[name].clone();
        let (first, second) = (
            "odoo.addons.order.first.First",
            "odoo.addons.order.second.Second",
        );
        assert_eq!(class(&last, first), class(&next, first));
        assert_ne!(class(&last, second), class(&next, second));
    }

    #[test]
    fn all_files_run_anew_after_what_one_file_cannot_show() {
        for (path, text) in [
            (
                "addons/order/__init__.py",
                "from . import second\nfrom . import first\n",
            ),
            ("addons/order/first.py", "from . import third\n"),
            ("odoo/odoo/fields.py", "class Field:\n    type = 'any'\n"),
        ] {
            assert!(edit(path, text).1.is_none(), "{path}");
        }
    }
}
