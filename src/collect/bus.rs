//! What the collector asks systemd over the system bus.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// An answer that is `None` when the bus or systemd could not give it.
pub type Reply<'a, T> = Pin<Box<dyn Future<Output = Option<T>> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitState {
    pub name: String,
    /// The `ActiveState`: `active`, `activating`, `inactive`, `failed`...
    pub active: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restarts {
    /// The times systemd restarted the service by itself; a start by hand clears it.
    pub count: u32,
    /// Since it last became active.
    pub up_for: Option<Duration>,
}

pub trait SystemBus: fmt::Debug + Send + Sync {
    /// The units that are `failed` or `activating`.
    fn unsettled(&mut self) -> Reply<'_, Vec<UnitState>>;
    /// The units of these names, whatever their state.
    fn states(&mut self, names: Vec<String>) -> Reply<'_, Vec<UnitState>>;
    fn restarts(&mut self, name: String) -> Reply<'_, Restarts>;
    fn clock_synchronised(&mut self) -> Reply<'_, bool>;
}
