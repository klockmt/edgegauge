//! Read-only monitoring agent for edge servers.

pub mod agent;
pub mod api;
pub mod cli;
pub mod collect;
pub mod config;
pub mod demo;
pub mod history;
pub mod hub;
pub mod listen;
pub mod log;
pub mod plugin_format;
pub mod plugins;
pub mod query;
pub mod schema;
pub mod series;
pub mod serve;
pub mod server;
pub mod state;
pub mod sums;
pub mod tailnet;
#[cfg(test)]
mod testing;
