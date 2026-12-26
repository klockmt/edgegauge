//! Who may hold a connection, and for how long: one device of the tailnet must not be able to use
//! up the agent's descriptors or memory, or keep the owner's page out.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use crate::log;

/// What the agent holds its connections to.
pub const LIMITS: Limits = Limits {
    total: 24,
    // A browser opens 6, and a device has two addresses: even both full leave room for another.
    per_client: 8,
    header: Duration::from_secs(10),
    // With the grace, a phone behind a slow relay gets a minute or more for any answer.
    life: Duration::from_secs(60),
    grace: Duration::from_secs(60),
};

/// Request heads of the page are far smaller; this also bounds what is read ahead.
const READ_BUFFER: usize = 16 * 1024;
/// Between two lines about refused connections, or whoever opens them would fill the log.
const TELL_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Open at once, over every address.
    pub total: usize,
    /// Of those, from one client address.
    pub per_client: usize,
    /// For a request's head to arrive, counted from when it is waited for, so that an idle
    /// connection ends too.
    pub header: Duration,
    /// Past this age a connection finishes the answer it is on and closes.
    pub life: Duration,
    /// How long it has for that. A client that does not read is cut here.
    pub grace: Duration,
}

/// How the clients of a listener are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clients {
    ByAddress,
    /// All together have the share of one.
    One,
}

impl Clients {
    fn counted_as(self, peer: IpAddr) -> IpAddr {
        match self {
            Clients::ByAddress => peer,
            Clients::One => Ipv4Addr::LOCALHOST.into(),
        }
    }
}

/// The connections open now, on every address together.
#[derive(Debug)]
pub struct Gate {
    limits: Limits,
    open: Mutex<Open>,
}

#[derive(Debug, Default)]
struct Open {
    by_client: HashMap<IpAddr, usize>,
    told: Option<Instant>,
}

/// A place among the open connections, given back when dropped.
#[derive(Debug)]
pub struct Pass {
    gate: Arc<Gate>,
    client: IpAddr,
}

impl Gate {
    pub fn new(limits: Limits) -> Arc<Gate> {
        let open = Mutex::default();
        Arc::new(Gate { limits, open })
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        // Counts stay right after every step, so a panic elsewhere does not spoil them.
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` when the client, or everyone together, has no place left.
    pub fn enter(self: &Arc<Gate>, client: IpAddr) -> Option<Pass> {
        let mut open = self.open();
        let total: usize = open.by_client.values().sum();
        let own = open.by_client.get(&client).copied().unwrap_or(0);
        if total >= self.limits.total || own >= self.limits.per_client {
            open.refused(client);
            return None;
        }
        open.by_client.insert(client, own + 1);
        Some(Pass {
            gate: self.clone(),
            client,
        })
    }
}

impl Open {
    fn refused(&mut self, client: IpAddr) {
        if self.told.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
            log::info("connections_refused", &client);
            self.told = Some(Instant::now());
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let mut open = self.gate.open();
        if let Some(count) = open.by_client.get_mut(&self.client) {
            *count -= 1;
            if *count == 0 {
                open.by_client.remove(&self.client);
            }
        }
    }
}

/// Accepts for as long as it is polled. A connection over the limits is closed at once rather
/// than left waiting, where it would stand in front of the owner's.
pub async fn serve(listener: TcpListener, router: Router, gate: Arc<Gate>, clients: Clients) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                if let Some(pass) = gate.enter(clients.counted_as(peer.ip())) {
                    tokio::spawn(answer(stream, router.clone(), pass));
                }
            }
            Err(error) => {
                log::error("accept_failed", &error);
                sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// Serves one connection within the limits. What goes wrong on it is the client's business, and
/// is not logged.
async fn answer(stream: TcpStream, router: Router, pass: Pass) {
    let limits = pass.gate.limits;
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(limits.header)
        .max_buf_size(READ_BUFFER);
    let service = TowerToHyperService::new(router);
    let mut connection = pin!(http.serve_connection(TokioIo::new(stream), service));
    if timeout(limits.life, connection.as_mut()).await.is_err() {
        connection.as_mut().graceful_shutdown();
        let _ = timeout(limits.grace, connection).await;
    }
}

#[cfg(test)]
mod tests;
