//! Runs the built program: `serve` on loopback, the demo and the real agent, and its errors.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const PROGRAM: &str = env!("CARGO_BIN_EXE_edgegauge");

/// A configuration with a free port and nothing outside cargo's directory for tests.
fn config(label: &str) -> (PathBuf, u16) {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("edgegauge.toml");
    let text = format!(
        "[server]\nport = {port}\n[history]\ndir = {:?}\n[plugins]\nexec_dirs = []\nmetrics_dirs = []\n",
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
        let (file, port) = config(label);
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
