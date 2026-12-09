//! What a run can reach outside the workflow.
//!
//! A node that has effects acts on something: a file, a device, a
//! database. The host that starts a run decides what those things are and
//! hands them over as [`Resources`]; a node asks for the one it needs by
//! type. A workflow therefore cannot name a resource the host did not
//! provide, and a test can provide a stand-in.

use std::any::{Any, TypeId, type_name};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// The resources of one run, at most one per type.
///
/// Cloning is cheap: the resources themselves are shared.
#[derive(Clone, Default)]
pub struct Resources {
    by_type: BTreeMap<TypeId, (&'static str, Arc<dyn Any + Send + Sync>)>,
}

impl Resources {
    pub fn new() -> Self {
        Self::default()
    }

    /// Provides `resource` to the nodes of a run, replacing one of the same
    /// type.
    pub fn insert<T: Any + Send + Sync>(&mut self, resource: Arc<T>) {
        self.by_type
            .insert(TypeId::of::<T>(), (type_name::<T>(), resource));
    }

    /// Like [`Resources::insert`], for building in one expression.
    pub fn with<T: Any + Send + Sync>(mut self, resource: Arc<T>) -> Self {
        self.insert(resource);
        self
    }

    /// The resource of type `T`, if the host provided one.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        let (_, resource) = self.by_type.get(&TypeId::of::<T>())?;
        Arc::clone(resource).downcast::<T>().ok()
    }

    pub fn is_empty(&self) -> bool {
        self.by_type.is_empty()
    }
}

impl fmt::Debug for Resources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set()
            .entries(self.by_type.values().map(|(name, _)| name))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn a_resource_is_found_by_its_type_and_shared() {
        let counter = Arc::new(AtomicU32::new(0));
        let resources = Resources::new().with(Arc::clone(&counter));
        assert!(resources.get::<String>().is_none());
        resources
            .clone()
            .get::<AtomicU32>()
            .unwrap()
            .fetch_add(1, Ordering::SeqCst);
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert!(format!("{resources:?}").contains("tomic"));
        assert!(Resources::new().is_empty());
    }
}
