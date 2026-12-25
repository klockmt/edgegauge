//! Runs the built program: `serve` on loopback, the demo and the real agent, and its errors.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const PROGRAM: &str = env!("CARGO_BIN_EXE_edgegauge");

/// A configuration with a free port and nothing outside cargo's directory for tests.
fn config(label: &str, exec_dirs: &[PathBuf]) -> (PathBuf, u16) {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("edgegauge.toml");
    let text = format!(
        "[server]\nport = {port}\n[history]\ndir = {:?}\n[plugins]\nexec_dirs = {exec_dirs:?}\nmetrics_dirs = []\n",
        dir.join("history")
    );
    std::fs::write(&file, text).unwrap();
    (file, port)
}

/// A running `serve`, killed if the test fails before stopping it.
struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn start(label: &str, extra: &[&str]) -> Server {
        Server::with_plugins(label, &[], extra)
    }

    fn with_plugins(label: &str, exec_dirs: &[PathBuf], extra: &[&str]) -> Server {
        let (file, port) = config(label, exec_dirs);
        let mut child = Command::new(PROGRAM)
            .args(["serve", "--config"])
            .arg(file)
            .args(extra)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut first = String::new();
        let log = child.stderr.as_mut().unwrap();
        BufReader::new(log).read_line(&mut first).unwrap();
        assert!(first.contains(r#""event":"listening""#), "{first}");
        Server { child, port }
    }

    /// Sends one request and gives the whole answer.
    fn ask(&self, method: &str, path: &str, host: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let request =
            format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    fn get(&self, path: &str) -> String {
        self.ask("GET", path, "localhost")
    }

    fn status(&self) -> Value {
        let answer = self.get("/api/v1/status");
        let (_, body) = answer.split_once("\r\n\r\n").expect("a body");
        serde_json::from_str(body).unwrap()
    }

    fn stop(mut self) {
        let pid = self.child.id().to_string();
        assert!(Command::new("kill").arg(pid).status().unwrap().success());
        assert!(
            self.child.wait().unwrap().success(),
            "a clean exit on SIGTERM"
        );
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn serves_the_demo_and_stops_on_a_signal() {
    let server = Server::start("demo", &["--demo", "fixtures", "--demo-state", "problem"]);
    let status = server.get("/api/v1/status");
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    assert!(status.contains(r#""state":"problem""#), "{status}");
    let history = server.get("/api/v1/history?series=cpu.usage_pct&period=15min");
    assert!(history.contains(r#""points":90"#), "{history}");
    assert!(server.get("/").contains("<title>edgegauge</title>"));
    assert!(
        server
            .ask("GET", "/", "example.com")
            .starts_with("HTTP/1.1 403")
    );
    assert!(
        server
            .ask("POST", "/api/v1/status", "localhost")
            .starts_with("HTTP/1.1 405")
    );
    assert!(server.get("/../Cargo.toml").starts_with("HTTP/1.1 404"));
    server.stop();
}

#[test]
fn serves_the_machine_it_runs_on() {
    let server = Server::start("agent", &[]);
    let status = server.get("/api/v1/status");
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    assert!(
        status.contains(r#""schema":"edgegauge.status/v1""#),
        "{status}"
    );
    assert!(server.get("/healthz").ends_with("ok\n"));
    server.stop();
}

/// Asks until `ready` gives an answer: the first sample is over after some seconds.
fn wait_for<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(answer) = ready() {
            return answer;
        }
        assert!(Instant::now() < deadline, "no answer in time");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The phone's plugin and one that hangs, which writes its pid to `dir`.
fn phone_and_a_hanging_plugin(dir: &Path) -> PathBuf {
    let plugins = dir.join("plugins.d");
    fs::create_dir(&plugins).unwrap();
    common::phone_plugin(&plugins);
    let pid_file = dir.join("hanging.pid");
    let hang = format!("echo $$ > '{}'\nexec sleep 60", pid_file.display());
    common::script(&plugins, "slow", &hang);
    plugins
}

fn still_runs(pid: u32) -> bool {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
    stat.is_ok_and(|stat| !stat.contains(") Z "))
}

/// The ids of the fixture's items, then of its sums, as the answer lists them.
fn expected_items() -> Vec<String> {
    let fixture = fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/plugin-phone.json"
    ));
    let report: Value = serde_json::from_slice(&fixture.unwrap()).unwrap();
    let ids = |list: &str| report[list].as_array().unwrap().clone();
    let both = ids("items").into_iter().chain(ids("sums"));
    both.map(|entry| entry["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn shows_a_plugin_and_its_sums_without_waiting_for_a_hanging_one() {
    let dir = common::fresh_dir("plugins");
    let plugins = phone_and_a_hanging_plugin(&dir);
    let server = Server::with_plugins("plugins-server", &[plugins], &[]);
    let pid_file = dir.join("hanging.pid");
    let hanging: u32 = wait_for(|| fs::read_to_string(&pid_file).ok()?.trim().parse().ok());
    let during = server.status();
    assert!(still_runs(hanging), "the answer waited for the plugin");
    assert_eq!(during["plugins"], Value::Array(Vec::new()));
    let status = wait_for(|| Some(server.status()).filter(|s| s["plugins"][1].is_object()));
    assert_the_phone_and_a_timeout(&status);
    server.stop();
}

fn assert_the_phone_and_a_timeout(status: &Value) {
    let (phone, slow) = (&status["plugins"][0], &status["plugins"][1]);
    assert_eq!(
        (&phone["id"], &phone["failure"]),
        (&"phone".into(), &Value::Null)
    );
    let items = phone["items"].as_array().unwrap().iter();
    let ids: Vec<&str> = items.map(|item| item["id"].as_str().unwrap()).collect();
    assert_eq!(ids, expected_items());
    assert!(
        ids.ends_with(&["energy_today", "above_limit_today"]),
        "{ids:?}"
    );
    assert_eq!(
        (&slow["id"], &slow["failure"]),
        (&"slow".into(), &"timeout".into())
    );
}

/// A plugin that leaves a process outside its group and writes its pid to `dir`.
fn leaking_plugin(dir: &Path) -> PathBuf {
    let plugins = dir.join("plugins.d");
    fs::create_dir(&plugins).unwrap();
    // It ends only once the process leads a group of its own, or the group kill would reach it.
    let body = format!(
        "setsid sleep 120 >/dev/null 2>&1 &\n\
         until [ \"$(cut -d' ' -f5 /proc/$!/stat)\" = $! ]; do sleep 0.01; done\n\
         echo $! > '{}'",
        dir.join("escaped.pid").display()
    );
    common::script(&plugins, "leak", &body);
    plugins
}

#[test]
fn ends_a_process_that_a_plugin_left_outside_its_group() {
    let dir = common::fresh_dir("strays");
    let server = Server::with_plugins("strays-server", &[leaking_plugin(&dir)], &[]);
    let pid_file = dir.join("escaped.pid");
    let escaped: u32 = wait_for(|| fs::read_to_string(&pid_file).ok()?.trim().parse().ok());
    let proc = format!("/proc/{escaped}");
    wait_for(|| (!Path::new(&proc).exists()).then_some(()));
    server.stop();
}

#[test]
fn prints_its_usage_for_help_and_does_nothing_else() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("help");
    std::fs::create_dir_all(&dir).unwrap();
    for args in [&["--help"][..], &["serve", "--help"], &["schema", "--help"]] {
        let output = Command::new(PROGRAM)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains("edgegauge serve") && text.contains("schema <dir>"),
            "{args:?}"
        );
    }
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "help wrote something"
    );
}

#[test]
fn explains_itself_and_fails_on_a_bad_start() {
    let run = |args: &[&str]| Command::new(PROGRAM).args(args).output().unwrap();
    assert!(String::from_utf8_lossy(&run(&["help"]).stdout).contains("serve"));
    assert!(String::from_utf8_lossy(&run(&["version"]).stdout).contains("edgegauge 0.1.0"));
    for args in [
        &["serve", "--address", "0.0.0.0"][..],
        &["serve", "--config", "/nowhere.toml"],
        &["serve", "--demo", "/nowhere", "--address", "127.0.0.2"],
    ] {
        let output = run(args);
        assert!(!output.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("edgegauge: "),
            "{args:?}"
        );
    }
}
