//! xtrapool-ltr: read-only figures per miner for a Lataris pool run by ltr-pool.
//!
//! ltr-pool publishes nothing per address. This service sits beside it and reads:
//!   - its ledger, followed as it grows: each share is dated when it appears, which gives
//!     an estimated hashrate per address; each block gives what every address earned;
//!   - the node, to tell which of those blocks are still in the chain and spendable, and
//!     to measure the network hashrate over the latest blocks;
//!   - a copy of the payout journal, when the payer sends one: what was paid.
//!
//! It listens on a loopback address only, answers GET only, writes nothing but its own
//! state file, and holds nothing that can spend: no wallet, no payout journal of its own.

mod ledger;
mod node;

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use ledger::{Block, Follower, Line, Shares, DAY};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

/// Blocks over which the network hashrate is measured (about one hour on Lataris).
const NETWORK_BLOCKS: u64 = 60;
/// Entries listed for one address.
const LIST: usize = 20;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

struct Settings {
    listen: std::net::SocketAddr,
    ledger: PathBuf,
    node: Option<node::Node>,
    payouts: Option<PathBuf>,
    state: Option<PathBuf>,
    maturity: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum InChain {
    Yes,
    No,
}

#[derive(Default)]
struct Chain {
    tip: u64,
    as_of: u64,
    /// Block hash -> (in the active chain or not, when it was last asked).
    seen: HashMap<String, (InChain, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Batch {
    number: u64,
    outputs: Vec<(String, u64)>,
    /// Each address's share of the transaction's fee, when the miners pay it (a pool whose
    /// payer was started with `--payout-miners-pay-fees`); empty otherwise.
    fees: Vec<(String, u64)>,
    txid: String,
    time: u64,
    state: String,
}

/// The round in progress: the work of the shares accepted since the pool's latest block.
/// It is only known in full when this service saw that block arrive; a round it found
/// already begun is marked as not complete, and no effort is given for it.
#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Round {
    work: f64,
    /// Time of the block that began the round.
    since: u64,
    /// Hash of that block; empty when the pool has no block yet.
    last_hash: String,
    complete: bool,
}

impl Round {
    /// A block was appended to the ledger while this service was following it.
    fn block_found(&mut self, block: &Block) {
        *self = Round {
            work: 0.0,
            since: block.time,
            last_hash: block.hash.clone(),
            complete: true,
        };
    }

    /// The ledger was read from its first byte: `latest` is the newest block it holds. The
    /// round goes on when that is still the block it began with (the shares accepted while
    /// this service was not looking are missed); otherwise its beginning was not seen.
    fn ledger_reread(&mut self, latest: Option<&Block>) {
        let hash = latest.map_or("", |b| b.hash.as_str());
        if self.last_hash != hash || hash.is_empty() {
            *self = Round {
                work: 0.0,
                since: latest.map_or(0, |b| b.time),
                last_hash: hash.to_string(),
                complete: false,
            };
        }
    }
}

/// What the state file holds.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Saved {
    shares: Shares,
    #[serde(default)]
    round: Round,
}

#[derive(Default)]
struct Shared {
    shares: Shares,
    round: Round,
    blocks: Vec<Block>,
    ledger_error: Option<String>,
    chain: Option<Chain>,
    network: Option<Value>,
    node_error: Option<String>,
    /// (batches, time of the copy), once a copy of the payout journal was read.
    payments: Option<(Vec<Batch>, u64)>,
}

type App = Arc<(Settings, RwLock<Shared>)>;

// ---------------------------------------------------------------- payout journal

/// The payout journal of ltr-pool, or the copy the payer sends without its signed
/// transactions. A batch is first written with its outputs, then one line per change of state.
fn parse_journal(text: &str) -> Vec<Batch> {
    let mut batches: Vec<Batch> = Vec::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(number) = value.get("batch").and_then(Value::as_u64) else {
            continue;
        };
        let state = value.get("state").and_then(Value::as_str).unwrap_or("");
        let time = value.get("time").and_then(Value::as_u64).unwrap_or(0);
        if let Some(outputs) = value.get("outputs").and_then(Value::as_object) {
            batches.retain(|b| b.number != number);
            batches.push(Batch {
                number,
                outputs: outputs
                    .iter()
                    .filter_map(|(a, u)| Some((a.clone(), u.as_u64()?)))
                    .filter(|(a, _)| ledger::valid_address(a))
                    .collect(),
                fees: value
                    .get("fees")
                    .and_then(Value::as_object)
                    .map(|fees| {
                        fees.iter()
                            .filter_map(|(a, u)| Some((a.clone(), u.as_u64()?)))
                            .filter(|(a, _)| ledger::valid_address(a))
                            .collect()
                    })
                    .unwrap_or_default(),
                txid: value
                    .get("txid")
                    .and_then(Value::as_str)
                    .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))
                    .unwrap_or("")
                    .to_string(),
                time,
                state: state.to_string(),
            });
        } else if let Some(batch) = batches.iter_mut().find(|b| b.number == number) {
            if !state.is_empty()
                && state.len() <= 20
                && state.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                batch.state = state.to_string();
                batch.time = time.max(batch.time);
            }
        }
    }
    batches
}

/// What one batch sent to an address, and that address's share of its fee.
fn sent_and_fee(batch: &Batch, address: &str) -> (u64, u64) {
    let of = |list: &[(String, u64)]| -> u64 {
        list.iter()
            .filter(|(a, _)| a == address)
            .map(|(_, u)| *u)
            .sum()
    };
    (of(&batch.outputs), of(&batch.fees))
}

/// (confirmed, on its way) for one address: what was sent and, when the miners pay the
/// fees, its share of them, as the payer counts it. An abandoned batch pays nothing.
fn paid(batches: &[Batch], address: &str) -> (u64, u64) {
    let mut sums = (0u64, 0u64);
    for batch in batches {
        let (sent, fee) = sent_and_fee(batch, address);
        let units = sent.saturating_add(fee);
        match batch.state.as_str() {
            "confirmed" => sums.0 += units,
            "prepared" | "sent" => sums.1 += units,
            _ => {}
        }
    }
    sums
}

// ---------------------------------------------------------------- earnings

#[derive(Default, Debug, PartialEq)]
struct Earned {
    payable: u64,
    immature: u64,
    orphaned: u64,
}

/// Same rule as "ltr-pool --balances": a block still in the chain is payable once it has
/// `maturity` confirmations, the tip counting for one. A block the node was not asked
/// about yet is counted as not yet spendable.
fn earned(blocks: &[Block], chain: &Chain, maturity: u64, address: &str) -> Earned {
    let mut sums = Earned::default();
    for block in blocks {
        let units: u64 = block
            .payouts
            .iter()
            .filter(|(a, _)| a == address)
            .map(|(_, u)| *u)
            .sum();
        if units == 0 {
            continue;
        }
        match chain.seen.get(&block.hash).map(|s| s.0) {
            Some(InChain::No) => sums.orphaned += units,
            Some(InChain::Yes) if chain.tip + 1 >= block.height + maturity => sums.payable += units,
            _ => sums.immature += units,
        }
    }
    sums
}

fn block_state(block: &Block, chain: Option<&Chain>, maturity: u64) -> &'static str {
    match chain.and_then(|c| c.seen.get(&block.hash).map(|s| (s.0, c.tip))) {
        Some((InChain::No, _)) => "orphaned",
        Some((InChain::Yes, tip)) if tip + 1 >= block.height + maturity => "payable",
        Some((InChain::Yes, _)) => "immature",
        None => "unchecked",
    }
}

// ---------------------------------------------------------------- background work

async fn follow_ledger(app: App) {
    let mut follower = Follower::default();
    let mut saved = now();
    loop {
        let read = follower.poll(&app.0.ledger);
        let time = now();
        {
            let mut shared = app.1.write().await;
            match read {
                Ok(read) => {
                    shared.ledger_error = None;
                    if read.from_start {
                        shared.blocks.clear();
                    }
                    for line in &read.lines {
                        match ledger::parse_line(line) {
                            // Shares read with the whole file are old ones: their date is unknown.
                            Line::Share { address, work } if !read.from_start => {
                                shared.shares.add(&address, work, time);
                                shared.round.work += work;
                            }
                            Line::Block(block)
                                if !shared.blocks.iter().any(|b| b.hash == block.hash) =>
                            {
                                if !read.from_start {
                                    shared.round.block_found(&block);
                                }
                                shared.blocks.push(block)
                            }
                            _ => {}
                        }
                    }
                    if read.from_start {
                        let latest = shared
                            .blocks
                            .iter()
                            .max_by_key(|b| (b.height, b.time))
                            .cloned();
                        shared.round.ledger_reread(latest.as_ref());
                    }
                    if shared.shares.since == 0 {
                        shared.shares.since = time;
                    }
                }
                Err(error) => shared.ledger_error = Some(error.to_string()),
            }
            if time >= saved + 60 {
                saved = time;
                shared.shares.prune(time);
                if let Some(path) = &app.0.state {
                    let saved = json!({ "shares": &shared.shares, "round": &shared.round });
                    if let Ok(text) = serde_json::to_string(&saved) {
                        let tmp = path.with_extension("tmp");
                        if std::fs::write(&tmp, text)
                            .and_then(|_| std::fs::rename(&tmp, path))
                            .is_err()
                        {
                            eprintln!("cannot write {}", path.display());
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn ask_node(app: &App, node: &node::Node) -> Result<(), String> {
    let tip = node.tip().await?;
    let time = now();
    // Which blocks to ask about: the new ones, and every ten minutes those that can still
    // leave the chain. A block deep enough to be payable is not asked about again.
    let to_ask: Vec<(u64, String)> = {
        let shared = app.1.read().await;
        let chain = shared.chain.as_ref();
        shared
            .blocks
            .iter()
            .filter(|b| match chain.and_then(|c| c.seen.get(&b.hash)) {
                None => true,
                Some((InChain::Yes, asked)) => {
                    tip + 1 < b.height + app.0.maturity && time >= asked + 600
                }
                Some((InChain::No, asked)) => time >= asked + 600,
            })
            .map(|b| (b.height, b.hash.clone()))
            .take(500)
            .collect()
    };
    let mut answers = Vec::new();
    for (height, hash) in to_ask {
        let in_chain = if height > tip {
            InChain::No
        } else if node.hash_at(height).await? == hash {
            InChain::Yes
        } else {
            InChain::No
        };
        answers.push((hash, in_chain));
    }
    let network = if tip >= 2 {
        let from = tip.saturating_sub(NETWORK_BLOCKS).max(1);
        let (old_work, old_time) = node.header_at(from).await?;
        let (new_work, new_time) = node.header_at(tip).await?;
        let seconds = new_time.saturating_sub(old_time);
        node::work_between(&old_work, &new_work).filter(|_| seconds > 0).map(|work| {
            json!({ "hashesPerSecond": work / seconds as f64, "blocks": tip - from, "seconds": seconds, "height": tip, "asOf": time })
        })
    } else {
        None
    };
    let mut shared = app.1.write().await;
    let chain = shared.chain.get_or_insert_with(Chain::default);
    chain.tip = tip;
    chain.as_of = time;
    for (hash, in_chain) in answers {
        chain.seen.insert(hash, (in_chain, time));
    }
    shared.network = network;
    Ok(())
}

async fn follow_node(app: App) {
    let Some(node) = &app.0.node else { return };
    loop {
        let result = ask_node(&app, node).await;
        app.1.write().await.node_error = result.err();
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

async fn follow_payouts(app: App) {
    let Some(path) = &app.0.payouts else { return };
    let mut known = (0u64, 0u64);
    loop {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let stamp = (meta.mtime() as u64, meta.len());
            // 16 MiB is far above a journal without its signed transactions.
            if stamp != known && meta.len() <= 16 << 20 {
                if let Ok(text) = std::fs::read_to_string(path) {
                    known = stamp;
                    app.1.write().await.payments = Some((parse_journal(&text), stamp.0));
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

// ---------------------------------------------------------------- answers

fn answer(status: StatusCode, body: Value) -> impl IntoResponse {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(body),
    )
}

async fn pool(State(app): State<App>) -> impl IntoResponse {
    let shared = app.1.read().await;
    answer(StatusCode::OK, pool_answer(&app.0, &shared, now()))
}

fn pool_answer(app: &Settings, shared: &Shared, time: u64) -> Value {
    // Blocks the node says left the chain are not counted; one it was not asked about yet is.
    let orphaned = |b: &Block| {
        shared
            .chain
            .as_ref()
            .and_then(|c| c.seen.get(&b.hash))
            .is_some_and(|s| s.0 == InChain::No)
    };
    let kept: Vec<&Block> = shared.blocks.iter().filter(|b| !orphaned(b)).collect();
    let last = kept.iter().max_by_key(|b| (b.height, b.time));
    json!({
        "network": shared.network,
        "blocks24h": kept.iter().filter(|b| b.time + DAY > time).count(),
        "lastBlock": last.map(|b| json!({ "height": b.height, "time": b.time })),
        "round": { "work": shared.round.work, "since": shared.round.since, "complete": shared.round.complete },
        "tip": shared.chain.as_ref().map(|c| c.tip),
        "maturity": app.maturity,
        "sharesSince": shared.shares.since,
        "blocks": shared.blocks.len(),
        "paymentsAsOf": shared.payments.as_ref().map(|p| p.1),
        "nodeAnswers": app.node.is_some() && shared.node_error.is_none() && shared.chain.is_some(),
        "ledgerRead": shared.ledger_error.is_none(),
        "time": time,
    })
}

fn miner_answer(app: &Settings, shared: &Shared, address: &str, time: u64) -> Value {
    let rate = |window| shared.shares.hashrate(address, window, time);
    let chain = shared.chain.as_ref();
    let earned = chain.map(|c| earned(&shared.blocks, c, app.maturity, address));
    let paid = shared
        .payments
        .as_ref()
        .map(|(batches, _)| paid(batches, address));
    let mut blocks: Vec<&Block> = shared
        .blocks
        .iter()
        .filter(|b| b.payouts.iter().any(|(a, _)| a == address))
        .collect();
    blocks.sort_by_key(|b| std::cmp::Reverse(b.height));
    let payments: Vec<Value> = shared.payments.as_ref().map_or(Vec::new(), |(batches, _)| {
        let mut mine: Vec<&Batch> = batches
            .iter()
            .filter(|b| b.outputs.iter().any(|(a, _)| a == address))
            .collect();
        mine.sort_by_key(|b| std::cmp::Reverse(b.number));
        mine.iter()
            .take(LIST)
            .map(|b| {
                // "units" is what left the miner's balance: what was sent and its share of
                // the transaction's fee ("fee", 0 when the pool pays the fees).
                let (sent, fee) = sent_and_fee(b, address);
                json!({ "batch": b.number, "time": b.time, "state": b.state, "txid": b.txid,
                    "units": sent.saturating_add(fee), "fee": fee })
            })
            .collect()
    });
    let last_share = shared.shares.by_address.get(address).map(|d| d.last_share);
    json!({
        "address": address,
        "known": last_share.is_some() || !blocks.is_empty() || !payments.is_empty(),
        "hashrate": { "m10": rate(600), "h1": rate(3600), "h24": rate(DAY) },
        "shares": { "h1": shared.shares.total(address, 3600, time).1, "h24": shared.shares.total(address, DAY, time).1 },
        "lastShare": last_share,
        "sharesSince": shared.shares.since,
        "series": shared.shares.series(address, 3600, time).iter().map(|(t, v)| json!({ "t": t, "v": v })).collect::<Vec<_>>(),
        "earned": earned.as_ref().map(|e| json!({ "payable": e.payable, "immature": e.immature, "orphaned": e.orphaned, "asOf": chain.map(|c| c.as_of) })),
        "paid": paid.map(|(confirmed, pending)| json!({ "confirmed": confirmed, "pending": pending, "asOf": shared.payments.as_ref().map(|p| p.1) })),
        // What is owed now: spendable earnings minus what was paid or is on its way.
        "due": earned.as_ref().zip(paid).map(|(e, (confirmed, pending))| e.payable.saturating_sub(confirmed).saturating_sub(pending)),
        "blockCount": blocks.len(),
        "blocks": blocks.iter().take(LIST).map(|b| json!({
            "height": b.height, "hash": b.hash, "time": b.time, "found": b.finder == address,
            "units": b.payouts.iter().filter(|(a, _)| a == address).map(|(_, u)| *u).sum::<u64>(),
            "state": block_state(b, chain, app.maturity),
        })).collect::<Vec<_>>(),
        "payments": payments,
        "time": time,
    })
}

async fn miner(State(app): State<App>, Path(address): Path<String>) -> impl IntoResponse {
    if !ledger::valid_address(&address) {
        return answer(
            StatusCode::BAD_REQUEST,
            json!({ "error": "not an address" }),
        );
    }
    let shared = app.1.read().await;
    answer(
        StatusCode::OK,
        miner_answer(&app.0, &shared, &address, now()),
    )
}

// ---------------------------------------------------------------- start

fn settings(args: &[String]) -> Result<Settings, String> {
    let mut values: HashMap<&str, &str> = HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let key = args[i]
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected argument: {}", args[i]))?;
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("--{key} needs a value"))?;
        if ![
            "listen",
            "ledger",
            "node-url",
            "node-cookie",
            "payouts",
            "state",
            "maturity",
        ]
        .contains(&key)
        {
            return Err(format!("unknown option: --{key}"));
        }
        values.insert(key, value);
        i += 2;
    }
    let listen: std::net::SocketAddr = values
        .get("listen")
        .unwrap_or(&"127.0.0.1:4102")
        .parse()
        .map_err(|_| "--listen: not an address:port")?;
    if !listen.ip().is_loopback() {
        return Err("--listen: a loopback address only; the public side is nginx's".into());
    }
    let node = match (values.get("node-url"), values.get("node-cookie")) {
        (Some(url), Some(cookie)) => {
            let (host, port) = node::parse_url(url)?;
            let credentials = std::fs::read_to_string(cookie)
                .map_err(|e| format!("--node-cookie {cookie}: {e}"))?
                .trim()
                .to_string();
            if !credentials.contains(':') {
                return Err("--node-cookie: the file must hold user:password".into());
            }
            Some(node::Node {
                host,
                port,
                credentials,
            })
        }
        (None, None) => None,
        _ => return Err("--node-url and --node-cookie go together".into()),
    };
    Ok(Settings {
        listen,
        ledger: values.get("ledger").ok_or("--ledger is required")?.into(),
        node,
        payouts: values.get("payouts").map(PathBuf::from),
        state: values.get("state").map(PathBuf::from),
        maturity: values
            .get("maturity")
            .unwrap_or(&"1000")
            .parse()
            .ok()
            .filter(|m| (1..=100_000).contains(m))
            .ok_or("--maturity: a number of blocks")?,
    })
}

const USAGE: &str = "usage: xtrapool-ltr serve --ledger FILE [--listen 127.0.0.1:4102] [--node-url http://HOST:PORT/ --node-cookie FILE]
                          [--payouts FILE] [--state FILE] [--maturity BLOCKS]";

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("serve") {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let settings = settings(&args[1..]).unwrap_or_else(|error| {
        eprintln!("xtrapool-ltr: {error}\n{USAGE}");
        std::process::exit(2);
    });
    let mut shared = Shared::default();
    if let Some(text) = settings
        .state
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
    {
        // The first version of this file held the dated shares alone.
        if let Ok(saved) = serde_json::from_str::<Saved>(&text) {
            shared.shares = saved.shares;
            shared.round = saved.round;
        } else if let Ok(shares) = serde_json::from_str::<Shares>(&text) {
            shared.shares = shares;
        }
        shared.shares.prune(now());
    }
    let listener = tokio::net::TcpListener::bind(settings.listen)
        .await
        .unwrap_or_else(|error| {
            eprintln!(
                "xtrapool-ltr: cannot listen on {}: {error}",
                settings.listen
            );
            std::process::exit(1);
        });
    eprintln!(
        "xtrapool-ltr listening on {}; ledger {}; node {}; payout journal {}",
        settings.listen,
        settings.ledger.display(),
        if settings.node.is_some() {
            "asked"
        } else {
            "not asked"
        },
        settings
            .payouts
            .as_ref()
            .map_or("none".to_string(), |p| p.display().to_string())
    );
    let app: App = Arc::new((settings, RwLock::new(shared)));
    tokio::spawn(follow_ledger(app.clone()));
    tokio::spawn(follow_node(app.clone()));
    tokio::spawn(follow_payouts(app.clone()));
    let router = Router::new()
        .route("/pool", get(pool))
        .route("/miner/{address}", get(miner))
        .with_state(app);
    let stop = async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    };
    if let Err(error) = axum::serve(listener, router)
        .with_graceful_shutdown(stop)
        .await
    {
        eprintln!("xtrapool-ltr: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "rlt1pn4er3fc0kearcy393kyajyqzj507pzkn34cskzgsjy9qecegwd4q8rvsmj";
    const B: &str = "rlt1p0vml4zk5en4lc2w6f3y8dt00lmg4xeyfxn26v7x5fw4rkfglyajqawadry";
    // Lines of a real journal of ltr-pool 0.1.1 (lab, regtest), without the signed transactions.
    const JOURNAL: &str = r#"{"dry_run":{"outputs":{"rlt1pn4er3fc0kearcy393kyajyqzj507pzkn34cskzgsjy9qecegwd4q8rvsmj":25000000000},"time":1797582590,"total":25000000000}}
{"batch":1,"outputs":{"rlt1pn4er3fc0kearcy393kyajyqzj507pzkn34cskzgsjy9qecegwd4q8rvsmj":25000000000},"state":"prepared","time":1797582645,"txid":"19e2b860a0fb73e437565aa4fd33a31cabf1cdfe1dc5684b6c7b045cb286f65e"}
{"batch":1,"reason":null,"state":"sent","time":1797582645}
{"batch":1,"reason":null,"state":"confirmed","time":1797582656}
{"batch":2,"outputs":{"rlt1pn4er3fc0kearcy393kyajyqzj507pzkn34cskzgsjy9qecegwd4q8rvsmj":25000000000,"rlt1p0vml4zk5en4lc2w6f3y8dt00lmg4xeyfxn26v7x5fw4rkfglyajqawadry":700},"state":"prepared","time":1797582666,"txid":"24ececf3c7382e316555f28554a43a9437836a59fdd3258c4e79d2c91728f3d5"}
{"batch":2,"reason":null,"state":"sent","time":1797582666}
{"batch":3,"outputs":{"rlt1p0vml4zk5en4lc2w6f3y8dt00lmg4xeyfxn26v7x5fw4rkfglyajqawadry":900},"state":"prepared","time":1797582700,"txid":"zz"}
{"batch": 3, "state": "abandoned", "time": 1797582800}
half a li"#;

    #[test]
    fn journal_states() {
        let batches = parse_journal(JOURNAL);
        assert_eq!(
            batches
                .iter()
                .map(|b| (b.number, b.state.as_str(), b.time))
                .collect::<Vec<_>>(),
            [
                (1, "confirmed", 1797582656),
                (2, "sent", 1797582666),
                (3, "abandoned", 1797582800)
            ]
        );
        assert_eq!(batches[0].txid.len(), 64);
        assert_eq!(batches[2].txid, "");
        assert_eq!(paid(&batches, A), (25000000000, 25000000000));
        assert_eq!(paid(&batches, B), (0, 700));
        assert_eq!(paid(&batches, "lt1pnobodyhere"), (0, 0));
    }

    #[test]
    fn a_fee_share_counts_as_paid_with_what_was_sent() {
        // A batch of a payer started with --payout-miners-pay-fees: 2,000 of fee for A,
        // 1,000 for B, taken from what was sent.
        let text = format!(
            r#"{{"batch":1,"fees":{{"{A}":2000,"{B}":1000}},"outputs":{{"{A}":5999998000,"{B}":2999999000}},"state":"prepared","time":10,"txid":"{}"}}
{{"batch":1,"reason":null,"state":"confirmed","time":20}}
{{"batch":2,"outputs":{{"{A}":700}},"state":"prepared","time":30,"txid":"{}"}}"#,
            "ab".repeat(32),
            "cd".repeat(32)
        );
        let batches = parse_journal(&text);
        assert_eq!(sent_and_fee(&batches[0], A), (5999998000, 2000));
        assert_eq!(sent_and_fee(&batches[0], B), (2999999000, 1000));
        // A batch without fee shares: the pool paid its fee.
        assert_eq!(sent_and_fee(&batches[1], A), (700, 0));
        assert_eq!(paid(&batches, A), (6000000000, 700));
        assert_eq!(paid(&batches, B), (3000000000, 0));
    }

    fn block(height: u64, hash: char, payouts: &[(&str, u64)]) -> Block {
        Block {
            height,
            hash: hash.to_string().repeat(64),
            time: 1_797_000_000 + height,
            reward: 0,
            finder: A.into(),
            payouts: payouts.iter().map(|(a, u)| (a.to_string(), *u)).collect(),
        }
    }

    #[test]
    fn earnings_follow_the_rule_of_ltr_pool() {
        // Tip 300, maturity 100: heights up to 201 are payable (checked against "ltr-pool --balances" on the lab).
        let blocks = [
            block(201, 'a', &[(A, 10), (B, 1)]),
            block(202, 'b', &[(A, 20)]),
            block(150, 'c', &[(A, 40)]),
            block(300, 'd', &[(A, 80)]),
            block(250, 'e', &[(B, 5)]),
        ];
        let mut chain = Chain {
            tip: 300,
            as_of: 1,
            seen: HashMap::new(),
        };
        for hash in ['a', 'b', 'e'] {
            chain
                .seen
                .insert(hash.to_string().repeat(64), (InChain::Yes, 1));
        }
        chain.seen.insert("c".repeat(64), (InChain::No, 1));
        assert_eq!(
            earned(&blocks, &chain, 100, A),
            Earned {
                payable: 10,
                immature: 20 + 80,
                orphaned: 40
            }
        );
        assert_eq!(
            earned(&blocks, &chain, 100, B),
            Earned {
                payable: 1,
                immature: 5,
                orphaned: 0
            }
        );
        assert_eq!(block_state(&blocks[0], Some(&chain), 100), "payable");
        assert_eq!(block_state(&blocks[1], Some(&chain), 100), "immature");
        assert_eq!(block_state(&blocks[2], Some(&chain), 100), "orphaned");
        assert_eq!(block_state(&blocks[3], Some(&chain), 100), "unchecked");
        assert_eq!(block_state(&blocks[3], None, 100), "unchecked");
    }

    #[test]
    fn what_is_due_never_goes_below_zero_and_needs_both_sources() {
        let app = Settings {
            listen: "127.0.0.1:1".parse().unwrap(),
            ledger: "x".into(),
            node: None,
            payouts: None,
            state: None,
            maturity: 100,
        };
        let mut shared = Shared {
            blocks: vec![block(10, 'a', &[(A, 30000000000)])],
            ..Shared::default()
        };
        let value = miner_answer(&app, &shared, A, 1_797_600_000);
        assert!(value["earned"].is_null() && value["paid"].is_null() && value["due"].is_null());
        assert_eq!(value["known"], true);
        assert_eq!(value["blocks"][0]["state"], "unchecked");

        let mut chain = Chain {
            tip: 300,
            as_of: 5,
            seen: HashMap::new(),
        };
        chain.seen.insert("a".repeat(64), (InChain::Yes, 5));
        shared.chain = Some(chain);
        shared.payments = Some((parse_journal(JOURNAL), 7));
        let value = miner_answer(&app, &shared, A, 1_797_600_000);
        assert_eq!(value["earned"]["payable"], 30000000000u64);
        assert_eq!(value["paid"]["confirmed"], 25000000000u64);
        assert_eq!(value["paid"]["pending"], 25000000000u64);
        assert_eq!(value["due"], 0);
        assert_eq!(value["payments"].as_array().unwrap().len(), 2);
        assert_eq!(value["payments"][0]["batch"], 2);
        assert_eq!(value["series"].as_array().unwrap().len(), 24);

        let stranger = miner_answer(&app, &shared, "lt1pnobodyhere", 1_797_600_000);
        assert_eq!(stranger["known"], false);
        assert_eq!(stranger["due"], 0);
    }

    #[test]
    fn a_round_is_complete_only_when_its_first_block_was_seen_arriving() {
        let mut round = Round::default();
        // First reading of a ledger that already holds blocks: the round began before.
        round.ledger_reread(Some(&block(10, 'a', &[])));
        assert_eq!(
            round,
            Round {
                work: 0.0,
                since: 1_797_000_010,
                last_hash: "a".repeat(64),
                complete: false
            }
        );
        round.work += 500.0;
        // The pool finds a block while the ledger is followed: a round seen from its start.
        round.block_found(&block(11, 'b', &[]));
        assert_eq!(
            (round.work, round.complete, round.since),
            (0.0, true, 1_797_000_011)
        );
        round.work += 300.0;
        // The ledger is rewritten (ltr-pool restarted) with the same latest block: the round goes on.
        round.ledger_reread(Some(&block(11, 'b', &[])));
        assert_eq!((round.work, round.complete), (300.0, true));
        // A block was found while this service was stopped: the new round was not seen from its start.
        round.ledger_reread(Some(&block(12, 'c', &[])));
        assert_eq!((round.work, round.complete), (0.0, false));
        // A ledger without any block.
        let mut empty = Round::default();
        empty.ledger_reread(None);
        assert!(!empty.complete && empty.last_hash.is_empty());
    }

    #[test]
    fn pool_answer_counts_the_blocks_of_the_last_24_hours_and_leaves_orphans_out() {
        let app = Settings {
            listen: "127.0.0.1:1".parse().unwrap(),
            ledger: "x".into(),
            node: None,
            payouts: None,
            state: None,
            maturity: 100,
        };
        let time = 1_797_000_000 + 200_000;
        // block() dates a block at 1_797_000_000 + height.
        let mut shared = Shared {
            blocks: vec![
                block(100, 'a', &[]),
                block(150_000, 'b', &[]),
                block(190_000, 'c', &[]),
                block(199_000, 'd', &[]),
            ],
            ..Shared::default()
        };
        let value = pool_answer(&app, &shared, time);
        assert_eq!(value["blocks24h"], 3);
        assert_eq!(value["lastBlock"]["height"], 199_000);
        assert_eq!(value["round"]["complete"], false);
        let mut chain = Chain {
            tip: 200_000,
            as_of: 1,
            seen: HashMap::new(),
        };
        chain.seen.insert("d".repeat(64), (InChain::No, 1));
        shared.chain = Some(chain);
        shared.round = Round {
            work: 42.0,
            since: 5,
            last_hash: "c".repeat(64),
            complete: true,
        };
        let value = pool_answer(&app, &shared, time);
        assert_eq!(value["blocks24h"], 2);
        assert_eq!(value["lastBlock"]["height"], 190_000);
        assert_eq!(value["round"]["work"], 42.0);
        assert!(pool_answer(&app, &Shared::default(), time)["lastBlock"].is_null());
    }

    #[test]
    fn the_state_file_of_the_first_version_is_still_read() {
        let old = serde_json::to_string(&Shares::default()).unwrap();
        assert!(serde_json::from_str::<Saved>(&old).is_err());
        assert!(serde_json::from_str::<Shares>(&old).is_ok());
        let round = Round {
            work: 1.0,
            since: 2,
            last_hash: "x".into(),
            complete: true,
        };
        let new = json!({ "shares": Shares::default(), "round": round }).to_string();
        assert_eq!(serde_json::from_str::<Saved>(&new).unwrap().round.work, 1.0);
    }

    #[test]
    fn settings_refuse_a_public_address_and_half_a_node() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(settings(&args(&["--ledger", "l"])).is_ok());
        assert!(settings(&args(&[])).is_err());
        assert!(settings(&args(&["--ledger", "l", "--listen", "0.0.0.0:4102"])).is_err());
        assert!(settings(&args(&[
            "--ledger",
            "l",
            "--node-url",
            "http://127.0.0.1:1/"
        ]))
        .is_err());
        assert!(settings(&args(&["--ledger", "l", "--maturity", "0"])).is_err());
        assert!(settings(&args(&["--ledger", "l", "--wallet", "x"])).is_err());
    }
}
