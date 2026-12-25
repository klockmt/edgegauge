use super::*;
use crate::api::{Localized, PluginFailure};

fn judge() -> Judge {
    Judge::new(Thresholds::default(), vec!["sshd.service".to_owned()])
}

fn disk(mount: &str, used_pct: f64) -> Disk {
    Disk {
        mount: mount.to_owned(),
        total_bytes: None,
        used_bytes: None,
        available_bytes: None,
        used_pct: Some(used_pct),
        read_bytes_per_s: None,
        write_bytes_per_s: None,
    }
}

fn full(used_pct: f64) -> Reading {
    Reading {
        disks: Some(vec![disk("/", used_pct)]),
        ..Reading::default()
    }
}

fn low_memory(available: u64) -> Reading {
    let mut reading = Reading::default();
    reading.memory.total_bytes = Some(1000);
    reading.memory.available_bytes = Some(available);
    reading
}

fn item(id: &str, state: State, value: Option<Value>) -> Item {
    let text = || "x".to_owned();
    Item {
        id: id.to_owned(),
        label: Localized {
            en: text(),
            pt_br: text(),
        },
        value,
        state,
    }
}

fn plugin(id: &str, failure: Option<PluginFailure>, items: Vec<Item>) -> Plugin {
    Plugin {
        id: id.to_owned(),
        title: None,
        failure,
        items,
    }
}

/// The level and `since_s` of the only problem after `seconds`, if any.
fn after(judge: &mut Judge, start: Instant, seconds: u64, used: f64) -> Option<(Level, u64)> {
    let now = start + Duration::from_secs(seconds);
    let problems = judge.judge(&full(used), &[], now);
    assert!(problems.len() <= 1);
    problems.first().map(|p| (p.level, p.since_s))
}

fn levels(reading: &Reading) -> Vec<(Level, Option<f64>)> {
    let problems = judge().judge(reading, &[], Instant::now());
    problems.iter().map(|p| (p.level, p.value)).collect()
}

#[test]
fn finds_nothing_in_an_unread_or_healthy_machine() {
    assert_eq!(levels(&Reading::default()), []);
    assert_eq!(levels(&full(84.9)), []);
    assert_eq!(levels(&low_memory(150)), []);
}

#[test]
fn judges_a_disk_by_its_used_share() {
    assert_eq!(levels(&full(85.0)), [(Level::Attention, Some(85.0))]);
    assert_eq!(levels(&full(95.0)), [(Level::Problem, Some(95.0))]);
    let problems = judge().judge(&full(96.0), &[], Instant::now());
    let shown = (problems[0].code, problems[0].section, problems[0].unit);
    let wanted = (ProblemCode::DiskUsed, Section::Disks, Some(Unit::Pct));
    assert_eq!(shown, wanted);
    assert_eq!(problems[0].subject.as_deref(), Some("/"));
}

#[test]
fn judges_memory_by_the_share_still_available() {
    let attention = [(Level::Attention, Some(14.9))];
    assert_eq!(levels(&low_memory(149)), attention);
    assert_eq!(levels(&low_memory(70)), [(Level::Attention, Some(7.0))]);
    assert_eq!(levels(&low_memory(69)), [(Level::Problem, Some(6.9))]);
}

#[test]
fn makes_a_failed_essential_service_a_problem() {
    let reading = Reading {
        failed_services: Some(vec!["a.service".to_owned(), "sshd.service".to_owned()]),
        ..Reading::default()
    };
    let problems = judge().judge(&reading, &[], Instant::now());
    let shown: Vec<(&str, Level)> = problems
        .iter()
        .map(|p| (p.subject.as_deref().unwrap_or_default(), p.level))
        .collect();
    let wanted = [
        ("sshd.service", Level::Problem),
        ("a.service", Level::Attention),
    ];
    assert_eq!(shown, wanted);
}

/// One plugin with an item of each state, and one that timed out.
fn two_plugins() -> [Plugin; 2] {
    let volts = Value::Number {
        number: 3.5,
        unit: Unit::V,
    };
    let items = vec![
        item("fine", State::Ok, None),
        item("volts", State::Problem, Some(volts)),
        item("charging", State::Attention, None),
    ];
    let failed = plugin("adguard", Some(PluginFailure::Timeout), Vec::new());
    [plugin("phone", None, items), failed]
}

#[test]
fn takes_the_word_of_a_plugin_and_reports_one_that_failed() {
    let problems = judge().judge(&Reading::default(), &two_plugins(), Instant::now());
    let shown: Vec<_> = problems
        .iter()
        .map(|p| (p.code, p.plugin.as_deref(), p.subject.as_deref(), p.value))
        .collect();
    let item = ProblemCode::PluginItem;
    let wanted = [
        (item, Some("phone"), Some("volts"), Some(3.5)),
        (item, Some("phone"), Some("charging"), None),
        (ProblemCode::PluginFailed, Some("adguard"), None, None),
    ];
    assert_eq!(shown, wanted);
}

#[test]
fn lists_the_worst_first_in_an_order_that_does_not_change() {
    let mut reading = low_memory(10);
    reading.disks = Some(vec![disk("/b", 90.0), disk("/a", 90.0)]);
    let mut judge = judge();
    let now = Instant::now();
    let order = |problems: &[Problem]| {
        let subjects = problems.iter().map(|p| p.subject.clone());
        subjects.collect::<Vec<_>>()
    };
    let first = judge.judge(&reading, &[], now);
    let wanted = [None, Some("/a".to_owned()), Some("/b".to_owned())];
    assert_eq!(order(&first), wanted);
    reading.disks = Some(vec![disk("/a", 90.0), disk("/b", 90.0)]);
    assert_eq!(order(&judge.judge(&reading, &[], now)), wanted);
}

#[test]
fn keeps_one_since_for_a_value_that_hovers() {
    let mut judge = judge();
    let start = Instant::now();
    let attention = |since| Some((Level::Attention, since));
    assert_eq!(after(&mut judge, start, 0, 85.1), attention(0));
    assert_eq!(after(&mut judge, start, 10, 84.9), attention(10));
    assert_eq!(after(&mut judge, start, 20, 85.1), attention(20));
    assert_eq!(after(&mut judge, start, 50, 84.9), attention(50));
}

#[test]
fn ends_a_problem_unseen_for_half_a_minute_and_counts_anew() {
    let mut judge = judge();
    let start = Instant::now();
    after(&mut judge, start, 0, 90.0);
    assert_eq!(after(&mut judge, start, 31, 50.0), None);
    let again = after(&mut judge, start, 40, 90.0);
    assert_eq!(again, Some((Level::Attention, 0)));
}

#[test]
fn holds_the_worst_level_for_as_long() {
    let mut judge = judge();
    let start = Instant::now();
    after(&mut judge, start, 0, 95.0);
    let held = after(&mut judge, start, 30, 94.9);
    assert_eq!(held, Some((Level::Problem, 30)));
    let eased = after(&mut judge, start, 31, 94.9);
    assert_eq!(eased, Some((Level::Attention, 31)));
    let worse = after(&mut judge, start, 32, 95.0);
    assert_eq!(worse, Some((Level::Problem, 32)));
}

#[test]
fn does_not_restart_a_problem_nobody_looked_at_for_long() {
    let mut judge = judge();
    let start = Instant::now();
    after(&mut judge, start, 0, 90.0);
    let still = after(&mut judge, start, 3600, 90.0);
    assert_eq!(still, Some((Level::Attention, 3600)));
}
