use std::sync::Mutex;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::{Instant, sleep};

use super::*;
use crate::api::{BlockDevices, Capabilities, HistoryAnswer, Status};
use crate::query::HistoryQuery;

struct FakeSource;

impl Source for FakeSource {
    async fn status(&self) -> Status {
        Status::default()
    }

    async fn history(&self, _: HistoryQuery) -> Option<HistoryAnswer> {
        None
    }

    async fn capabilities(&self) -> Capabilities {
        Capabilities::new(Vec::new(), None, false)
    }

    async fn block_devices(&self) -> BlockDevices {
        BlockDevices::new(None)
    }
}

/// A tailnet whose addresses the test sets. Every address of `127/8` is on the loopback.
#[derive(Clone, Default)]
struct FakeTailnet(Arc<Mutex<Vec<&'static str>>>);

impl FakeTailnet {
    fn set(&self, addresses: &[&'static str]) {
        *self.0.lock().unwrap() = addresses.to_vec();
    }
}

impl Addresses for FakeTailnet {
    fn current(&mut self) -> io::Result<BTreeSet<IpAddr>> {
        let addresses = self.0.lock().unwrap();
        Ok(addresses.iter().map(|a| a.parse().unwrap()).collect())
    }
}

fn service() -> Service<FakeSource> {
    Service {
        source: Arc::new(FakeSource),
        gate: Gate::new(connections::LIMITS),
    }
}

/// A port for one test alone while this lives: bound on `127.0.0.1` and not listening, so that the
/// servers under test take it on other addresses. A port let go at once could be given to another
/// test too, or become the source of a connection to itself; both made these tests fail.
///
/// Those addresses are of `127.0.7.0/24`, which these tests alone bind: a client that another test
/// binds to an address may get the same number, and then nothing can listen there for a minute.
struct Reserved {
    port: u16,
    _held: TcpSocket,
}

fn reserve() -> Reserved {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = socket.local_addr().unwrap().port();
    Reserved {
        port,
        _held: socket,
    }
}

/// The status line of `GET /healthz`, `None` when nothing listens there.
async fn get(address: &str, port: u16, host: &str) -> Option<String> {
    let mut stream = TcpStream::connect((address, port)).await.ok()?;
    let request = format!("GET /healthz HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.ok()?;
    answer.lines().next().map(str::to_owned)
}

/// Asks until the answer is the wanted one.
async fn until(address: &str, port: u16, wanted: Option<&str>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while get(address, port, "moto").await.as_deref() != wanted {
        assert!(Instant::now() < deadline, "{address}: not {wanted:?}");
        sleep(Duration::from_millis(5)).await;
    }
}

const OK: Option<&str> = Some("HTTP/1.1 200 OK");

/// The interface that has the fake tailnet's addresses.
const LOOPBACK: Side = Side {
    interface: "lo",
    this_machine: false,
};

/// Follows the fake tailnet until the returned guard is dropped.
fn following(tailnet: &FakeTailnet, port: u16) -> Open {
    let mut tailnet = tailnet.clone();
    let every = Duration::from_millis(5);
    Open(tokio::spawn(async move {
        follow(&mut tailnet, &[LOOPBACK], port, Arc::new(service()), every).await;
    }))
}

#[tokio::test]
async fn listens_when_an_address_appears_and_stops_when_it_leaves() {
    let (tailnet, reserved) = (FakeTailnet::default(), reserve());
    let port = reserved.port;
    let _following = following(&tailnet, port);
    sleep(Duration::from_millis(30)).await;
    assert_eq!(get("127.0.7.2", port, "moto").await, None);
    tailnet.set(&["127.0.7.2"]);
    until("127.0.7.2", port, OK).await;
    assert_eq!(get("127.0.0.1", port, "moto").await, None, "no wildcard");
    tailnet.set(&["127.0.7.3"]);
    until("127.0.7.3", port, OK).await;
    until("127.0.7.2", port, None).await;
    tailnet.set(&[]);
    until("127.0.7.3", port, None).await;
    tailnet.set(&["127.0.7.3"]);
    until("127.0.7.3", port, OK).await;
}

#[tokio::test]
async fn answers_each_address_for_its_own_names() {
    let (tailnet, reserved) = (FakeTailnet::default(), reserve());
    let port = reserved.port;
    tailnet.set(&["127.0.7.2", "127.0.7.3"]);
    let _following = following(&tailnet, port);
    until("127.0.7.2", port, OK).await;
    until("127.0.7.3", port, OK).await;
    for host in ["moto.tail1.ts.net", "127.0.7.2"] {
        assert_eq!(get("127.0.7.2", port, host).await.as_deref(), OK, "{host}");
    }
    let foreign = get("127.0.7.2", port, "example.com").await;
    assert_eq!(foreign.as_deref(), Some("HTTP/1.1 403 Forbidden"));
}

#[tokio::test]
async fn passes_over_an_address_that_is_already_gone() {
    let (tailnet, reserved) = (FakeTailnet::default(), reserve());
    let port = reserved.port;
    // TEST-NET-1: on no interface.
    tailnet.set(&["192.0.2.1", "127.0.7.2"]);
    let _following = following(&tailnet, port);
    until("127.0.7.2", port, OK).await;
}

/// A tailnet that cannot be asked.
struct BrokenTailnet;

impl Addresses for BrokenTailnet {
    fn current(&mut self) -> io::Result<BTreeSet<IpAddr>> {
        Err(io::Error::other("no netlink"))
    }
}

#[test]
fn keeps_what_is_open_when_the_addresses_cannot_be_read() {
    assert_eq!(read(&mut BrokenTailnet), None);
    assert_eq!(read(&mut FakeTailnet::default()), Some(BTreeSet::new()));
}

#[test]
fn remembers_what_it_has_said() {
    let address: IpAddr = "127.0.7.2".parse().unwrap();
    let mut following = Following::default();
    following.say_waiting(&BTreeSet::new());
    assert!(
        following.waiting,
        "said, and not again until there is an address"
    );
    following.say_waiting(&BTreeSet::from([address]));
    assert!(!following.waiting);
    following.not_had(address, &io::Error::from(ErrorKind::AddrNotAvailable));
    assert!(following.taken.is_empty(), "it only left");
    following.not_had(address, &io::Error::from(ErrorKind::AddrInUse));
    assert!(following.taken.contains(&address));
    following.close_gone(&BTreeSet::new());
    assert!(
        following.taken.is_empty(),
        "to be said again if it comes back"
    );
}

#[tokio::test]
async fn keeps_looking_while_another_program_holds_the_port() {
    let reserved = reserve();
    let port = reserved.port;
    let taken = std::net::TcpListener::bind(("127.0.7.2", port)).unwrap();
    let tailnet = FakeTailnet::default();
    tailnet.set(&["127.0.7.2", "127.0.7.3"]);
    let _following = following(&tailnet, port);
    until("127.0.7.3", port, OK).await;
    sleep(Duration::from_millis(30)).await;
    assert_eq!(get("127.0.7.3", port, "moto").await.as_deref(), OK);
    drop(taken);
    until("127.0.7.2", port, OK).await;
}

#[tokio::test]
async fn takes_a_given_address_at_once_and_a_tailnet_one_later() {
    let one = Listen::One("127.0.0.1".parse().unwrap());
    assert!(matches!(Door::at(one, 0).await, Ok(Door::Open(_))));
    let tailnet = Door::at(Listen::Tailnet, 8470).await;
    assert!(matches!(tailnet, Ok(Door::Tailnet(8470))));
    let gone = Listen::One("192.0.2.1".parse().unwrap());
    let error = Door::at(gone, 0).await.unwrap_err().to_string();
    assert!(error.starts_with("listen on 192.0.2.1:0: "), "{error}");
}

/// Both sides of an address have the same port, and each takes only what arrives on its interface.
#[tokio::test]
async fn listens_on_an_address_once_for_each_interface() {
    let reserved = reserve();
    let address = SocketAddr::new("127.0.7.4".parse().unwrap(), reserved.port);
    let _loopback = bind(address, Some("lo")).unwrap();
    let error = bind(address, None).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AddrInUse);
    let error = bind(address, Some("absent0")).unwrap_err();
    assert!(error.to_string().contains("No such device"), "{error}");
}

/// What a client does not read waits in the kernel, in the service's memory.
#[tokio::test]
async fn keeps_little_of_an_unread_answer_in_the_kernel() {
    let listener = bind("127.0.0.1:0".parse().unwrap(), None).unwrap();
    let address = listener.local_addr().unwrap();
    let _client = TcpStream::connect(address).await.unwrap();
    let (accepted, _) = listener.accept().await.unwrap();
    let accepted = TcpSocket::from_std_stream(accepted.into_std().unwrap());
    // The kernel answers with double what was asked for, for its own bookkeeping.
    assert_eq!(accepted.send_buffer_size().unwrap(), 2 * SEND_BUFFER);
}
