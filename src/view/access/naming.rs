// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Which places in the files of a view name a group or cover a field, found once for the view.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::snapshot::{GroupUse, ModuleNames};
use crate::syntax::GroupName;
use crate::text::Name;
use crate::threads;
use crate::view::ViewData;

#[derive(Debug)]
pub(crate) struct NamingPlaces {
    /// The files of each module of the view.
    modules: Vec<Arc<ModuleNames>>,
    by_group: FxHashMap<Name, Vec<Place>>,
    /// By the last name in the paths of the fields that a part of a view covers.
    by_field: FxHashMap<Name, Vec<Place>>,
}

/// Positions of a module, of its file and of a name in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    module: usize,
    file: usize,
    name: usize,
}

impl NamingPlaces {
    fn read(view: &ViewData) -> Self {
        let data = view.snapshot.data();
        let modules = threads::map(&view.modules, |name| {
            let module = data.layout.modules.get(name);
            module.map_or_default(|module| data.names_of_groups(module))
        });
        let mut found = Self {
            modules: Vec::new(),
            by_group: FxHashMap::default(),
            by_field: FxHashMap::default(),
        };
        for (module, names) in modules.iter().enumerate() {
            for (file, naming) in names.files.iter().enumerate() {
                for (name, named) in naming.names.iter().enumerate() {
                    found.add(Place { module, file, name }, named);
                }
            }
        }
        found.modules = modules;
        found
    }

    fn add(&mut self, place: Place, named: &GroupName) {
        let places = self.by_group.entry(named.group.clone()).or_default();
        places.push(place);
        let paths = named.part.iter().flat_map(|part| &part.fields);
        for field in paths.filter_map(|path| path.last()) {
            let places = self.by_field.entry(field.clone()).or_default();
            if places.last() != Some(&place) {
                places.push(place);
            }
        }
    }

    fn uses(
        &self,
        view: &ViewData,
        places: Option<&Vec<Place>>,
        is_wanted: impl Fn(&GroupName) -> bool,
    ) -> Vec<GroupUse> {
        let places = places.into_iter().flatten();
        let uses = places.filter_map(|place| {
            let file = self.modules.get(place.module)?.files.get(place.file)?;
            let named = file.names.get(place.name)?;
            let module = view.modules.get(place.module)?;
            is_wanted(named).then(|| GroupUse::new(module, file, named))
        });
        uses.collect()
    }
}

impl ViewData {
    fn naming(&self) -> &NamingPlaces {
        self.naming.get_or_init(|| NamingPlaces::read(self))
    }

    /// The places in the files of all modules of the view that name the group.
    pub(super) fn uses_of_group(&self, xmlid: &str) -> Vec<GroupUse> {
        let naming = self.naming();
        naming.uses(self, naming.by_group.get(xmlid), |_| true)
    }

    /// The places in views that cover a field with this name and fit.
    pub(super) fn uses_around_field(
        &self,
        field: &str,
        is_wanted: impl Fn(&GroupName) -> bool,
    ) -> Vec<GroupUse> {
        let naming = self.naming();
        naming.uses(self, naming.by_field.get(field), is_wanted)
    }
}
