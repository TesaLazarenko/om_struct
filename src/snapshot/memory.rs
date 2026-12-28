// Copyright 2026 Taras Shabaranskyi
// SPDX-License-Identifier: Apache-2.0

//! What a project keeps from one snapshot to the next.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::SnapshotData;
use super::loader::{Loaded, Loader};
use super::prefetch::with_prefetch;
use super::read_facts::read_facts;
use super::redo::load_again;
use super::source::{Source, Sources, changed};
use crate::file_cache::FileCache;
use crate::project::Layout;
use crate::syntax::{FileFacts, Shared};
use crate::threads;

#[derive(Debug, Default)]
pub(crate) struct Memory {
    files: FileCache<FileFacts>,
    last: Mutex<Option<Last>>,
}

/// The result of the last loading, from which the next one starts.
#[derive(Debug)]
struct Last {
    layout: Arc<Layout>,
    loaded: Arc<Loaded>,
}

impl Memory {
    pub(super) fn snapshot(&self, layout: &Arc<Layout>) -> SnapshotData {
        let loaded = match self.last_of(layout) {
            Some(last) => self.reload(layout, &last),
            None => self.load(layout),
        };
        *self.last() = Some(Last {
            layout: Arc::clone(layout),
            loaded: Arc::clone(&loaded),
        });
        SnapshotData {
            layout: Arc::clone(layout),
            loaded,
        }
    }

    /// The last result, if it came from the same modules; another one is let go.
    fn last_of(&self, layout: &Arc<Layout>) -> Option<Arc<Loaded>> {
        let mut last = self.last();
        drop(last.take_if(|last| !Arc::ptr_eq(&last.layout, layout)));
        last.as_ref().map(|last| Arc::clone(&last.loaded))
    }

    fn load(&self, layout: &Layout) -> Arc<Loaded> {
        let load = || Loader::new(layout, &self.files, Sources::default()).load_all();
        Arc::new(if self.files.is_empty() {
            with_prefetch(layout, &self.files, load)
        } else {
            load()
        })
    }

    /// The same as [`Self::load`] but without the work that the last result spares.
    fn reload(&self, layout: &Layout, last: &Arc<Loaded>) -> Arc<Loaded> {
        let changed = changed(&last.sources);
        if changed.is_empty() && !last.has_other_sources {
            return Arc::clone(last);
        }
        threads::map(&changed, |(_, source)| {
            if let Source::Package(path, stamp) | Source::File(path, stamp) = source {
                // The loader meets the same error and reports it.
                let _ = read_facts(&self.files, path, *stamp, &Shared::default());
            }
        });
        if !last.has_other_sources
            && let Some(loaded) = load_again(layout, &self.files, last, &changed)
        {
            return Arc::new(loaded);
        }
        let mut known = last.sources.clone();
        known.extend(changed);
        Arc::new(Loader::new(layout, &self.files, known).load_all())
    }

    fn last(&self) -> MutexGuard<'_, Option<Last>> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
