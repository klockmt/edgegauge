use super::*;

const REPORT: &str = r#"{
    "schema": "edgegauge.plugin/v1",
    "id": "phone",
    "title": {"en": "Phone", "pt-BR": "Celular"},
    "ttl_s": 30,
    "items": [
        {"id": "power", "label": {"en": "Power", "pt-BR": "Potência"},
         "value": {"type": "number", "number": 2.9, "unit": "w"}, "state": "ok"},
        {"id": "battery", "label": {"en": "Battery", "pt-BR": "Bateria"},
         "value": {"type": "number", "number": 78, "unit": "pct"}, "state": "ok"},
        {"id": "charge_limit", "label": {"en": "Limit", "pt-BR": "Limite"},
         "value": {"type": "number", "number": 80, "unit": "pct"}, "state": "ok"},
        {"id": "charging", "label": {"en": "Charging", "pt-BR": "Carregando"},
         "value": {"type": "boolean", "boolean": true}, "state": "ok"},
        {"id": "slot", "label": {"en": "Slot", "pt-BR": "Partição"},
         "value": {"type": "text", "text": {"en": "b", "pt-BR": "b"}}, "state": "attention"},
        {"id": "cycles", "label": {"en": "Cycles", "pt-BR": "Ciclos"}, "value": null, "state": "ok"}
    ],
    "sums": [
        {"kind": "daily_energy", "id": "energy_today",
         "label": {"en": "Energy today", "pt-BR": "Energia hoje"}, "power": "power"},
        {"kind": "daily_time_above", "id": "above_limit_today",
         "label": {"en": "Above limit", "pt-BR": "Acima do limite"},
         "item": "battery", "limit": "charge_limit"}
    ]
}"#;

fn report() -> Report {
    Report::parse(REPORT.as_bytes()).expect("the sample report is valid")
}

/// The sample report with one text replaced, and the error it gets.
fn refused(from: &str, to: &str) -> String {
    let text = REPORT.replacen(from, to, 1);
    assert_ne!(text, REPORT, "{from:?} is not in the sample");
    Report::parse(text.as_bytes()).unwrap_err().to_string()
}

#[test]
fn reads_both_kinds_of_sum_and_every_value() {
    let report = report();
    assert_eq!(report.items.len(), 6);
    assert_eq!(report.items[5].value, None);
    assert_eq!(report.items[4].state, State::Attention);
    assert_eq!(report.sums[0].id(), "energy_today");
    assert_eq!(report.sums[1].label().en, "Above limit");
}

#[test]
fn keeps_an_unread_value_as_null() {
    let json = serde_json::to_value(report()).unwrap();
    assert!(json["items"][5]["value"].is_null());
    assert!(json["items"][5].as_object().unwrap().contains_key("value"));
}

#[test]
fn refuses_an_unknown_field() {
    let error = refused("\"ttl_s\": 30", "\"ttl\": 30");
    assert!(error.contains("ttl"), "{error}");
}

#[test]
fn refuses_bad_ids_and_names_them() {
    let error = refused("\"id\": \"phone\"", "\"id\": \"Phone One\"");
    assert!(error.contains("Phone One"), "{error}");
    let error = refused("\"id\": \"cycles\"", "\"id\": \"a-b\"");
    assert!(error.contains("a-b"), "{error}");
}

#[test]
fn refuses_a_repeated_id_across_items_and_sums() {
    let error = refused("\"id\": \"energy_today\"", "\"id\": \"power\"");
    assert!(error.contains("only once"), "{error}");
}

#[test]
fn refuses_a_ttl_of_zero() {
    let error = refused("\"ttl_s\": 30", "\"ttl_s\": 0");
    assert!(error.contains("ttl_s 0"), "{error}");
}

#[test]
fn refuses_sums_of_the_wrong_items() {
    let missing = refused("\"power\": \"power\"", "\"power\": \"nothing\"");
    assert!(missing.contains("nothing"), "{missing}");
    let unit = refused("\"power\": \"power\"", "\"power\": \"battery\"");
    assert!(unit.contains("expected w"), "{unit}");
    let mixed = refused("\"limit\": \"charge_limit\"", "\"limit\": \"power\"");
    assert!(mixed.contains("expected the same"), "{mixed}");
    let kind = refused("\"item\": \"battery\"", "\"item\": \"charging\"");
    assert!(kind.contains("a number item"), "{kind}");
}

#[test]
fn accepts_a_sum_of_an_item_that_cannot_be_read() {
    let text = REPORT.replacen("\"power\": \"power\"", "\"power\": \"cycles\"", 1);
    assert!(Report::parse(text.as_bytes()).is_ok());
}

#[test]
fn checks_the_two_id_grammars() {
    assert!(is_plugin_id("phone-1_a"));
    assert!(!is_plugin_id(""));
    assert!(!is_item_id("a-b"));
    assert!(!is_item_id(&"a".repeat(65)));
}

/// The sample report with `while` on its time above a limit.
fn with_while(item: &str) -> String {
    let limit = r#""limit": "charge_limit""#;
    let text = REPORT.replacen(limit, &format!(r#"{limit}, "while": {item}"#), 1);
    assert_ne!(text, REPORT);
    text
}

#[test]
fn takes_a_boolean_item_as_the_time_that_counts() {
    let report = Report::parse(with_while(r#""charging""#).as_bytes()).unwrap();
    let written = serde_json::to_value(&report).unwrap();
    assert_eq!(written["sums"][1]["while"], "charging");
    // Without it, a report reads and writes as before.
    let plain = serde_json::to_value(self::report()).unwrap();
    assert!(!plain["sums"][1].as_object().unwrap().contains_key("while"));
    assert!(Report::parse(with_while("null").as_bytes()).is_ok());
}

#[test]
fn accepts_a_while_item_that_cannot_be_read() {
    assert!(Report::parse(with_while(r#""cycles""#).as_bytes()).is_ok());
}

#[test]
fn refuses_a_while_that_names_no_boolean_item() {
    for (item, wanted) in [
        ("nothing", "expected an item id"),
        ("power", "expected a boolean item"),
        ("slot", "expected a boolean item"),
        ("energy_today", "expected an item id"),
    ] {
        let text = with_while(&format!("{item:?}"));
        let error = Report::parse(text.as_bytes()).unwrap_err().to_string();
        let said = format!("sum \"above_limit_today\": while {item:?}: {wanted}");
        assert_eq!(error, said);
    }
}

#[test]
fn takes_no_while_on_an_energy() {
    let power = r#""power": "power""#;
    let text = REPORT.replacen(power, &format!(r#"{power}, "while": "charging""#), 1);
    let error = Report::parse(text.as_bytes()).unwrap_err().to_string();
    assert!(error.contains("while"), "{error}");
}

/// The sample report with `count` more items, each of its own id.
fn with_items(count: usize) -> Result<Report, FormatError> {
    let mut report = report();
    let item = report.items[0].clone();
    report.items.extend((0..count).map(|number| Item {
        id: format!("extra_{number}"),
        ..item.clone()
    }));
    report.check().map(|()| report)
}

#[test]
fn takes_no_more_items_or_sums_than_the_limits() {
    let room = MAX_ITEMS - report().items.len();
    assert!(with_items(room).is_ok());
    let error = with_items(room + 1).unwrap_err().to_string();
    assert_eq!(error, "129 items: expected at most 128");
    let mut sums = report();
    let sum = sums.sums[0].clone();
    sums.sums = vec![sum; MAX_SUMS + 1];
    let error = sums.check().unwrap_err().to_string();
    assert_eq!(error, "17 sums: expected at most 16");
}

#[test]
fn takes_no_longer_text_than_the_limit_anywhere() {
    // Characters, not bytes, as the schema's maxLength counts them.
    let longest = "é".repeat(MAX_TEXT_CHARS);
    for place in ["Phone", "Power", "b", "Energy today"] {
        let quoted = format!("\"en\": {place:?}");
        let fits = REPORT.replacen(&quoted, &format!("\"en\": {longest:?}"), 1);
        assert!(Report::parse(fits.as_bytes()).is_ok(), "{place}");
        let error = refused(&quoted, &format!("\"en\": \"{longest}x\""));
        assert!(error.contains("of 201 characters"), "{place}: {error}");
    }
    let error = refused("\"Celular\"", &format!("\"{longest}x\""));
    assert!(error.contains("of 201 characters"), "{error}");
}

#[test]
fn accepts_the_complete_example_of_the_plugin_guide() {
    let guide = include_str!("../../docs/PLUGINS.md");
    let (_, rest) = guide.split_once("```json\n").expect("a JSON example");
    let (example, _) = rest.split_once("```").expect("the example's end");
    let report = Report::parse(example.as_bytes()).unwrap();
    assert_eq!(report.sums.len(), 2);
}
