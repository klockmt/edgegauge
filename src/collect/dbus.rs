//! [`SystemBus`] over the real system bus, with one connection kept for every reading.
//!
//! No test reaches a bus: the tests cover what happens without one, and the rest is checked on a
//! machine with systemd.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};
use zbus_systemd::systemd1::{ManagerProxy, ServiceProxy, UnitProxy};
use zbus_systemd::timedate1::TimedatedProxy;
use zbus_systemd::zbus::proxy::CacheProperties;
use zbus_systemd::zbus::{self, Connection, connection};

use super::bus::{Reply, Restarts, SystemBus, UnitState};

/// A systemd that takes longer than this is stuck; the reading goes on without it.
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct DBus {
    socket: PathBuf,
    connection: Option<Connection>,
}

impl DBus {
    pub fn new(root: &Path) -> DBus {
        DBus {
            socket: root.join("run/dbus/system_bus_socket"),
            connection: None,
        }
    }

    async fn connection(&mut self) -> Option<Connection> {
        if self.connection.is_none() {
            let address = format!("unix:path={}", self.socket.display());
            let builder = connection::Builder::address(address.as_str()).method_timeout(TIMEOUT);
            let connected = tokio::time::timeout(TIMEOUT, builder.build()).await;
            self.connection = connected.ok()?.ok();
        }
        self.connection.clone()
    }

    /// A connection that broke or hung is dropped, to be opened again on the next reading.
    fn answer<T>(&mut self, reply: zbus::Result<T>) -> Option<T> {
        if matches!(reply, Err(zbus::Error::InputOutput(_))) {
            self.connection = None;
        }
        reply.ok()
    }
}

/// `ListUnits...` answers one tuple per unit: name first, `ActiveState` fourth.
macro_rules! unit_states {
    ($units:expr) => {
        $units.map(|units| {
            let state = |u: (String, _, _, String, _, _, _, _, _, _)| UnitState {
                name: u.0,
                active: u.3,
            };
            units.into_iter().map(state).collect::<Vec<_>>()
        })
    };
}

async fn manager(bus: &Connection) -> zbus::Result<ManagerProxy<'static>> {
    let proxy = ManagerProxy::builder(bus).cache_properties(CacheProperties::No);
    proxy.build().await
}

async fn unsettled(bus: &Connection) -> zbus::Result<Vec<UnitState>> {
    let states = vec!["failed".to_owned(), "activating".to_owned()];
    unit_states!(manager(bus).await?.list_units_filtered(states).await)
}

async fn states(bus: &Connection, names: Vec<String>) -> zbus::Result<Vec<UnitState>> {
    unit_states!(manager(bus).await?.list_units_by_names(names).await)
}

async fn restarts(bus: &Connection, name: String) -> zbus::Result<Restarts> {
    let path = manager(bus).await?.get_unit(name).await?;
    let service = ServiceProxy::builder(bus).path(path.clone());
    let service = service
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let unit = UnitProxy::builder(bus).path(path);
    let unit = unit.cache_properties(CacheProperties::No).build().await?;
    Ok(Restarts {
        count: service.n_restarts().await?,
        up_for: since_monotonic(unit.active_enter_timestamp_monotonic().await?),
    })
}

/// systemd stamps in microseconds of the monotonic clock, 0 for never.
fn since_monotonic(stamp_us: u64) -> Option<Duration> {
    let now = clock_gettime(ClockId::Monotonic);
    let now = Duration::new(now.tv_sec.try_into().ok()?, now.tv_nsec.try_into().ok()?);
    now.checked_sub(Duration::from_micros(stamp_us))
        .filter(|_| stamp_us > 0)
}

async fn synchronised(bus: &Connection) -> zbus::Result<bool> {
    let proxy = TimedatedProxy::builder(bus).cache_properties(CacheProperties::No);
    proxy.build().await?.ntp_synchronized().await
}

impl SystemBus for DBus {
    fn unsettled(&mut self) -> Reply<'_, Vec<UnitState>> {
        Box::pin(async move {
            let bus = self.connection().await?;
            let reply = unsettled(&bus).await;
            self.answer(reply)
        })
    }

    fn states(&mut self, names: Vec<String>) -> Reply<'_, Vec<UnitState>> {
        Box::pin(async move {
            let bus = self.connection().await?;
            let reply = states(&bus, names).await;
            self.answer(reply)
        })
    }

    fn restarts(&mut self, name: String) -> Reply<'_, Restarts> {
        Box::pin(async move {
            let bus = self.connection().await?;
            let reply = restarts(&bus, name).await;
            self.answer(reply)
        })
    }

    fn clock_synchronised(&mut self) -> Reply<'_, bool> {
        Box::pin(async move {
            let bus = self.connection().await?;
            let reply = synchronised(&bus).await;
            self.answer(reply)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    #[tokio::test]
    async fn answers_nothing_without_a_bus() {
        let tree = Tree::new();
        let mut bus = DBus::new(tree.root());
        assert_eq!(bus.unsettled().await, None);
        assert_eq!(bus.states(vec!["a.service".to_owned()]).await, None);
        assert_eq!(bus.restarts("a.service".to_owned()).await, None);
        assert_eq!(bus.clock_synchronised().await, None);
    }

    #[test]
    fn drops_a_broken_connection_and_keeps_the_answer_of_a_good_one() {
        let mut bus = DBus::new(Path::new("/nowhere"));
        assert_eq!(bus.answer(Ok(1)), Some(1));
        let broken = std::io::Error::other("closed");
        let reply: zbus::Result<u8> = Err(zbus::Error::from(broken));
        assert_eq!(bus.answer(reply), None);
    }

    #[test]
    fn counts_the_time_since_a_stamp_of_systemd() {
        assert_eq!(since_monotonic(0), None);
        assert_eq!(since_monotonic(u64::MAX), None);
        assert!(since_monotonic(1).is_some_and(|up| up > Duration::ZERO));
    }
}
