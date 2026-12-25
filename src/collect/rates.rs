//! Speeds from the kernel's running totals, between one call and the next.

use std::collections::HashMap;
use std::fmt;
use std::time::Instant;

/// A clock that does not jump.
pub trait Stopwatch: fmt::Debug + Send + Sync {
    fn now(&self) -> Instant;
}

#[derive(Debug)]
pub struct Monotonic;

impl Stopwatch for Monotonic {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The two totals of a device: what it read and wrote, or received and sent.
pub type Totals = [u64; 2];

#[derive(Debug, Default)]
pub struct Rates {
    previous: Option<(Instant, HashMap<String, Totals>)>,
}

impl Rates {
    /// Per second since the previous call: nothing on the first one, for a new device, or for a
    /// total that went back because the device was replaced.
    pub fn since_last(
        &mut self,
        now: Instant,
        totals: HashMap<String, Totals>,
    ) -> HashMap<String, [Option<f64>; 2]> {
        let previous = self.previous.replace((now, totals));
        let (Some((then, before)), Some((_, current))) = (previous, &self.previous) else {
            return HashMap::new();
        };
        let seconds = now.saturating_duration_since(then).as_secs_f64();
        let speed = |new: u64, old: u64| {
            let grown = new.checked_sub(old).filter(|_| seconds > 0.0)?;
            Some(grown as f64 / seconds)
        };
        let of = |(name, new): (&String, &Totals)| {
            let old = before.get(name)?;
            Some((name.clone(), [speed(new[0], old[0]), speed(new[1], old[1])]))
        };
        current.iter().filter_map(of).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn totals(name: &str, read: u64, written: u64) -> HashMap<String, Totals> {
        HashMap::from([(name.to_owned(), [read, written])])
    }

    #[test]
    fn divides_what_grew_by_the_time_that_passed() {
        let mut rates = Rates::default();
        let start = Instant::now();
        assert!(rates.since_last(start, totals("a", 100, 100)).is_empty());
        let later = start + Duration::from_secs(10);
        let speeds = rates.since_last(later, totals("a", 1100, 50));
        assert_eq!(speeds["a"], [Some(100.0), None]);
    }

    #[test]
    fn says_nothing_about_a_new_device_or_no_time() {
        let mut rates = Rates::default();
        let start = Instant::now();
        rates.since_last(start, totals("a", 1, 1));
        assert!(rates.since_last(start, totals("b", 2, 2)).is_empty());
        assert_eq!(
            rates.since_last(start, totals("b", 3, 3))["b"],
            [None, None]
        );
    }

    #[test]
    fn has_a_clock_that_goes_forward() {
        let first = Monotonic.now();
        assert!(Monotonic.now() >= first);
    }
}
