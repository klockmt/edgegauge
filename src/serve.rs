//! `edgegauge serve`: binds the address, starts the sampling and serves until told to stop.

use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::agent::{self, Agent};
use crate::cli::ServeOptions;
use crate::config::Config;
use crate::demo::Demo;
use crate::log;
use crate::server::{self, AllowedHosts, Source};

/// Runs until `SIGTERM` or `SIGINT`.
pub async fn serve(options: &ServeOptions) -> Result<(), Box<dyn Error>> {
    let config = match &options.config {
        Some(path) => Config::load(path)?,
        None => Config::default(),
    };
    let address = SocketAddr::new(options.address, config.port);
    let listener = TcpListener::bind(address).await;
    let listener = listener.map_err(|e| format!("listen on {address}: {e}"))?;
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
    let hosts = AllowedHosts::new(options.address, name.as_deref());
    match &options.demo {
        Some(demo) => {
            let source = Demo::load(&demo.dir, &demo.state)?;
            answer(listener, Arc::new(source), hosts).await?;
        }
        None => run_agent(listener, config, hosts).await?,
    }
    Ok(())
}

async fn run_agent(listener: TcpListener, config: Config, hosts: AllowedHosts) -> io::Result<()> {
    let (agent, sampler) = Agent::new(config, Path::new("/"));
    tokio::spawn(agent::sample_forever(agent.clone(), sampler));
    let served = answer(listener, agent.clone(), hosts).await;
    agent.flush().await;
    served
}

/// Open connections are dropped on a signal: nothing here is lost with them, and waiting for a
/// slow client would delay the history's last write.
async fn answer<S: Source>(
    listener: TcpListener,
    source: Arc<S>,
    hosts: AllowedHosts,
) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    log::info("listening", &listener.local_addr()?);
    let server = axum::serve(listener, server::router(source, hosts));
    tokio::select! {
        served = server => served,
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
    }
}
