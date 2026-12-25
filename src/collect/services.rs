//! The failed units, and the services systemd keeps restarting.
//!
//! A service in a restart loop is not `failed`: it goes between `activating` and `active`, and
//! `systemctl --failed` lists nothing. So a service that systemd has restarted by itself counts as
//! failed until it stays up for a minute, from the first reading that saw it `activating`. One
//! restart does not count: the count rises only when the next start begins.
//!
//! Known limit: a loop whose pauses are so short that no reading ever falls in one is seen only
//! when systemd gives up and marks it `failed`.

use std::collections::BTreeSet;
use std::time::Duration;

use super::bus::{Restarts, SystemBus, UnitState};

const SETTLED: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct FailedServices {
    restarting: BTreeSet<String>,
}

impl FailedServices {
    /// The names, in order. `None` without the system bus.
    pub async fn read(&mut self, bus: &mut dyn SystemBus) -> Option<Vec<String>> {
        let mut failed = BTreeSet::new();
        for unit in self.candidates(bus).await? {
            if unit.active == "failed" {
                failed.insert(unit.name);
            } else {
                self.follow(bus, unit).await;
            }
        }
        Some(failed.union(&self.restarting).cloned().collect())
    }

    /// What is unsettled now, and what was restarting and may have moved on.
    async fn candidates(&mut self, bus: &mut dyn SystemBus) -> Option<Vec<UnitState>> {
        let mut units = bus.unsettled().await?;
        let listed = |name: &String| units.iter().any(|u| &u.name == name);
        let others = self.restarting.iter().filter(|name| !listed(name));
        let others: Vec<String> = others.cloned().collect();
        if !others.is_empty() {
            units.extend(bus.states(others).await?);
        }
        Some(units)
    }

    async fn follow(&mut self, bus: &mut dyn SystemBus, unit: UnitState) {
        if !unit.name.ends_with(".service") {
            return;
        }
        // Stopped on purpose: nothing restarts it.
        if unit.active == "inactive" {
            self.restarting.remove(&unit.name);
            return;
        }
        let Some(restarts) = bus.restarts(unit.name.clone()).await else {
            return;
        };
        if still_restarting(&unit.active, restarts) {
            self.restarting.insert(unit.name);
        } else {
            self.restarting.remove(&unit.name);
        }
    }
}

fn still_restarting(active: &str, restarts: Restarts) -> bool {
    let settled = active == "active" && restarts.up_for.is_some_and(|up| up >= SETTLED);
    restarts.count > 0 && !settled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::FakeBus;

    async fn read(list: &mut FailedServices, bus: &mut FakeBus) -> Vec<String> {
        list.read(bus).await.expect("the bus answers")
    }

    #[tokio::test]
    async fn lists_every_failed_unit() {
        let mut bus = FakeBus::default();
        bus.unit("b.mount", "failed", 0, 0)
            .unit("a.service", "failed", 0, 0)
            .unit("c.service", "active", 3, 1);
        let mut list = FailedServices::default();
        assert_eq!(read(&mut list, &mut bus).await, ["a.service", "b.mount"]);
    }

    #[tokio::test]
    async fn counts_a_restart_loop_in_every_one_of_its_states() {
        let mut bus = FakeBus::default();
        let mut list = FailedServices::default();
        bus.unit("loop.service", "activating", 4, 0);
        assert_eq!(read(&mut list, &mut bus).await, ["loop.service"]);
        bus.unit("loop.service", "active", 5, 2);
        assert_eq!(read(&mut list, &mut bus).await, ["loop.service"]);
        bus.unit("loop.service", "deactivating", 5, 2);
        assert_eq!(read(&mut list, &mut bus).await, ["loop.service"]);
    }

    #[tokio::test]
    async fn forgets_a_loop_that_ended() {
        for (active, count, up) in [("active", 5, 60), ("active", 0, 1), ("inactive", 5, 0)] {
            let mut bus = FakeBus::default();
            let mut list = FailedServices::default();
            bus.unit("loop.service", "activating", 4, 0);
            read(&mut list, &mut bus).await;
            bus.unit("loop.service", active, count, up);
            assert!(read(&mut list, &mut bus).await.is_empty(), "{active} {up}");
        }
    }

    #[tokio::test]
    async fn does_not_count_a_start_or_one_restart_or_another_kind_of_unit() {
        let mut bus = FakeBus::default();
        bus.unit("boot.service", "activating", 0, 0)
            .unit("x.mount", "activating", 9, 0);
        let mut list = FailedServices::default();
        assert!(read(&mut list, &mut bus).await.is_empty());
    }

    #[tokio::test]
    async fn knows_nothing_without_the_bus() {
        let mut bus = FakeBus::default();
        bus.down = true;
        assert_eq!(FailedServices::default().read(&mut bus).await, None);
    }
}
