//! xtrapool-covenant: a pool server for Covenant Standard (CVN), run beside the node.
//!
//! The node is the project's own program, started so that it hands out work
//! (`--mining-listen 127.0.0.1`, mining for the pool's address). The pool logs in at its
//! work server once for itself and once for every miner, hands the node's jobs on with an
//! easier target, checks every share with the project's RandomX engine, passes the blocks
//! on to the node, keeps the register of what is owed (PPLNS and solo, less the pool's
//! fee) and pays with the project's signing program (`cvn_sign`).
//!
//! The key the pool pays with is a file only the pool's account may read (`--key`); it is
//! never given on the command line nor written to the journal. Without it the pool runs
//! and counts, and pays nobody.

mod engine;
mod ledger;
mod node;
mod pay;
mod stratum;

use ledger::{fmt_cvn, parse_cvn, BlockStatus, Mode, State};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct Config {
    pub pool_address: String,
    pub work: SocketAddr,
    pub http: SocketAddr,
    pub network: String,
    pub cvn_sign: PathBuf,
    pub key: Option<PathBuf>,
    pub listen_pplns: Option<SocketAddr>,
    pub listen_solo: Option<SocketAddr>,
    pub stats: Option<SocketAddr>,
    pub state_path: PathBuf,
    pub fee_bps: u64,
    pub min_payout: u64,
    pub payment_fee: u64,
    pub confirmations: u64,
    pub pplns_window: f64,
    pub start_diff: u64,
    pub min_diff: u64,
    pub share_time: f64,
    pub payout_interval: u64,
    pub check_threads: usize,
    pub max_conns: usize,
    pub max_per_ip: usize,
    pub proxy_protocol: bool,
}

/// What the node last said of the chain and of the work it hands out.
#[derive(Clone, Default)]
pub struct Tip {
    pub height: u64,
    pub net_diff: u64,
    pub hashrate: f64,
    pub reward: u64,
    pub read_at: u64,
}

pub struct Pool {
    pub cfg: Config,
    pub node: node::Node,
    pub network: String,
    pub engine: engine::Engine,
    pub state: Mutex<State>,
    pub conns: Mutex<HashMap<u64, Arc<stratum::Conn>>>,
    pub valid_addrs: Mutex<HashSet<String>>,
    pub checks: Semaphore,
    pub next_conn: AtomicU64,
    /// The height of the chain's newest block, as the node's jobs tell it.
    pub tip_height: AtomicU64,
    pub tip: Mutex<Tip>,
    pub stop: AtomicBool,
    pub started: u64,
    /// Why no work is handed out, when that is the case.
    pub paused: Mutex<Option<String>>,
    pub last_payout_note: Mutex<String>,
}

pub struct Semaphore {
    free: Mutex<usize>,
    wake: Condvar,
}

pub struct Permit<'a>(&'a Semaphore);

impl Semaphore {
    fn new(n: usize) -> Self {
        Semaphore { free: Mutex::new(n.max(1)), wake: Condvar::new() }
    }
    pub fn acquire(&self) -> Permit<'_> {
        let mut free = self.free.lock().unwrap();
        while *free == 0 {
            free = self.wake.wait(free).unwrap();
        }
        *free -= 1;
        Permit(self)
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap() += 1;
        self.0.wake.notify_one();
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn log(message: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

const USAGE: &str = "\
Usage: xtrapool-covenant --pool-address CVN_... --state FILE [options]
       xtrapool-covenant --selftest     checks the proof-of-work engine against the project's published values

  --pool-address ADDRESS   the address the node mines for: it receives the block rewards
  --state FILE             the register (JSON), created when absent
  --work HOST:PORT         the node's work server (default 127.0.0.1:18083)
  --http HOST:PORT         the node's pages (default 127.0.0.1:18081)
  --cvn-sign FILE          the project's signing program (default /opt/cvn/current/cvn_sign)
  --key FILE               the key of the pool address, as cvn_sign keeps it. Without it: no payouts
  --listen-pplns IP:PORT   port of the PPLNS miners
  --listen-solo IP:PORT    port of the solo miners
  --stats IP:PORT          read-only figures in JSON (/pool/stats, /pool/miner/ADDRESS)
  --fee PERCENT            pool fee, 0 to 50 (default 1)
  --min-payout CVN         a balance is paid from this amount (default 1)
  --payment-fee CVN        network fee of one transfer, shared among those it pays (default 0.001)
  --confirmations N        blocks on top of a found block before it is credited (default 100)
  --pplns-window X         PPLNS window, in multiples of the network difficulty (default 2)
  --start-diff N           share difficulty of a new miner (default 20000)
  --min-diff N             lowest share difficulty (default 1000)
  --share-time SECONDS     one share per miner about every... (default 20)
  --payout-interval SEC    time between two payout rounds (default 3600)
  --check-threads N        shares checked at the same time (default: the processors)
  --max-conns N            miner connections at most (default 1500)
  --max-per-ip N           connections per address at most, 0 = no limit (default 0)
  --proxy-protocol         every connection starts with a PROXY line (relay of the pool server)
";

fn parse_args() -> Result<Config, String> {
    let mut cfg = Config {
        pool_address: String::new(),
        work: "127.0.0.1:18083".parse().unwrap(),
        http: "127.0.0.1:18081".parse().unwrap(),
        network: String::new(),
        cvn_sign: PathBuf::from("/opt/cvn/current/cvn_sign"),
        key: None,
        listen_pplns: None,
        listen_solo: None,
        stats: None,
        state_path: PathBuf::new(),
        fee_bps: 100,
        min_payout: ledger::COIN,
        payment_fee: 100_000,
        confirmations: 100,
        pplns_window: 2.0,
        start_diff: 20_000,
        min_diff: 1_000,
        share_time: 20.0,
        payout_interval: 3600,
        check_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        max_conns: 1500,
        max_per_ip: 0,
        proxy_protocol: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--proxy-protocol" {
            cfg.proxy_protocol = true;
            continue;
        }
        if flag == "-h" || flag == "--help" {
            print!("{USAGE}");
            std::process::exit(0);
        }
        let value = args.next().ok_or_else(|| format!("{flag}: value missing"))?;
        let bad = || format!("{flag}: bad value ({value})");
        let addr = || value.parse::<SocketAddr>().map_err(|_| bad());
        match flag.as_str() {
            "--pool-address" => cfg.pool_address = value.clone(),
            "--state" => cfg.state_path = PathBuf::from(&value),
            "--work" => cfg.work = addr()?,
            "--http" => cfg.http = addr()?,
            "--cvn-sign" => cfg.cvn_sign = PathBuf::from(&value),
            "--key" => cfg.key = Some(PathBuf::from(&value)),
            "--listen-pplns" => cfg.listen_pplns = Some(addr()?),
            "--listen-solo" => cfg.listen_solo = Some(addr()?),
            "--stats" => cfg.stats = Some(addr()?),
            "--fee" => {
                let percent: f64 = value.parse().map_err(|_| bad())?;
                if !(0.0..=50.0).contains(&percent) {
                    return Err(bad());
                }
                cfg.fee_bps = (percent * 100.0).round() as u64;
            }
            "--min-payout" => cfg.min_payout = parse_cvn(&value).filter(|v| *v >= pay::SMALLEST_COIN * 2).ok_or_else(bad)?,
            "--payment-fee" => cfg.payment_fee = parse_cvn(&value).filter(|v| *v <= ledger::COIN).ok_or_else(bad)?,
            "--confirmations" => cfg.confirmations = value.parse::<u64>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--pplns-window" => cfg.pplns_window = value.parse::<f64>().ok().filter(|v| *v > 0.0).ok_or_else(bad)?,
            "--start-diff" => cfg.start_diff = value.parse::<u64>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--min-diff" => cfg.min_diff = value.parse::<u64>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--share-time" => cfg.share_time = value.parse::<f64>().ok().filter(|v| *v >= 1.0).ok_or_else(bad)?,
            "--payout-interval" => cfg.payout_interval = value.parse::<u64>().ok().filter(|v| *v >= 10).ok_or_else(bad)?,
            "--check-threads" => cfg.check_threads = value.parse::<usize>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            // The node takes 2,000 connections in all, and each miner holds one there.
            "--max-conns" => cfg.max_conns = value.parse::<usize>().ok().filter(|v| (1..=1900).contains(v)).ok_or_else(bad)?,
            "--max-per-ip" => cfg.max_per_ip = value.parse().map_err(|_| bad())?,
            _ => return Err(format!("unknown option: {flag}")),
        }
    }
    if !stratum::is_address_shaped(&cfg.pool_address) {
        return Err("--pool-address is required: CVN_ followed by 48 characters".into());
    }
    if cfg.state_path.as_os_str().is_empty() {
        return Err("--state is required".into());
    }
    if cfg.listen_pplns.is_none() && cfg.listen_solo.is_none() {
        return Err("give --listen-pplns, --listen-solo, or both".into());
    }
    cfg.start_diff = cfg.start_diff.max(cfg.min_diff);
    if cfg.min_payout <= cfg.payment_fee + pay::SMALLEST_COIN {
        return Err("--min-payout must be well above --payment-fee".into());
    }
    Ok(cfg)
}

/// The worked job of the project's MINING_SOFTWARE.md (section 7): the pool's engine must
/// give those hashes, or it would judge shares otherwise than the node judges blocks. Says
/// too how many shares a second one processor checks.
fn selftest() -> bool {
    const KEY: &str = "f06f41b64ea81648531dd486e85dca97bf56df4b3463822e93e406c0ed5f8936";
    const CASES: [(&str, &str, bool); 2] = [
        ("010000000000000123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef33000000", "167d8e6267477edd82bd69c5e51750381639bda9e79f572638eb9f4760efdf00", true),
        ("010000000000000123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef00000000", "6e90b1067bdb8a1c8dbf639a15cba8cf1a45c3b58cea586506417fe12e9ff7b3", false),
    ];
    let key = hex::decode(KEY).unwrap();
    let mut good = true;
    // Both of the project's networks, whose programs are made the published way; the
    // values are the same the other way for this key.
    for name in ["cvn_testnet", "devnet"] {
        let engine = match engine::Engine::for_network(name) {
            Ok(engine) => engine,
            Err(e) => {
                println!("FAIL {e}");
                return false;
            }
        };
        let begun = Instant::now();
        for (blob, wanted, meets) in CASES {
            let hash = engine.hash(1, &key, &hex::decode(blob).unwrap());
            let same = hash.map(hex::encode).as_deref() == Some(wanted);
            let judged = hash.is_some_and(|h| (stratum::tail_of(&h) < stratum::target_of(100)) == meets);
            println!("{} {name}: hash of {}…{}", if same && judged { "ok  " } else { "FAIL" }, &blob[..16], &blob[78..]);
            good &= same && judged;
        }
        if name == "devnet" {
            continue;
        }
        println!("memory for a key made in {:.1} s", begun.elapsed().as_secs_f64());
        println!("programs run as the processor's own code: {}", if engine.runs_own_code(1, &key) { "yes" } else { "no (slower, same answers)" });
        let mut blob = hex::decode(CASES[0].0).unwrap();
        let timed = Instant::now();
        let rounds = 40u32;
        for nonce in 0..rounds {
            blob[39..43].copy_from_slice(&nonce.to_le_bytes());
            good &= engine.hash(1, &key, &blob).is_some();
        }
        println!("{:.0} shares checked a second on one processor", f64::from(rounds) / timed.elapsed().as_secs_f64());
    }
    good
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--selftest") {
        std::process::exit(if selftest() { 0 } else { 1 });
    }
    let cfg = match parse_args() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("xtrapool-covenant: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(cfg) {
        eprintln!("xtrapool-covenant: {e}");
        std::process::exit(1);
    }
}

fn run(mut cfg: Config) -> Result<(), String> {
    let node = node::Node::new(cfg.http);
    // The node must be there, and say which network it is on: the transfers are signed for it.
    let figures = node.get("/network").map_err(|e| format!("the node's pages ({}): {e}", cfg.http))?;
    let network = figures.get("network").and_then(Value::as_str).unwrap_or("").to_string();
    if network.is_empty() || !network.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("the node did not say which network it is on".into());
    }
    cfg.network = network.clone();
    if !cfg.cvn_sign.is_file() {
        return Err(format!("--cvn-sign: {} is not there", cfg.cvn_sign.display()));
    }
    // The key must be the pool address's own: a transfer signed with another spends nothing.
    if let Some(key) = cfg.key.clone() {
        let of_key = pay::address_of_key(&cfg.cvn_sign, &key)?;
        if of_key != cfg.pool_address {
            return Err(format!("--key is the key of {of_key}, not of the pool address {}", cfg.pool_address));
        }
    }
    let state = State::load(&cfg.state_path)?;

    log(&format!(
        "xtrapool-covenant {} on {network}: fee {} %, payout from {} CVN every {} s, {} confirmations, register {}",
        env!("CARGO_PKG_VERSION"),
        cfg.fee_bps as f64 / 100.0,
        fmt_cvn(cfg.min_payout),
        cfg.payout_interval,
        cfg.confirmations,
        cfg.state_path.display()
    ));
    log(&format!("pool address {}", cfg.pool_address));
    log(if cfg.key.is_some() { "payouts: ON (key given)" } else { "payouts: OFF (no key given)" });
    if !state.unresolved.is_empty() {
        log(&format!("WARNING: {} payment line(s) with an unknown outcome in the register: their addresses are not paid until checked", state.unresolved.len()));
    }

    let pool = Arc::new(Pool {
        checks: Semaphore::new(cfg.check_threads),
        node,
        engine: engine::Engine::for_network(&network)?,
        network,
        state: Mutex::new(state),
        conns: Mutex::new(HashMap::new()),
        valid_addrs: Mutex::new(HashSet::new()),
        next_conn: AtomicU64::new(1),
        tip_height: AtomicU64::new(figures.get("height").and_then(Value::as_u64).unwrap_or(0)),
        tip: Mutex::new(Tip::default()),
        stop: AtomicBool::new(false),
        started: now(),
        paused: Mutex::new(Some("the pool is starting".into())),
        last_payout_note: Mutex::new(String::new()),
        cfg,
    });
    read_network(&pool);

    for (addr, mode) in [(pool.cfg.listen_pplns, Mode::Pplns), (pool.cfg.listen_solo, Mode::Solo)] {
        if let Some(addr) = addr {
            let listener = TcpListener::bind(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
            log(&format!("{mode:?} miners: {addr}"));
            let pool = pool.clone();
            std::thread::spawn(move || stratum::serve(pool, listener, mode));
        }
    }
    if let Some(addr) = pool.cfg.stats {
        let listener = TcpListener::bind(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
        log(&format!("figures: http://{addr}/pool/stats"));
        let pool = pool.clone();
        std::thread::spawn(move || serve_stats(pool, listener));
    }
    {
        let pool = pool.clone();
        ctrlc::set_handler(move || pool.stop.store(true, Ordering::Relaxed)).map_err(|e| e.to_string())?;
    }
    {
        let pool = pool.clone();
        std::thread::spawn(move || accounting_loop(pool));
    }

    work_loop(&pool);

    // Stop: no new work, register written.
    pool.stop.store(true, Ordering::Relaxed);
    let mut state = pool.state.lock().unwrap();
    match state.save(&pool.cfg.state_path) {
        Ok(()) => log("register written, stopping"),
        Err(e) => log(&format!("REGISTER NOT WRITTEN at stop: {e}")),
    }
    Ok(())
}

/// The pool's own connection to the node's work server. While it is held the node's own
/// miner stays paused, so every block of the pool's address is one a miner of the pool
/// found; its jobs tell the chain's height; and its loss is how the pool learns that the
/// node hands out no work.
fn work_loop(pool: &Pool) {
    let mut idle_at = Instant::now();
    while !pool.stop.load(Ordering::Relaxed) {
        match stratum::login_at_node(pool, "pool") {
            Ok((stream, session, first)) => {
                note_job(pool, &first);
                if pool.paused.lock().unwrap().take().is_some() {
                    log("the node gives work: the pool hands it out");
                }
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut writer = match stream.try_clone() {
                    Ok(writer) => writer,
                    Err(_) => continue,
                };
                let mut reader = BufReader::new(stream);
                let mut spoke = Instant::now();
                let mut heard = Instant::now();
                let mut pending = String::new();
                while !pool.stop.load(Ordering::Relaxed) {
                    if spoke.elapsed() >= Duration::from_secs(60) {
                        let word = json!({"id": 0, "jsonrpc": "2.0", "method": "keepalived", "params": {"id": session}});
                        if writer.write_all(format!("{word}\n").as_bytes()).is_err() {
                            break;
                        }
                        spoke = Instant::now();
                    }
                    if idle_at.elapsed() >= Duration::from_secs(30) {
                        stratum::retarget_idle(pool);
                        idle_at = Instant::now();
                    }
                    // The node sends a job at least every 15 seconds: two minutes of silence
                    // and it is not handing out work any more.
                    if heard.elapsed() >= Duration::from_secs(120) {
                        break;
                    }
                    match reader.by_ref().take(16 * 1024).read_line(&mut pending) {
                        Ok(0) => break,
                        Ok(_) if !pending.ends_with('\n') => continue,
                        Ok(_) => {}
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                        Err(_) => break,
                    }
                    let line = std::mem::take(&mut pending);
                    heard = Instant::now();
                    if let Ok(message) = serde_json::from_str::<Value>(line.trim()) {
                        if message.get("method").and_then(Value::as_str) == Some("job") {
                            if let Some(job) = message.get("params") {
                                note_job(pool, job);
                            }
                        }
                    }
                }
                if !pool.stop.load(Ordering::Relaxed) {
                    pause(pool, "the pool's node stopped handing out work");
                }
            }
            Err(reason) => pause(pool, &reason),
        }
        for _ in 0..6 {
            if pool.stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// What a job of the node tells: the height being mined, and the key the shares will be
/// checked under, whose memory is made ready ahead of the first share.
fn note_job(pool: &Pool, job: &Value) {
    if let Some(height) = job.get("height").and_then(Value::as_u64) {
        pool.tip_height.fetch_max(height.saturating_sub(1), Ordering::Relaxed);
    }
    if let (Some(height), Some(seed)) = (job.get("height").and_then(Value::as_u64), job.get("seed_hash").and_then(Value::as_str).and_then(|s| hex::decode(s).ok())) {
        pool.engine.make_ready(height, &seed);
    }
}

/// No work: the miners are disconnected once, so that they stop working on a block that
/// can no longer be used; they come back by themselves and are told why they must wait.
fn pause(pool: &Pool, reason: &str) {
    let mut paused = pool.paused.lock().unwrap();
    if paused.is_none() {
        let conns: Vec<Arc<stratum::Conn>> = pool.conns.lock().unwrap().values().cloned().collect();
        for conn in conns {
            conn.close();
        }
    }
    if paused.as_deref() != Some(reason) {
        log(&format!("PAUSED: {reason}"));
        *paused = Some(reason.to_string());
    }
}

/// The chain's figures, from the node's `/network` page.
fn read_network(pool: &Pool) {
    let Ok(figures) = pool.node.get("/network") else { return };
    let number = |key: &str| figures.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let height = figures.get("height").and_then(Value::as_u64).unwrap_or(0);
    pool.tip_height.fetch_max(height, Ordering::Relaxed);
    *pool.tip.lock().unwrap() = Tip {
        height,
        net_diff: number("difficulty") as u64,
        hashrate: number("hashrate"),
        reward: figures.get("reward_units").and_then(Value::as_u64).unwrap_or(0) + figures.get("vault_payout_units").and_then(Value::as_u64).unwrap_or(0),
        read_at: now(),
    };
}

/// A miner's answer was taken by the node as the block at `height`. The block is read
/// back from the node: its identifier, and what it pays the pool's address.
#[allow(clippy::too_many_arguments)]
pub fn block_found(pool: &Pool, mode: Mode, addr: &str, worker: &str, height: u64, nonce: u32, net_diff: f64, t: u64) {
    let mut found: Option<(String, u64)> = None;
    for attempt in 0..10 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(300));
        }
        let Ok(Value::Array(blocks)) = pool.node.get(&format!("/blocks/batch?start={height}")) else { continue };
        let Some(block) = blocks.iter().find(|b| b.get("current_height").and_then(Value::as_u64) == Some(height)) else { continue };
        // The block at that height must be the one this miner found.
        if block.get("nonce").and_then(Value::as_u64) != Some(u64::from(nonce)) {
            break;
        }
        let reward: u64 = block
            .get("transactions")
            .and_then(|txs| txs.get(0))
            .and_then(|tx| tx.get("outputs"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|o| o.get("recipient").and_then(Value::as_str) == Some(pool.cfg.pool_address.as_str()))
            .filter_map(|o| o.get("amount").and_then(Value::as_u64))
            .sum();
        let hash = block.get("block_hash").and_then(Value::as_str).unwrap_or("").to_string();
        if reward > 0 && !hash.is_empty() {
            found = Some((hash, reward));
        }
        break;
    }
    let Some((hash, reward)) = found else {
        log(&format!("block {height} by {}{}: taken by the node, but not found again on its chain: nothing is credited", stratum::short(addr), stratum::dot(worker)));
        return;
    };
    let mut state = pool.state.lock().unwrap();
    if state.blocks.iter().any(|b| b.hash == hash) {
        return;
    }
    state.add_block(mode, addr, worker, height, &hash, reward, pool.cfg.fee_bps, net_diff, t);
    if let Err(e) = state.save(&pool.cfg.state_path) {
        log(&format!("REGISTER NOT WRITTEN after a block: {e}"));
    }
    log(&format!("BLOCK {height} found by {}{} ({mode:?}), {} CVN, hash {hash}", stratum::short(addr), stratum::dot(worker), fmt_cvn(reward)));
}

/// Confirms or drops the found blocks, pays, follows the payments, and writes the
/// register when it changed.
fn accounting_loop(pool: Arc<Pool>) {
    // The first round waits a little: the node must have been seen at work first.
    let mut last_payout = Instant::now() - Duration::from_secs(pool.cfg.payout_interval.saturating_sub(60));
    let mut ticks: u64 = 0;
    while !pool.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        ticks += 1;
        if ticks.is_multiple_of(10) {
            read_network(&pool);
            settle_blocks(&pool);
        }
        if ticks.is_multiple_of(30) {
            pay::follow_payments(&pool);
        }
        if last_payout.elapsed() >= Duration::from_secs(pool.cfg.payout_interval) {
            last_payout = Instant::now();
            if pool.paused.lock().unwrap().is_none() {
                pay::pay(&pool);
            }
        }
        if ticks.is_multiple_of(5) {
            let mut state = pool.state.lock().unwrap();
            if state.dirty {
                if let Err(e) = state.save(&pool.cfg.state_path) {
                    log(&format!("REGISTER NOT WRITTEN: {e}"));
                }
            }
        }
    }
}

fn settle_blocks(pool: &Pool) {
    let pending: Vec<(usize, u64, String)> = {
        let state = pool.state.lock().unwrap();
        state.blocks.iter().enumerate().filter(|(_, b)| b.status == BlockStatus::Pending).map(|(i, b)| (i, b.height, b.hash.clone())).collect()
    };
    if pending.is_empty() {
        return;
    }
    let height = pool.tip_height.load(Ordering::Relaxed);
    for (index, block_height, hash) in pending {
        if height < block_height + pool.cfg.confirmations {
            continue;
        }
        match pool.node.get(&format!("/blockhash?height={block_height}")) {
            Ok(on_chain) => {
                let mut state = pool.state.lock().unwrap();
                if state.blocks.get(index).is_none_or(|b| b.hash != hash) {
                    continue;
                }
                if on_chain.get("hash").and_then(Value::as_str) == Some(hash.as_str()) {
                    let credited: u64 = state.blocks[index].credits.iter().map(|c| c.1).sum();
                    state.confirm_block(index);
                    log(&format!("block {block_height} confirmed: {} CVN credited", fmt_cvn(credited)));
                } else {
                    state.orphan_block(index);
                    log(&format!("block {block_height} is no longer on the chain (orphan): nothing credited"));
                }
            }
            Err(e) => log(&format!("block {block_height} not checked: {e}")),
        }
    }
}

// ---- read-only figures -------------------------------------------------------------------

fn serve_stats(pool: Arc<Pool>, listener: TcpListener) {
    for stream in listener.incoming() {
        if pool.stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let mut buffer = [0u8; 2048];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]);
        let mut parts = request.split_whitespace();
        let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let path = path.split('?').next().unwrap_or("");
        let (status, body) = if method != "GET" {
            ("405 Method Not Allowed", json!({"error": "GET only"}))
        } else if path == "/pool/stats" {
            ("200 OK", stats(&pool))
        } else if let Some(addr) = path.strip_prefix("/pool/miner/") {
            if stratum::is_address_shaped(addr) {
                ("200 OK", miner_stats(&pool, addr))
            } else {
                ("404 Not Found", json!({"error": "not found"}))
            }
        } else {
            ("404 Not Found", json!({"error": "not found"}))
        };
        let body = body.to_string();
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Pplns => "pplns",
        Mode::Solo => "solo",
    }
}

fn stats(pool: &Pool) -> Value {
    let t = now();
    let mut per_mode: HashMap<&str, (HashSet<String>, usize, f64)> = HashMap::new();
    for conn in pool.conns.lock().unwrap().values() {
        let mut c = conn.inner.lock().unwrap();
        let Some(addr) = c.addr.clone() else { continue };
        let rate = c.rate(t);
        let entry = per_mode.entry(mode_name(conn.mode)).or_default();
        entry.0.insert(addr);
        entry.1 += 1;
        entry.2 += rate;
    }
    let mode_json = |name: &str, port: Option<SocketAddr>| {
        let (miners, workers, rate) = per_mode.get(name).map(|e| (e.0.len(), e.1, e.2)).unwrap_or((0, 0, 0.0));
        json!({"port": port.map(|p| p.port()), "miners": miners, "workers": workers, "hashrate": rate})
    };
    let tip = pool.tip.lock().unwrap().clone();
    let state = pool.state.lock().unwrap();
    let count = |status: BlockStatus| state.blocks.iter().filter(|b| b.status == status).count();
    let owed: u64 = state.accounts.values().map(|a| a.balance).sum();
    let paid: u64 = state.accounts.values().map(|a| a.paid).sum();
    let pending: u64 = state.blocks.iter().filter(|b| b.status == BlockStatus::Pending).flat_map(|b| b.credits.iter()).map(|c| c.1).sum();
    let blocks: Vec<Value> = state.blocks.iter().rev().take(50).map(|b| json!({
        "height": b.height, "hash": b.hash, "mode": mode_name(b.mode), "finder": b.finder, "worker": b.worker, "time": b.t,
        "reward": fmt_cvn(b.reward), "status": b.status, "confirmations_needed": pool.cfg.confirmations,
    })).collect();
    let payments: Vec<Value> = state.payments.iter().rev().take(50).map(|p| json!({
        "time": p.t, "address": p.addr, "amount": fmt_cvn(p.amount), "fee": fmt_cvn(p.fee), "txid": p.txid, "height": p.height, "settled": p.height.is_some(),
    })).collect();
    json!({
        "pool": "xtrapool-covenant", "version": env!("CARGO_PKG_VERSION"), "coin": "CVN", "network": pool.network,
        "algorithm": "randomx-cvn",
        "time": t, "uptime": t.saturating_sub(pool.started),
        "pool_address": pool.cfg.pool_address,
        "fee_percent": pool.cfg.fee_bps as f64 / 100.0,
        "min_payout": fmt_cvn(pool.cfg.min_payout),
        "payment_fee": fmt_cvn(pool.cfg.payment_fee),
        "payout_interval": pool.cfg.payout_interval,
        "confirmations": pool.cfg.confirmations,
        "payouts": pool.cfg.key.is_some(),
        "paused": *pool.paused.lock().unwrap(),
        // Read by the pool server's installer: its relay must send the PROXY line exactly
        // when the pool expects one.
        "proxy_protocol": pool.cfg.proxy_protocol,
        "modes": {"pplns": mode_json("pplns", pool.cfg.listen_pplns), "solo": mode_json("solo", pool.cfg.listen_solo)},
        "network_height": pool.tip_height.load(Ordering::Relaxed),
        "network_difficulty": tip.net_diff,
        "network_hashrate": tip.hashrate,
        "block_reward": fmt_cvn(tip.reward),
        "blocks_pending": count(BlockStatus::Pending), "blocks_confirmed": count(BlockStatus::Confirmed), "blocks_orphaned": count(BlockStatus::Orphaned),
        "owed": fmt_cvn(owed), "pending": fmt_cvn(pending), "paid": fmt_cvn(paid), "kept": fmt_cvn(state.kept),
        "payments_to_check": state.unresolved.len() + state.late_payments(),
        "blocks": blocks, "payments": payments,
    })
}

fn miner_stats(pool: &Pool, addr: &str) -> Value {
    let t = now();
    let mut workers: Vec<Value> = Vec::new();
    let mut total = 0.0;
    for conn in pool.conns.lock().unwrap().values() {
        let mut c = conn.inner.lock().unwrap();
        if c.addr.as_deref() != Some(addr) {
            continue;
        }
        let rate = c.rate(t);
        total += rate;
        workers.push(json!({
            "worker": c.worker, "mode": mode_name(conn.mode), "hashrate": rate, "difficulty": c.diff,
            "accepted": c.accepted, "rejected": c.rejected, "since": c.since, "last_share": c.last_share,
        }));
    }
    let state = pool.state.lock().unwrap();
    let account = state.accounts.get(addr).cloned().unwrap_or_default();
    let payments: Vec<Value> = state.payments.iter().rev().filter(|p| p.addr == addr).take(50).map(|p| json!({
        "time": p.t, "amount": fmt_cvn(p.amount), "fee": fmt_cvn(p.fee), "txid": p.txid, "height": p.height,
    })).collect();
    json!({
        "pool": "xtrapool-covenant", "address": addr, "hashrate": total, "workers": workers,
        "balance": fmt_cvn(account.balance), "pending": fmt_cvn(state.pending_of(addr)),
        "paid": fmt_cvn(account.paid), "fees": fmt_cvn(account.fees),
        "payment_to_check": state.is_blocked(addr),
        "payments": payments,
    })
}
