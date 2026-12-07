//! A value shared between the handle a test keeps and the copy an access
//! owns (a transport or a store is moved into the access).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Shared, mutable, `Send + Sync`. Cloning shares.
#[derive(Debug, Default)]
pub(crate) struct Shared<T>(Arc<Mutex<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Shared<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(value)))
    }

    /// The value, for the duration of the guard. A test that panicked while
    /// holding the lock must not turn every later call into a second panic:
    /// the value is used as it was left.
    pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
