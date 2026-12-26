use axum::routing::get;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpSocket;

use super::*;

const BIG: usize = 8 << 20;
const SHORT: Limits = Limits {
    total: 3,
    per_client: 2,
    header: Duration::from_millis(300),
    life: Duration::from_millis(600),
    grace: Duration::from_millis(600),
};

/// A server of one small and one large answer, held to `limits`.
async fn server(limits: Limits) -> std::net::SocketAddr {
    server_for(limits, Clients::ByAddress).await
}

async fn server_for(limits: Limits, clients: Clients) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new()
        .route("/", get(async || "ok"))
        .route("/big", get(async || vec![b'x'; BIG]));
    tokio::spawn(serve(listener, router, Gate::new(limits), clients));
    address
}

/// A connection from an address of `127/8`, that takes little before it is read.
async fn from(client: &str, server: std::net::SocketAddr) -> TcpStream {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(4096).unwrap();
    socket.bind(format!("{client}:0").parse().unwrap()).unwrap();
    socket.connect(server).await.unwrap()
}

/// What comes until the server closes; `None` if it does not within `patience`.
async fn rest(stream: &mut TcpStream, patience: Duration) -> Option<Vec<u8>> {
    let mut answer = Vec::new();
    // A reset ends the answer too: the bytes before it stay.
    let read = timeout(patience, stream.read_to_end(&mut answer)).await;
    read.is_ok().then_some(answer)
}

/// Whether a request on a new connection is answered.
async fn gets_in(client: &str, server: std::net::SocketAddr) -> bool {
    let mut stream = from(client, server).await;
    let request = "GET / HTTP/1.1\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(request.as_bytes()).await;
    rest(&mut stream, Duration::from_secs(2))
        .await
        .is_some_and(|answer| answer.starts_with(b"HTTP/1.1 200"))
}

#[tokio::test]
async fn closes_a_connection_that_does_not_finish_or_start_a_request() {
    let server = server(SHORT).await;
    for sent in ["GET / HTTP/1.1\r\n", ""] {
        let mut stream = from("127.0.0.1", server).await;
        stream.write_all(sent.as_bytes()).await.unwrap();
        let started = Instant::now();
        assert!(
            rest(&mut stream, Duration::from_secs(5)).await.is_some(),
            "{sent:?}"
        );
        assert!(started.elapsed() >= SHORT.header, "{sent:?}");
    }
}

#[tokio::test]
async fn keeps_a_share_for_each_client_and_a_place_for_the_next() {
    let server = server(SHORT).await;
    let mut held = Vec::new();
    for _ in 0..5 {
        held.push(from("127.0.0.2", server).await);
    }
    assert!(!gets_in("127.0.0.2", server).await, "over its share");
    assert!(gets_in("127.0.0.3", server).await, "another client");
    held.push(from("127.0.0.3", server).await);
    assert!(!gets_in("127.0.0.4", server).await, "over the total");
}

#[tokio::test]
async fn gives_this_machine_one_share_whatever_address_it_shows() {
    let server = server_for(SHORT, Clients::One).await;
    let _held = [
        from("127.0.0.2", server).await,
        from("127.0.0.3", server).await,
    ];
    assert!(!gets_in("127.0.0.4", server).await);
}

#[tokio::test]
async fn gives_a_place_back_when_a_connection_ends() {
    let gate = Gate::new(SHORT);
    let client = "127.0.0.9".parse().unwrap();
    let both = [gate.enter(client), gate.enter(client)];
    assert!(both.iter().all(Option::is_some) && gate.enter(client).is_none());
    drop(both);
    assert!(gate.enter(client).is_some());
    assert!(gate.open().by_client.is_empty(), "nothing kept of a client");
}

#[tokio::test]
async fn cuts_a_client_that_does_not_read_its_answer() {
    let server = server(SHORT).await;
    let mut stream = from("127.0.0.1", server).await;
    let request = "GET /big HTTP/1.1\r\n\r\n";
    stream.write_all(request.as_bytes()).await.unwrap();
    sleep(SHORT.life + SHORT.grace + Duration::from_millis(500)).await;
    let answer = rest(&mut stream, Duration::from_secs(5))
        .await
        .expect("closed");
    assert!(answer.len() < BIG, "the whole answer waited for it");
}

#[tokio::test]
async fn lets_a_reader_that_takes_its_time_have_the_whole_answer() {
    let server = server(SHORT).await;
    let mut stream = from("127.0.0.1", server).await;
    let request = "GET /big HTTP/1.1\r\n\r\n";
    stream.write_all(request.as_bytes()).await.unwrap();
    // Past the life of the connection, within its grace.
    sleep(SHORT.life + Duration::from_millis(100)).await;
    let answer = rest(&mut stream, Duration::from_secs(5))
        .await
        .expect("closed");
    assert!(answer.len() > BIG, "cut after {} bytes", answer.len());
}

#[tokio::test]
async fn ends_an_old_connection_after_the_answer_it_is_on() {
    let limits = Limits {
        header: Duration::from_secs(5),
        ..SHORT
    };
    let server = server(limits).await;
    let mut stream = from("127.0.0.1", server).await;
    let started = Instant::now();
    assert!(rest(&mut stream, Duration::from_secs(5)).await.is_some());
    let lived = started.elapsed();
    assert!(lived >= limits.life && lived < limits.header, "{lived:?}");
}
