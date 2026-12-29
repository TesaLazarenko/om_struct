// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What the loader notes about each run of a file, for [`super::redo`] to start from.

use std::sync::Arc;

use rustc_hash::FxHashSet;

use super::history::{Answer, Attachment, Run, Segment, Trace};
use super::loader::{Frame, Loader, Redo, Target, count, is_addon, module_of};
use super::source::SourceFile;
use crate::text::Name;

/// How far a file has come at the point that the running file has reached.
#[derive(Clone, Copy, Debug)]
pub(super) enum Progress {
    /// It is the running file.
    Own,
    /// It waits for the running file.
    Running,
    Ended,
    /// A file that runs again finds that this one ran only after that point.
    Later,
}

impl Loader<'_> {
    /// What `name` of a module gives, noted as something that the running file took from it.
    pub(super) fn read(&mut self, py_module: &Name, name: &str) -> Answer {
        match self.progress(py_module) {
            Some(Progress::Later) => return Answer::default(),
            Some(Progress::Running) => return self.read_running(py_module, name),
            Some(Progress::Ended) => self.note_read(py_module),
            Some(Progress::Own) | None => {}
        }
        self.check_replaced(py_module, name);
        self.answer(py_module, name)
    }

    /// The names that `from module import *` gives.
    pub(super) fn read_public(&mut self, py_module: &Name) -> Vec<(Name, Target)> {
        match self.progress(py_module) {
            Some(Progress::Running) => self.forbid_running_alone(py_module),
            Some(Progress::Ended) => self.note_read(py_module),
            Some(Progress::Later | Progress::Own) | None => {}
        }
        let later = self.attached_later(py_module);
        let names = self.loaded.namespaces.get(py_module).into_iter();
        names
            .flat_map(|names| names.iter())
            .filter(|(name, _)| !name.starts_with('_'))
            .filter(|(name, _)| !later.contains(*name) || self.meaning(py_module, name).is_some())
            .map(|(name, target)| (name.clone(), target.clone()))
            .collect()
    }

    fn answer(&self, py_module: &Name, name: &str) -> Answer {
        Answer {
            target: self.meaning(py_module, name),
            is_unclear: self.is_unclear(py_module, name),
        }
    }

    /// The same as [`Self::read`] from a module that is still running.
    fn read_running(&mut self, py_module: &Name, name: &str) -> Answer {
        let key = (py_module.clone(), Name::from(name));
        let answer = match &self.redo {
            Some(redo) => {
                let before = self.loaded.history.run(redo.id);
                let before = before.and_then(|run| run.trace.partial.get(&key));
                // The module has run since then, so only what was seen then is right.
                before.cloned().unwrap_or_else(|| {
                    self.give_up();
                    Answer::default()
                })
            }
            None => self.answer(py_module, name),
        };
        if let Some(frame) = self.running.last_mut() {
            frame.trace.partial.insert(key, answer.clone());
        }
        answer
    }

    /// What `name` of a module stands for, leaving out the submodule of that name: that one is
    /// found anyway, so it makes no difference whether its package has the name yet.
    pub(super) fn meaning(&self, py_module: &str, name: &str) -> Option<Target> {
        let target = self.loaded.namespaces.get(py_module)?.get(name)?;
        let is_submodule = matches!(target, Target::Module(found)
            if found.strip_prefix(py_module).and_then(|rest| rest.strip_prefix('.')) == Some(name)
                && self.loaded.namespaces.contains_key(found));
        (!is_submodule).then(|| target.clone())
    }

    /// How far a module has come; `None` for a folder and for what has not been found yet.
    pub(super) fn progress(&self, py_module: &Name) -> Option<Progress> {
        let history = &self.loaded.history;
        let id = *history.order.ids.get(py_module)?;
        if self.running.last().is_some_and(|frame| frame.id == id) {
            return Some(Progress::Own);
        }
        let Some(run) = history.run(id) else {
            return Some(Progress::Running);
        };
        Some(match &self.redo {
            Some(redo) if run.ended < redo.now => Progress::Ended,
            Some(redo) if run.subtree(id).contains(&redo.id) => Progress::Running,
            Some(_) => Progress::Later,
            None => Progress::Ended,
        })
    }

    /// A file that runs again sees only the last meaning of a name of Odoo.
    pub(super) fn check_replaced(&mut self, py_module: &Name, name: &str) {
        let Some(redo) = &self.redo else { return };
        if !is_addon(py_module)
            && self
                .loaded
                .history
                .is_replaced_after(py_module, name, redo.now)
        {
            self.give_up();
        }
    }

    /// Notes that the running file reads a module that has run. What files of Odoo itself give
    /// changes only when they take it from addons.
    fn note_read(&mut self, py_module: &Name) {
        let run = self.loaded.history.run_of(py_module);
        let may_change =
            is_addon(py_module) || run.is_some_and(|(_, run)| !run.trace.reads.is_empty());
        if may_change && let Some(frame) = self.running.last_mut() {
            frame.trace.reads.insert(py_module.clone());
        }
    }

    /// Makes a running file one that cannot run again alone: nobody would notice a new name that
    /// `from … import *` misses.
    fn forbid_running_alone(&mut self, py_module: &Name) {
        self.give_up();
        let id = self.loaded.history.order.ids.get(py_module);
        let frame = self.running.iter_mut().find(|frame| Some(&frame.id) == id);
        if let Some(frame) = frame {
            frame.trace.cannot_run_alone = true;
        }
    }

    /// Submodules that a package got after the point that a file which runs again has reached.
    pub(super) fn attached_later(&mut self, package: &Name) -> FxHashSet<Name> {
        let mut later = FxHashSet::default();
        let Some(&Redo { now, .. }) = self.redo.as_ref() else {
            return later;
        };
        let order = Arc::clone(&self.loaded.history.order);
        for attachment in order.attachments.get(package).into_iter().flatten() {
            let py_module: Name = format!("{package}.{}", attachment.part).into();
            if attachment.at > now {
                later.insert(attachment.part.clone());
            } else if attachment.at == now && !order.ids.contains_key(&py_module) {
                // No run ends with a folder, so it may have come before or after this point.
                self.give_up();
            }
        }
        later
    }

    /// Gives a package the name of its submodule unless it uses the name for something else.
    pub(super) fn attach(&mut self, package: &Name, part: &str, py_module: &Name) {
        if let Some(names) = self.loaded.namespaces.get_mut(package) {
            let names = Arc::make_mut(names);
            names
                .entry(part.into())
                .or_insert_with(|| Target::Module(py_module.clone()));
        }
    }

    /// Keeps what a package got from a file other than its own, which running it again does
    /// not repeat.
    pub(super) fn note_attachment(&mut self, package: &Name, part: &str) {
        let id = self.loaded.history.order.ids.get(package).copied();
        let mut frames = self.running.iter().rev();
        // The package gets its own submodules again when it runs again.
        if id.is_some() && frames.next().map(|frame| frame.id) == id {
            return;
        }
        let running = frames.find(|frame| Some(frame.id) == id);
        let after = running.map_or(usize::MAX, |frame| frame.trace.children.len());
        let order = Arc::make_mut(&mut self.loaded.history.order);
        let attachment = Attachment {
            after,
            at: order.now(),
            part: part.into(),
        };
        let attached = order.attachments.entry(package.clone()).or_default();
        attached.push(attachment);
    }

    /// Runs a file for the first time and records the run.
    pub(super) fn run_new(&mut self, dotted: &Name, file: SourceFile) {
        let id = self.loaded.history.runs.len();
        self.loaded.history.runs.push(None);
        let order = Arc::make_mut(&mut self.loaded.history.order);
        let started = order.now();
        order.ids.insert(dotted.clone(), id);
        order.timeline.push((id, 0));
        if let Some(parent) = self.running.last_mut() {
            parent.trace.children.push(dotted.clone());
        }
        self.running.push(Frame {
            id,
            trace: Trace::default(),
        });
        self.execute(dotted, file);
        let trace = self.running.pop().map(|frame| frame.trace);
        let size = count(self.loaded.history.runs.len() - id);
        let order = Arc::make_mut(&mut self.loaded.history.order);
        let ended = order.now();
        order.ended.push(id);
        if let Some(parent) = self.running.last_mut() {
            order
                .timeline
                .push((parent.id, parent.trace.segments.len()));
            parent.trace.segments.push(Segment::default());
        }
        let run = Run {
            dotted: dotted.clone(),
            module: module_of(dotted),
            started,
            ended,
            size,
            trace: trace.unwrap_or_default(),
        };
        if let Some(place) = self.loaded.history.runs.get_mut(id) {
            *place = Some(Arc::new(run));
        }
    }

    /// The part of the running file that records go to now.
    pub(super) fn segment(&mut self) -> Option<&mut Segment> {
        self.running.last_mut()?.trace.segments.last_mut()
    }
}
