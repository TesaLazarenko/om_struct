// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! Classes after their imports are resolved. They do not depend on a view.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use super::extent::Extent;
use crate::file_cache::Stamp;
use crate::member_table::MemberTable;
use crate::model_name::ModelName;
use crate::text::{Location, Name, Place};
use crate::value::{Attributes, Value};

/// A shared class; equal only to itself.
#[derive(Clone)]
pub(crate) struct ClassHandle(Arc<Class>);

/// One `class` statement with resolved bases and members.
pub(crate) struct Class {
    pub(crate) name: Name,
    pub(crate) qualified_name: Name,
    /// The addons module; `None` for classes of Odoo itself.
    pub(crate) module: Option<Name>,
    pub(crate) path: Arc<Path>,
    /// The state of the file when it was read.
    pub(crate) stamp: Stamp,
    pub(crate) place: Place,
    /// The Python classes it inherits from in the order of attribute lookup, without itself.
    pub(crate) ancestry: Vec<ClassHandle>,
    /// Its own bases that were not found.
    pub(crate) unresolved: Vec<Name>,
    /// Whether a base that was not found may be a model.
    pub(crate) may_be_model: bool,
    pub(crate) has_conflict: bool,
    pub(crate) has_runtime_members: bool,
    pub(crate) attributes: Attributes,
    pub(crate) model: ModelName,
    /// `_inherit`; `None` when it is computed.
    pub(crate) inherit: Option<Vec<Name>>,
    /// `_inherits` as pairs of a model and a field; `None` when it is computed.
    pub(crate) inherits: Option<Vec<(Name, Name)>>,
    pub(crate) members: Arc<MemberTable>,
    /// The part of fingerprints that comes from this class, found when first asked for.
    pub(crate) digest: OnceLock<u64>,
    /// The classes of the fields of its members, each one once.
    pub(crate) field_classes: OnceLock<Box<[ClassHandle]>>,
    /// The part of fingerprints that the class gives when it is a class of fields.
    pub(crate) field_digest: OnceLock<u64>,
}

impl Class {
    /// Whether the class extends its model rather than declares it, as far as `_inherit` tells;
    /// `None` when that is computed.
    pub(crate) fn extends_itself(&self) -> Option<bool> {
        let ModelName::Literal(name) = &self.model else {
            return None;
        };
        Some(self.inherit.as_ref()?.contains(name))
    }

    /// The value of an attribute as `getattr` on the class would find it.
    pub(crate) fn attribute(&self, name: &str) -> Option<&Value> {
        let own = self.attributes.get(name);
        own.or_else(|| {
            self.ancestry
                .iter()
                .find_map(|class| class.attributes.get(name))
        })
    }

    pub(crate) fn is_or_inherits(&self, qualified_name: &str) -> bool {
        &*self.qualified_name == qualified_name
            || self
                .ancestry
                .iter()
                .any(|class| &*class.qualified_name == qualified_name)
    }

    pub(crate) fn location(&self) -> Location<'_> {
        Location::new(&self.path, self.place)
    }

    /// The lines of the class or of its member at `place`.
    pub(crate) fn extent(&self, place: Place) -> Extent {
        Extent::new(Arc::clone(&self.path), self.stamp, place)
    }
}

impl ClassHandle {
    /// The class will not change any more, so it keeps no spare room.
    pub(crate) fn new(mut class: Class) -> Self {
        if let Some(own) = Arc::get_mut(&mut class.members) {
            own.shrink_to_fit();
        }
        Self(Arc::new(class))
    }
}

impl Deref for ClassHandle {
    type Target = Class;

    fn deref(&self) -> &Class {
        &self.0
    }
}

impl PartialEq for ClassHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ClassHandle {}

impl Hash for ClassHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

impl fmt::Debug for ClassHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.qualified_name)
    }
}
