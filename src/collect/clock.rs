//! Whether the clock has been set from the network, asked without root.
//!
//! `adjtimex` would need no daemon, but `ProtectClock=` refuses it even for reading. So:
//! timesyncd's marker file first, then `timedated`, which also speaks for chrony. Once set the
//! clock stays trusted, as the marker itself does until a reboot, and `timedated` is left alone.
//! Until then it is asked once a minute: it stops after 30 s without a question, and asked at
//! every sample it would never stop.

use std::path::Path;
use std::time::{Duration, Instant};

use super::bus::SystemBus;

const MARKER: &str = "run/systemd/timesync/synchronized";
const ASK_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct ClockSync {
    synchronised: bool,
    /// When `timedated` was last asked and what it said.
    asked: Option<(Instant, Option<bool>)>,
}

impl ClockSync {
    pub async fn read(
        &mut self,
        root: &Path,
        bus: &mut dyn SystemBus,
        now: Instant,
    ) -> Option<bool> {
        if self.synchronised || root.join(MARKER).exists() {
            self.synchronised = true;
            return Some(true);
        }
        if let Some((at, answer)) = self.asked
            && now.saturating_duration_since(at) < ASK_EVERY
        {
            return answer;
        }
        let answer = bus.clock_synchronised().await;
        self.synchronised = answer == Some(true);
        self.asked = Some((now, answer));
        answer
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use crate::collect::testing::{FakeBus, Tree};

    #[tokio::test]
    async fn trusts_the_marker_of_timesyncd_without_asking() {
        let tree = Tree::new();
        tree.file(MARKER, "");
        let mut bus = FakeBus::default();
        let mut clock = ClockSync::default();
        let answer = clock.read(tree.root(), &mut bus, Instant::now()).await;
        assert_eq!(answer, Some(true));
        assert_eq!(bus.clock_asked, 0);
    }

    /// What the clock says after `seconds`, of a machine without the marker.
    async fn at(clock: &mut ClockSync, bus: &mut FakeBus, seconds: u64) -> Option<bool> {
        let now = *START + Duration::from_secs(seconds);
        clock.read(Path::new("/nowhere"), bus, now).await
    }

    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    #[tokio::test]
    async fn asks_until_the_clock_is_set_and_then_no_more() {
        let (mut bus, mut clock) = (FakeBus::default(), ClockSync::default());
        assert_eq!(at(&mut clock, &mut bus, 0).await, None);
        bus.clock = Some(false);
        assert_eq!(at(&mut clock, &mut bus, 60).await, Some(false));
        bus.clock = Some(true);
        assert_eq!(at(&mut clock, &mut bus, 120).await, Some(true));
        bus.clock = None;
        assert_eq!(at(&mut clock, &mut bus, 600).await, Some(true));
        assert_eq!(bus.clock_asked, 3);
    }

    #[tokio::test]
    async fn asks_no_more_than_once_a_minute_and_repeats_the_answer_meanwhile() {
        let (mut bus, mut clock) = (FakeBus::default(), ClockSync::default());
        bus.clock = Some(false);
        assert_eq!(at(&mut clock, &mut bus, 0).await, Some(false));
        bus.clock = Some(true);
        for seconds in [1, 10, 20, 30, 40, 50, 59] {
            assert_eq!(at(&mut clock, &mut bus, seconds).await, Some(false));
        }
        assert_eq!(bus.clock_asked, 1);
        assert_eq!(at(&mut clock, &mut bus, 60).await, Some(true));
    }
}
