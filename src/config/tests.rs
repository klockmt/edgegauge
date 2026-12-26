use super::*;
use crate::testing::TempDir;

const EXAMPLE: &str = include_str!("../../config/edgegauge.example.toml");
const PHONE: &str = include_str!("../../config/phone.toml");

fn error(toml: &str) -> String {
    Config::parse(toml).unwrap_err().to_string()
}

#[test]
fn needs_no_key() {
    assert_eq!(Config::parse("").unwrap(), Config::default());
}

#[test]
fn the_example_shows_the_defaults() {
    assert_eq!(Config::parse(EXAMPLE).unwrap(), Config::default());
}

#[test]
fn the_phones_names_what_it_cannot_lose() {
    let phone = Config::parse(PHONE).unwrap();
    assert_eq!(phone.machine.kind, Some(MachineKind::Phone));
    assert_eq!(
        phone.essential_services,
        ["sshd.service", "tailscaled.service", "adguardhome.service"]
    );
}

#[test]
fn reads_every_key() {
    let config = Config::parse(
        r#"
        [machine]
        kind = "phone"
        name = "moto-g60"
        [thresholds]
        disk_used_attention_pct = 70
        disk_used_problem_pct = 80
        memory_available_attention_pct = 30
        memory_available_problem_pct = 20
        [services]
        essential = ["sshd.service"]
        [history]
        limit_bytes = 1000000
        dir = "/srv/history"
        [server]
        port = 80
        [plugins]
        exec_dirs = ["/a"]
        metrics_dirs = []
        "#,
    )
    .unwrap();
    assert_eq!(config.machine.kind, Some(MachineKind::Phone));
    assert_eq!(config.machine.name.as_deref(), Some("moto-g60"));
    assert_eq!(config.thresholds.memory_available_problem_pct, 20);
    assert_eq!(config.essential_services, ["sshd.service"]);
    assert_eq!(config.history.dir, PathBuf::from("/srv/history"));
    assert_eq!((config.history.limit_bytes, config.port), (1_000_000, 80));
    assert_eq!(config.plugins.exec_dirs, [PathBuf::from("/a")]);
    assert!(config.plugins.metrics_dirs.is_empty());
}

#[test]
fn names_an_unknown_key_its_value_and_what_is_known() {
    let text = error("[server]\nprot = 80");
    assert_eq!(
        text,
        "config key `server.prot` = 80: expected no such key; [server] takes port"
    );
    assert!(error("colour = \"red\"").contains("`colour` = \"red\""));
    assert!(error("[sever]\nport = 1").contains("`sever`"));
}

#[test]
fn names_a_value_out_of_range() {
    let cases = [
        ("[server]\nport = 0", "`server.port` = 0"),
        ("[server]\nport = 70000", "`server.port` = 70000"),
        (
            "[history]\nlimit_bytes = 2000000000",
            "`history.limit_bytes` = 2000000000",
        ),
        ("[history]\ndir = \"here\"", "an absolute path"),
        (
            "[machine]\nkind = \"toaster\"",
            "`machine.kind` = \"toaster\"",
        ),
        ("[machine]\nname = \" \"", "a text"),
        ("[thresholds]\ndisk_used_problem_pct = 101", "from 1 to 100"),
        (
            "[thresholds]\ndisk_used_problem_pct = 50",
            "more than disk_used_attention_pct (85)",
        ),
        (
            "[thresholds]\nmemory_available_problem_pct = 15",
            "less than",
        ),
        ("[services]\nessential = \"sshd\"", "a list of unit names"),
        ("[plugins]\nexec_dirs = [1]", "a list of absolute paths"),
        ("server = 3", "`server` = 3: expected a table"),
    ];
    for (toml, wanted) in cases {
        let text = error(toml);
        assert!(text.contains(wanted), "{toml:?} gave {text:?}");
    }
}

#[test]
fn says_when_the_file_is_not_toml_or_not_there() {
    assert!(error("port =").starts_with("config file is not TOML"));
    let dir = TempDir::new("config");
    let missing = Config::load(&dir.path().join("none.toml")).unwrap_err();
    assert!(missing.to_string().contains("none.toml"), "{missing}");
    let file = dir.write("some.toml", "[server]\nport = 81");
    assert_eq!(Config::load(&file).unwrap().port, 81);
}

#[test]
fn reads_the_machines_of_a_hub() {
    let hub = Config::parse(
        "[server]\nport = 80\n[hub.machines]\nphone = \"100.64.0.7\"\npc = \"[::1]:8471\"",
    );
    let machines = hub.unwrap().machines;
    let shown: Vec<_> = machines
        .iter()
        .map(|m| format!("{} {}", m.id, m.address))
        .collect();
    assert_eq!(shown, ["pc [::1]:8471", "phone 100.64.0.7:80"]);
}

#[test]
fn refuses_a_machine_that_is_no_name_or_no_address() {
    for id in ["\"\"", "\"..\"", "\"a/b\"", "\"a b\""] {
        let text = error(&format!("[hub.machines]\n{id} = \"100.64.0.7\""));
        assert!(text.contains("expected a name of at most 64"), "{text}");
    }
    assert!(error("[hub.machines]\nphone = \"moto\"").contains("an address such as"));
    assert!(error("[hub]\nmachine = 1").contains("[hub] takes machines"));
}

#[test]
fn reads_the_machines_that_the_device_command_wrote() {
    let dir = TempDir::new("config");
    let config = dir.write("config.toml", "[hub.machines]\nphone = \"100.64.0.7\"");
    assert_eq!(Config::load(&config).unwrap().machines.len(), 1);
    dir.write(
        "hub.toml",
        "[machines]\nphone = { address = \"100.64.0.9\", limit_bytes = 2000000 }",
    );
    let machines = Config::load(&config).unwrap().machines;
    assert_eq!((machines.len(), machines[0].limit_bytes), (1, 2_000_000));
    assert_eq!(machines[0].address.to_string(), "100.64.0.9:8470");
    dir.write("hub.toml", "");
    assert_eq!(Config::load(&config).unwrap().machines.len(), 1);
    dir.write("hub.toml", "[machine]");
    assert!(Config::load(&config).is_err());
}

#[test]
fn refuses_a_machine_with_a_limit_out_of_range_or_a_key_too_many() {
    for rest in ["limit_bytes = 1", "limit_bytes = 1000000001", "cache = 1"] {
        let text = format!("[hub.machines]\na = {{ address = \"100.64.0.7\", {rest} }}");
        assert!(error(&text).contains("limit_bytes"), "{rest}");
    }
}

#[test]
fn reads_every_kind_of_machine() {
    let kinds = [
        ("phone", MachineKind::Phone),
        ("laptop", MachineKind::Laptop),
        ("desktop", MachineKind::Desktop),
        ("server", MachineKind::Server),
    ];
    for (word, wanted) in kinds {
        let config = Config::parse(&format!("[machine]\nkind = \"{word}\"")).unwrap();
        assert_eq!(config.machine.kind, Some(wanted));
    }
    assert!(error("[machine]\nkind = \"toaster\"").contains("laptop"));
}
