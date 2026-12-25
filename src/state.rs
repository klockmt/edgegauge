//! Lot B: decides what is wrong, and since when. The page and, later, the hub only show it.
//!
//! Contract with the agent:
//! - [`Judge::judge`] is called for every reading, sampled or live, in the order they were taken.
//!   It returns all problems of that moment; `api::State::of` turns them into the machine's state.
//! - `since_s` counts from the first call that saw the problem, using `now`, a clock that does not
//!   jump. A problem that went away and came back starts again.
//! - A `None` figure is neither fine nor wrong: it raises no problem.

use std::time::Instant;

use crate::api::{Plugin, Problem};
use crate::collect::Reading;
use crate::config::Thresholds;

#[derive(Debug)]
pub struct Judge {
    #[expect(dead_code, reason = "read by the rules of lot B")]
    thresholds: Thresholds,
    #[expect(dead_code, reason = "read by the rules of lot B")]
    essential_services: Vec<String>,
}

impl Judge {
    pub fn new(thresholds: Thresholds, essential_services: Vec<String>) -> Judge {
        Judge {
            thresholds,
            essential_services,
        }
    }

    /// The problems of this reading and these plugins.
    pub fn judge(
        &mut self,
        _reading: &Reading,
        _plugins: &[Plugin],
        _now: Instant,
    ) -> Vec<Problem> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_no_problem_yet() {
        let mut judge = Judge::new(Thresholds::default(), vec!["sshd.service".to_owned()]);
        let problems = judge.judge(&Reading::default(), &[], Instant::now());
        assert!(problems.is_empty());
    }
}
