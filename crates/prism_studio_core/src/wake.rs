//! A way for a background thread to tell the UI that there is something to read.
//!
//! The Studio draws no frame while nothing changes (proposal §4.6), so a result that arrives on a
//! channel (a file change, a line of Cargo's output) has to wake the event loop. The core does not
//! know the UI: it calls the [`Waker`] it was given after it sends.

use std::fmt;
use std::sync::Arc;

/// Calls a function from any thread. Cloning shares the function.
#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);

impl Waker {
    /// A waker that calls `f`.
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Wakes whoever listens.
    pub fn wake(&self) {
        (self.0)();
    }
}

impl fmt::Debug for Waker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Waker")
    }
}
