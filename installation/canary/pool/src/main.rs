//! xtrapool-canary: a pool server for Canary (CANARY), run beside the node.
//!
//! It asks the node for block templates (getblocktemplate), hands them to the miners of
//! `canary pool-mine`, checks every share with the project's own proof-of-work code,
//! submits the blocks (submitblock), keeps the register of what is owed (PPLNS and solo)
//! and pays from the node's wallet (unlock, sendtoaddress, lock).
//!
//! Secrets are read on standard input, never on the command line:
//!   line 1: RPC login, "user:password"   line 2: wallet password (empty: no payouts)

mod ledger;
mod rpc;
mod stratum;
mod work;

use ledger::{fmt_canary, parse_canary, BlockStatus, Mode, State};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use work::Job;

pub struct Config {
    pub pool_address: String,
    pub rpc: SocketAddr,
    pub listen_pplns: Option<SocketAddr>,
    pub listen_solo: Option<SocketAddr>,
    pub stats: Option<SocketAddr>,
    pub state_path: PathBuf,
    pub fee_bps: u64,
    pub min_payout: u64,
    pub max_payout: u64,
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

pub struct Pool {
    pub cfg: Config,
    pub node: rpc::Node,
    pub network: String,
    pub state: Mutex<State>,
    pub job: RwLock<Option<Arc<Job>>>,
    /// The last job built, kept for the figures while there is none.
    pub last_job: RwLock<Option<Arc<Job>>>,
    /// The jobs of the current height: shares of any of them are taken.
    pub jobs: Mutex<VecDeque<Arc<Job>>>,
    pub conns: Mutex<HashMap<u64, Arc<stratum::Conn>>>,
    pub valid_addrs: Mutex<HashSet<String>>,
    pub checks: Semaphore,
    /// One block submission at a time.
    pub submitting: Mutex<()>,
    pub next_conn: AtomicU64,
    pub refresh: AtomicBool,
    pub stop: AtomicBool,
    pub wallet_password: Option<String>,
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
Usage: xtrapool-canary --pool-address ADDRESS --state FILE [options]   (secrets on standard input)

  --pool-address ADDRESS   address of the node's wallet that receives the block rewards
  --state FILE             the register (JSON), created when absent
  --rpc HOST:PORT          the node's RPC (default 127.0.0.1:18621)
  --listen-pplns IP:PORT   port of the PPLNS miners
  --listen-solo IP:PORT    port of the solo miners
  --stats IP:PORT          read-only figures in JSON (/pool/stats, /pool/miner/ADDRESS)
  --fee PERCENT            pool fee (default 1)
  --min-payout CANARY      a balance is paid from this amount (default 1)
  --max-payout CANARY      at most this much per transaction (default 400)
  --confirmations N        blocks on top of a found block before it is credited (default 110)
  --pplns-window X         PPLNS window, in multiples of the network difficulty (default 2)
  --start-diff N           share difficulty of a new miner (default 32)
  --min-diff N             lowest share difficulty (default 4)
  --share-time SECONDS     one share per miner about every... (default 20)
  --payout-interval SEC    time between two payout rounds (default 600)
  --check-threads N        full share checks run at the same time (default: the processors)
  --max-conns N            miner connections at most (default 2000)
  --max-per-ip N           connections per address at most, 0 = no limit (default 0)
  --proxy-protocol         every connection starts with a PROXY line (relay of the pool server)
";

fn parse_args() -> Result<Config, String> {
    let mut cfg = Config {
        pool_address: String::new(),
        rpc: "127.0.0.1:18621".parse().unwrap(),
        listen_pplns: None,
        listen_solo: None,
        stats: None,
        state_path: PathBuf::new(),
        fee_bps: 100,
        min_payout: ledger::COIN,
        max_payout: 400 * ledger::COIN,
        confirmations: 110,
        pplns_window: 2.0,
        start_diff: 32,
        min_diff: 4,
        share_time: 20.0,
        payout_interval: 600,
        check_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        max_conns: 2000,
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
            "--rpc" => cfg.rpc = addr()?,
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
            "--min-payout" => cfg.min_payout = parse_canary(&value).filter(|v| *v > 0).ok_or_else(bad)?,
            "--max-payout" => cfg.max_payout = parse_canary(&value).filter(|v| *v > 0).ok_or_else(bad)?,
            "--confirmations" => cfg.confirmations = value.parse().map_err(|_| bad())?,
            "--pplns-window" => cfg.pplns_window = value.parse::<f64>().ok().filter(|v| *v > 0.0).ok_or_else(bad)?,
            "--start-diff" => cfg.start_diff = value.parse::<u64>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--min-diff" => cfg.min_diff = value.parse::<u64>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--share-time" => cfg.share_time = value.parse::<f64>().ok().filter(|v| *v >= 1.0).ok_or_else(bad)?,
            "--payout-interval" => cfg.payout_interval = value.parse::<u64>().ok().filter(|v| *v >= 10).ok_or_else(bad)?,
            "--check-threads" => cfg.check_threads = value.parse::<usize>().ok().filter(|v| *v >= 1).ok_or_else(bad)?,
            "--max-conns" => cfg.max_conns = value.parse::<usize>().ok().filter(|v| (1..=60000).contains(v)).ok_or_else(bad)?,
            "--max-per-ip" => cfg.max_per_ip = value.parse().map_err(|_| bad())?,
            _ => return Err(format!("unknown option: {flag}")),
        }
    }
    if cfg.pool_address.is_empty() {
        return Err("--pool-address is required".into());
    }
    if cfg.state_path.as_os_str().is_empty() {
        return Err("--state is required".into());
    }
    if cfg.listen_pplns.is_none() && cfg.listen_solo.is_none() {
        return Err("give --listen-pplns, --listen-solo, or both".into());
    }
    cfg.start_diff = cfg.start_diff.max(cfg.min_diff);
    if cfg.max_payout < cfg.min_payout {
        return Err("--max-payout is below --min-payout".into());
    }
    Ok(cfg)
}

fn main() {
    let cfg = match parse_args() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("xtrapool-canary: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(cfg) {
        eprintln!("xtrapool-canary: {e}");
        std::process::exit(1);
    }
}

fn run(cfg: Config) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let login = lines.next().and_then(Result::ok).unwrap_or_default();
    let password = lines.next().and_then(Result::ok).unwrap_or_default();
    drop(lines);
    let login = login.trim_end_matches(['\r', '\n']);
    if !login.contains(':') {
        return Err("standard input, line 1: the RPC login is expected as user:password".into());
    }
    let node = rpc::Node::new(cfg.rpc, login);

    // The node must be there, on a known network, and know the pool address.
    let info = node.call("getblockchaininfo", json!([])).map_err(|e| format!("getblockchaininfo: {e}"))?;
    let network = info.get("network").and_then(Value::as_str).unwrap_or("").to_string();
    if network == "mainnet" && cfg.confirmations < 101 {
        return Err("--confirmations: at least 101 on the main network (a reward cannot be spent before 100 blocks)".into());
    }
    let check = node.call("validateaddress", json!([cfg.pool_address])).map_err(|e| format!("validateaddress: {e}"))?;
    if check.get("isvalid").and_then(Value::as_bool) != Some(true) {
        return Err(format!("--pool-address is not a valid address of the {network} network"));
    }
    let state = State::load(&cfg.state_path)?;
    let wallet_password = if password.is_empty() { None } else { Some(password) };

    log(&format!(
        "xtrapool-canary {} on {network}: fee {} %, payout from {} CANARY, {} confirmations, register {}",
        env!("CARGO_PKG_VERSION"),
        cfg.fee_bps as f64 / 100.0,
        fmt_canary(cfg.min_payout),
        cfg.confirmations,
        cfg.state_path.display()
    ));
    log(&format!("pool address {}", cfg.pool_address));
    log(if wallet_password.is_some() { "payouts: ON (wallet password given)" } else { "payouts: OFF (no wallet password given)" });
    if !state.unresolved.is_empty() {
        log(&format!("WARNING: {} payment(s) with an unknown outcome in the register: their addresses are not paid until checked", state.unresolved.len()));
    }

    let pool = Arc::new(Pool {
        checks: Semaphore::new(cfg.check_threads),
        cfg,
        node,
        network,
        state: Mutex::new(state),
        job: RwLock::new(None),
        last_job: RwLock::new(None),
        jobs: Mutex::new(VecDeque::new()),
        conns: Mutex::new(HashMap::new()),
        valid_addrs: Mutex::new(HashSet::new()),
        submitting: Mutex::new(()),
        next_conn: AtomicU64::new(1),
        refresh: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        wallet_password,
        started: now(),
        paused: Mutex::new(None),
        last_payout_note: Mutex::new(String::new()),
    });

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

    let outcome = work_loop(&pool);

    // Stop: no new work, register written.
    pool.stop.store(true, Ordering::Relaxed);
    let mut state = pool.state.lock().unwrap();
    match state.save(&pool.cfg.state_path) {
        Ok(()) => log("register written, stopping"),
        Err(e) => log(&format!("REGISTER NOT WRITTEN at stop: {e}")),
    }
    outcome
}

/// Follows the node: a new job when the tip changes, when a block was found, and every
/// 45 seconds (fresh transactions and time).
fn work_loop(pool: &Pool) -> Result<(), String> {
    let mut tip = String::new();
    let mut job_at = Instant::now();
    let mut counter: u64 = 0;
    let mut idle_at = Instant::now();
    while !pool.stop.load(Ordering::Relaxed) {
        match pool.node.call_timeout("getbestblockhash", json!([]), 10) {
            Ok(best) => {
                let best = best.as_str().unwrap_or("").to_string();
                let changed = best != tip;
                let refresh = pool.refresh.swap(false, Ordering::Relaxed);
                let no_job = pool.job.read().unwrap().is_none();
                if changed || refresh || no_job || job_at.elapsed() >= Duration::from_secs(45) {
                    match pool.node.call("getblocktemplate", json!([pool.cfg.pool_address])) {
                        Ok(template) => match build_job(&template, &mut counter) {
                            Ok(job) => {
                                let job = Arc::new(job);
                                let clean = {
                                    let mut jobs = pool.jobs.lock().unwrap();
                                    let clean = jobs.back().is_none_or(|j| j.prev != job.prev);
                                    if clean {
                                        jobs.clear();
                                    }
                                    jobs.push_back(job.clone());
                                    while jobs.len() > 8 {
                                        jobs.pop_front();
                                    }
                                    clean
                                };
                                *pool.job.write().unwrap() = Some(job.clone());
                                *pool.last_job.write().unwrap() = Some(job.clone());
                                if pool.paused.lock().unwrap().take().is_some() {
                                    log("the node gives work again: the pool resumes");
                                }
                                stratum::broadcast(pool, &job, clean);
                                tip = best;
                                job_at = Instant::now();
                            }
                            Err(e) => pause(pool, &format!("template not understood: {e}")),
                        },
                        Err(rpc::RpcError::Auth) => return Err("the node refuses the RPC login (restarted?): stopping, to be started again with its current cookie".into()),
                        // The node refuses to give work when it has no peer or is behind: so does the pool.
                        Err(e) => pause(pool, &format!("no work from the node: {e}")),
                    }
                }
            }
            Err(rpc::RpcError::Auth) => return Err("the node refuses the RPC login (restarted?): stopping, to be started again with its current cookie".into()),
            Err(e) => pause(pool, &format!("{e}")),
        }
        if idle_at.elapsed() >= Duration::from_secs(30) {
            stratum::retarget_idle(pool);
            idle_at = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

/// No job: no share is taken until the node gives work again. The miners are disconnected
/// once, so that they stop working on a block that can no longer be used; they come back
/// by themselves and wait for the next job.
fn pause(pool: &Pool, reason: &str) {
    *pool.job.write().unwrap() = None;
    pool.jobs.lock().unwrap().clear();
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

fn build_job(template: &Value, counter: &mut u64) -> Result<Job, String> {
    let block = hex::decode(template.get("block").and_then(Value::as_str).ok_or("no block")?).map_err(|e| e.to_string())?;
    let header = work::header_of(&block).ok_or("block not decoded")?;
    let target = hex::decode(template.get("lottery_target").and_then(Value::as_str).ok_or("no lottery_target")?).map_err(|e| e.to_string())?;
    let net_target: [u8; 32] = target.try_into().map_err(|_| "lottery_target is not 32 bytes")?;
    *counter += 1;
    Ok(Job {
        id: format!("{:x}", *counter),
        height: template.get("height").and_then(Value::as_u64).ok_or("no height")?,
        prev: template.get("previousblockhash").and_then(Value::as_str).unwrap_or("").to_string(),
        reward: template.get("coinbase_value").and_then(Value::as_u64).ok_or("no coinbase_value")?,
        net_diff: work::diff_of_target(&net_target),
        net_target,
        header,
        block,
        seen: Mutex::new(HashSet::new()),
        solved: AtomicBool::new(false),
    })
}

/// Confirms or drops the found blocks, pays, and writes the register when it changed.
fn accounting_loop(pool: Arc<Pool>) {
    let mut last_payout = Instant::now() - Duration::from_secs(pool.cfg.payout_interval);
    let mut ticks: u64 = 0;
    while !pool.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        ticks += 1;
        if ticks % 10 == 0 {
            settle_blocks(&pool);
        }
        if last_payout.elapsed() >= Duration::from_secs(pool.cfg.payout_interval) {
            last_payout = Instant::now();
            pay(&pool);
        }
        if ticks % 5 == 0 {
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
    let Ok(height) = pool.node.call_timeout("getblockcount", json!([]), 10).map(|v| v.as_u64().unwrap_or(0)) else {
        return;
    };
    for (index, block_height, hash) in pending {
        if height < block_height + pool.cfg.confirmations {
            continue;
        }
        match pool.node.call_timeout("getblockhash", json!([block_height]), 10) {
            Ok(on_chain) => {
                let mut state = pool.state.lock().unwrap();
                if state.blocks.get(index).is_none_or(|b| b.hash != hash) {
                    continue;
                }
                if on_chain.as_str() == Some(hash.as_str()) {
                    state.confirm_block(index);
                    log(&format!("block {block_height} confirmed: {} CANARY credited", fmt_canary(state_credit_total(&state, block_height, &hash))));
                } else {
                    state.orphan_block(index);
                    log(&format!("block {block_height} is no longer on the chain (orphan): nothing credited"));
                }
            }
            Err(e) => log(&format!("block {block_height} not checked: {e}")),
        }
    }
}

fn state_credit_total(state: &State, height: u64, hash: &str) -> u64 {
    state.blocks.iter().find(|b| b.height == height && b.hash == hash).map(|b| b.credits.iter().map(|c| c.1).sum()).unwrap_or(0)
}

fn note(pool: &Pool, text: &str) {
    let mut last = pool.last_payout_note.lock().unwrap();
    if *last != text {
        log(text);
        *last = text.to_string();
    }
}

/// One payout round. The network fee of each payment is taken from the miner's balance.
fn pay(pool: &Pool) {
    let Some(password) = pool.wallet_password.as_deref() else { return };
    let list = pool.state.lock().unwrap().payable(pool.cfg.min_payout);
    if list.is_empty() {
        return;
    }
    if let Err(e) = pool.node.call("unlock", json!([password])) {
        note(pool, &format!("payouts not done: the wallet does not open ({e})"));
        return;
    }
    for (addr, balance) in list.into_iter().take(50) {
        if pool.stop.load(Ordering::Relaxed) {
            break;
        }
        let mut debit = balance.min(pool.cfg.max_payout);
        // What the node would charge to send that much, and how large the transaction is.
        let mut fee = None;
        for _ in 0..3 {
            match pool.node.call("previewsend", json!([fmt_canary(debit)])) {
                Ok(preview) => {
                    let bytes = preview.get("bytes").and_then(Value::as_u64).unwrap_or(0);
                    if bytes > 90_000 {
                        debit = (u128::from(debit) * 80_000 / u128::from(bytes)) as u64;
                        continue;
                    }
                    fee = preview.get("fee_feathers").and_then(Value::as_u64);
                    break;
                }
                Err(e) => {
                    note(pool, &format!("payout to {} not prepared: {e}", stratum::short(&addr)));
                    break;
                }
            }
        }
        let Some(fee) = fee else { break };
        if fee >= debit {
            continue;
        }
        let send = debit - fee;
        {
            let mut state = pool.state.lock().unwrap();
            state.begin_payment(&addr, send, fee, now());
            if let Err(e) = state.save(&pool.cfg.state_path) {
                state.abort_payment();
                log(&format!("payouts stopped: REGISTER NOT WRITTEN ({e}), nothing was sent"));
                break;
            }
        }
        match pool.node.call_timeout("sendtoaddress", json!([addr, fmt_canary(send)]), 300) {
            Ok(txid) => {
                let txid = txid.as_str().map(str::to_string).unwrap_or_else(|| txid.to_string());
                let mut state = pool.state.lock().unwrap();
                state.finish_payment(&txid, now());
                if let Err(e) = state.save(&pool.cfg.state_path) {
                    log(&format!("REGISTER NOT WRITTEN after a payment: {e}"));
                }
                log(&format!("paid {} CANARY to {} (network fee {}), transaction {txid}", fmt_canary(send), stratum::short(&addr), fmt_canary(fee)));
                *pool.last_payout_note.lock().unwrap() = String::new();
            }
            Err(e @ (rpc::RpcError::Refused(_) | rpc::RpcError::Connect(_) | rpc::RpcError::Auth)) => {
                let mut state = pool.state.lock().unwrap();
                state.abort_payment();
                let _ = state.save(&pool.cfg.state_path);
                drop(state);
                note(pool, &format!("payout to {} not sent: {e}", stratum::short(&addr)));
                break;
            }
            Err(e) => {
                let mut state = pool.state.lock().unwrap();
                state.suspend_payment();
                let _ = state.save(&pool.cfg.state_path);
                drop(state);
                log(&format!("PAYMENT TO CHECK: {} CANARY to {addr}: {e}. This address is not paid again until the register is corrected by hand", fmt_canary(send)));
                break;
            }
        }
    }
    if let Err(e) = pool.node.call("lock", json!([])) {
        log(&format!("WARNING: the wallet was not locked again: {e}"));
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
        let (status, body) = if method != "GET" {
            ("405 Method Not Allowed", json!({"error": "GET only"}))
        } else if path == "/pool/stats" {
            ("200 OK", stats(&pool))
        } else if let Some(addr) = path.strip_prefix("/pool/miner/") {
            if !addr.is_empty() && addr.len() <= 200 && addr.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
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
    let job = pool.last_job.read().unwrap().clone();
    let state = pool.state.lock().unwrap();
    let count = |status: BlockStatus| state.blocks.iter().filter(|b| b.status == status).count();
    let owed: u64 = state.accounts.values().map(|a| a.balance).sum();
    let paid: u64 = state.accounts.values().map(|a| a.paid).sum();
    let pending: u64 = state.blocks.iter().filter(|b| b.status == BlockStatus::Pending).flat_map(|b| b.credits.iter()).map(|c| c.1).sum();
    let blocks: Vec<Value> = state.blocks.iter().rev().take(50).map(|b| json!({
        "height": b.height, "hash": b.hash, "mode": mode_name(b.mode), "finder": b.finder, "worker": b.worker, "time": b.t,
        "reward": fmt_canary(b.reward), "status": b.status, "confirmations_needed": pool.cfg.confirmations,
    })).collect();
    let payments: Vec<Value> = state.payments.iter().rev().take(50).map(|p| json!({
        "time": p.t, "address": p.addr, "amount": fmt_canary(p.amount), "fee": fmt_canary(p.fee), "txid": p.txid,
    })).collect();
    json!({
        "pool": "xtrapool-canary", "version": env!("CARGO_PKG_VERSION"), "coin": "CANARY", "network": pool.network,
        "time": t, "uptime": t.saturating_sub(pool.started),
        "fee_percent": pool.cfg.fee_bps as f64 / 100.0,
        "min_payout": fmt_canary(pool.cfg.min_payout),
        "confirmations": pool.cfg.confirmations,
        "payouts": pool.wallet_password.is_some(),
        "paused": *pool.paused.lock().unwrap(),
        // Read by the pool server's installer: its relay must send the PROXY line exactly
        // when the pool expects one.
        "proxy_protocol": pool.cfg.proxy_protocol,
        "hashrate_unit": "tickets/s",
        "modes": {"pplns": mode_json("pplns", pool.cfg.listen_pplns), "solo": mode_json("solo", pool.cfg.listen_solo)},
        "network_height": job.as_ref().map(|j| j.height.saturating_sub(1)),
        "network_difficulty": job.as_ref().map(|j| j.net_diff),
        "block_reward": job.as_ref().map(|j| fmt_canary(j.reward)),
        "blocks_pending": count(BlockStatus::Pending), "blocks_confirmed": count(BlockStatus::Confirmed), "blocks_orphaned": count(BlockStatus::Orphaned),
        "owed": fmt_canary(owed), "pending": fmt_canary(pending), "paid": fmt_canary(paid), "kept": fmt_canary(state.kept),
        "payments_to_check": state.unresolved.len(),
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
        "time": p.t, "amount": fmt_canary(p.amount), "fee": fmt_canary(p.fee), "txid": p.txid,
    })).collect();
    json!({
        "address": addr, "hashrate": total, "hashrate_unit": "tickets/s", "workers": workers,
        "balance": fmt_canary(account.balance), "pending": fmt_canary(state.pending_of(addr)),
        "paid": fmt_canary(account.paid), "fees": fmt_canary(account.fees),
        "payment_to_check": state.is_blocked(addr),
        "payments": payments,
    })
}
