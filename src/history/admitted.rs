//! Which series the history takes while the agent runs. Mounts come and go, and whoever can make
//! one names it: without a limit, new names would push out the owner's figures and fill the memory.

use std::collections::BTreeSet;

use crate::series::SeriesId;

/// The distinct mounts recorded until the agent stops, each with three series.
const MOST_MOUNTS: usize = 64;

#[derive(Debug, Default)]
pub struct Admitted {
    mounts: BTreeSet<String>,
}

impl Admitted {
    /// The values to record: those of a mount past the limit are left out, and those
    /// whose name the files could not give back.
    pub fn only(&mut self, values: &[(SeriesId, f64)]) -> Vec<(SeriesId, f64)> {
        let taken = values
            .iter()
            .filter(|(id, _)| id.reads_back() && self.takes(id));
        taken.cloned().collect()
    }

    fn takes(&mut self, id: &SeriesId) -> bool {
        let Some(mount) = id.mount() else { return true };
        if self.mounts.contains(mount) {
            return true;
        }
        let room = self.mounts.len() < MOST_MOUNTS;
        if room {
            self.mounts.insert(mount.to_owned());
        }
        room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(mount: usize) -> (SeriesId, f64) {
        (SeriesId::DiskUsedBytes(format!("/{mount}")), 1.0)
    }

    #[test]
    fn takes_so_many_mounts_and_goes_on_with_those_it_knows() {
        let mut admitted = Admitted::default();
        let many: Vec<_> = (0..MOST_MOUNTS + 5).map(used).collect();
        assert_eq!(admitted.only(&many), many[..MOST_MOUNTS]);
        let later = [used(9_999), used(0), (SeriesId::CpuLoad1m, 1.0)];
        assert_eq!(admitted.only(&later), later[1..]);
    }

    #[test]
    fn leaves_out_a_name_that_could_not_be_read_back() {
        let odd = |mount: &str| (SeriesId::DiskUsedBytes(mount.to_owned()), 1.0);
        let values = [odd("/a\nb"), odd(&"x".repeat(256)), odd("/a b")];
        assert_eq!(Admitted::default().only(&values), values[2..]);
    }
}
