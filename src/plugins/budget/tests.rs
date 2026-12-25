use super::*;
use crate::plugin_format::{Item, Localized, State};

/// A report of `id` with one item for each number.
fn report(id: &str, numbers: std::ops::Range<usize>) -> Report {
    let empty = crate::plugins::testing::report(id);
    let mut report = Report::parse(empty.as_bytes()).unwrap();
    let text = Localized {
        en: "N".to_owned(),
        pt_br: "N".to_owned(),
    };
    report.items = numbers
        .map(|number| Item {
            id: format!("item_{number}"),
            label: text.clone(),
            value: None,
            state: State::Ok,
        })
        .collect();
    report
}

#[test]
fn counts_each_id_of_a_plugin_once() {
    let mut budget = Budget::default();
    for _ in 0..1000 {
        budget.admit(&report("a", 0..100)).unwrap();
    }
    budget.admit(&report("a", 100..MAX_IDS_PER_PLUGIN)).unwrap();
    let error = budget.admit(&report("a", 300..301)).unwrap_err();
    assert_eq!(
        error,
        "1 new item ids after 256: a plugin may name 256 while the agent runs"
    );
    // What it named before still passes, and another plugin has its own count.
    budget.admit(&report("a", 200..256)).unwrap();
    budget.admit(&report("b", 300..301)).unwrap();
}

#[test]
fn counts_nothing_of_a_report_over_the_limit() {
    let mut budget = Budget::default();
    budget.admit(&report("a", 0..200)).unwrap();
    assert!(budget.admit(&report("a", 150..300)).is_err());
    budget.admit(&report("a", 200..256)).unwrap();
}

#[test]
fn counts_sums_with_the_items() {
    let mut budget = Budget::default();
    budget.admit(&report("a", 0..255)).unwrap();
    let mut with_sum = report("a", 0..255);
    with_sum.sums = vec![Sum::DailyEnergy {
        id: "energy".to_owned(),
        label: with_sum.title.clone(),
        power: "item_0".to_owned(),
    }];
    budget.admit(&with_sum).unwrap();
    assert!(budget.admit(&report("a", 255..256)).is_err());
}

#[test]
fn stops_all_plugins_together_at_the_total() {
    let mut budget = Budget::default();
    let plugins = MAX_IDS / MAX_IDS_PER_PLUGIN;
    for number in 0..plugins {
        let full = report(&format!("p{number}"), 0..MAX_IDS_PER_PLUGIN);
        budget.admit(&full).unwrap();
    }
    let error = budget.admit(&report("late", 0..1)).unwrap_err();
    assert!(error.contains("they may name 1024"), "{error}");
    budget.admit(&report("p0", 0..MAX_IDS_PER_PLUGIN)).unwrap();
    budget.admit(&report("late", 0..0)).unwrap();
}
