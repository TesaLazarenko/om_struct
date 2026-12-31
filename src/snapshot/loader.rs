// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Follows imports as Python does, because they decide which classes exist and in what order.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::build_class::FieldClass;
use super::class::ClassHandle;
use super::history::{History, Replacement, Trace};
use super::read_facts::{read_facts, unreadable};
use super::source::{Source, SourceFile, Sources};
use crate::file_cache::{FileCache, Stamp};
use crate::member::FieldFacts;
use crate::project::{Layout, MANIFEST};
use crate::python_files::python_files;
use crate::rules::{ImplicitField, Version};
use crate::syntax::{Breakage, Condition, FileFacts, Shared, Statement, Step, mentioned_models};
use crate::text::{Name, first_part, is_odoo};
use crate::value::{MAX_WEIGHT, Value};
use rustc_hash::FxHashMap;

const NOT_IMPORTED: [&str; 5] = ["tests", "static", "migrations", "upgrades", "node_modules"];

/// Longer chains of re-exports are taken for a loop.
const MAX_REEXPORTS: usize = 32;

/// A Python file that was not understood completely.
#[derive(Clone, Debug)]
pub(crate) struct BrokenFile {
    /// The addons module; `None` for files of Odoo itself.
    pub(crate) module: Option<Name>,
    pub(crate) path: Arc<Path>,
    pub(crate) breakage: Breakage,
}

/// Everything that the files give.
#[derive(Debug, Default)]
pub(crate) struct Loaded {
    /// Classes that build models, by module, in the order in which Odoo registers them.
    pub(crate) definitions: BTreeMap<Name, Vec<ClassHandle>>,
    /// All classes by their dotted names.
    pub(crate) classes: BTreeMap<Name, ClassHandle>,
    pub(crate) broken: Vec<BrokenFile>,
    /// Everything that imports lead to, found or not.
    pub(super) sources: Sources,
    /// Whether something was read or failed that `sources` do not tell about.
    pub(super) has_other_sources: bool,
    /// Modules that replace the functions of Odoo that build models, with the file.
    pub(crate) patches: BTreeMap<Name, Arc<Path>>,
    /// Modules that add members to classes from other files, with the dotted names of these.
    pub(crate) extended_classes: BTreeMap<Name, BTreeSet<Name>>,
    /// What a next loading after a change of files starts from.
    pub(super) history: History,
    pub(super) namespaces: FxHashMap<Name, Arc<Names>>,
    /// Names of each file through which no constant is known, see [`FileFacts::unclear`].
    pub(super) unclear: FxHashMap<Name, Arc<BTreeSet<Name>>>,
}

impl Loaded {
    /// The value of a name in a Python module, also when it is imported there.
    pub(super) fn constant(&self, py_module: &str, name: &str) -> Option<Arc<Value>> {
        let (mut py_module, mut name): (Name, Name) = (py_module.into(), name.into());
        for _ in 0..MAX_REEXPORTS {
            let unclear = self.unclear.get(&py_module);
            if unclear.is_some_and(|unclear| unclear.contains(&name)) {
                return None;
            }
            match self.namespaces.get(&py_module)?.get(&name)? {
                Target::Constant(value) => return Some(Arc::clone(value)),
                Target::Deferred {
                    py_module: next,
                    name: original,
                } => (py_module, name) = (next.clone(), original.clone()),
                Target::Module(_) | Target::Class(_) | Target::Other => return None,
            }
        }
        None
    }
}

/// The names of a module with what they stand for.
pub(super) type Names = FxHashMap<Name, Target>;

/// The fields that Odoo adds to models.
pub(super) type Implicit = Arc<[(ImplicitField, FieldFacts)]>;

/// What a name in a module stands for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    Module(Name),
    Class(ClassHandle),
    /// `name` of `py_module`; looked up only when it is needed.
    Deferred {
        py_module: Name,
        name: Name,
    },
    /// A value; what the name stands for only when the name is not unclear.
    Constant(Arc<Value>),
    Other,
}

impl Target {
    /// Something unknown in place of a constant that is reached through an unclear name.
    fn or_other(self, is_unclear: bool) -> Self {
        match self {
            Self::Constant(_) if is_unclear => Self::Other,
            _ => self,
        }
    }
}

/// A file that is being read.
pub(super) struct FileContext {
    pub(super) dotted: Name,
    pub(super) path: Arc<Path>,
    pub(super) stamp: Stamp,
    pub(super) module: Option<Name>,
    facts: Arc<FileFacts>,
    is_package: bool,
}

/// A file that is running.
pub(super) struct Frame {
    pub(super) id: usize,
    pub(super) trace: Trace,
}

pub(super) struct Loader<'l> {
    pub(super) layout: &'l Layout,
    cache: &'l FileCache<FileFacts>,
    /// What is known about the disk without looking at it.
    known: Sources,
    shared: Shared,
    /// The fields that Odoo adds to models; found when the first model needs them.
    pub(super) implicit: Option<Implicit>,
    pub(super) field_classes: FxHashMap<ClassHandle, Arc<FieldClass>>,
    pub(super) loaded: Loaded,
    /// The files that are running, the innermost last.
    pub(super) running: Vec<Frame>,
    /// Set while one file runs again after a change.
    pub(super) redo: Option<Redo>,
}

/// How far a file that runs again has come.
pub(super) struct Redo {
    pub(super) id: usize,
    /// How many runs had ended when the file was at this point for the first time.
    pub(super) now: u32,
    /// How many of its children it has met.
    pub(super) child: usize,
    pub(super) has_given_up: bool,
}

impl<'l> Loader<'l> {
    pub(super) fn new(layout: &'l Layout, cache: &'l FileCache<FileFacts>, known: Sources) -> Self {
        Self {
            layout,
            cache,
            known,
            shared: Shared::default(),
            implicit: None,
            field_classes: FxHashMap::default(),
            loaded: Loaded::default(),
            running: Vec::new(),
            redo: None,
        }
    }

    /// Imports every module in the order of loading.
    pub(super) fn load_all(mut self) -> Loaded {
        for name in &self.layout.order {
            self.import_addon(&format!("odoo.addons.{name}"));
        }
        self.finish()
    }

    pub(super) fn finish(mut self) -> Loaded {
        let history = std::mem::take(&mut self.loaded.history);
        history.fill(&mut self.loaded);
        self.loaded.history = history;
        self.loaded
    }

    /// The class that a dotted name stands for in a file.
    pub(super) fn class_named(&mut self, file: &Name, dotted: &str) -> Option<ClassHandle> {
        match self.lookup(file, dotted)? {
            Target::Class(class) => Some(class),
            _ => None,
        }
    }

    /// The dotted names that stand for constants in a file, with their values.
    pub(super) fn constants(
        &mut self,
        file: &FileContext,
        names: &[Name],
    ) -> Vec<(Name, Arc<Value>)> {
        if file.facts.has_many_stars {
            return Vec::new();
        }
        let found = names
            .iter()
            .filter_map(|name| match self.lookup(&file.dotted, name)? {
                Target::Constant(value) => Some((name.clone(), value)),
                _ => None,
            });
        found.collect()
    }

    /// A class of Odoo itself by its dotted name.
    pub(super) fn core_class(&mut self, py_module: &str, name: &str) -> Option<ClassHandle> {
        let member = Target::Deferred {
            py_module: py_module.into(),
            name: name.into(),
        };
        match self.resolve(member)? {
            Target::Class(class) => Some(class),
            _ => None,
        }
    }

    fn lookup(&mut self, file: &Name, dotted: &str) -> Option<Target> {
        let mut parts = dotted.split('.');
        let first = parts.next()?;
        let target = self.loaded.namespaces.get(file)?.get(first)?.clone();
        let mut is_unclear = self.is_unclear(file, first);
        let mut current = self.resolve(target)?;
        for part in parts {
            let Target::Module(py_module) = current else {
                return None;
            };
            is_unclear |= self.read(&py_module, part).is_unclear;
            current = self.resolve(Target::Deferred {
                py_module,
                name: part.into(),
            })?;
        }
        Some(current.or_other(is_unclear))
    }

    pub(super) fn is_unclear(&self, file: &Name, name: &str) -> bool {
        let names = self.loaded.unclear.get(file);
        names.is_some_and(|names| names.contains(name))
    }

    fn mark_unclear(&mut self, file: &FileContext, name: &Name) {
        let names = self.loaded.unclear.entry(file.dotted.clone()).or_default();
        Arc::make_mut(names).insert(name.clone());
    }

    /// Makes a name as unclear as the one of another file or of this one that it stands for.
    fn follow_unclear(&mut self, file: &FileContext, name: &Name, source: &Name, original: &str) {
        if self.read(source, original).is_unclear {
            self.mark_unclear(file, name);
        }
    }

    /// Follows re-exports to a module or a class.
    fn resolve(&mut self, target: Target) -> Option<Target> {
        let mut current = target;
        let mut is_unclear = false;
        for _ in 0..MAX_REEXPORTS {
            let Target::Deferred { py_module, name } = &current else {
                return Some(current.or_other(is_unclear));
            };
            if !is_addon(py_module) {
                self.run(py_module);
            }
            let answer = self.read(py_module, name);
            is_unclear |= answer.is_unclear;
            current = match answer.target {
                Some(next) if next != current => next,
                _ => {
                    let child: Name = format!("{py_module}.{name}").into();
                    if !self.exists(&child) {
                        return None;
                    }
                    Target::Module(child)
                }
            };
        }
        None
    }

    fn exists(&mut self, dotted: &Name) -> bool {
        self.loaded.namespaces.contains_key(dotted)
            || !matches!(self.source(dotted), None | Some(Source::Missing(_)))
    }

    /// `None` for a name that is not in the directories of Odoo and of the modules.
    pub(super) fn source(&mut self, dotted: &Name) -> Option<Source> {
        if let Some(source) = self.loaded.sources.get(dotted) {
            return Some(source.clone());
        }
        let source = match self.known.remove(dotted) {
            Some(source) => source,
            None => Source::at(self.path(dotted)?),
        };
        let found = source.clone();
        self.loaded.sources.insert(dotted.clone(), source);
        Some(found)
    }

    fn path(&self, dotted: &str) -> Option<PathBuf> {
        let relative = |rest: &str| rest.replace('.', "/");
        if let Some(rest) = dotted.strip_prefix("odoo.addons.") {
            let (module, rest) = rest.split_once('.').unwrap_or((rest, ""));
            let path = &self.layout.modules.get(module)?.path;
            return Some(if rest.is_empty() {
                path.to_path_buf()
            } else {
                path.join(relative(rest))
            });
        }
        is_odoo(dotted).then(|| self.layout.odoo.join(relative(dotted)))
    }

    /// Runs a module of addons after the packages that hold it.
    fn import_addon(&mut self, dotted: &str) {
        // The packages that hold it have run before it. A file that runs again meets them
        // all anew, to check that they come in the same order.
        if self.redo.is_none() && self.loaded.namespaces.contains_key(dotted) {
            return;
        }
        let Some(rest) = dotted.strip_prefix("odoo.addons.") else {
            return;
        };
        let mut parent: Name = "odoo.addons".into();
        for part in rest.split('.') {
            let current: Name = format!("{parent}.{part}").into();
            let is_new = self.redo.is_none() && !self.loaded.namespaces.contains_key(&current);
            if !self.run(&current) {
                return;
            }
            if is_new && self.loaded.namespaces.contains_key(&parent) {
                self.attach(&parent, part, &current);
                self.note_attachment(&parent, part);
            }
            parent = current;
        }
    }

    /// Runs one file once; `false` when it does not exist.
    fn run(&mut self, dotted: &Name) -> bool {
        if self.redo.is_some() {
            return self.meet(dotted);
        }
        if self.loaded.namespaces.contains_key(dotted) {
            return true;
        }
        match self.source(dotted) {
            None | Some(Source::Missing(_)) => false,
            Some(Source::Folder(_)) => {
                self.loaded
                    .namespaces
                    .insert(dotted.clone(), Arc::default());
                // No run shows when its package got the folder.
                if is_addon(dotted)
                    && let Some(frame) = self.running.last_mut()
                {
                    frame.trace.cannot_run_alone = true;
                }
                true
            }
            Some(source @ (Source::Package(..) | Source::File(..))) => {
                if let Some(file) = source.file() {
                    self.run_new(dotted, file);
                }
                true
            }
        }
    }

    /// Runs the code of a file.
    pub(super) fn execute(&mut self, dotted: &Name, file: SourceFile) {
        let SourceFile {
            path,
            stamp,
            is_package,
        } = file;
        self.loaded
            .namespaces
            .insert(dotted.clone(), Arc::default());
        let facts = read_facts(self.cache, &path, stamp, &self.shared).unwrap_or_else(|error| {
            self.loaded.has_other_sources = true;
            unreadable(&error).into()
        });
        self.loaded
            .unclear
            .insert(dotted.clone(), Arc::clone(&facts.unclear));
        let file = FileContext {
            dotted: dotted.clone(),
            path,
            stamp,
            module: module_of(dotted),
            facts,
            is_package,
        };
        if let Some(breakage) = &file.facts.breakage {
            self.report(&file, breakage);
        }
        self.run_steps(&file);
    }

    /// Runs the statements; handlers of `try` only when something in its body is not found.
    fn run_steps(&mut self, file: &FileContext) {
        let mut failed = BTreeSet::new();
        for step in &file.facts.steps {
            let is_skipped = step.conditions.iter().any(
                |condition| matches!(condition, Condition::Failed(number) if !failed.contains(number)),
            );
            if !is_skipped && !self.statement(file, step) {
                let mut tries = step.conditions.iter().rev();
                failed.extend(tries.find_map(|condition| match condition {
                    Condition::Trying(number) => Some(*number),
                    _ => None,
                }));
            }
        }
    }

    fn report(&mut self, file: &FileContext, breakage: &Breakage) {
        let mut breakage = breakage.clone();
        if let (true, Some(mentioned)) = (file.is_package, &mut breakage.mentioned) {
            let package = file.path.parent().unwrap_or(&file.path);
            mentioned.extend(mentioned_in_folder(package));
            self.loaded.has_other_sources = true;
        }
        let broken = BrokenFile {
            module: file.module.clone(),
            path: Arc::clone(&file.path),
            breakage,
        };
        if let Some(segment) = self.segment() {
            segment.broken.push(broken);
        }
    }

    /// Notes something that may hide any model.
    fn report_line(&mut self, file: &FileContext, line: u32, message: &str) {
        if file.module.is_some() {
            let breakage = Breakage {
                line,
                message: message.into(),
                mentioned: None,
            };
            self.report(file, &breakage);
        }
    }

    /// `false` when the statement would raise an error, as far as it is known.
    fn statement(&mut self, file: &FileContext, step: &Step) -> bool {
        let is_certain = !step.conditions.contains(&Condition::Perhaps);
        match &step.statement {
            Statement::Import { path, alias } => {
                self.import_addon(path);
                let (name, target) = if let Some(alias) = alias {
                    (alias.clone(), path.clone())
                } else {
                    let first = Name::from(first_part(path));
                    (first.clone(), first)
                };
                self.bind(file, name, Some(Target::Module(target)), is_certain);
                !is_odoo(path) || self.exists(path)
            }
            Statement::ImportFrom {
                level,
                path,
                names,
                line,
            } => {
                let Some(source) =
                    import_source(&file.dotted, file.is_package, *level, path.as_deref())
                else {
                    return false;
                };
                let are_found = self.import_names(file, &source, names, &step.conditions);
                let is_own = *level > 0 && step.conditions.is_empty();
                if is_own && !are_found && self.lacks_file(&source, path.is_none()) {
                    self.report_line(file, *line, "imports a module that is not found");
                }
                are_found
            }
            Statement::Class(facts) => {
                let class = self.build_class(file, facts);
                if let Some(frame) = self.running.last_mut() {
                    frame.trace.classes.push(class.clone());
                }
                self.bind(
                    file,
                    facts.name.clone(),
                    Some(Target::Class(class)),
                    is_certain,
                );
                true
            }
            Statement::Alias { name, target } => {
                let found = self.lookup(&file.dotted, target);
                let is_found = found.is_some() || self.is_outside(&file.dotted, target);
                let is_not_from_odoo = !self.is_from_odoo(&file.dotted, target);
                let found = found.or(is_not_from_odoo.then_some(Target::Other));
                let owner = first_part(target);
                self.follow_unclear(file, name, &file.dotted, owner);
                self.bind(file, name.clone(), found, is_certain);
                is_found
            }
            Statement::Constant { name, value, outer } => {
                let known = self.constants(file, outer);
                let mut value = Arc::clone(value);
                if !known.is_empty() {
                    let mut budget = MAX_WEIGHT;
                    Arc::make_mut(&mut value).fill(&known, &mut budget);
                }
                self.bind(
                    file,
                    name.clone(),
                    Some(Target::Constant(value)),
                    is_certain,
                );
                true
            }
            Statement::Rebind(name) => {
                self.bind(file, name.clone(), Some(Target::Other), is_certain);
                true
            }
            Statement::SetAttribute { owner, name, value } => {
                self.note_patch(file, owner, name.as_deref());
                if let (Some(name), Some(value)) = (name, value) {
                    self.extend_core_module(file, owner, name, value);
                }
                true
            }
            Statement::DynamicImport { line } => {
                self.report_line(file, *line, "imports modules by computed names");
                true
            }
        }
    }

    /// Gives a name a new meaning; no target is a name that this version of Odoo lacks. In a
    /// branch that may not run such a name changes nothing, and a class together with anything
    /// else makes the name unclear.
    fn bind(&mut self, file: &FileContext, name: Name, target: Option<Target>, is_certain: bool) {
        let mut target = target;
        if !is_certain {
            let is_of_odoo = match &target {
                Some(Target::Deferred { py_module, .. }) => is_odoo(py_module),
                other => other.is_none(),
            };
            let found = target.clone().and_then(|target| self.resolve(target));
            if found.is_none() && is_of_odoo {
                return;
            }
            let names = self.loaded.namespaces.get(&file.dotted);
            let known = names.and_then(|names| names.get(&name)).cloned();
            let known = known.and_then(|known| self.resolve(known));
            let is_unclear = match (&known, &found) {
                (Some(Target::Class(_)), _) => known != found,
                (Some(Target::Constant(_) | Target::Other), Some(Target::Class(_))) => true,
                _ => false,
            };
            target = target.filter(|_| !is_unclear);
        }
        if file.facts.breakage.is_some() {
            self.mark_unclear(file, &name);
        }
        let names = self
            .loaded
            .namespaces
            .entry(file.dotted.clone())
            .or_default();
        Arc::make_mut(names).insert(name, target.unwrap_or(Target::Other));
    }

    /// Binds the names of `from source import …`; `false` when some of them are not found.
    fn import_names(
        &mut self,
        file: &FileContext,
        source: &Name,
        names: &[(Name, Option<Name>)],
        conditions: &[Condition],
    ) -> bool {
        let is_certain = !conditions.contains(&Condition::Perhaps);
        let mut are_found = true;
        for (original, alias) in names {
            let target = self.import_name(file, source, original, conditions);
            are_found &= target.is_some();
            if &**original != "*" {
                let name = alias.as_ref().unwrap_or(original).clone();
                let target = target.unwrap_or(Target::Other);
                self.follow_unclear(file, &name, source, original);
                self.bind(file, name, Some(target), is_certain);
            }
        }
        are_found
    }

    /// What `from source import name` gives; `None` when there is no such name. A star binds
    /// all names itself.
    fn import_name(
        &mut self,
        file: &FileContext,
        source: &Name,
        name: &Name,
        conditions: &[Condition],
    ) -> Option<Target> {
        let is_addon = is_addon(source);
        if is_addon {
            self.import_addon(source);
        }
        if &**name == "*" {
            self.run(source);
            let is_certain = !conditions.contains(&Condition::Perhaps);
            for (name, target) in self.read_public(source) {
                if !conditions.is_empty() {
                    self.mark_unclear(file, &name);
                }
                self.follow_unclear(file, &name, source, &name);
                self.bind(file, name, Some(target), is_certain);
            }
            return Some(Target::Other);
        }
        if is_addon {
            return self.addon_member(source, name);
        }
        let member = Target::Deferred {
            py_module: source.clone(),
            name: name.clone(),
        };
        let is_tried = |condition: &Condition| matches!(condition, Condition::Trying(_));
        let may_fail = conditions.iter().any(is_tried) && is_odoo(source);
        let is_found = !may_fail || self.resolve(member.clone()).is_some();
        is_found.then_some(member)
    }

    /// What `from source import name` gives at this moment. A submodule is run if needed.
    fn addon_member(&mut self, source: &Name, name: &Name) -> Option<Target> {
        let known = self.read(source, name).target;
        known.or_else(|| {
            let child = Name::from(format!("{source}.{name}"));
            self.import_addon(&child);
            self.loaded
                .namespaces
                .contains_key(&child)
                .then_some(Target::Module(child))
        })
    }

    /// Whether an import failed because of a file: the module itself or, for `from . import
    /// name`, a module in its package. A name may also be made by code that is not followed.
    fn lacks_file(&self, source: &Name, names_modules: bool) -> bool {
        names_modules || !self.loaded.namespaces.contains_key(source)
    }

    /// Whether a dotted name starts with something that is not in the sources of Odoo.
    pub(super) fn is_outside(&self, file: &Name, dotted: &str) -> bool {
        let first = first_part(dotted);
        if !first
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
        {
            return false;
        }
        let names = self.loaded.namespaces.get(file);
        match names.and_then(|names| names.get(first)) {
            None => true,
            Some(Target::Module(py_module) | Target::Deferred { py_module, .. }) => {
                !is_odoo(py_module)
            }
            Some(Target::Class(_) | Target::Constant(_) | Target::Other) => false,
        }
    }

    /// Whether a dotted name starts with a module or a name of Odoo.
    fn is_from_odoo(&self, file: &Name, dotted: &str) -> bool {
        let first = first_part(dotted);
        let names = self.loaded.namespaces.get(file);
        match names.and_then(|names| names.get(first)) {
            Some(Target::Module(py_module) | Target::Deferred { py_module, .. }) => {
                is_odoo(py_module)
            }
            _ => false,
        }
    }

    /// `fields.Serialized = Serialized` gives a module of Odoo a new class.
    fn extend_core_module(&mut self, file: &FileContext, owner: &str, name: &Name, value: &str) {
        let Some(class) = self.class_named(&file.dotted, value) else {
            return;
        };
        let Some(Target::Module(py_module)) = self.lookup(&file.dotted, owner) else {
            return;
        };
        if !is_addon(&py_module) && self.run(&py_module) {
            let order = Arc::make_mut(&mut self.loaded.history.order);
            order.replaced.push(Replacement {
                py_module: py_module.clone(),
                name: name.clone(),
                at: order.now(),
            });
            let names = self.loaded.namespaces.entry(py_module).or_default();
            Arc::make_mut(names).insert(name.clone(), Target::Class(class));
            self.implicit = None;
            // Running it again alone would not take the change back.
            if let Some(frame) = self.running.last_mut() {
                frame.trace.cannot_run_alone = true;
            }
        }
    }

    /// Notes assignments to classes of addons and to the functions and classes of Odoo from which
    /// models are built. Its functions named `_check…` only raise errors, so they do not count.
    fn note_patch(&mut self, file: &FileContext, owner: &str, name: Option<&str>) {
        if file.module.is_none() {
            return;
        }
        let changes_models = match self.lookup(&file.dotted, owner) {
            Some(Target::Module(path)) => {
                let is_check = name.is_some_and(|name| name.starts_with("_check"));
                &*path == Version::MODEL_CLASSES && !is_check
            }
            Some(Target::Class(class)) if class.module.is_some() => {
                if let Some(frame) = self.running.last_mut() {
                    let extended = &mut frame.trace.extended_classes;
                    extended.push(class.qualified_name.clone());
                }
                false
            }
            Some(Target::Class(class)) => {
                class.module.is_none() && class.is_or_inherits(self.layout.version.base_model())
            }
            _ => false,
        };
        if changes_models && let Some(segment) = self.segment() {
            segment.patch = Some(Arc::clone(&file.path));
        }
    }
}

/// How many runs there are; a project has far fewer files than `u32` counts.
pub(super) fn count(runs: usize) -> u32 {
    u32::try_from(runs).unwrap_or(u32::MAX)
}

pub(super) fn module_of(dotted: &str) -> Option<Name> {
    let rest = dotted.strip_prefix("odoo.addons.")?;
    Some(first_part(rest).into())
}

pub(super) fn is_addon(dotted: &str) -> bool {
    dotted == "odoo.addons" || dotted.starts_with("odoo.addons.")
}

/// The module from which `from … import` takes names.
pub(super) fn import_source(
    file: &str,
    is_package: bool,
    level: u32,
    path: Option<&str>,
) -> Option<Name> {
    if level == 0 {
        return path.map(Into::into);
    }
    let mut package = file;
    let steps = if is_package { level - 1 } else { level };
    for _ in 0..steps {
        package = package.rsplit_once('.')?.0;
    }
    Some(match path {
        Some(path) => format!("{package}.{path}").into(),
        None => package.into(),
    })
}

/// Names of models in the files of a package whose `__init__.py` is broken.
fn mentioned_in_folder(folder: &Path) -> BTreeSet<Name> {
    let mut found = BTreeSet::new();
    for path in python_files(folder, is_not_imported) {
        if !path.ends_with(MANIFEST) && Stamp::of(&path).is_some() {
            let bytes = fs::read(&path).unwrap_or_default();
            found.extend(mentioned_models(&String::from_utf8_lossy(&bytes)).unwrap_or_default());
        }
    }
    found
}

/// Whether Odoo does not import this folder of a module when it starts.
pub(super) fn is_not_imported(folder: &Path) -> bool {
    NOT_IMPORTED.iter().any(|name| folder.ends_with(name))
}
