//! The HTTP side. It only reads: `GET` and `HEAD`, for the names the machine is known by, with no
//! CORS header, so that no other site's page can read an answer.

mod assets;
pub mod connections;
mod hosts;

use std::future::Future;
use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};

use crate::api::{
    BlockDevices, Capabilities, HistoryAnswer, MachineSummary, Machines, MachinesSchema, Status,
};
use crate::hub::Remote;
use crate::query::HistoryQuery;
pub use hosts::AllowedHosts;

/// The page loads its own files and calls its own API, nothing else.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
img-src 'self'; font-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; \
form-action 'none'; frame-ancestors 'none'";

/// Where the server gets its answers: the agent, the fixtures of `--demo`, or a fake in tests.
pub trait Source: Send + Sync + 'static {
    fn status(&self) -> impl Future<Output = Status> + Send;
    /// `None`: there is no history to ask.
    fn history(&self, query: HistoryQuery) -> impl Future<Output = Option<HistoryAnswer>> + Send;
    fn capabilities(&self) -> impl Future<Output = Capabilities> + Send;
    fn block_devices(&self) -> impl Future<Output = BlockDevices> + Send;
    /// The other machines a hub answers for.
    fn others(&self) -> &[Arc<Remote>] {
        &[]
    }
}

/// Every route of the agent.
pub fn router<S: Source>(source: Arc<S>, hosts: AllowedHosts) -> Router {
    Router::new()
        .route("/api/v1/status", get(status::<S>))
        .route("/api/v1/history", get(history::<S>))
        .route("/api/v1/capabilities", get(capabilities::<S>))
        .route("/api/v1/block-devices", get(block_devices::<S>))
        .route("/api/v1/machines", get(machines::<S>))
        .route("/api/v1/machines/{id}/status", get(other_status::<S>))
        .route("/api/v1/machines/{id}/history", get(other_history::<S>))
        .route(
            "/api/v1/machines/{id}/block-devices",
            get(other_block_devices::<S>),
        )
        .route("/api/v1/schema", get(schema))
        .route("/healthz", get(healthz))
        .fallback(asset)
        .with_state(source)
        .layer(middleware::from_fn_with_state(Arc::new(hosts), guard))
        .layer(middleware::from_fn(secure_headers))
}

async fn guard(State(hosts): State<Arc<AllowedHosts>>, request: Request, next: Next) -> Response {
    if !hosts.accepts(&request) {
        return (StatusCode::FORBIDDEN, "host not allowed\n").into_response();
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        let allow = [(header::ALLOW, "GET, HEAD")];
        let status = StatusCode::METHOD_NOT_ALLOWED;
        return (status, allow, "method not allowed\n").into_response();
    }
    next.run(request).await
}

async fn secure_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let live = path.starts_with("/api/") || path == "/healthz";
    let mut response = next.run(request).await;
    // The page is embedded in the agent, so a browser must ask again after an update.
    let cache = if live { "no-store" } else { "no-cache" };
    let added = [
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, cache),
    ];
    for (name, value) in added {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn status<S: Source>(State(source): State<Arc<S>>) -> Json<Status> {
    Json(source.status().await)
}

async fn capabilities<S: Source>(State(source): State<Arc<S>>) -> Json<Capabilities> {
    Json(source.capabilities().await)
}

async fn block_devices<S: Source>(State(source): State<Arc<S>>) -> Json<BlockDevices> {
    Json(source.block_devices().await)
}

type Pairs = Result<Query<Vec<(String, String)>>, QueryRejection>;

fn history_query(pairs: Pairs) -> Result<HistoryQuery, StatusCode> {
    let query = pairs.ok().and_then(|Query(p)| HistoryQuery::parse(&p).ok());
    query.ok_or(StatusCode::BAD_REQUEST)
}

/// The words for an answer that is not there.
fn refusal(status: StatusCode) -> Response {
    let text = match status {
        StatusCode::BAD_REQUEST => "bad request\n",
        StatusCode::NOT_FOUND => "not found\n",
        _ => "unavailable\n",
    };
    (status, text).into_response()
}

async fn history<S: Source>(State(source): State<Arc<S>>, pairs: Pairs) -> Response {
    let query = match history_query(pairs) {
        Ok(query) => query,
        Err(status) => return refusal(status),
    };
    match source.history(query).await {
        Some(answer) => Json(answer).into_response(),
        None => refusal(StatusCode::SERVICE_UNAVAILABLE),
    }
}

async fn machines<S: Source>(State(source): State<Arc<S>>) -> Json<Machines> {
    let own = source.status().await;
    let own = MachineSummary {
        id: None,
        name: own.machine.name,
        kind: Some(own.machine.kind),
        state: Some(own.state),
        age_s: Some(0),
    };
    let others = source.others().iter().map(|other| other.summary());
    Json(Machines {
        schema: MachinesSchema::V1,
        machines: std::iter::once(own).chain(others).collect(),
    })
}

/// A name the hub does not follow gets the answer of a path that is not there.
fn other<'a, S: Source>(source: &'a S, id: &str) -> Result<&'a Remote, StatusCode> {
    let found = source.others().iter().find(|other| other.id() == id);
    found.map(Arc::as_ref).ok_or(StatusCode::NOT_FOUND)
}

/// `Age` says how long ago the figures were true: they are kept while the machine is silent.
async fn other_status<S: Source>(State(source): State<Arc<S>>, Path(id): Path<String>) -> Response {
    let known = match other(&*source, &id) {
        Ok(machine) => machine.status().await,
        Err(status) => return refusal(status),
    };
    let Some(known) = known else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE);
    };
    let age = [(header::AGE, known.age_s.to_string())];
    (age, Json(known.status)).into_response()
}

async fn other_history<S: Source>(
    State(source): State<Arc<S>>,
    Path(id): Path<String>,
    pairs: Pairs,
) -> Response {
    let answer = async {
        let machine = other(&*source, &id)?;
        let answer = machine.history(history_query(pairs)?).await;
        answer.ok_or(StatusCode::SERVICE_UNAVAILABLE)
    };
    answer.await.map(Json).map_err(refusal).into_response()
}

async fn other_block_devices<S: Source>(
    State(source): State<Arc<S>>,
    Path(id): Path<String>,
) -> Response {
    let answer = async {
        let answer = other(&*source, &id)?.block_devices().await;
        answer.ok_or(StatusCode::SERVICE_UNAVAILABLE)
    };
    answer.await.map(Json).map_err(refusal).into_response()
}

async fn schema() -> Json<serde_json::Map<String, serde_json::Value>> {
    let documents = crate::schema::documents();
    Json(
        documents
            .into_iter()
            .map(|(name, s)| (name.to_owned(), s))
            .collect(),
    )
}

async fn healthz() -> &'static str {
    "ok\n"
}

/// The page's files, looked up by exact name: no path reaches the file system.
async fn asset(uri: Uri) -> Response {
    match assets::find(uri.path()) {
        Some(file) => ([(header::CONTENT_TYPE, file.content_type)], file.body).into_response(),
        None => (StatusCode::NOT_FOUND, "not found\n").into_response(),
    }
}

#[cfg(test)]
mod tests;
