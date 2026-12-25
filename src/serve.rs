//! `edgegauge serve`: starts the sampling and serves until told to stop.

use std::error::Error;
use std::io;
use std::path::Path;
use std::sync::Arc;

use tokio::signal::unix::{SignalKind, signal};

use crate::agent::{self, Agent};
use crate::cli::ServeOptions;
use crate::config::Config;
use crate::demo::Demo;
use crate::listen::{Door, Service};
use crate::server::Source;
use crate::server::connections::{self, Gate};

/// Runs until `SIGTERM` or `SIGINT`.
pub async fn serve(options: &ServeOptions) -> Result<(), Box<dyn Error>> {
    let config = match &options.config {
        Some(path) => Config::load(path)?,
        None => Config::default(),
    };
    let door = Door::at(options.listen, config.port).await?;
    match &options.demo {
        Some(demo) => {
            let source = Demo::load(&demo.dir, &demo.state)?;
            answer(door, Arc::new(source)).await?;
        }
        None => run_agent(door, config).await?,
    }
    Ok(())
}

/// Samples from the start, whether or not there is an address to answer on yet.
async fn run_agent(door: Door, config: Config) -> io::Result<()> {
    let (agent, sampler) = Agent::new(config, Path::new("/"));
    tokio::spawn(agent::sample_forever(agent.clone(), sampler));
    let served = answer(door, agent.clone()).await;
    agent.flush().await;
    served
}

/// Open connections are dropped on a signal: nothing here is lost with them, and waiting for a
/// slow client would delay the history's last write.
async fn answer<S: Source>(door: Door, source: Arc<S>) -> io::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
    let gate = Gate::new(connections::LIMITS);
    let service = Service {
        source,
        hostname,
        gate,
    };
    tokio::select! {
        served = door.answer(service) => served,
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
    }
}
