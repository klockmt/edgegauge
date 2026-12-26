//! Where the server listens: one address from the command line, or the tailnet's addresses, which
//! come and go with tailscaled. Never anything else: with no address, nothing listens.
//!
//! Linux answers for an address on every interface, so a neighbour on the LAN could reach the
//! tailnet's by routing to it through this machine. Each tailnet listener is therefore bound to an
//! interface too: Tailscale's, and the loopback, where this machine's own connections arrive.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::{TcpListener, TcpSocket};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::cli::Listen;
use crate::log;
use crate::server::connections::{self, Clients, Gate};
use crate::server::{self, AllowedHosts, Source};
use crate::tailnet::Tailnet;

/// The send buffer of each connection. Left alone the kernel grows it to some 2.5 MB, and what a
/// client does not read sits there, counted in the service's memory: 24 such connections took 60 MB.
/// This still sends 300 kB/s to a client 200 ms away.
const SEND_BUFFER: u32 = 64 * 1024;
/// Connections waiting to be accepted.
const BACKLOG: u32 = 128;
/// How soon an address that came or went is noticed.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The addresses to listen on, as they are now.
pub trait Addresses: Send {
    fn current(&mut self) -> io::Result<BTreeSet<IpAddr>>;
}

/// Where connections to a tailnet address are taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Side {
    interface: &'static str,
    /// Whether all that comes is this machine's: then it is one client, whatever address it shows.
    /// Any user may connect from each address of `127/8`, and would have a share for each.
    this_machine: bool,
}

const SIDES: [Side; 2] = [
    Side {
        interface: crate::tailnet::INTERFACE,
        this_machine: false,
    },
    Side {
        interface: "lo",
        this_machine: true,
    },
];

/// What is served, the same on every address.
pub struct Service<S> {
    pub source: Arc<S>,
    /// Who holds a connection now, on whichever address.
    pub gate: Arc<Gate>,
}

impl<S: Source> Service<S> {
    async fn serve_on(&self, listener: TcpListener, clients: Clients) -> io::Result<()> {
        let address = listener.local_addr()?;
        let hosts = AllowedHosts::new(address.ip());
        // Once for an address of two listeners.
        if clients == Clients::ByAddress {
            log::info("listening", &address);
        }
        let router = server::router(self.source.clone(), hosts);
        connections::serve(listener, router, self.gate.clone(), clients).await;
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
            Listen::One(address) => Ok(Door::Open(bind(SocketAddr::new(address, port), None)?)),
            Listen::Tailnet => Ok(Door::Tailnet(port)),
        }
    }

    pub async fn answer<S: Source>(self, service: Service<S>) -> io::Result<()> {
        match self {
            Door::Open(listener) => service.serve_on(listener, Clients::ByAddress).await,
            Door::Tailnet(port) => {
                follow(&mut Tailnet, &SIDES, port, Arc::new(service), LOOK_EVERY).await;
                Ok(())
            }
        }
    }
}

fn bind(address: SocketAddr, interface: Option<&str>) -> io::Result<TcpListener> {
    let listener = listener(address, interface);
    listener.map_err(|e| io::Error::new(e.kind(), format!("listen on {address}: {e}")))
}

/// Accepted connections take the buffer's size after their listener.
fn listener(address: SocketAddr, interface: Option<&str>) -> io::Result<TcpListener> {
    let socket = match address {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    // So that a restart can take the port while its old connections are still closing.
    socket.set_reuseaddr(true)?;
    socket.set_send_buffer_size(SEND_BUFFER)?;
    socket.bind_device(interface.map(str::as_bytes))?;
    socket.bind(address)?;
    socket.listen(BACKLOG)
}

/// The servers of one address on one side, closed when dropped.
struct Open(JoinHandle<()>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What is listened on, and what could not be.
#[derive(Default)]
struct Following {
    open: BTreeMap<(IpAddr, Side), Open>,
    /// Addresses whose port another program holds.
    taken: BTreeSet<IpAddr>,
    /// Whether it was said that there is no address, until there is one again.
    waiting: bool,
}

/// Serves on each address for as long as the machine has it. It never ends: what cannot be had
/// now is tried again at the next look, and the sampling goes on meanwhile.
async fn follow<S: Source>(
    addresses: &mut dyn Addresses,
    sides: &[Side],
    port: u16,
    service: Arc<Service<S>>,
    every: Duration,
) {
    let mut following = Following::default();
    let mut ticks = tokio::time::interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        if let Some(wanted) = read(addresses) {
            following.close_gone(&wanted);
            following.say_waiting(&wanted);
            for side in sides {
                following.open_new(&wanted, *side, port, &service);
            }
        }
    }
}

/// `None` when they cannot be read: what is open stays open until they can.
fn read(addresses: &mut dyn Addresses) -> Option<BTreeSet<IpAddr>> {
    let read = addresses.current();
    read.inspect_err(|e| log::error("addresses_unread", e)).ok()
}

impl Following {
    /// Logged when the last address is gone, not at every look.
    fn say_waiting(&mut self, wanted: &BTreeSet<IpAddr>) {
        if wanted.is_empty() && !self.waiting {
            log::info("waiting_for_tailnet", &"no tailnet address yet");
        }
        self.waiting = wanted.is_empty();
    }

    fn close_gone(&mut self, wanted: &BTreeSet<IpAddr>) {
        self.taken.retain(|address| wanted.contains(address));
        self.open.retain(|(address, side), _| {
            let kept = wanted.contains(address);
            if !kept && !side.this_machine {
                log::info("stopped_listening", address);
            }
            kept
        });
    }

    fn open_new<S: Source>(
        &mut self,
        wanted: &BTreeSet<IpAddr>,
        side: Side,
        port: u16,
        service: &Arc<Service<S>>,
    ) {
        for &address in wanted {
            if self.open.contains_key(&(address, side)) {
                continue;
            }
            match bind(SocketAddr::new(address, port), Some(side.interface)) {
                Ok(listener) => {
                    self.taken.remove(&address);
                    let server = spawn(listener, side, service.clone());
                    self.open.insert((address, side), server);
                }
                Err(error) => self.not_had(address, &error),
            }
        }
    }

    /// Said once, though tried at every look.
    fn not_had(&mut self, address: IpAddr, error: &io::Error) {
        // Gone again since it was read: the next look knows.
        if error.kind() != ErrorKind::AddrNotAvailable && self.taken.insert(address) {
            log::error("listen_failed", error);
        }
    }
}

fn spawn<S: Source>(listener: TcpListener, side: Side, service: Arc<Service<S>>) -> Open {
    let clients = match side.this_machine {
        true => Clients::One,
        false => Clients::ByAddress,
    };
    Open(tokio::spawn(async move {
        if let Err(error) = service.serve_on(listener, clients).await {
            log::error("serve_failed", &error);
        }
    }))
}

#[cfg(test)]
mod tests;
