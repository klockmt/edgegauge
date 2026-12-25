//! Read-only monitoring agent for edge servers.

pub mod api;
pub mod config;
pub mod plugin_format;
pub mod query;
pub mod series;
#[cfg(test)]
mod testing;
