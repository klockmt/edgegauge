//! Every file of `fixtures/` parses into the types and back without loss, and tells one story.

use std::path::{Path, PathBuf};

use edgegauge::api::{BlockDevices, HistoryAnswer, Period, State, Status};
use edgegauge::plugin_format::Report;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

const STATES: [&str; 5] = ["ok", "problem", "attention", "first-run", "nulls"];

fn path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

fn text(name: &str) -> Vec<u8> {
    std::fs::read(path(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// JSON does not tell 18 from 18.0, so numbers are compared as numbers.
fn same_numbers(value: Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().into(),
        Value::Array(list) => list.into_iter().map(same_numbers).collect(),
        Value::Object(map) => map.into_iter().map(|(k, v)| (k, same_numbers(v))).collect(),
        other => other,
    }
}

/// Parses a fixture and checks that writing it again loses and adds nothing.
fn round_trip<T: Serialize + DeserializeOwned>(name: &str) -> T {
    let parsed: T = serde_json::from_slice(&text(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let written = serde_json::to_value(&parsed).unwrap();
    let file: Value = serde_json::from_slice(&text(name)).unwrap();
    assert_eq!(same_numbers(written), same_numbers(file), "{name}");
    parsed
}

fn status(state: &str) -> Status {
    round_trip(&format!("status-{state}.json"))
}

#[test]
fn the_statuses_round_trip_and_agree_with_their_problems() {
    for state in STATES {
        let status = status(state);
        assert_eq!(status.state, State::of(&status.problems), "{state}");
    }
    assert_eq!(status("problem").state, State::Problem);
    assert_eq!(status("attention").state, State::Attention);
    assert_eq!(status("first-run").time.clock_synchronised, Some(false));
}

#[test]
fn the_null_status_has_everything_that_may_be_null_as_null() {
    let nulls = status("nulls");
    let mut wanted = Status {
        agent_version: nulls.agent_version.clone(),
        plugins: nulls.plugins.clone(),
        ..Status::default()
    };
    wanted.time.unix_s = nulls.time.unix_s;
    assert_eq!(nulls, wanted);
    let plugin = &nulls.plugins[0];
    assert!(plugin.title.is_none() && plugin.failure.is_none());
    assert!(plugin.items.iter().all(|item| item.value.is_none()));
}

#[test]
fn the_history_fixtures_round_trip_in_the_shape_of_their_period() {
    for period in Period::ALL {
        let name = format!("history-{}.json", period.name());
        let answer: HistoryAnswer = round_trip(&name);
        assert_eq!(
            (answer.step_s, answer.points),
            (period.step_s(), period.points()),
            "{name}"
        );
        for series in &answer.series {
            for column in [&series.mean, &series.min, &series.max] {
                assert_eq!(
                    column.len(),
                    period.points() as usize,
                    "{name} {}",
                    series.id
                );
            }
        }
    }
}

#[test]
fn the_phone_report_is_valid_and_is_what_the_status_shows() {
    let report: Report = round_trip("plugin-phone.json");
    assert_eq!(report.check(), Ok(()));
    let shown = &status("ok").plugins[0];
    assert_eq!(shown.id, report.id);
    assert_eq!(shown.items[..report.items.len()], report.items[..]);
    let derived: Vec<&str> = shown.items[report.items.len()..]
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    let declared: Vec<&str> = report.sums.iter().map(|s| s.id()).collect();
    assert_eq!(derived, declared);
}

/// A lot may add a `status-*.json` or `plugin-*.json` without editing this file.
#[test]
fn every_other_fixture_parses_as_what_its_name_says() {
    for entry in std::fs::read_dir(path("")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.starts_with("status-") {
            let status: Status = round_trip(&name);
            assert_eq!(status.state, State::of(&status.problems), "{name}");
        } else if name.starts_with("plugin-") {
            let report: Report = round_trip(&name);
            assert_eq!(report.check(), Ok(()), "{name}");
        } else if name == "block-devices.json" {
            let blocks: BlockDevices = round_trip(&name);
            assert!(blocks.devices.is_some(), "{name}");
        } else {
            let periods = Period::ALL.map(|p| format!("history-{}.json", p.name()));
            assert!(periods.contains(&name), "{name}: not a kind of fixture");
        }
    }
}
