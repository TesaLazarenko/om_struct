//! Follows imports as Python does, because they decide which classes exist and in what order.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::cache::{FileCache, Stamp, read_facts};
use super::class::ClassHandle;
use crate::project::Layout;
use crate::syntax::{Breakage, FileFacts, Statement, mentioned_models};
use crate::text::Name;
use rustc_hash::FxHashMap;

/// Longer chains of re-exports are taken for a loop.
const MAX_REEXPORTS: usize = 32;

/// A Python file that was not understood completely.
#[derive(Debug)]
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
    /// Modules that replace the functions of Odoo that build models, with the file.
    pub(crate) patches: BTreeMap<Name, Arc<Path>>,
}

/// What a name in a module stands for.
#[derive(Clone, Debug, PartialEq)]
enum Binding {
    Module(Name),
    Class(ClassHandle),
    /// `name` of `module`; looked up only when it is needed.
    Member {
        module: Name,
        name: Name,
    },
    Other,
}

/// A file that is being read.
pub(super) struct FileContext {
    pub(super) dotted: Name,
    pub(super) path: Arc<Path>,
    pub(super) module: Option<Name>,
    is_package: bool,
}

enum Source {
    File {
        path: PathBuf,
        stamp: Stamp,
        is_package: bool,
    },
    Folder,
}

pub(super) struct Loader<'l> {
    pub(super) layout: &'l Layout,
    cache: &'l FileCache<FileFacts>,
    namespaces: FxHashMap<Name, FxHashMap<Name, Binding>>,
    /// Whether modules that were only named, not run, have a file.
    existing: FxHashMap<Name, bool>,
    pub(super) loaded: Loaded,
}

impl<'l> Loader<'l> {
    pub(super) fn new(layout: &'l Layout, cache: &'l FileCache<FileFacts>) -> Self {
        Self {
            layout,
            cache,
            namespaces: FxHashMap::default(),
            existing: FxHashMap::default(),
            loaded: Loaded::default(),
        }
    }

    /// Imports every module in the order of loading.
    pub(super) fn load_all(mut self) -> Loaded {
        for name in &self.layout.order {
            self.import_addon(&format!("odoo.addons.{name}"));
        }
        self.loaded
    }

    /// The class that a dotted name stands for in a file.
    pub(super) fn class_named(&mut self, file: &Name, dotted: &str) -> Option<ClassHandle> {
        match self.lookup(file, dotted)? {
            Binding::Class(class) => Some(class),
            _ => None,
        }
    }

    /// A class of Odoo itself by its dotted name.
    pub(super) fn core_class(&mut self, module: &str, name: &str) -> Option<ClassHandle> {
        let member = Binding::Member {
            module: module.into(),
            name: name.into(),
        };
        match self.resolve(member)? {
            Binding::Class(class) => Some(class),
            _ => None,
        }
    }

    fn lookup(&mut self, file: &Name, dotted: &str) -> Option<Binding> {
        let mut parts = dotted.split('.');
        let first = self.namespaces.get(file)?.get(parts.next()?)?.clone();
        let mut current = self.resolve(first)?;
        for part in parts {
            let Binding::Module(module) = current else {
                return None;
            };
            current = self.resolve(Binding::Member {
                module,
                name: part.into(),
            })?;
        }
        Some(current)
    }

    /// Follows re-exports to a module or a class.
    fn resolve(&mut self, binding: Binding) -> Option<Binding> {
        let mut current = binding;
        for _ in 0..MAX_REEXPORTS {
            let Binding::Member { module, name } = &current else {
                return Some(current);
            };
            if !is_addon(module) {
                self.run(module);
            }
            let found = self
                .namespaces
                .get(module)
                .and_then(|names| names.get(name))
                .cloned();
            current = match found {
                Some(next) if next != current => next,
                _ => {
                    let child: Name = format!("{module}.{name}").into();
                    if !self.exists(&child) {
                        return None;
                    }
                    Binding::Module(child)
                }
            };
        }
        None
    }

    fn exists(&mut self, dotted: &Name) -> bool {
        if self.namespaces.contains_key(dotted) {
            return true;
        }
        if let Some(exists) = self.existing.get(dotted) {
            return *exists;
        }
        let exists = self.source(dotted).is_some();
        self.existing.insert(dotted.clone(), exists);
        exists
    }

    fn source(&self, dotted: &str) -> Option<Source> {
        let path = self.path(dotted)?;
        let package = path.join("__init__.py");
        if let Some(stamp) = Stamp::of(&package) {
            return Some(Source::File {
                path: package,
                stamp,
                is_package: true,
            });
        }
        let mut file = path.clone().into_os_string();
        file.push(".py");
        let file = PathBuf::from(file);
        if let Some(stamp) = Stamp::of(&file) {
            return Some(Source::File {
                path: file,
                stamp,
                is_package: false,
            });
        }
        path.is_dir().then_some(Source::Folder)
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
        let is_odoo = dotted == "odoo" || dotted.starts_with("odoo.");
        is_odoo.then(|| self.layout.odoo.join(relative(dotted)))
    }

    /// Runs a module of addons after the packages that hold it.
    fn import_addon(&mut self, dotted: &str) {
        let Some(rest) = dotted.strip_prefix("odoo.addons.") else {
            return;
        };
        let mut parent: Name = "odoo.addons".into();
        for part in rest.split('.') {
            let current: Name = format!("{parent}.{part}").into();
            let is_new = !self.namespaces.contains_key(&current);
            if !self.run(&current) {
                return;
            }
            if is_new && let Some(names) = self.namespaces.get_mut(&parent) {
                names
                    .entry(part.into())
                    .or_insert_with(|| Binding::Module(current.clone()));
            }
            parent = current;
        }
    }

    /// Runs one file once; `false` when it does not exist.
    fn run(&mut self, dotted: &Name) -> bool {
        if self.namespaces.contains_key(dotted) {
            return true;
        }
        let Some(source) = self.source(dotted) else {
            return false;
        };
        self.namespaces.insert(dotted.clone(), FxHashMap::default());
        let Source::File {
            path,
            stamp,
            is_package,
        } = source
        else {
            return true;
        };
        let facts = read_facts(self.cache, &path, stamp);
        let module = dotted
            .strip_prefix("odoo.addons.")
            .and_then(|rest| rest.split('.').next());
        let file = FileContext {
            dotted: dotted.clone(),
            path: path.into(),
            module: module.map(Name::from),
            is_package,
        };
        if let Some(breakage) = &facts.breakage {
            self.report(&file, breakage);
        }
        for statement in &facts.statements {
            self.statement(&file, statement);
        }
        true
    }

    fn report(&mut self, file: &FileContext, breakage: &Breakage) {
        let mut breakage = breakage.clone();
        if let (true, Some(mentioned)) = (file.is_package, &mut breakage.mentioned) {
            let package = file.path.parent().unwrap_or(&file.path);
            mentioned.extend(mentioned_in_folder(package));
        }
        self.loaded.broken.push(BrokenFile {
            module: file.module.clone(),
            path: Arc::clone(&file.path),
            breakage,
        });
    }

    fn statement(&mut self, file: &FileContext, statement: &Statement) {
        match statement {
            Statement::Import { path, alias } => {
                self.import_addon(path);
                let (name, target) = if let Some(alias) = alias {
                    (alias.clone(), path.clone())
                } else {
                    let first = Name::from(path.split('.').next().unwrap_or(path));
                    (first.clone(), first)
                };
                self.bind(file, name, Binding::Module(target));
            }
            Statement::ImportFrom { level, path, names } => {
                let Some(source) = import_source(file, *level, path.as_deref()) else {
                    return;
                };
                for (name, alias) in names {
                    self.import_name(file, &source, name, alias.as_ref());
                }
            }
            Statement::Class(facts) => {
                let class = self.build_class(file, facts);
                self.loaded
                    .classes
                    .insert(class.qualified_name.clone(), class.clone());
                self.bind(file, facts.name.clone(), Binding::Class(class));
            }
            Statement::Alias { name, target } => {
                let binding = self.lookup(&file.dotted, target).unwrap_or(Binding::Other);
                self.bind(file, name.clone(), binding);
            }
            Statement::Rebind(name) => self.bind(file, name.clone(), Binding::Other),
            Statement::SetAttribute { owner, name, value } => {
                if !name.starts_with("_check") {
                    self.note_patch(file, owner);
                }
                if let Some(value) = value {
                    self.extend_core_module(file, owner, name, value);
                }
            }
        }
    }

    fn bind(&mut self, file: &FileContext, name: Name, binding: Binding) {
        self.namespaces
            .entry(file.dotted.clone())
            .or_default()
            .insert(name, binding);
    }

    fn import_name(
        &mut self,
        file: &FileContext,
        source: &Name,
        name: &Name,
        alias: Option<&Name>,
    ) {
        let is_addon = is_addon(source);
        if is_addon {
            self.import_addon(source);
        }
        if &**name == "*" {
            self.run(source);
            let names = self.namespaces.get(source).cloned().unwrap_or_default();
            for (name, binding) in names {
                if !name.starts_with('_') {
                    self.bind(file, name, binding);
                }
            }
            return;
        }
        let member = Binding::Member {
            module: source.clone(),
            name: name.clone(),
        };
        let binding = if is_addon {
            self.addon_member(source, name)
        } else {
            member
        };
        self.bind(file, alias.unwrap_or(name).clone(), binding);
    }

    /// What `from source import name` gives at this moment. A submodule is run if needed.
    fn addon_member(&mut self, source: &Name, name: &Name) -> Binding {
        let known = self
            .namespaces
            .get(source)
            .and_then(|names| names.get(name))
            .cloned();
        known.unwrap_or_else(|| {
            let child = format!("{source}.{name}");
            self.import_addon(&child);
            if self.namespaces.contains_key(&*child) {
                Binding::Module(child.into())
            } else {
                Binding::Other
            }
        })
    }

    /// `fields.Serialized = Serialized` gives a module of Odoo a new class.
    fn extend_core_module(&mut self, file: &FileContext, owner: &str, name: &Name, value: &str) {
        let Some(class) = self.class_named(&file.dotted, value) else {
            return;
        };
        let Some(Binding::Module(module)) = self.lookup(&file.dotted, owner) else {
            return;
        };
        if !is_addon(&module) && self.run(&module) {
            self.namespaces
                .entry(module)
                .or_default()
                .insert(name.clone(), Binding::Class(class));
        }
    }

    /// Notes assignments to the functions and classes of Odoo from which models are built.
    /// Functions named `_check…` only raise errors, so they do not count.
    fn note_patch(&mut self, file: &FileContext, owner: &str) {
        let Some(module) = &file.module else { return };
        let changes_models = match self.lookup(&file.dotted, owner) {
            Some(Binding::Module(path)) => &*path == "odoo.orm.model_classes",
            Some(Binding::Class(class)) => {
                class.module.is_none() && class.is_or_inherits(self.layout.version.base_model())
            }
            _ => false,
        };
        if changes_models {
            self.loaded
                .patches
                .insert(module.clone(), Arc::clone(&file.path));
        }
    }
}

fn is_addon(dotted: &str) -> bool {
    dotted == "odoo.addons" || dotted.starts_with("odoo.addons.")
}

/// The module from which `from … import` takes names.
fn import_source(file: &FileContext, level: u32, path: Option<&str>) -> Option<Name> {
    if level == 0 {
        return path.map(Into::into);
    }
    let mut package = &*file.dotted;
    let steps = if file.is_package { level - 1 } else { level };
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
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    for path in entries.map(|entry| entry.path()) {
        if path.is_dir() {
            if !path.ends_with("tests") {
                found.extend(mentioned_in_folder(&path));
            }
        } else if path.extension().is_some_and(|extension| extension == "py") {
            let bytes = fs::read(&path).unwrap_or_default();
            found.extend(mentioned_models(&String::from_utf8_lossy(&bytes)));
        }
    }
    found
}
