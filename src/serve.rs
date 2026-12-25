//! `edgegauge serve`: starts the sampling and serves until told to stop.

use std::error::Error;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};
use tokio::signal::unix::{SignalKind, signal};

use crate::agent::{self, Agent};
use crate::cli::ServeOptions;
use crate::config::Config;
use crate::demo::Demo;
use crate::listen::{Door, Service};
use crate::server::Source;
use crate::server::connections::{self, Gate};

/// Longer than the agent runs.
const KEEP_THREAD: Duration = Duration::from_secs(365 * 24 * 3600);

/// The runtime [`serve`] runs on: its own thread, and one for file work, made at once and kept.
/// With the service's `TasksMax` used up by plugins, a thread that could not be made again would
/// end the agent.
pub fn runtime() -> io::Result<Runtime> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .thread_keep_alive(KEEP_THREAD)
        .build()?;
    runtime
        .block_on(runtime.spawn_blocking(|| ()))
        .map_err(io::Error::other)?;
    Ok(runtime)
}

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

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    /// Holds its thread a moment, so that a second job cannot reuse it by luck.
    fn thread_of_a_job() -> thread::ThreadId {
        thread::sleep(Duration::from_millis(50));
        thread::current().id()
    }

    #[test]
    fn does_all_file_work_on_one_thread() {
        let (first, second) = runtime().unwrap().block_on(async {
            tokio::join!(
                tokio::task::spawn_blocking(thread_of_a_job),
                tokio::task::spawn_blocking(thread_of_a_job)
            )
        });
        assert_eq!(first.unwrap(), second.unwrap());
    }
}
