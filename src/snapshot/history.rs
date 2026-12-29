// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What each run of a file gave and what it took from other files, so that after a change only
//! the files that the change reaches run again.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};

use super::class::ClassHandle;
use super::loader::{BrokenFile, Loaded, Target, count};
use crate::text::Name;

/// What a name of a module gave to the file that asked for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Answer {
    pub(super) target: Option<Target>,
    /// Whether no constant is known through the name.
    pub(super) is_unclear: bool,
}

/// The part of a file between two files that it makes run.
#[derive(Clone, Debug, Default)]
pub(super) struct Segment {
    /// Classes that build models, in the order of registration.
    pub(super) definitions: Vec<ClassHandle>,
    pub(super) broken: Vec<BrokenFile>,
    /// The last file that replaces functions of Odoo that build models.
    pub(super) patch: Option<Arc<Path>>,
}

/// What the code of one file gave and took.
#[derive(Debug)]
pub(super) struct Trace {
    /// Modules read after they had run: those of addons and files of Odoo itself that read from
    /// addons.
    pub(super) reads: FxHashSet<Name>,
    /// What was read from modules that were still running.
    pub(super) partial: FxHashMap<(Name, Name), Answer>,
    /// Files that ran first because of this one, in order.
    pub(super) children: Vec<Name>,
    /// One more than there are children.
    pub(super) segments: Vec<Segment>,
    pub(super) classes: Vec<ClassHandle>,
    /// Dotted names of classes of addons that get members from here.
    pub(super) extended_classes: Vec<Name>,
    /// Whether the file cannot run again alone.
    pub(super) cannot_run_alone: bool,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            reads: FxHashSet::default(),
            partial: FxHashMap::default(),
            children: Vec::new(),
            segments: vec![Segment::default()],
            classes: Vec::new(),
            extended_classes: Vec::new(),
            cannot_run_alone: false,
        }
    }
}

/// One file that ran.
#[derive(Debug)]
pub(super) struct Run {
    pub(super) dotted: Name,
    /// The addons module; `None` for files of Odoo itself.
    pub(super) module: Option<Name>,
    /// How many runs had ended when this one began, and when it ended.
    pub(super) started: u32,
    pub(super) ended: u32,
    /// How many runs there are from this one to the last one that it caused.
    pub(super) size: u32,
    pub(super) trace: Trace,
}

impl Run {
    /// The numbers of this run, whose number is `id`, and of the runs that happened during it.
    pub(super) fn subtree(&self, id: usize) -> Range<usize> {
        id..id + self.size as usize
    }
}

/// A submodule that another file added to a package that had already started to run.
#[derive(Clone, Debug)]
pub(super) struct Attachment {
    /// How many children the package had then; `usize::MAX` when it had ended.
    pub(super) after: usize,
    /// How many runs had ended by then.
    pub(super) at: u32,
    pub(super) part: Name,
}

/// The order of runs, which a change of the contents of files keeps.
#[derive(Clone, Debug, Default)]
pub(super) struct Order {
    pub(super) ids: FxHashMap<Name, usize>,
    /// Runs in the order in which they ended.
    pub(super) ended: Vec<usize>,
    /// Segments of runs in the order in which they began.
    pub(super) timeline: Vec<(usize, usize)>,
    /// By the package.
    pub(super) attachments: FxHashMap<Name, Vec<Attachment>>,
    /// Names of modules of Odoo that got another meaning while files ran.
    pub(super) replaced: Vec<Replacement>,
}

/// A name of a module of Odoo that a file gave another meaning.
#[derive(Clone, Debug)]
pub(super) struct Replacement {
    pub(super) py_module: Name,
    pub(super) name: Name,
    /// How many runs had ended by then.
    pub(super) at: u32,
}

impl Order {
    /// How many runs have ended by now.
    pub(super) fn now(&self) -> u32 {
        count(self.ended.len())
    }
}

/// All runs of one loading; a run is known by its place in the order of starting.
#[derive(Clone, Debug, Default)]
pub(super) struct History {
    pub(super) runs: Vec<Option<Arc<Run>>>,
    pub(super) order: Arc<Order>,
}

impl History {
    pub(super) fn run(&self, id: usize) -> Option<&Arc<Run>> {
        self.runs.get(id)?.as_ref()
    }

    pub(super) fn run_of(&self, dotted: &Name) -> Option<(usize, &Arc<Run>)> {
        let id = *self.order.ids.get(dotted)?;
        Some((id, self.run(id)?))
    }

    /// Whether a name of a module of Odoo got another meaning after `now` runs had ended.
    pub(super) fn is_replaced_after(&self, py_module: &str, name: &str, now: u32) -> bool {
        self.order.replaced.iter().any(|replaced| {
            replaced.at >= now && *replaced.py_module == *py_module && *replaced.name == *name
        })
    }

    /// The runs that must happen again when the files of `edited` change, in the order in which
    /// they ended: those files and whatever read from a run of this list.
    pub(super) fn reached_by(&self, edited: &FxHashSet<Name>) -> Vec<usize> {
        let mut reached = edited.clone();
        let mut ids = Vec::new();
        for &id in &self.order.ended {
            let Some(run) = self.run(id) else { continue };
            let is_reached = edited.contains(&run.dotted)
                || run.trace.reads.iter().any(|name| reached.contains(name));
            if is_reached {
                reached.insert(run.dotted.clone());
                ids.push(id);
            }
        }
        ids
    }

    /// Puts together what all runs give.
    pub(super) fn fill(&self, loaded: &mut Loaded) {
        for &(id, segment) in &self.order.timeline {
            let Some(run) = self.run(id) else { continue };
            let Some(segment) = run.trace.segments.get(segment) else {
                continue;
            };
            loaded.broken.extend_from_slice(&segment.broken);
            let Some(module) = &run.module else { continue };
            if !segment.definitions.is_empty() {
                let models = loaded.definitions.entry(module.clone()).or_default();
                models.extend_from_slice(&segment.definitions);
            }
            if let Some(path) = &segment.patch {
                loaded.patches.insert(module.clone(), Arc::clone(path));
            }
        }
        for run in self.runs.iter().flatten() {
            let Some(module) = &run.module else { continue };
            if !run.trace.extended_classes.is_empty() {
                let extended = loaded.extended_classes.entry(module.clone()).or_default();
                extended.extend(run.trace.extended_classes.iter().cloned());
            }
        }
        let classes = self.runs.iter().flatten();
        loaded.classes = classes
            .flat_map(|run| &run.trace.classes)
            .map(|class| (class.qualified_name.clone(), class.clone()))
            .collect();
    }
}
