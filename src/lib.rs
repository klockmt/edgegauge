//! Read-only monitoring agent for edge servers.

pub mod api;
pub mod collect;
pub mod config;
pub mod history;
pub mod plugin_format;
pub mod plugins;
pub mod query;
pub mod series;
pub mod state;
#[cfg(test)]
mod testing;
