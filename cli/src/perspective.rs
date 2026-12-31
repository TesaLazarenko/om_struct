// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Whose eyes the question is asked with, and what to say about names that they do not see.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use om_struct::{
    DefinitionRef, Extent, Gap, GroupRef, Lookup, ModelName, ModelRef, ModuleRef, Problem,
    Snapshot, View,
};

use crate::Mistake;
use crate::arguments::{Command, Request};
use crate::listing::is_of;
use crate::members::Members;
use crate::plain::{self, PlainNames};
use crate::similar::similar;

/// All modules, shared by the points of view of several of them.
pub(crate) struct Sources<'s> {
    pub(crate) snapshot: &'s Snapshot,
    current: PathBuf,
    everything: OnceLock<View>,
    members: OnceLock<Members>,
    plain: Mutex<PlainNames>,
    of_framework: OnceLock<BTreeSet<String>>,
}

/// The module in this directory, when the word is not a module but a path to one.
pub(crate) fn module_at(snapshot: &Snapshot, current: &Path, word: &str) -> Option<String> {
    let folder = current.join(word);
    if snapshot.module(word).is_some() || !folder.is_dir() {
        return None;
    }
    let module = snapshot.module_of(&folder)?;
    let is_same = folder.canonicalize().ok()? == module.path().canonicalize().ok()?;
    is_same.then(|| module.name().to_owned())
}

/// The models as one module or all modules see them.
pub(crate) struct Perspective<'s> {
    sources: Arc<Sources<'s>>,
    pub(crate) view: View,
    module: Option<String>,
    /// ` -m MODULE` for the commands in answers, when the question had it.
    pub(crate) option: String,
    visible: BTreeSet<String>,
    /// The models that inherit each model under another name.
    heirs: OnceCell<BTreeMap<String, BTreeSet<String>>>,
    /// Python classes of the ORM that every model has.
    of_every_model: BTreeSet<String>,
}

/// What a method may use although its module does not depend on it.
#[derive(Default)]
pub(crate) struct Optional {
    /// Modules out of sight that the method asks about, with everything they depend on.
    modules: BTreeSet<String>,
    /// It asks about a name that no module on the disk adds.
    has_unknown: bool,
}

/// Why a name is not there and what to do.
pub(crate) enum Hint {
    /// These modules add it and can be put into `depends`.
    Addable(Vec<String>),
    /// These modules add it but depend on the asking one, which is the last.
    Dependent(Vec<String>, String),
    /// Nobody adds it; the nearest names.
    Similar(Vec<String>),
}

impl<'s> Sources<'s> {
    pub(crate) fn new(snapshot: &'s Snapshot, current: &Path) -> Self {
        Self {
            snapshot,
            current: current.to_owned(),
            everything: OnceLock::new(),
            members: OnceLock::new(),
            plain: Mutex::default(),
            of_framework: OnceLock::new(),
        }
    }

    fn everything(&self) -> &View {
        self.everything.get_or_init(|| self.snapshot.view_all())
    }

    fn members(&self) -> &Members {
        self.members.get_or_init(|| Members::of(self.snapshot))
    }

    /// Whether ordinary Python code of Odoo or of one of the modules defines the name.
    fn is_plain_name(&self, modules: &BTreeSet<String>, name: &str) -> bool {
        let of_framework = self.of_framework.get_or_init(|| {
            let base = self.snapshot.module("base");
            let folder = base.and_then(|base| base.path().parent()?.parent());
            folder.map_or_default(plain::of_framework)
        });
        of_framework.contains(name) || {
            let mut plain = self.plain.lock().unwrap_or_else(PoisonError::into_inner);
            plain.are_in(self.snapshot, modules, name)
        }
    }

    pub(crate) fn module(&self, name: &str) -> Result<ModuleRef<'s>, Mistake> {
        self.snapshot.module(name).ok_or_else(|| {
            let names = self.snapshot.modules().map(|module| module.name());
            Mistake(match self.trouble_with(name) {
                Some(trouble) => format!("no module {name}: {trouble}"),
                None => with_similar(&format!("no module {name}"), &similar(name, names)),
            })
        })
    }

    /// Why a module that is on the disk is not there.
    fn trouble_with(&self, name: &str) -> Option<String> {
        let mut problems = self.snapshot.problems().into_iter();
        problems.find_map(|problem| match &problem {
            Problem::NoModules { path }
                if path.join("__manifest__.py").is_file()
                    && path.file_name().is_some_and(|folder| folder == name) =>
            {
                Some(format!(
                    "{} is the module itself, but addons must name the directory that holds it",
                    self.path(path)
                ))
            }
            _ => (problem.module() == Some(name)).then(|| problem.to_string()),
        })
    }

    /// The path of a file, from the current directory when the file is in it.
    pub(crate) fn path(&self, path: &Path) -> String {
        path.strip_prefix(&self.current)
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// The module with everything it depends on.
    fn closure(&self, module: &str) -> BTreeSet<&'s str> {
        let mut found = BTreeSet::new();
        let mut waiting: Vec<_> = self.snapshot.module(module).into_iter().collect();
        while let Some(module) = waiting.pop() {
            if found.insert(module.name()) {
                waiting.extend(
                    module
                        .depends()
                        .filter_map(|name| self.snapshot.module(name)),
                );
            }
        }
        found
    }
}

impl<'s> Perspective<'s> {
    pub(crate) fn new(
        snapshot: &'s Snapshot,
        request: &Request,
        current: &Path,
    ) -> Result<Self, Mistake> {
        let sources = Sources::new(snapshot, current);
        let here = snapshot.module_of(current).map(|module| module.name());
        let asked = match request.command {
            Command::Module => request.names.first(),
            _ => request.module.as_ref(),
        };
        let module = asked.map(String::as_str).or(here);
        if module.is_none() && request.command == Command::Module {
            return Err(Mistake(
                "the current directory is not in a module: om-struct module MODULE".to_owned(),
            ));
        }
        if let Some(from) = &request.from {
            sources.module(from)?;
        }
        let mut seen = Self::of(sources.into(), module)?;
        if let Some(module) = &request.module {
            seen.option = format!(" -m {module}");
        }
        if let Some(from) = &request.from
            && !seen.sees(from)
        {
            return Err(Mistake(format!(
                "{from} is not visible, {}; add -m {from}",
                seen.title()
            )));
        }
        Ok(seen)
    }

    /// The point of view of a module, or of all modules together.
    pub(crate) fn of(sources: Arc<Sources<'s>>, module: Option<&str>) -> Result<Self, Mistake> {
        let view = match module {
            Some(name) => {
                sources.module(name)?;
                sources.snapshot.view(name)?
            }
            None => sources.everything().clone(),
        };
        let visible = view.modules().map(|module| module.name().to_owned());
        let base = match view.model("base") {
            Lookup::Found(base) => Some(base),
            Lookup::Absent | Lookup::Unknown(_) => None,
        };
        let of_every_model = base.iter().flat_map(ModelRef::linearization);
        let of_every_model = of_every_model
            .filter(|class| class.module().is_none())
            .map(|class| class.class_name().to_owned())
            .collect();
        Ok(Self {
            of_every_model,
            heirs: OnceCell::new(),
            visible: visible.collect(),
            module: module.map(ToOwned::to_owned),
            option: String::new(),
            view,
            sources,
        })
    }

    /// Whether every model has the class among its own.
    pub(crate) fn is_of_every_model(&self, class: &DefinitionRef<'_>) -> bool {
        is_of(class, "base")
            || class.module().is_none() && self.of_every_model.contains(class.class_name())
    }

    /// What a method that asks about these modules and names may use.
    pub(crate) fn optional(&self, modules: &BTreeSet<&str>, names: &BTreeSet<&str>) -> Optional {
        let members = self.sources.members();
        let strange = names.iter().filter(|name| !self.has_member(name));
        let mut asked: BTreeSet<&str> = modules.clone();
        let mut has_unknown = false;
        for name in strange {
            if let Some(adders) = members.writers(name) {
                asked.extend(adders.iter().map(String::as_str));
                continue;
            }
            let model = self.sources.everything().model(name).found();
            has_unknown |= model.is_none();
            let classes = model.iter().flat_map(ModelRef::linearization);
            asked.extend(classes.filter_map(|class| Some(class.module()?.name())));
        }
        let out_of_sight = asked.into_iter().filter(|module| !self.sees(module));
        let closures = out_of_sight.flat_map(|module| self.sources.closure(module));
        Optional {
            modules: closures
                .filter(|module| !self.sees(module))
                .map(str::to_owned)
                .collect(),
            has_unknown,
        }
    }

    /// Whether one of the optional modules adds the member or the model.
    pub(crate) fn is_optional(&self, optional: &Optional, name: &str) -> bool {
        if optional.modules.is_empty() && !optional.has_unknown {
            return false;
        }
        if let Some(adders) = self.sources.members().writers(name) {
            return !adders.is_disjoint(&optional.modules);
        }
        match self.sources.everything().model(name).found() {
            Some(model) => model
                .linearization()
                .filter_map(|class| class.module())
                .any(|module| optional.modules.contains(module.name())),
            None => optional.has_unknown,
        }
    }

    /// Whether a visible model that inherits this one under another name has the member.
    pub(crate) fn heirs_have(&self, model: &ModelRef<'_>, name: &str) -> bool {
        let heirs = self.heirs().get(model.name());
        heirs.into_iter().flatten().any(|heir| {
            let heir = self.view.model(heir).found();
            heir.is_some_and(|heir| heir.member(name).found().is_some())
        })
    }

    fn heirs(&self) -> &BTreeMap<String, BTreeSet<String>> {
        self.heirs.get_or_init(|| {
            let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for model in self.view.models() {
                let parents = model
                    .linearization()
                    .filter_map(|class| match class.model() {
                        ModelName::Literal(parent) => Some(parent.to_string()),
                        _ => None,
                    });
                for parent in parents.filter(|parent| *parent != *model.name()) {
                    let heirs = found.entry(parent).or_default();
                    heirs.insert(model.name().to_owned());
                }
            }
            found
        })
    }

    /// What is known about a name when its model is not.
    pub(crate) fn hint_for_name(&self, name: &str) -> Hint {
        let members = self.sources.members();
        let adders = members.writers(name);
        let adding = adders.and_then(|adders| self.hint_from_adders(adders));
        adding.unwrap_or_else(|| Hint::Similar(members.similar(name, &self.visible)))
    }

    /// Whether something in sight has a member with this name: a model or a class of Python.
    pub(crate) fn is_known_name(&self, name: &str) -> bool {
        self.has_member(name) || self.sources.is_plain_name(&self.visible, name)
    }

    /// Whether a class of a visible module has a member with this name.
    fn has_member(&self, name: &str) -> bool {
        self.sources.members().are_written(&self.visible, name)
    }

    /// The module whose eyes these are.
    pub(crate) fn module(&self) -> Option<ModuleRef<'s>> {
        self.sources.snapshot.module(self.module.as_deref()?)
    }

    /// `seen from sale`.
    pub(crate) fn title(&self) -> String {
        let module = self.module.as_deref().unwrap_or("all modules");
        format!("seen from {module}")
    }

    pub(crate) fn sees(&self, module: &str) -> bool {
        self.visible.contains(module)
    }

    pub(crate) fn path(&self, path: &Path) -> String {
        self.sources.path(path)
    }

    /// `file:first-last`.
    pub(crate) fn lines(&self, extent: &Extent) -> String {
        let (first, last) = (extent.start_line(), extent.end_line());
        format!("{}:{first}-{last}", self.path(extent.path()))
    }

    /// The model, or what to answer when it is not there.
    pub(crate) fn model(&self, name: &str) -> Result<ModelRef<'_>, String> {
        match self.view.model(name) {
            Lookup::Found(model) => Ok(model),
            Lookup::Absent => {
                let title = format!("no model {name}, {}", self.title());
                Err(format!("{title}\n{}", self.hint_for_model(name).lines()))
            }
            Lookup::Unknown(gaps) => {
                let hint = self.hint_for_model(name);
                Err(self.cannot_tell(&format!("no sources have model {name}"), &hint, &gaps))
            }
        }
    }

    /// The group, or what to answer when it is not there.
    pub(crate) fn group(&self, xmlid: &str) -> Result<GroupRef<'_>, String> {
        match self.view.group(xmlid) {
            Lookup::Found(group) => Ok(group),
            Lookup::Absent => {
                let title = format!("no group {xmlid}, {}", self.title());
                Err(format!("{title}\n{}", self.hint_for_group(xmlid).lines()))
            }
            Lookup::Unknown(gaps) => {
                let hint = self.hint_for_group(xmlid);
                Err(self.cannot_tell(&format!("no sources have group {xmlid}"), &hint, &gaps))
            }
        }
    }

    /// The view of all modules.
    pub(crate) fn everything(&self) -> &View {
        self.sources.everything()
    }

    pub(crate) fn hint_for_group(&self, xmlid: &str) -> Hint {
        let elsewhere = self.sources.everything().group(xmlid).found();
        let creator = elsewhere.and_then(|group| Some(group.definitions().last()?.module()));
        let creator = creator.map(|module| module.name().to_owned());
        let creator = creator.filter(|module| !self.sees(module));
        self.hint_from_adders(&creator.into_iter().collect())
            .unwrap_or_else(|| {
                let groups = self.view.groups();
                Hint::similar(&similar(xmlid, groups.iter().map(GroupRef::xmlid)))
            })
    }

    /// Where a record of access that the module does not see comes from.
    pub(crate) fn hint_for_record(&self, xmlid: &str) -> Hint {
        let everything = self.sources.everything();
        let is_known = everything
            .access_records()
            .any(|record| record.xmlid() == Some(xmlid));
        let owner = xmlid.split('.').next().unwrap_or_default();
        let owner = (is_known && !self.sees(owner)).then(|| owner.to_owned());
        self.hint_from_adders(&owner.into_iter().collect())
            .unwrap_or_else(|| {
                let records = self.view.access_records();
                let known: Vec<_> = records.filter_map(|record| record.xmlid()).collect();
                Hint::similar(&similar(xmlid, known.into_iter()))
            })
    }

    /// The reason with the path as in the rest of the answer.
    pub(crate) fn reason(&self, gap: &Gap) -> String {
        let reason = gap.to_string();
        let Some(path) = gap.path() else {
            return reason;
        };
        let rest = reason.strip_prefix(&*path.to_string_lossy());
        rest.map_or(reason.clone(), |rest| format!("{}{rest}", self.path(path)))
    }

    /// The answer about a member that a model does not have.
    pub(crate) fn missing_member(&self, model: &ModelRef<'_>, name: &str) -> String {
        let model_name = model.name();
        match model.member(name) {
            Lookup::Unknown(gaps) => {
                let hint = self.hint_for_member(model, name);
                let title = format!("no sources have {name} in {model_name}");
                self.cannot_tell(&title, &hint, &gaps)
            }
            _ => format!(
                "{model_name} has no {name}, {}\n{}",
                self.title(),
                self.hint_for_member(model, name).lines()
            ),
        }
    }

    /// The answer about a name that nothing defines, when there may be more than the sources show.
    fn cannot_tell(&self, title: &str, hint: &Hint, gaps: &[Gap]) -> String {
        let reasons: Vec<_> = gaps.iter().map(|gap| format!("  {gap}\n")).collect();
        let reasons = reasons.concat();
        format!(
            "{title}, {}\n{}it is not certain that it does not exist:\n{reasons}",
            self.title(),
            hint.lines()
        )
    }

    /// Whether some module has a model with this name.
    pub(crate) fn is_model(&self, name: &str) -> bool {
        let is_in = |view: &View| view.model(name).found().is_some();
        is_in(&self.view) || is_in(self.sources.everything())
    }

    pub(crate) fn hint_for_model(&self, name: &str) -> Hint {
        let declares = |class: &DefinitionRef<'_>| {
            let parents = class.inherit();
            is_of(class, name) && parents.is_some_and(|parents| !parents.contains(&name))
        };
        self.hint_from_adders(&self.adders(name, declares))
            .unwrap_or_else(|| {
                let models = self.view.models().filter(|model| !is_only_extended(model));
                let names = models.map(|model| model.name());
                Hint::similar(&similar(name, names))
            })
    }

    pub(crate) fn hint_for_member(&self, model: &ModelRef<'_>, name: &str) -> Hint {
        self.adding_modules(model, name).unwrap_or_else(|| {
            let definitions = model.linearization().flat_map(|class| class.members());
            Hint::similar(&similar(name, definitions.map(|member| member.name())))
        })
    }

    /// The modules out of sight that give the model a member with this name.
    pub(crate) fn adding_modules(&self, model: &ModelRef<'_>, name: &str) -> Option<Hint> {
        let everything = self.sources.everything();
        let has = |parent: &str| {
            let parent = everything.model(parent).found();
            parent.is_some_and(|parent| parent.member(name).found().is_some())
        };
        let adds = |class: &DefinitionRef<'_>| {
            let own = class.model();
            let is_other =
                |parent: &&str| !matches!(own, ModelName::Literal(own) if **own == **parent);
            let mut parents = class
                .inherit()
                .unwrap_or_default()
                .into_iter()
                .filter(is_other);
            let mut delegates = class.inherits().unwrap_or_default().into_iter();
            class.member(name).is_some()
                || parents.any(has)
                || delegates.any(|(parent, _)| has(parent))
        };
        self.hint_from_adders(&self.adders(model.name(), adds))
    }

    /// The modules out of sight whose classes of the model pass the test.
    fn adders(&self, model: &str, adds: impl Fn(&DefinitionRef<'_>) -> bool) -> BTreeSet<String> {
        let model = self.sources.everything().model(model).found();
        let classes = model.iter().flat_map(ModelRef::linearization);
        let out_of_sight = classes.filter_map(|class| {
            let module = class.module()?.name();
            (!self.sees(module) && adds(&class)).then(|| module.to_owned())
        });
        out_of_sight.collect()
    }

    fn hint_from_adders(&self, adders: &BTreeSet<String>) -> Option<Hint> {
        let closures: Vec<_> = adders
            .iter()
            .map(|name| (name, self.sources.closure(name)))
            .collect();
        // A module that depends on another one of them only overrides the name.
        let first = closures.iter().filter(|(name, closure)| {
            !adders
                .iter()
                .any(|other| other != *name && closure.contains(other.as_str()))
        });
        let (dependent, addable): (Vec<_>, Vec<_>) = first.partition(|(_, closure)| {
            let module = self.module.as_deref();
            module.is_some_and(|module| closure.contains(module))
        });
        let names = |found: Vec<&(&String, BTreeSet<&str>)>| {
            found.into_iter().map(|(name, _)| (*name).clone()).collect()
        };
        if !addable.is_empty() {
            return Some(Hint::Addable(names(addable)));
        }
        let module = self.module.clone().unwrap_or_default();
        (!dependent.is_empty()).then(|| Hint::Dependent(names(dependent), module))
    }
}

impl Hint {
    pub(crate) fn similar(names: &[&str]) -> Self {
        Self::Similar(names.iter().map(|name| (*name).to_owned()).collect())
    }

    /// The hint as lines after the answer.
    fn lines(&self) -> String {
        match self {
            Self::Addable(names) => {
                format!("but {} it: put it into depends\n", added_by(names))
            }
            Self::Dependent(names, module) => {
                let depend = if names.len() == 1 {
                    "depends"
                } else {
                    "depend"
                };
                format!(
                    "but only {} it, which {depend} on {module}: do not use it here\n",
                    added_by(names)
                )
            }
            Self::Similar(names) if names.is_empty() => String::new(),
            Self::Similar(names) => format!("similar: {}\n", names.join(", ")),
        }
    }

    /// The hint after a finding, on the same line.
    pub(crate) fn tail(&self) -> String {
        let lines = self.lines();
        let line = lines.trim_end();
        if line.is_empty() {
            String::new()
        } else {
            format!("; {line}")
        }
    }
}

fn added_by(names: &[String]) -> String {
    let verb = if names.len() == 1 { "adds" } else { "add" };
    format!("{} {verb}", names.join(", "))
}

pub(crate) fn with_similar(message: &str, names: &[&str]) -> String {
    if names.is_empty() {
        message.to_owned()
    } else {
        format!("{message}\nsimilar: {}", names.join(", "))
    }
}

/// Whether classes extend the model but nobody declares it.
pub(crate) fn is_only_extended(model: &ModelRef<'_>) -> bool {
    model
        .gaps()
        .iter()
        .any(|gap| matches!(gap, Gap::MissingParent { parent, .. } if **parent == *model.name()))
}
