//! Whether the clock has been set from the network, asked without root.
//!
//! `adjtimex` would need no daemon, but `ProtectClock=` refuses it even for reading. So:
//! timesyncd's marker file first, then `timedated`, which also speaks for chrony. Once set the
//! clock stays trusted, as the marker itself does until a reboot, and `timedated` is left alone.

use std::path::Path;

use super::bus::SystemBus;

const MARKER: &str = "run/systemd/timesync/synchronized";

#[derive(Debug, Default)]
pub struct ClockSync {
    synchronised: bool,
}

impl ClockSync {
    pub async fn read(&mut self, root: &Path, bus: &mut dyn SystemBus) -> Option<bool> {
        if self.synchronised || root.join(MARKER).exists() {
            self.synchronised = true;
            return Some(true);
        }
        let answer = bus.clock_synchronised().await;
        self.synchronised = answer == Some(true);
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::{FakeBus, Tree};

    #[tokio::test]
    async fn trusts_the_marker_of_timesyncd_without_asking() {
        let tree = Tree::new();
        tree.file(MARKER, "");
        let mut bus = FakeBus::default();
        let answer = ClockSync::default().read(tree.root(), &mut bus).await;
        assert_eq!(answer, Some(true));
        assert_eq!(bus.clock_asked, 0);
    }

    #[tokio::test]
    async fn asks_until_the_clock_is_set_and_then_no_more() {
        let tree = Tree::new();
        let mut bus = FakeBus::default();
        let mut clock = ClockSync::default();
        assert_eq!(clock.read(tree.root(), &mut bus).await, None);
        bus.clock = Some(false);
        assert_eq!(clock.read(tree.root(), &mut bus).await, Some(false));
        bus.clock = Some(true);
        assert_eq!(clock.read(tree.root(), &mut bus).await, Some(true));
        bus.clock = None;
        assert_eq!(clock.read(tree.root(), &mut bus).await, Some(true));
        assert_eq!(bus.clock_asked, 3);
    }
}
