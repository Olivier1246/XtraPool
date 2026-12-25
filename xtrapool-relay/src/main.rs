//! xtrapool-relay: the miners' ports of a pool that runs on another machine.
//!
//! Some pools of XtraPool run beside their node and their wallet, on a machine of the
//! operator's local network, so that no key ever sits on the public server (Canary:
//! installation/canary/). Their miners speak a plain TCP line protocol. This program is the
//! public end: it listens on the miners' ports of the pool server and carries every
//! connection, byte for byte, to the pool through the WireGuard tunnel.
//!
//! It is the only place that sees the miners' own addresses (the gateway of the local
//! network replaces them with its own), so the limits per address are enforced here:
//!   - connections open at the same time from one address;
//!   - new connections per minute from one address;
//!   - connections open in all.
//!
//! With ",proxy" on a route, the first line sent to the pool is
//! "PROXY TCP4 <miner> <relay> <port> <port>", so that the pool's journal names the miner.
//!
//! It reads nothing of what the miners and the pool say to each other, holds no secret and
//! writes no file.

mod limits;

use limits::{key_of, Limits, Refusal};
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

const USAGE: &str = "\
xtrapool-relay --route LISTEN=UPSTREAM[,proxy] [--route ...] [options]

  --route LISTEN=UPSTREAM[,proxy]
                        LISTEN: address and port the miners reach (0.0.0.0:3344).
                        UPSTREAM: address and port of the pool (192.168.0.50:3344).
                        ,proxy: start every connection to the pool with a PROXY line
                        (the pool must expect it). Repeatable
  --max-per-address N   connections open at the same time from one address (default 64)
  --new-per-minute N    new connections per minute from one address (default 120)
  --max-connections N   connections open in all (default 2000)
  --idle SECONDS        a connection with no byte either way for this long is closed
                        (default 600)
  --connect-timeout S   time allowed to reach the pool (default 5)
  --check               read the options, print what would be served, and stop
  -h, --help            this help
";

#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub listen: SocketAddr,
    pub upstream: SocketAddr,
    pub proxy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub routes: Vec<Route>,
    pub max_per_address: usize,
    pub new_per_minute: u32,
    pub max_connections: usize,
    pub idle: Duration,
    pub connect_timeout: Duration,
    pub check: bool,
}

pub fn parse_route(text: &str) -> Result<Route, String> {
    let (listen, rest) = text
        .split_once('=')
        .ok_or_else(|| format!("--route {text}: LISTEN=UPSTREAM expected"))?;
    let (upstream, proxy) = match rest.split_once(',') {
        Some((upstream, "proxy")) => (upstream, true),
        Some((_, other)) => {
            return Err(format!(
                "--route {text}: unknown word \"{other}\" (only \"proxy\")"
            ))
        }
        None => (rest, false),
    };
    let listen: SocketAddr = listen
        .parse()
        .map_err(|_| format!("--route {text}: \"{listen}\" is not ADDRESS:PORT"))?;
    let upstream: SocketAddr = upstream
        .parse()
        .map_err(|_| format!("--route {text}: \"{upstream}\" is not ADDRESS:PORT"))?;
    if listen.port() == 0 || upstream.port() == 0 {
        return Err(format!("--route {text}: port 0"));
    }
    if upstream.ip().is_unspecified() {
        return Err(format!(
            "--route {text}: the pool's own address is needed, not {}",
            upstream.ip()
        ));
    }
    Ok(Route {
        listen,
        upstream,
        proxy,
    })
}

pub fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut cfg = Config {
        routes: Vec::new(),
        max_per_address: 64,
        new_per_minute: 120,
        max_connections: 2000,
        idle: Duration::from_secs(600),
        connect_timeout: Duration::from_secs(5),
        check: false,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--check" {
            cfg.check = true;
            continue;
        }
        let value = it
            .next()
            .ok_or_else(|| format!("{flag}: a value is missing"))?;
        let number = |low: u64, high: u64| -> Result<u64, String> {
            value
                .parse::<u64>()
                .ok()
                .filter(|n| (low..=high).contains(n))
                .ok_or_else(|| format!("{flag} {value}: a whole number from {low} to {high}"))
        };
        match flag.as_str() {
            "--route" => cfg.routes.push(parse_route(value)?),
            "--max-per-address" => cfg.max_per_address = number(1, 100_000)? as usize,
            "--new-per-minute" => cfg.new_per_minute = number(1, 1_000_000)? as u32,
            "--max-connections" => cfg.max_connections = number(1, 100_000)? as usize,
            "--idle" => cfg.idle = Duration::from_secs(number(30, 86_400)?),
            "--connect-timeout" => cfg.connect_timeout = Duration::from_secs(number(1, 60)?),
            other => return Err(format!("unknown option {other}")),
        }
    }
    if cfg.routes.is_empty() {
        return Err("at least one --route is needed".into());
    }
    for (i, a) in cfg.routes.iter().enumerate() {
        if cfg.routes[..i].iter().any(|b| b.listen == a.listen) {
            return Err(format!("--route: {} is listened on twice", a.listen));
        }
        if cfg
            .routes
            .iter()
            .any(|b| b.listen.port() == a.upstream.port() && a.upstream.ip().is_loopback())
        {
            return Err(format!(
                "--route: {} would relay to this relay itself",
                a.listen
            ));
        }
    }
    Ok(cfg)
}

/// "PROXY TCP4 <miner> <relay> <miner port> <relay port>\r\n" (version 1 of the PROXY
/// protocol). An IPv4 miner that arrived on an IPv6 socket is written as IPv4.
pub fn proxy_line(miner: SocketAddr, local: SocketAddr) -> String {
    let (miner_ip, local_ip) = (miner.ip().to_canonical(), local.ip().to_canonical());
    match (miner_ip, local_ip) {
        (std::net::IpAddr::V4(m), std::net::IpAddr::V4(l)) => {
            format!("PROXY TCP4 {m} {l} {} {}\r\n", miner.port(), local.port())
        }
        (std::net::IpAddr::V6(m), std::net::IpAddr::V6(l)) => {
            format!("PROXY TCP6 {m} {l} {} {}\r\n", miner.port(), local.port())
        }
        // Mixed families cannot be written in one line: the pool is told so.
        _ => "PROXY UNKNOWN\r\n".to_string(),
    }
}

/// One line per subject and per minute at most: a flood must not fill the journal.
struct Quiet {
    last: Mutex<std::collections::HashMap<&'static str, (Instant, u64)>>,
}

impl Quiet {
    fn say(&self, subject: &'static str, text: &str) {
        let mut last = self.last.lock().unwrap();
        let now = Instant::now();
        match last.get_mut(subject) {
            Some((when, skipped)) if now.duration_since(*when) < Duration::from_secs(60) => {
                *skipped += 1
            }
            entry => {
                let skipped = entry.as_ref().map(|(_, n)| *n).unwrap_or(0);
                let more = if skipped > 0 {
                    format!(" ({skipped} more like this in the last minute)")
                } else {
                    String::new()
                };
                eprintln!("{text}{more}");
                last.insert(subject, (now, 0));
            }
        }
    }
}

struct Shared {
    cfg: Config,
    limits: Mutex<Limits>,
    quiet: Quiet,
}

/// Carries bytes both ways until one side closes, an error, or `idle` with no byte at all.
async fn pump(mut miner: TcpStream, mut pool: TcpStream, idle: Duration) {
    let (mut miner_in, mut miner_out) = miner.split();
    let (mut pool_in, mut pool_out) = pool.split();
    let (mut a, mut b) = ([0u8; 4096], [0u8; 4096]);
    let write_limit = Duration::from_secs(30);
    loop {
        tokio::select! {
            read = miner_in.read(&mut a) => match read {
                Ok(n) if n > 0 => if !matches!(timeout(write_limit, pool_out.write_all(&a[..n])).await, Ok(Ok(()))) { break },
                _ => break,
            },
            read = pool_in.read(&mut b) => match read {
                Ok(n) if n > 0 => if !matches!(timeout(write_limit, miner_out.write_all(&b[..n])).await, Ok(Ok(()))) { break },
                _ => break,
            },
            _ = sleep(idle) => break,
        }
    }
}

async fn serve(shared: Arc<Shared>, route: Route, miner: TcpStream, from: SocketAddr) {
    let key = key_of(from.ip());
    let admitted = shared.limits.lock().unwrap().admit(key, Instant::now());
    if let Err(refusal) = admitted {
        let (subject, why) = match refusal {
            Refusal::PerAddress => ("per-address", "too many connections open from this address"),
            Refusal::TooFast => (
                "too-fast",
                "too many new connections per minute from this address",
            ),
            Refusal::Full => ("full", "the relay is full"),
        };
        shared.quiet.say(
            subject,
            &format!(
                "refused {} on {}: {why}",
                from.ip().to_canonical(),
                route.listen
            ),
        );
        return; // the connection is closed by dropping it
    }
    let _ = miner.set_nodelay(true);
    match timeout(
        shared.cfg.connect_timeout,
        TcpStream::connect(route.upstream),
    )
    .await
    {
        Ok(Ok(mut pool)) => {
            let _ = pool.set_nodelay(true);
            let local = miner.local_addr().unwrap_or(route.listen);
            let greeted = !route.proxy
                || pool
                    .write_all(proxy_line(from, local).as_bytes())
                    .await
                    .is_ok();
            if greeted {
                pump(miner, pool, shared.cfg.idle).await;
            }
        }
        Ok(Err(e)) => shared.quiet.say(
            "upstream",
            &format!("the pool at {} does not answer: {e}", route.upstream),
        ),
        Err(_) => shared.quiet.say(
            "upstream",
            &format!(
                "the pool at {} does not answer in {} s",
                route.upstream,
                shared.cfg.connect_timeout.as_secs()
            ),
        ),
    }
    shared.limits.lock().unwrap().release(key);
}

async fn listen(shared: Arc<Shared>, route: Route, listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((miner, from)) => {
                tokio::spawn(serve(shared.clone(), route.clone(), miner, from));
            }
            Err(e) => {
                // Out of file descriptors, for instance: wait instead of spinning.
                shared
                    .quiet
                    .say("accept", &format!("accept on {}: {e}", route.listen));
                sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

async fn report(shared: Arc<Shared>) {
    let mut last = (usize::MAX, 0u64);
    loop {
        sleep(Duration::from_secs(600)).await;
        let now = {
            let mut limits = shared.limits.lock().unwrap();
            limits.forget_old(Instant::now());
            (limits.open(), limits.refused())
        };
        if now != last {
            eprintln!(
                "{} connection(s) open from {} address(es), {} refused since the start",
                now.0,
                shared.limits.lock().unwrap().addresses(),
                now.1
            );
            last = now;
        }
    }
}

pub async fn run(cfg: Config) -> Result<(), String> {
    let mut listeners = Vec::new();
    for route in &cfg.routes {
        let listener = TcpListener::bind(route.listen)
            .await
            .map_err(|e| format!("cannot listen on {}: {e}", route.listen))?;
        eprintln!(
            "{} -> {}{}",
            route.listen,
            route.upstream,
            if route.proxy { " (PROXY line)" } else { "" }
        );
        listeners.push((route.clone(), listener));
    }
    eprintln!(
        "limits: {} open per address, {} new per minute per address, {} open in all; idle {} s",
        cfg.max_per_address,
        cfg.new_per_minute,
        cfg.max_connections,
        cfg.idle.as_secs()
    );
    let shared = Arc::new(Shared {
        limits: Mutex::new(Limits::new(
            cfg.max_per_address,
            cfg.new_per_minute,
            cfg.max_connections,
        )),
        quiet: Quiet {
            last: Mutex::new(Default::default()),
        },
        cfg,
    });
    let mut tasks = Vec::new();
    for (route, listener) in listeners {
        tasks.push(tokio::spawn(listen(shared.clone(), route, listener)));
    }
    tokio::spawn(report(shared));
    for task in tasks {
        let _ = task.await;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let cfg = match parse_args(&args) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("xtrapool-relay: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if cfg.check {
        for route in &cfg.routes {
            println!(
                "{} -> {}{}",
                route.listen,
                route.upstream,
                if route.proxy { " (PROXY line)" } else { "" }
            );
        }
        return ExitCode::SUCCESS;
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("xtrapool-relay: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(cfg)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtrapool-relay: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
