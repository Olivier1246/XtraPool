//! The miners' side: the line protocol of `canary pool-mine` (README of the project,
//! "Pool mining"), one thread per connection.
//!
//!   -> {"id":1,"method":"mining.subscribe","params":["agent"]}
//!   <- {"id":1,"result":["<session>","<extranonce: 4 hex digits>"],"error":null}
//!   -> {"id":2,"method":"mining.authorize","params":["<address>[.<machine>]","x"]}
//!   <- {"id":null,"method":"mining.set_target","params":["<64 hex digits>"]}
//!   <- {"id":null,"method":"mining.notify","params":["<job>","<header hex>",<height>,<clean>]}
//!   -> {"id":3,"method":"mining.submit","params":["<user>","<job>","<nonce: 16 hex>","v1,v2,..."]}

use crate::ledger::Mode;
use crate::work::{self, Job};
use crate::{log, now, Pool};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 8192;
const IDLE_SECONDS: u64 = 900;
/// A changed target reaches the miner a moment later: shares found against the previous
/// one are still taken for this long.
const GRACE: Duration = Duration::from_secs(20);
const RATE_WINDOW: u64 = 600;

pub struct Conn {
    pub id: u64,
    pub mode: Mode,
    pub peer: String,
    pub extranonce: u16,
    writer: Mutex<TcpStream>,
    pub inner: Mutex<ConnState>,
}

pub struct ConnState {
    pub addr: Option<String>,
    pub worker: String,
    pub diff: u64,
    prev_diff: u64,
    changed_at: Instant,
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

impl Conn {
    fn send(&self, value: &Value) -> bool {
        let mut line = value.to_string();
        line.push('\n');
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(line.as_bytes()).is_ok()
    }

    pub fn close(&self) {
        let _ = self.writer.lock().unwrap().shutdown(Shutdown::Both);
    }

    fn send_work(&self, job: &Job, clean: bool, with_target: bool) -> bool {
        if with_target {
            let diff = self.inner.lock().unwrap().diff;
            if !self.send(&json!({"id": null, "method": "mining.set_target", "params": [hex::encode(work::target_for(diff))]})) {
                return false;
            }
        }
        self.send(&json!({"id": null, "method": "mining.notify", "params": [job.id, hex::encode(&job.header), job.height, clean]}))
    }
}

impl ConnState {
    /// Tickets per second, from the accepted shares of the last ten minutes.
    pub fn rate(&mut self, t: u64) -> f64 {
        while self.recent.front().is_some_and(|(at, _)| *at + RATE_WINDOW < t) {
            self.recent.pop_front();
        }
        let sum: u64 = self.recent.iter().map(|(_, d)| *d).sum();
        let span = t.saturating_sub(self.since).clamp(30, RATE_WINDOW);
        sum as f64 / span as f64
    }

    /// Variable difficulty: aims at one share every `share_time` seconds. Returns the new
    /// difficulty when it moves by a quarter or more.
    pub(crate) fn retarget(&mut self, share_time: f64, min_diff: u64) -> Option<u64> {
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if self.window_shares < 8 && elapsed < share_time * 4.0 {
            return None;
        }
        let per_share = if self.window_shares == 0 { elapsed * 2.0 } else { elapsed / f64::from(self.window_shares) };
        // Steps of a factor two at most, so that a lucky or unlucky run of a few shares does
        // not throw the difficulty about; sixteen when the shares come eight times too fast
        // (a large miner on its first seconds), since each one costs the pool a full check.
        let up = if per_share * 8.0 < share_time { 16.0 } else { 2.0 };
        let ratio = (share_time / per_share.max(0.001)).clamp(0.5, up);
        let wanted = ((self.diff as f64 * ratio).round() as u64).max(min_diff);
        self.window_start = Instant::now();
        self.window_shares = 0;
        let moved = (wanted as f64 - self.diff as f64).abs() / self.diff as f64;
        if moved < 0.25 {
            return None;
        }
        self.prev_diff = self.diff;
        self.diff = wanted;
        self.changed_at = Instant::now();
        Some(wanted)
    }
}

/// Sends the current job to every authorized miner.
pub fn broadcast(pool: &Pool, job: &Job, clean: bool) {
    let conns: Vec<Arc<Conn>> = pool.conns.lock().unwrap().values().cloned().collect();
    for conn in conns {
        if conn.inner.lock().unwrap().addr.is_some() && !conn.send_work(job, clean, false) {
            conn.close();
        }
    }
}

/// Lowers the difficulty of the miners that send too few shares (the ones that send too
/// many are handled when their shares arrive).
pub fn retarget_idle(pool: &Pool) {
    let conns: Vec<Arc<Conn>> = pool.conns.lock().unwrap().values().cloned().collect();
    for conn in conns {
        let changed = {
            let mut state = conn.inner.lock().unwrap();
            if state.addr.is_none() {
                continue;
            }
            state.retarget(pool.cfg.share_time, pool.cfg.min_diff)
        };
        if let Some(diff) = changed {
            if !conn.send(&json!({"id": null, "method": "mining.set_target", "params": [hex::encode(work::target_for(diff))]})) {
                conn.close();
            }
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

    // One extranonce per connection: the top 16 bits of every nonce of this miner.
    let (id, extranonce) = {
        let mut conns = pool.conns.lock().unwrap();
        if conns.len() >= pool.cfg.max_conns {
            return Err("too many connections".into());
        }
        if pool.cfg.max_per_ip > 0 && conns.values().filter(|c| c.peer == peer).count() >= pool.cfg.max_per_ip {
            return Err("too many connections from one address".into());
        }
        let id = pool.next_conn.fetch_add(1, Ordering::Relaxed);
        let mut extranonce = (id % 65535) as u16 + 1;
        while conns.values().any(|c| c.extranonce == extranonce) {
            extranonce = extranonce % 65535 + 1;
        }
        let conn = Arc::new(Conn {
            id,
            mode,
            peer: peer.clone(),
            extranonce,
            writer: Mutex::new(stream),
            inner: Mutex::new(ConnState {
                addr: None,
                worker: String::new(),
                diff: pool.cfg.start_diff,
                prev_diff: pool.cfg.start_diff,
                changed_at: Instant::now(),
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
        conns.insert(id, conn);
        (id, extranonce)
    };
    let conn = pool.conns.lock().unwrap().get(&id).cloned().unwrap();
    let result = session(&pool, &conn, &mut reader, extranonce);
    pool.conns.lock().unwrap().remove(&id);
    conn.close();
    result
}

fn session(pool: &Pool, conn: &Conn, reader: &mut BufReader<TcpStream>, extranonce: u16) -> Result<(), String> {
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
        let text = |i: usize| params.get(i).and_then(Value::as_str).unwrap_or("").to_string();
        match message.get("method").and_then(Value::as_str).unwrap_or("") {
            "mining.subscribe" => {
                conn.send(&json!({"id": id, "result": [format!("{:x}", conn.id), format!("{extranonce:04x}")], "error": null}));
            }
            "mining.authorize" => match authorize(pool, &text(0)) {
                Ok((addr, worker)) => {
                    {
                        let mut state = conn.inner.lock().unwrap();
                        state.addr = Some(addr);
                        state.worker = worker;
                    }
                    conn.send(&json!({"id": id, "result": true, "error": null}));
                    let job = pool.job.read().unwrap().clone();
                    match job {
                        Some(job) => {
                            conn.send_work(&job, true, true);
                        }
                        None => {
                            let diff = conn.inner.lock().unwrap().diff;
                            conn.send(&json!({"id": null, "method": "mining.set_target", "params": [hex::encode(work::target_for(diff))]}));
                        }
                    }
                }
                Err(reason) => {
                    conn.send(&json!({"id": id, "result": false, "error": reason}));
                    return Err("authorization refused".into());
                }
            },
            "mining.submit" => {
                let outcome = submit(pool, conn, &text(1), &text(2), &text(3));
                let mut kick = false;
                match &outcome {
                    Ok(()) => {
                        conn.send(&json!({"id": id, "result": true, "error": null}));
                    }
                    Err(reason) => {
                        let mut state = conn.inner.lock().unwrap();
                        state.rejected += 1;
                        kick = state.invalid >= 20;
                        drop(state);
                        conn.send(&json!({"id": id, "result": false, "error": reason}));
                    }
                }
                if kick {
                    log(&format!("miner {} disconnected: too many invalid shares", conn.peer));
                    return Err("too many invalid shares".into());
                }
            }
            _ => {
                conn.send(&json!({"id": id, "result": null, "error": "unknown method"}));
            }
        }
    }
}

/// "address" or "address.machine". The address is checked by the node, once.
fn authorize(pool: &Pool, user: &str) -> Result<(String, String), String> {
    let (addr, worker) = user.split_once('.').unwrap_or((user, ""));
    if addr.is_empty() || addr.len() > 200 || !addr.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return Err("user must be a Canary address, optionally followed by .machine".into());
    }
    let worker: String = worker.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).take(32).collect();
    if !pool.valid_addrs.lock().unwrap().contains(addr) {
        let answer = pool.node.call("validateaddress", json!([addr])).map_err(|e| format!("address not checked: {e}"))?;
        if answer.get("isvalid").and_then(Value::as_bool) != Some(true) {
            let why = answer.get("error").and_then(Value::as_str).unwrap_or("not a valid address");
            return Err(format!("address refused: {why}"));
        }
        let mut valid = pool.valid_addrs.lock().unwrap();
        if valid.len() > 100_000 {
            valid.clear();
        }
        valid.insert(addr.to_string());
    }
    Ok((addr.to_string(), worker))
}

fn submit(pool: &Pool, conn: &Conn, job_id: &str, nonce_hex: &str, vector_text: &str) -> Result<(), String> {
    let (addr, worker, diff, prev_diff, in_grace) = {
        let state = conn.inner.lock().unwrap();
        let Some(addr) = state.addr.clone() else {
            return Err("not authorized".into());
        };
        (addr, state.worker.clone(), state.diff, state.prev_diff, state.changed_at.elapsed() < GRACE)
    };
    let job = pool.jobs.lock().unwrap().iter().find(|j| j.id == job_id).cloned().ok_or("stale job")?;
    if nonce_hex.len() != 16 {
        return Err("nonce must be 16 hex digits".into());
    }
    let nonce = u64::from_str_radix(nonce_hex, 16).map_err(|_| "nonce must be 16 hex digits")?;
    if (nonce >> 48) as u16 != conn.extranonce {
        return Err("nonce outside this connection's extranonce".into());
    }
    let vector: Vec<i64> = vector_text.split(',').map(|v| v.trim().parse::<i64>()).collect::<Result<_, _>>().map_err(|_| "bad vector")?;
    let bad = |reason: &str, weight: u32| -> String {
        conn.inner.lock().unwrap().invalid += weight;
        reason.to_string()
    };

    // 1. Cheap check against the share target (the previous one too, just after a change).
    let mut credited = diff;
    let mut hash = work::precheck(&job.header, nonce, &vector, &work::target_for(diff));
    if hash.is_none() && in_grace && prev_diff < diff {
        credited = prev_diff;
        hash = work::precheck(&job.header, nonce, &vector, &work::target_for(prev_diff));
    }
    let Some(hash) = hash else {
        return Err(bad("above the share target, or not a vector of this nonce", 1));
    };
    if !job.seen.lock().unwrap().insert(nonce) {
        return Err(bad("duplicate share", 1));
    }

    // 2. Full check: the search is run again, as the node will do. Only so many at a time.
    let full = {
        let _permit = pool.checks.acquire();
        work::ticket(&job.header, nonce)
    };
    if full != Some(hash) {
        // The nonce itself is not used up: the true share of this nonce stays acceptable.
        job.seen.lock().unwrap().remove(&nonce);
        return Err(bad("the vector is not the one the search returns", 5));
    }

    // 3. The share counts.
    let t = now();
    let changed = {
        let mut state = conn.inner.lock().unwrap();
        state.accepted += 1;
        state.last_share = t;
        state.window_shares += 1;
        state.recent.push_back((t, credited));
        state.invalid = state.invalid.saturating_sub(1);
        state.retarget(pool.cfg.share_time, pool.cfg.min_diff)
    };
    if conn.mode == Mode::Pplns {
        pool.state.lock().unwrap().add_share(&addr, credited, t, pool.cfg.pplns_window * job.net_diff);
    }
    if let Some(new_diff) = changed {
        conn.send(&json!({"id": null, "method": "mining.set_target", "params": [hex::encode(work::target_for(new_diff))]}));
    }

    // 4. A block? One submission at a time, and one block per height: once the node has
    // taken a block of the pool, the other shares of that height are shares only.
    if hash < job.net_target {
        let _one = pool.submitting.lock().unwrap();
        if job.solved.load(Ordering::Relaxed) {
            return Ok(());
        }
        match work::seal(&job.block, nonce) {
            Some(sealed) => match pool.node.call("submitblock", json!([hex::encode(&sealed)])) {
                Ok(answer) => {
                    let result = answer.get("result").and_then(Value::as_str).unwrap_or("").to_string();
                    let block_hash = answer.get("hash").and_then(Value::as_str).unwrap_or("").to_string();
                    if result == "extended" || result == "reorg" {
                        // The jobs of this height are over: their later shares are stale.
                        {
                            let mut jobs = pool.jobs.lock().unwrap();
                            for other in jobs.iter() {
                                other.solved.store(true, Ordering::Relaxed);
                            }
                            jobs.clear();
                        }
                        *pool.job.write().unwrap() = None;
                        let mut state = pool.state.lock().unwrap();
                        state.add_block(conn.mode, &addr, &worker, job.height, &block_hash, job.reward, pool.cfg.fee_bps, job.net_diff, t);
                        if let Err(e) = state.save(&pool.cfg.state_path) {
                            log(&format!("REGISTER NOT WRITTEN after a block: {e}"));
                        }
                        log(&format!("BLOCK {} found by {}{} ({:?}), hash {}", job.height, short(&addr), dot(&worker), conn.mode, block_hash));
                    } else {
                        log(&format!("block candidate at height {} not kept by the node: {result}", job.height));
                    }
                    pool.refresh.store(true, Ordering::Relaxed);
                }
                Err(e) => log(&format!("block candidate at height {} not submitted: {e}", job.height)),
            },
            None => log("block candidate could not be sealed"),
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

fn dot(worker: &str) -> String {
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
            diff,
            prev_diff: diff,
            changed_at: past,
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
        // The previous difficulty is kept for the shares already on their way.
        let mut s = state(100, 8, 80);
        s.retarget(20.0, 4);
        assert_eq!((s.prev_diff, s.diff, s.window_shares), (100, 200, 0));
    }
}
