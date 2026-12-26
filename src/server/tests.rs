use std::path::Path;
use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::http::HeaderMap;
use serde_json::json;
use tower::ServiceExt;

use super::*;
use crate::api::{Range, Series};
use crate::config::HubMachine;

/// Answers fixed figures and remembers the history query it got.
struct FakeSource {
    has_history: bool,
    others: Vec<Arc<Remote>>,
    asked: Mutex<Option<HistoryQuery>>,
}

impl Source for FakeSource {
    fn others(&self) -> &[Arc<Remote>] {
        &self.others
    }

    async fn status(&self) -> Status {
        let mut status = Status::default();
        status.machine.name = Some("fake".to_owned());
        status
    }

    async fn history(&self, query: HistoryQuery) -> Option<HistoryAnswer> {
        let range: Range = query.range(0);
        let series = query
            .series
            .iter()
            .map(|id| Series::gaps(id.clone(), range.points));
        let answer = HistoryAnswer::new(range, series.collect());
        *self.asked.lock().unwrap() = Some(query);
        self.has_history.then_some(answer)
    }

    async fn capabilities(&self) -> Capabilities {
        Capabilities::new(Vec::new(), None, false)
    }

    async fn block_devices(&self) -> BlockDevices {
        BlockDevices::new(None)
    }
}

/// One the hub follows, where nothing listens and nothing can be kept.
fn silent_machine() -> Remote {
    let machine = HubMachine {
        id: "phone".to_owned(),
        address: "127.0.0.1:1".parse().unwrap(),
        limit_bytes: 1_000_000,
    };
    Remote::new(&machine, Path::new("/dev/null"))
}

fn app(has_history: bool) -> (Router, Arc<FakeSource>) {
    let source = Arc::new(FakeSource {
        has_history,
        others: vec![Arc::new(silent_machine())],
        asked: Mutex::new(None),
    });
    let hosts = AllowedHosts::new("127.0.0.1".parse().unwrap());
    (router(source.clone(), hosts), source)
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: header::HeaderName) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
}

async fn send(method: Method, path: &str, host: &str) -> Answer {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, host)
        .body(Body::empty())
        .unwrap();
    let response = app(true).0.oneshot(request).await.unwrap();
    Answer {
        status: response.status(),
        headers: response.headers().clone(),
        body: to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    }
}

async fn fetch(path: &str) -> Answer {
    send(Method::GET, path, "127.0.0.1:8470").await
}

fn json(answer: &Answer) -> serde_json::Value {
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.header(header::CONTENT_TYPE), "application/json");
    serde_json::from_slice(&answer.body).unwrap()
}

#[tokio::test]
async fn answers_every_api_route_from_the_source() {
    assert_eq!(
        json(&fetch("/api/v1/status").await)["machine"]["name"],
        "fake"
    );
    let capabilities = json(&fetch("/api/v1/capabilities").await);
    assert_eq!(capabilities["schema"], "edgegauge.capabilities/v1");
    let blocks = json(&fetch("/api/v1/block-devices").await);
    assert_eq!(blocks["schema"], "edgegauge.block-devices/v1");
    let schema = json(&fetch("/api/v1/schema").await);
    for name in [
        "block-devices",
        "capabilities",
        "history",
        "plugin",
        "status",
    ] {
        assert!(schema[name]["$schema"].is_string(), "{name}");
    }
    let healthz = fetch("/healthz").await;
    assert_eq!(
        (healthz.status, healthz.body.as_slice()),
        (StatusCode::OK, &b"ok\n"[..])
    );
}

#[tokio::test]
async fn hands_the_history_query_to_the_source() {
    let (router, source) = app(true);
    let uri = "/api/v1/history?series=disks.used_bytes%3A%2F&series=cpu.usage_pct&period=1h";
    let request = Request::builder()
        .uri(uri)
        .header(header::HOST, "localhost");
    let response = router
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let asked = source.asked.lock().unwrap().clone().unwrap();
    assert_eq!(asked.series[0].to_string(), "disks.used_bytes:/");
    assert_eq!(asked.series.len(), 2);
}

#[tokio::test]
async fn refuses_a_bad_query_without_repeating_it() {
    for query in [
        "",
        "?series=%3Cscript%3E&period=1h",
        "?period=1h",
        "?series=%ff&period=1h",
    ] {
        let answer = fetch(&format!("/api/v1/history{query}")).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(answer.body, b"bad request\n", "{query}");
    }
}

#[tokio::test]
async fn says_when_there_is_no_history() {
    let request = Request::builder()
        .uri("/api/v1/history?series=cpu.usage_pct&period=1h")
        .header(header::HOST, "localhost");
    let response = app(false).0.oneshot(request.body(Body::empty()).unwrap());
    assert_eq!(
        response.await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

fn web_files(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path.ends_with("web/tests") {
                web_files(&path, found);
            }
        } else if !path
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b".")
        {
            found.push(path);
        }
    }
}

#[tokio::test]
async fn serves_every_file_of_the_page_as_it_is() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let mut files = Vec::new();
    web_files(&root, &mut files);
    assert!(files.len() >= 3, "{files:?}");
    for file in files {
        let url = format!("/{}", file.strip_prefix(&root).unwrap().display());
        let answer = fetch(&url).await;
        assert_eq!(answer.status, StatusCode::OK, "{url}");
        assert_eq!(answer.body, std::fs::read(&file).unwrap(), "{url}");
        assert!(!answer.header(header::CONTENT_TYPE).is_empty(), "{url}");
    }
    let page = fetch("/").await;
    assert_eq!(
        page.header(header::CONTENT_TYPE),
        "text/html; charset=utf-8"
    );
}

#[tokio::test]
async fn finds_nothing_outside_the_page() {
    for path in [
        "/nothing",
        "/../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/api/v1/nothing",
    ] {
        assert_eq!(fetch(path).await.status, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn takes_only_get_and_head() {
    for path in ["/", "/api/v1/status", "/nothing"] {
        for method in [Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS] {
            let answer = send(method.clone(), path, "localhost").await;
            assert_eq!(
                answer.status,
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} {path}"
            );
            assert_eq!(answer.header(header::ALLOW), "GET, HEAD");
        }
    }
    let head = send(Method::HEAD, "/api/v1/status", "localhost").await;
    assert_eq!((head.status, head.body.len()), (StatusCode::OK, 0));
}

#[tokio::test]
async fn refuses_a_wrong_host_before_anything_else() {
    for (method, path) in [(Method::GET, "/"), (Method::POST, "/api/v1/status")] {
        let answer = send(method, path, "example.com").await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        assert_eq!(answer.body, b"host not allowed\n");
    }
}

#[tokio::test]
async fn guards_every_answer_with_its_headers() {
    let cases = [
        ("/", "localhost", "no-cache"),
        ("/api/v1/status", "localhost", "no-store"),
        ("/api/v1/history", "localhost", "no-store"),
        ("/api/v1/status", "example.com", "no-store"),
        ("/healthz", "localhost", "no-store"),
    ];
    for (path, host, cache) in cases {
        let answer = send(Method::GET, path, host).await;
        assert_eq!(answer.header(header::CACHE_CONTROL), cache, "{path}");
        assert_eq!(answer.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
        let policy = answer.header(header::CONTENT_SECURITY_POLICY);
        assert!(policy.starts_with("default-src 'none'"), "{policy}");
        assert!(!policy.contains("unsafe"), "{policy}");
        assert!(
            !answer
                .headers
                .keys()
                .any(|k| k.as_str().starts_with("access-control"))
        );
    }
}

#[tokio::test]
async fn lists_its_own_machine_first_and_then_those_it_follows() {
    let list = json(&fetch("/api/v1/machines").await);
    assert_eq!(list["schema"], "edgegauge.machines/v1");
    let own = &list["machines"][0];
    assert_eq!((&own["id"], &own["name"]), (&json!(null), &json!("fake")));
    let phone = &list["machines"][1];
    assert_eq!(
        (&phone["id"], &phone["age_s"]),
        (&json!("phone"), &json!(null))
    );
}

#[tokio::test]
async fn answers_only_for_the_machines_it_follows() {
    let cases = [
        ("phone/status", StatusCode::SERVICE_UNAVAILABLE),
        ("phone/block-devices", StatusCode::SERVICE_UNAVAILABLE),
        (
            "phone/history?series=cpu.usage_pct&period=1h",
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        ("phone/history?period=1h", StatusCode::BAD_REQUEST),
        ("other/status", StatusCode::NOT_FOUND),
        ("other/history?period=1h", StatusCode::NOT_FOUND),
        ("..%2Fphone/status", StatusCode::NOT_FOUND),
    ];
    for (path, wanted) in cases {
        let answer = fetch(&format!("/api/v1/machines/{path}")).await;
        assert_eq!(answer.status, wanted, "{path}");
    }
}
