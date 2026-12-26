//! Asks another machine's agent over HTTP. Its answers are not trusted: each has a size and a time.

use std::fmt::Debug;
use std::future::Future;
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::pin::Pin;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

/// 16 series of 1000 points in three columns take about 1 MB.
const MAX_ANSWER_BYTES: usize = 4_000_000;
const TIMEOUT: Duration = Duration::from_secs(4);

pub type Answer<'a> = Pin<Box<dyn Future<Output = io::Result<Vec<u8>>> + Send + 'a>>;

/// Where a machine's answers come from: its agent, or a fake in tests.
pub trait Fetch: Debug + Send + Sync {
    /// The body of a `GET` of this path, with its query.
    fn get<'a>(&'a self, path: &'a str) -> Answer<'a>;
}

/// The agent at one address.
#[derive(Debug)]
pub struct Http(pub SocketAddr);

impl Fetch for Http {
    fn get<'a>(&'a self, path: &'a str) -> Answer<'a> {
        Box::pin(async move {
            let late = |_| io::Error::from(ErrorKind::TimedOut);
            tokio::time::timeout(TIMEOUT, get(self.0, path))
                .await
                .map_err(late)?
        })
    }
}

async fn get(address: SocketAddr, path: &str) -> io::Result<Vec<u8>> {
    let stream = TcpStream::connect(address).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(io::Error::other)?;
    let connection = tokio::spawn(connection);
    let request = Request::get(path)
        .header(header::HOST, address.to_string())
        .body(Body::empty())
        .map_err(io::Error::other)?;
    let answer = sender.send_request(request).await;
    let body = async {
        let answer = answer.map_err(io::Error::other)?;
        if answer.status() != StatusCode::OK {
            let text = format!("HTTP {}, expected 200", answer.status().as_u16());
            return Err(io::Error::other(text));
        }
        let body = Body::new(answer.into_body());
        let bytes = to_bytes(body, MAX_ANSWER_BYTES).await;
        bytes.map(|b| b.to_vec()).map_err(io::Error::other)
    };
    let body = body.await;
    connection.abort();
    body
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// An agent that gives this answer, whatever it is asked.
    async fn agent(answer: String) -> Http {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 1024]).await;
            let _ = stream.write_all(answer.as_bytes()).await;
        });
        Http(address)
    }

    fn http(status: &str, body: &str) -> String {
        let length = body.len();
        format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{body}")
    }

    #[tokio::test]
    async fn gives_the_body_of_a_good_answer_only() {
        let good = agent(http("200 OK", "figures")).await;
        assert_eq!(good.get("/api/v1/status").await.unwrap(), b"figures");
        let bad = agent(http("503 Service Unavailable", "no")).await;
        let error = bad.get("/").await.unwrap_err().to_string();
        assert_eq!(error, "HTTP 503, expected 200");
    }

    #[tokio::test]
    async fn refuses_an_answer_that_is_too_long() {
        let long = agent(http("200 OK", &"x".repeat(MAX_ANSWER_BYTES + 1))).await;
        assert!(long.get("/").await.is_err());
    }
}
