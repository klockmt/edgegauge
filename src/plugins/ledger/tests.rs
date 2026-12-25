use super::*;
use crate::plugin_format::{Item, State};

fn parsed(id: &str) -> Report {
    Report::parse(crate::plugins::testing::report(id).as_bytes()).unwrap()
}

fn reported(path: &str, id: &str) -> (PathBuf, Ran) {
    (path.into(), Ran::Reported(Ok(parsed(id))))
}

fn failed(path: &str) -> (PathBuf, Ran) {
    let ran = Ran::failed(PluginFailure::Timeout, "too slow".to_owned());
    (path.into(), ran)
}

fn ids(answer: &[Collected]) -> Vec<&str> {
    answer.iter().map(|c| c.id.as_str()).collect()
}

fn events(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.event).collect()
}

#[test]
fn logs_a_failure_once_and_its_end_once() {
    let mut ledger = Ledger::default();
    let (_, lines) = ledger.settle(vec![failed("/p/a")]);
    let detail = "/p/a: too slow".to_owned();
    assert_eq!(
        lines,
        [Line {
            event: FAILED,
            detail
        }]
    );
    assert_eq!(ledger.settle(vec![failed("/p/a")]).1, []);
    let (_, lines) = ledger.settle(vec![reported("/p/a", "a")]);
    assert_eq!(events(&lines), [RECOVERED]);
    assert_eq!(ledger.settle(vec![reported("/p/a", "a")]).1, []);
    lines.iter().for_each(Line::log);
}

#[test]
fn logs_a_refusal_once_and_leaves_it_out() {
    let mut ledger = Ledger::default();
    let refused = || vec![(PathBuf::from("/p/a"), Ran::Refused("open".to_owned()))];
    let (answer, lines) = ledger.settle(refused());
    assert_eq!((answer.len(), events(&lines)), (0, vec![REFUSED]));
    assert_eq!(ledger.settle(refused()).1, []);
    lines.iter().for_each(Line::log);
}

#[test]
fn keeps_the_first_of_two_with_one_id() {
    let mut ledger = Ledger::default();
    let both = || vec![reported("/p/a", "phone"), failed("/p/phone.sh")];
    let (answer, lines) = ledger.settle(both());
    assert_eq!(ids(&answer), ["phone"]);
    assert!(answer[0].report.is_ok());
    assert_eq!(events(&lines), [DUPLICATE]);
    assert_eq!(ledger.settle(both()).1, []);
}

#[test]
fn names_a_failed_plugin_by_its_last_id() {
    let mut ledger = Ledger::default();
    let (answer, _) = ledger.settle(vec![failed("/p/10-Phone.sh")]);
    assert_eq!(ids(&answer), ["10-phone"]);
    ledger.settle(vec![reported("/p/10-Phone.sh", "phone")]);
    let (answer, _) = ledger.settle(vec![failed("/p/10-Phone.sh")]);
    assert_eq!(ids(&answer), ["phone"]);
}

#[test]
fn a_refused_report_gives_its_id_to_the_failure() {
    let mut ledger = Ledger::default();
    let stale = Failed::new(PluginFailure::Stale, String::new()).of(&parsed("phone"));
    let (answer, _) = ledger.settle(vec![("/p/x.json".into(), Ran::Reported(Err(stale)))]);
    assert_eq!(ids(&answer), ["phone"]);
}

#[test]
fn an_id_does_not_change_while_the_file_is_there() {
    let mut ledger = Ledger::default();
    ledger.settle(vec![reported("/p/a", "one")]);
    let (answer, lines) = ledger.settle(vec![reported("/p/a", "two")]);
    assert_eq!(ids(&answer), ["one"]);
    assert_eq!(answer[0].report, Err(PluginFailure::Invalid));
    assert!(lines[0].detail.contains(r#"id "two": expected "one""#));
}

#[test]
fn forgets_a_removed_file() {
    let mut ledger = Ledger::default();
    ledger.settle(vec![reported("/p/a", "one")]);
    assert_eq!(ledger.settle(Vec::new()), (Vec::new(), Vec::new()));
    let (answer, _) = ledger.settle(vec![reported("/p/a", "two")]);
    assert_eq!(ids(&answer), ["two"]);
}

#[test]
fn a_file_removed_while_listing_says_nothing() {
    let mut ledger = Ledger::default();
    let gone = vec![(PathBuf::from("/p/a"), Ran::Gone)];
    assert_eq!(ledger.settle(gone), (Vec::new(), Vec::new()));
}

#[test]
fn logs_one_short_line_whatever_the_plugin_printed() {
    let why = format!("no\nbattery\u{1b}[31m\t{}", "x".repeat(1000));
    let mut ledger = Ledger::default();
    let ran = Ran::failed(PluginFailure::ExitStatus, why);
    let (_, lines) = ledger.settle(vec![("/p/a".into(), ran)]);
    let detail = &lines[0].detail;
    assert!(detail.starts_with("/p/a: no battery [31m xxx"), "{detail}");
    assert_eq!(detail.chars().count(), "/p/a: ".len() + LOG_CHARS);
}

/// A report of 100 figures under ids no earlier run used.
fn churning(run: usize) -> (PathBuf, Ran) {
    let mut report = parsed("churn");
    let item = |number| Item {
        id: format!("r{run}_{number}"),
        label: report.title.clone(),
        value: None,
        state: State::Ok,
    };
    report.items = (0..100).map(item).collect();
    ("/p/churn".into(), Ran::Reported(Ok(report)))
}

#[test]
fn fails_the_plugin_that_keeps_naming_new_figures_and_no_other() {
    let mut ledger = Ledger::default();
    let mut sample = |run| ledger.settle(vec![churning(run), reported("/p/good", "good")]);
    assert!(sample(0).0[0].report.is_ok());
    assert!(sample(1).0[0].report.is_ok());
    let (answer, lines) = sample(2);
    assert_eq!(ids(&answer), ["churn", "good"]);
    assert_eq!(answer[0].report, Err(PluginFailure::Invalid));
    assert!(answer[1].report.is_ok());
    assert!(
        lines[0].detail.contains("a plugin may name 256"),
        "{lines:?}"
    );
    assert_eq!(sample(3).1, []);
}

#[test]
fn says_once_that_processes_were_left_behind() {
    let mut ledger = Ledger::default();
    assert_eq!(ledger.note_strays(&[]), None);
    let line = ledger.note_strays(&["sleep".to_owned(), "a\nb".to_owned()]);
    let line = line.unwrap();
    assert_eq!(line.event, LEFT);
    assert!(
        line.detail.ends_with("process group: sleep, a b"),
        "{line:?}"
    );
    assert_eq!(ledger.note_strays(&["sleep".to_owned()]), None);
    assert_eq!(ledger.note_strays(&[]), None);
    assert!(ledger.note_strays(&["sleep".to_owned()]).is_some());
}

#[tokio::test]
async fn knows_which_processes_are_stuck() {
    let mut ledger = Ledger::default();
    let mut sleep = tokio::process::Command::new("sleep");
    let child = sleep.arg("60").kill_on_drop(true).spawn().unwrap();
    let pid = child.id().unwrap();
    ledger.hold(Path::new("/p/a"), Some(child));
    assert_eq!(ledger.stuck(), BTreeSet::from([pid]));
}

#[test]
fn makes_an_id_of_any_file_name() {
    let long = "a".repeat(80);
    for (name, id) in [
        ("My Plug.in.sh", "my_plug_in"),
        ("é", "_"),
        (&long, &long[..64]),
    ] {
        assert_eq!(name_id(Path::new(name)), id);
        assert!(crate::plugin_format::is_plugin_id(id), "{id}");
    }
}
