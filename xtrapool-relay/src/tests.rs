use super::*;
use limits::Key;
use std::net::{IpAddr, Ipv4Addr};
use tokio::io::{AsyncBufReadExt, BufReader};

fn v4(a: u8, b: u8, c: u8, d: u8) -> Key {
    key_of(IpAddr::V4(Ipv4Addr::new(a, b, c, d)))
}

fn args(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

#[test]
fn one_address_cannot_take_every_place() {
    let mut limits = Limits::new(3, 100, 5);
    let t = Instant::now();
    let (greedy, other) = (v4(203, 0, 113, 7), v4(198, 51, 100, 9));
    for _ in 0..3 {
        assert_eq!(limits.admit(greedy, t), Ok(()));
    }
    assert_eq!(limits.admit(greedy, t), Err(Refusal::PerAddress));
    // The others still get in, up to the total.
    assert_eq!(limits.admit(other, t), Ok(()));
    assert_eq!(limits.admit(other, t), Ok(()));
    assert_eq!(limits.admit(other, t), Err(Refusal::Full));
    assert_eq!(
        (limits.open(), limits.addresses(), limits.refused()),
        (5, 2, 2)
    );
    // A place freed by the greedy address is a place again.
    limits.release(greedy);
    assert_eq!(limits.admit(other, t), Ok(()));
    assert_eq!(limits.open(), 5);
}

#[test]
fn new_connections_per_minute() {
    let mut limits = Limits::new(100, 4, 100);
    let t = Instant::now();
    let k = v4(203, 0, 113, 7);
    for _ in 0..4 {
        assert_eq!(limits.admit(k, t), Ok(()));
        limits.release(k);
    }
    // Nothing is open any more, but the minute is used up; refused attempts count too.
    assert_eq!(
        limits.admit(k, t + Duration::from_secs(10)),
        Err(Refusal::TooFast)
    );
    assert_eq!(
        limits.admit(k, t + Duration::from_secs(59)),
        Err(Refusal::TooFast)
    );
    assert_eq!(limits.admit(k, t + Duration::from_secs(61)), Ok(()));
    assert_eq!(limits.open(), 1);
}

#[test]
fn release_never_goes_below_zero_and_old_addresses_are_forgotten() {
    let mut limits = Limits::new(2, 10, 10);
    let t = Instant::now();
    let (a, b) = (v4(10, 0, 0, 1), v4(10, 0, 0, 2));
    limits.release(a); // never admitted
    assert_eq!(limits.admit(a, t), Ok(()));
    limits.release(a);
    limits.release(a);
    assert_eq!(limits.open(), 0);
    assert_eq!(limits.admit(b, t), Ok(()));
    limits.forget_old(t + Duration::from_secs(120));
    // "a" has nothing open: forgotten. "b" is still connected: kept, and still counted.
    assert_eq!(limits.addresses(), 1);
    assert_eq!(limits.admit(b, t + Duration::from_secs(120)), Ok(()));
    assert_eq!(
        limits.admit(b, t + Duration::from_secs(120)),
        Err(Refusal::PerAddress)
    );
}

#[test]
fn what_counts_as_one_address() {
    // An IPv4 miner seen through an IPv6 socket is the same miner.
    assert_eq!(
        key_of("::ffff:203.0.113.7".parse().unwrap()),
        v4(203, 0, 113, 7)
    );
    assert_ne!(v4(203, 0, 113, 7), v4(203, 0, 113, 8));
    // IPv6: a whole /64 is one address.
    let a = key_of("2001:db8:1:2::1".parse().unwrap());
    assert_eq!(
        a,
        key_of("2001:db8:1:2:ffff:ffff:ffff:ffff".parse().unwrap())
    );
    assert_ne!(a, key_of("2001:db8:1:3::1".parse().unwrap()));
}

#[test]
fn options() {
    let cfg = parse_args(&args("--route 0.0.0.0:3344=192.168.0.50:3344,proxy --route 0.0.0.0:3345=192.168.0.50:3345 --max-per-address 8 --idle 90")).unwrap();
    assert_eq!(cfg.routes.len(), 2);
    assert!(cfg.routes[0].proxy && !cfg.routes[1].proxy);
    assert_eq!(cfg.routes[1].upstream, "192.168.0.50:3345".parse().unwrap());
    assert_eq!(
        (cfg.max_per_address, cfg.new_per_minute, cfg.max_connections),
        (8, 120, 2000)
    );
    assert_eq!(cfg.idle, Duration::from_secs(90));

    for bad in [
        "",                                                                              // no route
        "--route 0.0.0.0:3344",                       // no upstream
        "--route 0.0.0.0:3344=pool.example:3344",     // a name, not an address
        "--route 0.0.0.0:3344=192.168.0.50",          // no port
        "--route 0.0.0.0:3344=0.0.0.0:3344",          // not the pool's address
        "--route 0.0.0.0:3344=192.168.0.50:3344,tls", // unknown word
        "--route 0.0.0.0:3344=192.168.0.50:3344 --route 0.0.0.0:3344=192.168.0.50:3345", // same port twice
        "--route 0.0.0.0:3344=127.0.0.1:3344",                                           // itself
        "--route 0.0.0.0:3344=192.168.0.50:3344 --max-per-address 0",
        "--route 0.0.0.0:3344=192.168.0.50:3344 --idle 5",
        "--route 0.0.0.0:3344=192.168.0.50:3344 --idle",
        "--route 0.0.0.0:3344=192.168.0.50:3344 --frobnicate 1",
    ] {
        assert!(parse_args(&args(bad)).is_err(), "accepted: {bad}");
    }
}

#[test]
fn the_proxy_line() {
    let line = proxy_line(
        "203.0.113.7:51000".parse().unwrap(),
        "192.0.2.10:3344".parse().unwrap(),
    );
    assert_eq!(line, "PROXY TCP4 203.0.113.7 192.0.2.10 51000 3344\r\n");
    let line = proxy_line(
        "[::ffff:203.0.113.7]:51000".parse().unwrap(),
        "[::ffff:192.0.2.10]:3344".parse().unwrap(),
    );
    assert_eq!(line, "PROXY TCP4 203.0.113.7 192.0.2.10 51000 3344\r\n");
    let line = proxy_line(
        "[2001:db8::7]:51000".parse().unwrap(),
        "[2001:db8::10]:3344".parse().unwrap(),
    );
    assert_eq!(line, "PROXY TCP6 2001:db8::7 2001:db8::10 51000 3344\r\n");
    assert_eq!(
        proxy_line(
            "[2001:db8::7]:51000".parse().unwrap(),
            "192.0.2.10:3344".parse().unwrap()
        ),
        "PROXY UNKNOWN\r\n"
    );
}

// ---- With real sockets, on the loopback ---------------------------------------------------

/// A stand-in for the pool: answers every line with "echo <line>".
async fn echo_pool() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if write
                        .write_all(format!("echo {line}\n").as_bytes())
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    });
    at
}

async fn free_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
}

async fn start_relay(extra: &str, upstream: SocketAddr, proxy: bool) -> SocketAddr {
    let listen = free_port().await;
    let route = format!("{listen}={upstream}{}", if proxy { ",proxy" } else { "" });
    let cfg = parse_args(&args(&format!("--route {route} {extra}"))).unwrap();
    tokio::spawn(async move { run(cfg).await.unwrap() });
    for _ in 0..100 {
        if TcpStream::connect(listen).await.is_ok() {
            // that probe used one place for an instant; let the relay release it
            sleep(Duration::from_millis(50)).await;
            return listen;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the relay does not listen");
}

async fn ask(stream: &mut TcpStream, line: &str) -> Option<String> {
    stream
        .write_all(format!("{line}\n").as_bytes())
        .await
        .ok()?;
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match timeout(Duration::from_secs(2), stream.read(&mut byte)).await {
            Ok(Ok(1)) if byte[0] == b'\n' => return String::from_utf8(answer).ok(),
            Ok(Ok(1)) => answer.push(byte[0]),
            _ => return None,
        }
    }
}

#[tokio::test]
async fn bytes_go_both_ways_and_the_pool_sees_the_miner() {
    let pool = echo_pool().await;
    let plain = start_relay("--new-per-minute 1000", pool, false).await;
    let mut miner = TcpStream::connect(plain).await.unwrap();
    assert_eq!(
        ask(&mut miner, "{\"id\":1,\"method\":\"mining.subscribe\"}")
            .await
            .as_deref(),
        Some("echo {\"id\":1,\"method\":\"mining.subscribe\"}")
    );
    assert_eq!(
        ask(&mut miner, "second").await.as_deref(),
        Some("echo second")
    );

    let with_proxy = start_relay("--new-per-minute 1000", pool, true).await;
    let mut miner = TcpStream::connect(with_proxy).await.unwrap();
    let port = miner.local_addr().unwrap().port();
    // The pool (here: the echo) received the PROXY line first, with the miner's address and port.
    let first = ask(&mut miner, "hello").await.unwrap();
    assert_eq!(
        first,
        format!(
            "echo PROXY TCP4 127.0.0.1 127.0.0.1 {port} {}",
            with_proxy.port()
        )
    );
    assert_eq!(
        ask(&mut miner, "again").await.as_deref(),
        Some("echo hello")
    );
}

#[tokio::test]
async fn the_limit_per_address_is_enforced_on_real_connections() {
    let pool = echo_pool().await;
    let relay = start_relay("--max-per-address 3 --new-per-minute 1000", pool, false).await;
    let mut kept = Vec::new();
    for i in 0..3 {
        let mut miner = TcpStream::connect(relay).await.unwrap();
        assert_eq!(
            ask(&mut miner, &format!("m{i}")).await,
            Some(format!("echo m{i}"))
        );
        kept.push(miner);
    }
    // The fourth is accepted by the system, then closed by the relay without a byte.
    let mut fourth = TcpStream::connect(relay).await.unwrap();
    assert_eq!(ask(&mut fourth, "m3").await, None);
    // The three first ones are not disturbed.
    assert_eq!(
        ask(&mut kept[0], "still").await.as_deref(),
        Some("echo still")
    );
    // One leaves: its place is free again.
    drop(kept.pop());
    sleep(Duration::from_millis(100)).await;
    let mut next = TcpStream::connect(relay).await.unwrap();
    assert_eq!(ask(&mut next, "next").await.as_deref(), Some("echo next"));
}

#[tokio::test]
async fn too_many_new_connections_per_minute() {
    let pool = echo_pool().await;
    // The probe of start_relay counts as one: 1 + 4 allowed, the next refused.
    let relay = start_relay("--new-per-minute 5", pool, false).await;
    for i in 0..4 {
        let mut miner = TcpStream::connect(relay).await.unwrap();
        assert_eq!(
            ask(&mut miner, &format!("m{i}")).await,
            Some(format!("echo m{i}"))
        );
    }
    sleep(Duration::from_millis(100)).await;
    let mut late = TcpStream::connect(relay).await.unwrap();
    assert_eq!(ask(&mut late, "late").await, None);
}

#[tokio::test]
async fn a_silent_connection_is_closed_and_a_dead_pool_frees_the_place() {
    let pool = echo_pool().await;
    let mut cfg = parse_args(&args(
        "--route 127.0.0.2:1=192.0.2.1:1 --max-per-address 1 --new-per-minute 1000",
    ))
    .unwrap();
    let listen = free_port().await;
    cfg.routes[0].listen = listen;
    cfg.routes[0].upstream = pool;
    cfg.idle = Duration::from_millis(300); // shorter than the option allows, for the test
    tokio::spawn(async move { run(cfg).await.unwrap() });
    sleep(Duration::from_millis(100)).await;

    let mut miner = TcpStream::connect(listen).await.unwrap();
    assert_eq!(
        ask(&mut miner, "alive").await.as_deref(),
        Some("echo alive")
    );
    sleep(Duration::from_millis(600)).await;
    // Closed for silence: the place (there is only one) is free for another connection.
    assert_eq!(ask(&mut miner, "too late").await, None);
    let mut other = TcpStream::connect(listen).await.unwrap();
    assert_eq!(
        ask(&mut other, "other").await.as_deref(),
        Some("echo other")
    );
    drop(other);
    sleep(Duration::from_millis(100)).await;

    // A pool that refuses the connection: the miner is closed at once, and the place is free.
    let dead = free_port().await; // nothing listens there
    let mut cfg = parse_args(&args(
        "--route 127.0.0.2:1=192.0.2.1:1 --max-per-address 1 --new-per-minute 1000",
    ))
    .unwrap();
    let listen = free_port().await;
    cfg.routes[0].listen = listen;
    cfg.routes[0].upstream = dead;
    tokio::spawn(async move { run(cfg).await.unwrap() });
    sleep(Duration::from_millis(100)).await;
    for _ in 0..3 {
        let mut miner = TcpStream::connect(listen).await.unwrap();
        assert_eq!(ask(&mut miner, "anyone?").await, None);
    }
}
