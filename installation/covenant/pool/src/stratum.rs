//! The miners' side: the JSON lines XMRig speaks (the Covenant Standard project's
//! MINING_SOFTWARE.md, section 6), one thread per connection, and behind each miner one
//! connection of its own to the node's work server.
//!
//! The node gives every connection work of its own (each job carries a tag that is its
//! alone), so two miners never search the same block. The pool logs in there with the
//! POOL's address: a block found pays the pool, which shares it out (PPLNS or solo). The
//! pool hands the node's job on with an easier target, checks every answer itself with
//! the project's RandomX engine, and passes on to the node only an answer that is a block.
//!
//!   -> {"id":1,"method":"login","params":{"login":"CVN_...[.machine]","pass":"x"}}
//!   <- {"id":1,"result":{"id":"<session>","job":{"blob","job_id","target","algo","height","seed_hash"},"status":"OK"}}
//!   <- {"method":"job","params":{...}}
//!   -> {"id":2,"method":"submit","params":{"id":"<session>","job_id":"..","nonce":"8 hex","result":".."}}

use crate::ledger::Mode;
use crate::{log, now, Pool};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 16 * 1024;
const IDLE_SECONDS: u64 = 900;
const RATE_WINDOW: u64 = 600;
const JOBS_KEPT: usize = 8;
/// The node closes a miner that has said nothing for ten minutes: the pool says a word
/// to it on each connection well before that.
const UPSTREAM_KEEPALIVE: Duration = Duration::from_secs(120);
const BLOB_SIZE: usize = 43;
const NONCE_AT: usize = 39;

/// A job of the node, as handed to one miner.
pub struct JobRec {
    pub id: String,
    pub blob: Vec<u8>,
    pub seed: Vec<u8>,
    pub seed_hex: String,
    pub height: u64,
    /// The node's own target: an answer under it is a block.
    pub net_target: u64,
    /// The difficulty this job was handed out with.
    pub share_diff: u64,
    seen: HashSet<[u8; 4]>,
    solved: bool,
}

pub struct Conn {
    pub id: u64,
    pub mode: Mode,
    pub peer: String,
    writer: Mutex<TcpStream>,
    upstream: Mutex<Option<TcpStream>>,
    /// Answers of the node to what this connection handed in, by request number.
    waiting: Mutex<HashMap<u64, mpsc::Sender<Value>>>,
    next_request: AtomicU64,
    pub inner: Mutex<ConnState>,
}

pub struct ConnState {
    pub addr: Option<String>,
    pub worker: String,
    /// The session the node gave this connection.
    upstream_session: String,
    pub diff: u64,
    jobs: VecDeque<JobRec>,
    window_start: Instant,
    window_shares: u32,
    /// (time, difficulty) of the accepted shares of the last ten minutes.
    recent: VecDeque<(u64, u64)>,
    pub accepted: u64,
    pub rejected: u64,
    invalid: u32,
    pub since: u64,
    pub last_share: u64,
}

/// The 8-byte target XMRig is given for a difficulty: (2^64 - 1) / difficulty.
pub fn target_of(diff: u64) -> u64 {
    u64::MAX / diff.max(1)
}

pub fn diff_of(target: u64) -> u64 {
    u64::MAX / target.max(1)
}

/// The part of a RandomX hash a miner compares with its target: the last 8 bytes, lowest first.
pub fn tail_of(hash: &[u8; 32]) -> u64 {
    u64::from_le_bytes(hash[24..32].try_into().unwrap())
}

fn target_hex(target: u64) -> String {
    hex::encode(target.to_le_bytes())
}

fn parse_target(text: &str) -> Option<u64> {
    let bytes = hex::decode(text).ok()?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

impl Conn {
    fn send(&self, value: &Value) -> bool {
        let mut line = value.to_string();
        line.push('\n');
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(line.as_bytes()).is_ok()
    }

    fn send_upstream(&self, value: &Value) -> bool {
        let mut line = value.to_string();
        line.push('\n');
        match self.upstream.lock().unwrap().as_mut() {
            Some(stream) => stream.write_all(line.as_bytes()).is_ok(),
            None => false,
        }
    }

    pub fn close(&self) {
        let _ = self.writer.lock().unwrap().shutdown(Shutdown::Both);
        if let Some(stream) = self.upstream.lock().unwrap().as_ref() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn reply(&self, id: &Value, result: Value) -> bool {
        self.send(&json!({"id": id, "jsonrpc": "2.0", "error": null, "result": result}))
    }

    fn refuse(&self, id: &Value, message: &str) -> bool {
        self.send(&json!({"id": id, "jsonrpc": "2.0", "error": {"code": -1, "message": message}, "result": null}))
    }
}

impl ConnState {
    /// Hashes per second, from the accepted shares of the last ten minutes.
    pub fn rate(&mut self, t: u64) -> f64 {
        while self.recent.front().is_some_and(|(at, _)| *at + RATE_WINDOW < t) {
            self.recent.pop_front();
        }
        let sum: u64 = self.recent.iter().map(|(_, d)| *d).sum();
        let span = t.saturating_sub(self.since).clamp(30, RATE_WINDOW);
        sum as f64 / span as f64
    }

    /// Variable difficulty: aims at one share every `share_time` seconds. Returns the new
    /// difficulty when it moves by a quarter or more. It takes effect with the next job.
    pub(crate) fn retarget(&mut self, share_time: f64, min_diff: u64) -> Option<u64> {
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if self.window_shares < 8 && elapsed < share_time * 4.0 {
            return None;
        }
        let per_share = if self.window_shares == 0 { elapsed * 2.0 } else { elapsed / f64::from(self.window_shares) };
        // Steps of a factor two at most, so that a lucky or unlucky run of a few shares does
        // not throw the difficulty about; sixteen when the shares come eight times too fast
        // (a large miner on its first seconds), since each one costs the pool a full hash.
        let up = if per_share * 8.0 < share_time { 16.0 } else { 2.0 };
        let ratio = (share_time / per_share.max(0.001)).clamp(0.5, up);
        let wanted = ((self.diff as f64 * ratio).round() as u64).max(min_diff);
        self.window_start = Instant::now();
        self.window_shares = 0;
        let moved = (wanted as f64 - self.diff as f64).abs() / self.diff as f64;
        if moved < 0.25 {
            return None;
        }
        self.diff = wanted;
        Some(wanted)
    }

    /// Keeps a job of the node and gives what the miner is sent for it.
    fn take_job(&mut self, job: &Value) -> Option<Value> {
        let text = |key: &str| job.get(key).and_then(Value::as_str).unwrap_or("");
        let blob = hex::decode(text("blob")).ok().filter(|b| b.len() == BLOB_SIZE)?;
        let seed = hex::decode(text("seed_hash")).ok().filter(|s| s.len() == 32)?;
        let net_target = parse_target(text("target"))?;
        let height = job.get("height").and_then(Value::as_u64)?;
        let id = text("job_id").to_string();
        if id.is_empty() || id.len() > 64 {
            return None;
        }
        // A share is never asked to be harder than a block.
        let share_diff = self.diff.min(diff_of(net_target)).max(1);
        // The chain moved on: the jobs of the heights before are over.
        if self.jobs.back().is_some_and(|last| last.height != height) {
            self.jobs.clear();
        }
        self.jobs.retain(|kept| kept.id != id);
        self.jobs.push_back(JobRec { id: id.clone(), blob, seed, seed_hex: text("seed_hash").to_string(), height, net_target, share_diff, seen: HashSet::new(), solved: false });
        while self.jobs.len() > JOBS_KEPT {
            self.jobs.pop_front();
        }
        Some(json!({
            "blob": text("blob"), "job_id": id, "target": target_hex(target_of(share_diff).max(net_target)),
            "algo": "rx/0", "height": height, "seed_hash": text("seed_hash"),
        }))
    }
}

/// Lowers the difficulty of the miners that send too few shares (the ones that send too
/// many are handled when their shares arrive). The next job carries it.
pub fn retarget_idle(pool: &Pool) {
    let conns: Vec<Arc<Conn>> = pool.conns.lock().unwrap().values().cloned().collect();
    for conn in conns {
        let mut state = conn.inner.lock().unwrap();
        if state.addr.is_some() {
            state.retarget(pool.cfg.share_time, pool.cfg.min_diff);
        }
    }
}

pub fn serve(pool: Arc<Pool>, listener: TcpListener, mode: Mode) {
    for stream in listener.incoming() {
        if pool.stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(stream) = stream else { continue };
        let pool = pool.clone();
        let spawned = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            let _ = handle(pool, stream, mode);
        });
        if spawned.is_err() {
            log("cannot start a thread for a new miner connection");
        }
    }
}

fn handle(pool: Arc<Pool>, stream: TcpStream, mode: Mode) -> Result<(), String> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(IDLE_SECONDS)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut peer = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);

    if pool.cfg.proxy_protocol {
        // First line added by the relay of the pool server: "PROXY TCP4 <miner> <relay> <port> <port>".
        let mut line = String::new();
        (&mut reader).take(256).read_line(&mut line).map_err(|e| e.to_string())?;
        let mut parts = line.split_whitespace();
        if parts.next() != Some("PROXY") {
            return Err("no PROXY line".into());
        }
        if let (Some(_family), Some(source)) = (parts.next(), parts.next()) {
            if source.parse::<std::net::IpAddr>().is_ok() {
                peer = source.to_string();
            }
        }
    }

    let conn = {
        let mut conns = pool.conns.lock().unwrap();
        if conns.len() >= pool.cfg.max_conns {
            return Err("too many connections".into());
        }
        if pool.cfg.max_per_ip > 0 && conns.values().filter(|c| c.peer == peer).count() >= pool.cfg.max_per_ip {
            return Err("too many connections from one address".into());
        }
        let id = pool.next_conn.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Conn {
            id,
            mode,
            peer: peer.clone(),
            writer: Mutex::new(stream),
            upstream: Mutex::new(None),
            waiting: Mutex::new(HashMap::new()),
            next_request: AtomicU64::new(10),
            inner: Mutex::new(ConnState {
                addr: None,
                worker: String::new(),
                upstream_session: String::new(),
                diff: pool.cfg.start_diff,
                jobs: VecDeque::new(),
                window_start: Instant::now(),
                window_shares: 0,
                recent: VecDeque::new(),
                accepted: 0,
                rejected: 0,
                invalid: 0,
                since: now(),
                last_share: 0,
            }),
        });
        conns.insert(id, conn.clone());
        conn
    };
    let result = session(&pool, &conn, &mut reader);
    pool.conns.lock().unwrap().remove(&conn.id);
    conn.close();
    result
}

fn session(pool: &Arc<Pool>, conn: &Arc<Conn>, reader: &mut BufReader<TcpStream>) -> Result<(), String> {
    loop {
        let mut line = String::new();
        let read = reader.by_ref().take(MAX_LINE).read_line(&mut line).map_err(|e| e.to_string())?;
        if read == 0 || pool.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !line.ends_with('\n') {
            return Err("line too long".into());
        }
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
            return Err("not JSON".into());
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        let logged_in = conn.inner.lock().unwrap().addr.is_some();
        match message.get("method").and_then(Value::as_str).unwrap_or("") {
            "login" if logged_in => {
                conn.refuse(&id, "this connection is already logged in");
            }
            "login" => {
                if let Some(reason) = pool.paused.lock().unwrap().clone() {
                    conn.refuse(&id, &format!("the pool hands out no work for now: {reason}"));
                    return Err("paused".into());
                }
                let (addr, worker) = match authorize(pool, &text("login")) {
                    Ok(pair) => pair,
                    Err(reason) => {
                        conn.refuse(&id, &reason);
                        return Err("login refused".into());
                    }
                };
                match open_upstream(pool, conn) {
                    Ok(first) => {
                        let job = {
                            let mut state = conn.inner.lock().unwrap();
                            state.addr = Some(addr);
                            state.worker = worker;
                            state.since = now();
                            state.window_start = Instant::now();
                            state.take_job(&first)
                        };
                        let Some(job) = job else {
                            conn.refuse(&id, "the node's work was not understood");
                            return Err("first job not understood".into());
                        };
                        conn.reply(&id, json!({"id": format!("{:x}", conn.id), "job": job, "extensions": ["algo", "keepalive"], "status": "OK"}));
                    }
                    Err(reason) => {
                        conn.refuse(&id, &reason);
                        return Err(reason);
                    }
                }
            }
            "submit" if logged_in => {
                let outcome = submit(pool, conn, &text("job_id"), &text("nonce"));
                let mut kick = false;
                match &outcome {
                    Ok(()) => {
                        conn.reply(&id, json!({"status": "OK"}));
                    }
                    Err(reason) => {
                        let mut state = conn.inner.lock().unwrap();
                        state.rejected += 1;
                        kick = state.invalid >= 30;
                        drop(state);
                        conn.refuse(&id, reason);
                    }
                }
                if kick {
                    log(&format!("miner {} disconnected: too many invalid shares", conn.peer));
                    return Err("too many invalid shares".into());
                }
            }
            "keepalived" if logged_in => {
                conn.reply(&id, json!({"status": "KEEPALIVED"}));
            }
            "getjob" if logged_in => {
                // The miner already holds the newest job: the node sends each one as it is made.
                let state = conn.inner.lock().unwrap();
                match state.jobs.back() {
                    Some(job) => {
                        let job = json!({
                            "blob": hex::encode(&job.blob), "job_id": job.id, "target": target_hex(target_of(job.share_diff).max(job.net_target)),
                            "algo": "rx/0", "height": job.height, "seed_hash": job.seed_hex,
                        });
                        drop(state);
                        conn.reply(&id, job);
                    }
                    None => {
                        drop(state);
                        conn.refuse(&id, "no work available");
                    }
                }
            }
            "submit" | "keepalived" | "getjob" => {
                conn.refuse(&id, "log in first");
                return Err("not logged in".into());
            }
            _ => {
                conn.refuse(&id, "unknown method");
            }
        }
    }
}

/// "CVN_..." alone, or followed by ".machine" or "+machine". The address is checked by
/// the project's own signing program, once.
fn authorize(pool: &Pool, login: &str) -> Result<(String, String), String> {
    let cut = login.find(['.', '+']).unwrap_or(login.len());
    let (addr, worker) = (&login[..cut], login.get(cut + 1..).unwrap_or(""));
    if !is_address_shaped(addr) {
        return Err("log in with a CVN wallet address: CVN_ followed by 48 characters, then .machine if you wish".into());
    }
    if addr == pool.cfg.pool_address {
        return Err("this is the pool's own address: log in with yours".into());
    }
    let worker: String = worker.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).take(32).collect();
    if !pool.valid_addrs.lock().unwrap().contains(addr) {
        if !crate::pay::address_is_valid(pool, addr)? {
            return Err("this is not a CVN address (a character is wrong): check it".into());
        }
        let mut valid = pool.valid_addrs.lock().unwrap();
        if valid.len() > 100_000 {
            valid.clear();
        }
        valid.insert(addr.to_string());
    }
    Ok((addr.to_string(), worker))
}

pub fn is_address_shaped(addr: &str) -> bool {
    addr.len() == 52 && addr.starts_with("CVN_") && addr[4..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Connects to the node's work server and logs in for the pool. Gives the first job, and
/// starts the thread that reads what the node sends on that connection.
fn open_upstream(pool: &Arc<Pool>, conn: &Arc<Conn>) -> Result<Value, String> {
    let (stream, session, job) = login_at_node(pool, &format!("m{:x}", conn.id))?;
    let reader = stream.try_clone().map_err(|e| e.to_string())?;
    *conn.upstream.lock().unwrap() = Some(stream);
    conn.inner.lock().unwrap().upstream_session = session;
    let (pool, conn) = (pool.clone(), conn.clone());
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            follow_upstream(&pool, &conn, reader);
            // The node's side is gone: the miner connects again and gets a new one.
            conn.close();
        })
        .map_err(|_| "the pool cannot take another miner for now".to_string())?;
    Ok(job)
}

/// One login at the node's work server, for the pool's address. Used for every miner and
/// for the pool's own connection (see `main.rs`).
pub fn login_at_node(pool: &Pool, name: &str) -> Result<(TcpStream, String, Value), String> {
    let mut stream = TcpStream::connect_timeout(&pool.cfg.work, Duration::from_secs(5)).map_err(|_| "the pool's node gives no work for now".to_string())?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let login = json!({"id": 1, "jsonrpc": "2.0", "method": "login", "params": {"login": format!("{}.{name}", pool.cfg.pool_address), "pass": "x", "agent": concat!("xtrapool-covenant/", env!("CARGO_PKG_VERSION"))}});
    stream.write_all(format!("{login}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream.try_clone().map_err(|e| e.to_string())?).take(MAX_LINE).read_line(&mut line).map_err(|_| "the pool's node did not answer".to_string())?;
    let answer: Value = serde_json::from_str(line.trim()).map_err(|_| "the pool's node did not answer".to_string())?;
    if let Some(message) = answer.get("error").filter(|e| !e.is_null()).and_then(|e| e.get("message")).and_then(Value::as_str) {
        return Err(format!("the pool's node gives no work for now: {message}"));
    }
    let result = answer.get("result").ok_or("the pool's node did not answer")?;
    let session = result.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let job = result.get("job").cloned().ok_or("the pool's node gave no work")?;
    Ok((stream, session, job))
}

/// Reads the node's side of one miner: new jobs go on to the miner with its own target,
/// answers go to whoever waits for them.
fn follow_upstream(pool: &Pool, conn: &Conn, stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream);
    let mut spoke = Instant::now();
    let mut pending = String::new();
    loop {
        if pool.stop.load(Ordering::Relaxed) {
            return;
        }
        if spoke.elapsed() >= UPSTREAM_KEEPALIVE {
            let session = conn.inner.lock().unwrap().upstream_session.clone();
            if !conn.send_upstream(&json!({"id": 0, "jsonrpc": "2.0", "method": "keepalived", "params": {"id": session}})) {
                return;
            }
            spoke = Instant::now();
        }
        match reader.by_ref().take(MAX_LINE).read_line(&mut pending) {
            Ok(0) => return,
            Ok(_) if !pending.ends_with('\n') => continue,
            Ok(_) => {}
            // Nothing for thirty seconds: time for a word to the node, at most.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => return,
        }
        let line = std::mem::take(&mut pending);
        let Ok(message) = serde_json::from_str::<Value>(line.trim()) else { continue };
        if message.get("method").and_then(Value::as_str) == Some("job") {
            let Some(params) = message.get("params") else { continue };
            let job = conn.inner.lock().unwrap().take_job(params);
            if let Some(job) = job {
                if !conn.send(&json!({"jsonrpc": "2.0", "method": "job", "params": job})) {
                    return;
                }
            }
        } else if let Some(request) = message.get("id").and_then(Value::as_u64) {
            if let Some(waiter) = conn.waiting.lock().unwrap().remove(&request) {
                let _ = waiter.send(message);
            }
        }
    }
}

fn submit(pool: &Pool, conn: &Conn, job_id: &str, nonce_hex: &str) -> Result<(), String> {
    let nonce: [u8; 4] = hex::decode(nonce_hex).ok().and_then(|b| b.try_into().ok()).ok_or("malformed nonce")?;
    if nonce_hex.len() != 8 {
        return Err("malformed nonce".into());
    }
    // 1. The job, and the nonce once only.
    let (addr, worker, mut blob, seed, height, net_target, share_diff) = {
        let mut state = conn.inner.lock().unwrap();
        let Some(addr) = state.addr.clone() else {
            return Err("log in first".into());
        };
        let worker = state.worker.clone();
        let Some(job) = state.jobs.iter_mut().find(|j| j.id == job_id) else {
            return Err("unknown or expired job".into());
        };
        if job.solved {
            return Err("stale job: this height has its block".into());
        }
        if !job.seen.insert(nonce) {
            state.invalid += 1;
            return Err("duplicate share".into());
        }
        (addr, worker, job.blob.clone(), job.seed.clone(), job.height, job.net_target, job.share_diff)
    };
    // A job of a height the chain has left is worth nothing.
    if pool.tip_height.load(Ordering::Relaxed) > height {
        return Err("stale job: the chain moved on".into());
    }

    // 2. The hash, worked out again here. Only so many at a time.
    blob[NONCE_AT..NONCE_AT + 4].copy_from_slice(&nonce);
    let hash = {
        let _permit = pool.checks.acquire();
        pool.engine.hash(height, &seed, &blob)
    };
    let Some(hash) = hash else {
        return Err("the pool could not check this share".into());
    };
    let tail = tail_of(&hash);
    let is_block = tail < net_target;
    if tail >= target_of(share_diff) && !is_block {
        conn.inner.lock().unwrap().invalid += 1;
        return Err("low difficulty share".into());
    }

    // 3. The share counts.
    let t = now();
    {
        let mut state = conn.inner.lock().unwrap();
        state.accepted += 1;
        state.last_share = t;
        state.window_shares += 1;
        state.recent.push_back((t, share_diff));
        state.invalid = state.invalid.saturating_sub(1);
        state.retarget(pool.cfg.share_time, pool.cfg.min_diff);
    }
    let net_diff = diff_of(net_target);
    if conn.mode == Mode::Pplns {
        pool.state.lock().unwrap().add_share(&addr, share_diff, t, pool.cfg.pplns_window * net_diff as f64);
    }

    // 4. A block? The node judges it: it is handed the same answer, on this miner's
    // connection, where the job came from.
    if is_block {
        let request = conn.next_request.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        conn.waiting.lock().unwrap().insert(request, sender);
        let session = conn.inner.lock().unwrap().upstream_session.clone();
        let handed = conn.send_upstream(&json!({"id": request, "jsonrpc": "2.0", "method": "submit", "params": {"id": session, "job_id": job_id, "nonce": nonce_hex, "result": hex::encode(hash)}}));
        let answer = if handed { receiver.recv_timeout(Duration::from_secs(20)).ok() } else { None };
        conn.waiting.lock().unwrap().remove(&request);
        let taken = answer.as_ref().and_then(|a| a.get("result")).and_then(|r| r.get("status")).and_then(Value::as_str) == Some("OK");
        if taken {
            // The jobs of this height are over on this connection; the others learn it from
            // the node's next job, and from the chain's height.
            for job in conn.inner.lock().unwrap().jobs.iter_mut() {
                job.solved = true;
            }
            pool.tip_height.fetch_max(height, Ordering::Relaxed);
            crate::block_found(pool, conn.mode, &addr, &worker, height, u32::from_le_bytes(nonce), net_diff as f64, t);
        } else {
            let why = answer
                .as_ref()
                .and_then(|a| a.get("error"))
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("no answer from the node");
            log(&format!("block candidate at height {height} by {} not kept by the node: {why}", short(&addr)));
        }
    }
    Ok(())
}

pub fn short(addr: &str) -> String {
    if addr.len() > 20 {
        format!("{}…{}", &addr[..12], &addr[addr.len() - 6..])
    } else {
        addr.to_string()
    }
}

pub fn dot(worker: &str) -> String {
    if worker.is_empty() {
        String::new()
    } else {
        format!(".{worker}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(diff: u64, shares: u32, seconds: u64) -> ConnState {
        let past = Instant::now() - Duration::from_secs(seconds);
        ConnState {
            addr: Some("a".into()),
            worker: String::new(),
            upstream_session: String::new(),
            diff,
            jobs: VecDeque::new(),
            window_start: past,
            window_shares: shares,
            recent: VecDeque::new(),
            accepted: 0,
            rejected: 0,
            invalid: 0,
            since: 0,
            last_share: 0,
        }
    }

    #[test]
    fn variable_difficulty() {
        // Too few shares and too little time: nothing moves.
        assert_eq!(state(32, 3, 10).retarget(20.0, 4), None);
        // Eight shares in 80 s for a wish of 20 s: twice too fast, doubled.
        assert_eq!(state(100, 8, 80).retarget(20.0, 4), Some(200));
        // Eight shares in 2 s: far too fast, sixteen times at once.
        assert_eq!(state(32, 8, 2).retarget(20.0, 4), Some(512));
        // Two shares in 160 s: four times too slow, halved only.
        assert_eq!(state(400, 2, 160).retarget(20.0, 4), Some(200));
        // No share at all: halved, never under the floor.
        assert_eq!(state(6, 0, 200).retarget(20.0, 4), Some(4));
        assert_eq!(state(4, 0, 200).retarget(20.0, 4), None);
        // About right: left alone.
        assert_eq!(state(200, 8, 150).retarget(20.0, 4), None);
    }

    /// The targets of the project's MINING_SOFTWARE.md, section 5.
    #[test]
    fn targets_as_the_project_publishes_them() {
        assert_eq!(target_hex(target_of(1)), "ffffffffffffffff");
        assert_eq!(target_hex(target_of(100)), "5c8fc2f5285c8f02");
        assert_eq!(target_hex(target_of(5000)), "96218e75711b0d00");
        assert_eq!(target_hex(target_of(2_500_000)), "2bafa6fcb5060000");
        assert_eq!(parse_target("5c8fc2f5285c8f02"), Some(target_of(100)));
        assert_eq!(diff_of(target_of(5000)), 5000);
        assert_eq!(parse_target("5c8f"), None);
    }

    /// The job of the same page, section 6: kept, and handed on with the miner's target.
    #[test]
    fn a_job_of_the_node_is_handed_on_with_an_easier_target() {
        let job = json!({"blob": "010000000000000123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef00000000", "job_id": "1",
            "target": "2bafa6fcb5060000", "algo": "rx/0", "height": 7, "seed_hash": "f06f41b64ea81648531dd486e85dca97bf56df4b3463822e93e406c0ed5f8936"});
        let mut s = state(5000, 0, 0);
        let sent = s.take_job(&job).unwrap();
        assert_eq!(sent["target"], "96218e75711b0d00");
        assert_eq!((sent["blob"].clone(), sent["job_id"].clone(), sent["height"].clone()), (job["blob"].clone(), json!("1"), json!(7)));
        assert_eq!((s.jobs[0].share_diff, s.jobs[0].net_target, s.jobs[0].blob.len()), (5000, target_of(2_500_000), 43));
        // Never harder than a block.
        let mut hard = state(9_000_000, 0, 0);
        assert_eq!(hard.take_job(&job).unwrap()["target"], "2bafa6fcb5060000");
        assert_eq!(hard.jobs[0].share_diff, 2_500_000);
        // Another height: the jobs before are dropped. The same height: kept beside.
        let mut same = job.clone();
        same["job_id"] = json!("2");
        s.take_job(&same).unwrap();
        assert_eq!(s.jobs.len(), 2);
        let mut next = job.clone();
        next["job_id"] = json!("3");
        next["height"] = json!(8);
        s.take_job(&next).unwrap();
        assert_eq!(s.jobs.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), vec!["3"]);
        // A blob of another size is no job.
        let mut bad = job.clone();
        bad["blob"] = json!("0100");
        assert!(s.take_job(&bad).is_none());
    }

    #[test]
    fn addresses_and_hash_tails() {
        assert!(is_address_shaped("CVN_2c5ca880fca57a45b375e8a51ca757ad9bada8ec20eee26b"));
        assert!(!is_address_shaped("cvn_2c5ca880fca57a45b375e8a51ca757ad9bada8ec20eee26b"));
        assert!(!is_address_shaped("CVN_2C5CA880fca57a45b375e8a51ca757ad9bada8ec20eee26b"));
        assert!(!is_address_shaped("CVN_2c5ca880"));
        // The example answer of MINING_SOFTWARE.md, section 6, for difficulty 100.
        let hash: [u8; 32] = hex::decode("167d8e6267477edd82bd69c5e51750381639bda9e79f572638eb9f4760efdf00").unwrap().try_into().unwrap();
        assert!(tail_of(&hash) < target_of(100));
    }
}
