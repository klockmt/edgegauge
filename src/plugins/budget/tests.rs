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

/// Plugins at their limit until what all share is gone.
fn filled() -> Budget {
    let mut budget = Budget::default();
    let each = MAX_IDS_PER_PLUGIN - OWN_IDS;
    let full = SHARED_IDS / each;
    for number in 0..full {
        let report = report(&format!("full{number}"), 0..MAX_IDS_PER_PLUGIN);
        budget.admit(&report).unwrap();
    }
    let rest = OWN_IDS + SHARED_IDS - full * each;
    budget.admit(&report("rest", 0..rest)).unwrap();
    budget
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
        "257 item ids: a plugin may name 256 while the agent runs"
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
fn leaves_every_plugin_its_own_when_the_shared_room_is_full() {
    let mut budget = filled();
    budget.admit(&report("phone", 0..OWN_IDS)).unwrap();
    let error = budget.admit(&report("phone", 0..OWN_IDS + 1)).unwrap_err();
    assert!(error.contains("the 1024 all share are taken"), "{error}");
    // Those already in go on.
    budget
        .admit(&report("full0", 0..MAX_IDS_PER_PLUGIN))
        .unwrap();
}

#[test]
fn takes_no_new_plugin_id_beyond_the_limit() {
    let mut budget = Budget::default();
    for number in 0..MAX_PLUGIN_IDS {
        budget.admit(&report(&format!("p{number}"), 0..1)).unwrap();
    }
    let error = budget.admit(&report("late", 0..1)).unwrap_err();
    assert!(error.starts_with("one plugin id too many: 48"), "{error}");
    budget.admit(&report("p0", 0..2)).unwrap();
    // A report that names nothing takes no room.
    budget.admit(&report("late", 0..0)).unwrap();
}
