//! Ending what plugins leave outside their process group. It makes the whole process a reaper
//! that ends every child of its own, so this file holds one test and nothing else.

mod common;

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use edgegauge::config::PluginSettings;
use edgegauge::plugins::{Plugins, adopt_orphans};

/// Leaves a process that left the group, which leaves a child of its own.
fn leaking_plugin(dir: &Path) {
    let d = dir.display();
    let outside = format!("echo $$ > {d}/daemon; sleep 60 & echo $! > {d}/child; wait");
    let report =
        r#"{"schema":"edgegauge.plugin/v1","id":"leak","title":{"en":"L","pt-BR":"L"},"items":[]}"#;
    let body = format!(
        "setsid sh -c '{outside}' >/dev/null 2>&1 &\n\
         until [ -s {d}/child ]; do sleep 0.01; done\n\
         echo '{report}'"
    );
    common::script(&dir.join("plugins.d"), "leak", &body);
}

#[tokio::test]
async fn ends_and_reaps_what_left_the_group() {
    adopt_orphans().unwrap();
    let dir = common::fresh_dir("orphans");
    fs::create_dir(dir.join("plugins.d")).unwrap();
    leaking_plugin(&dir);
    let settings = PluginSettings {
        exec_dirs: vec![dir.join("plugins.d")],
        metrics_dirs: Vec::new(),
    };
    let collected = Plugins::new(&settings).collect(SystemTime::now()).await;
    assert!(collected[0].report.is_ok(), "{collected:?}");
    for name in ["daemon", "child"] {
        let pid = fs::read_to_string(dir.join(name)).unwrap();
        // Gone, not a zombie: we reaped it.
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        assert!(stat.is_err(), "{name} is still there: {stat:?}");
    }
}
