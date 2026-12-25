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
