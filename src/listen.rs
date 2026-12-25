//! Where the server listens: one address from the command line, or the tailnet's addresses, which
//! come and go with tailscaled. Never anything else: with no address, nothing listens.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::cli::Listen;
use crate::log;
use crate::server::connections::{self, Gate};
use crate::server::{self, AllowedHosts, Source};
use crate::tailnet::Tailnet;

/// How soon an address that came or went is noticed.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The addresses to listen on, as they are now.
pub trait Addresses: Send {
    fn current(&mut self) -> io::Result<BTreeSet<IpAddr>>;
}

/// What is served, the same on every address.
pub struct Service<S> {
    pub source: Arc<S>,
    pub hostname: Option<String>,
    /// Who holds a connection now, on whichever address.
    pub gate: Arc<Gate>,
}

impl<S: Source> Service<S> {
    async fn serve_on(&self, listener: TcpListener) -> io::Result<()> {
        let address = listener.local_addr()?;
        let hosts = AllowedHosts::new(address.ip(), self.hostname.as_deref());
        log::info("listening", &address);
        let router = server::router(self.source.clone(), hosts);
        connections::serve(listener, router, self.gate.clone()).await;
        Ok(())
    }
}

/// Where the server is going to be.
#[derive(Debug)]
pub enum Door {
    Open(TcpListener),
    /// Opened and closed as the tailnet's addresses come and go.
    Tailnet(u16),
}

impl Door {
    /// Takes a given address at once, so that a port in use stops the start.
    pub async fn at(listen: Listen, port: u16) -> io::Result<Door> {
        match listen {
            Listen::One(address) => Ok(Door::Open(bind(SocketAddr::new(address, port)).await?)),
            Listen::Tailnet => Ok(Door::Tailnet(port)),
        }
    }

    pub async fn answer<S: Source>(self, service: Service<S>) -> io::Result<()> {
        match self {
            Door::Open(listener) => service.serve_on(listener).await,
            Door::Tailnet(port) => follow(&mut Tailnet, port, Arc::new(service), LOOK_EVERY).await,
        }
    }
}

async fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    let listener = TcpListener::bind(address).await;
    listener.map_err(|e| io::Error::new(e.kind(), format!("listen on {address}: {e}")))
}

/// The server of one address, closed when dropped.
struct Open(JoinHandle<()>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Serves on each address for as long as the machine has it. Returns only when the port cannot
/// be had, which waiting would not mend.
async fn follow<S: Source>(
    addresses: &mut dyn Addresses,
    port: u16,
    service: Arc<Service<S>>,
    every: Duration,
) -> io::Result<()> {
    let mut open: BTreeMap<IpAddr, Open> = BTreeMap::new();
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut had_one = true;
    loop {
        ticks.tick().await;
        let Some(wanted) = read(addresses) else {
            continue;
        };
        close_gone(&mut open, &wanted);
        say_waiting(&wanted, &mut had_one);
        open_new(&mut open, &wanted, port, &service).await?;
    }
}

/// `None` when they cannot be read: what is open stays open until they can.
fn read(addresses: &mut dyn Addresses) -> Option<BTreeSet<IpAddr>> {
    let read = addresses.current();
    read.inspect_err(|e| log::error("addresses_unread", e)).ok()
}

/// Logged when the last address is gone, not at every look.
fn say_waiting(wanted: &BTreeSet<IpAddr>, had_one: &mut bool) {
    if wanted.is_empty() && *had_one {
        log::info("waiting_for_tailnet", &"no tailnet address yet");
    }
    *had_one = !wanted.is_empty();
}

fn close_gone(open: &mut BTreeMap<IpAddr, Open>, wanted: &BTreeSet<IpAddr>) {
    open.retain(|address, _| {
        let kept = wanted.contains(address);
        if !kept {
            log::info("stopped_listening", address);
        }
        kept
    });
}

async fn open_new<S: Source>(
    open: &mut BTreeMap<IpAddr, Open>,
    wanted: &BTreeSet<IpAddr>,
    port: u16,
    service: &Arc<Service<S>>,
) -> io::Result<()> {
    for &address in wanted {
        if open.contains_key(&address) {
            continue;
        }
        match bind(SocketAddr::new(address, port)).await {
            Ok(listener) => {
                open.insert(address, spawn(listener, service.clone()));
            }
            // It left again since it was read: the next look knows.
            Err(error) if error.kind() == ErrorKind::AddrNotAvailable => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn spawn<S: Source>(listener: TcpListener, service: Arc<Service<S>>) -> Open {
    Open(tokio::spawn(async move {
        if let Err(error) = service.serve_on(listener).await {
            log::error("serve_failed", &error);
        }
    }))
}

#[cfg(test)]
mod tests;
