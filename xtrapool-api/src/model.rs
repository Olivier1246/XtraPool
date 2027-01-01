//! What the public API says, built from what the pool's programs already publish: no
//! request to a database, a node or a wallet is made from here, and nothing in these
//! documents is about one miner.
//!
//! One document per coin and per proof-of-work algorithm. The field names are those of the
//! "miningboard-pool-v1" format where it has one (`coin`, `pool.hashrate`, `pool.miners`,
//! `network.height`…), so that the same address serves a pool-tracking site and a miner's own
//! tool. Hashrates are raw hashes per second, amounts are in the coin.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

pub const SPEC: &str = "miningboard-pool-v1";
pub const INDEX_SPEC: &str = "miningboard-pool-index-v1";

/// What does not depend on the coin.
pub struct Context {
    /// Shown as the pool's name.
    pub pool_name: String,
    /// "https://xtrapool.net": the public address of the site, without a trailing slash.
    pub homepage: String,
    /// The name miners connect to.
    pub host: String,
    /// Unix time of the reading.
    pub now: u64,
}

/// One document of the API, under `/api/v1/pool/{id}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub doc: Value,
}

/// Whether the blocks a pool found in the last 24 hours could be counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Known(u64),
    /// More than the list read holds, or the list could not be read.
    Unknown,
}

// ---------------------------------------------------------------- small readers

/// A figure of a source, whether it writes it as a number or, as ltr-pool does for its
/// large ones, as text.
fn number(value: Option<&Value>) -> f64 {
    let read = match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match read {
        Some(n) if n.is_finite() && n >= 0.0 => n,
        _ => 0.0,
    }
}

fn whole(value: Option<&Value>) -> u64 {
    let n = number(value);
    if (0.0..1.8e19).contains(&n) {
        n as u64
    } else {
        0
    }
}

fn text(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or("")
}

/// A name shown as it is: printable, short, no markup characters.
fn label(value: Option<&Value>) -> Option<String> {
    let s = text(value).trim();
    let ok = !s.is_empty()
        && s.chars().count() <= 40
        && s.chars()
            .all(|c| c.is_alphanumeric() || " .+-_()/".contains(c));
    ok.then(|| s.to_string())
}

/// A host name or an IPv4 address.
pub fn host_name(s: &str) -> Option<&str> {
    let ok = !s.is_empty()
        && s.len() <= 253
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    ok.then_some(s)
}

/// The pools of external.json to publish, with what the operator chose for each in the
/// administration (`external` of site.json): a hidden pool is left out, and the values the
/// site is to announce replace the installer's. A choice that is not well formed changes
/// nothing.
pub fn chosen_pools(external: &Value, site: &Value) -> Vec<Value> {
    let choices = site.get("external").and_then(Value::as_object);
    external
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(16)
        .filter_map(|pool| {
            let choice = pool
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| choices?.get(id))
                .and_then(Value::as_object);
            let Some(choice) = choice else {
                return Some(pool.clone());
            };
            if choice.get("shown") == Some(&Value::Bool(false)) {
                return None;
            }
            let mut out = pool.clone();
            let Some(fields) = out.as_object_mut() else {
                return Some(pool.clone());
            };
            if let Some(every) = choice
                .get("payoutEvery")
                .and_then(Value::as_str)
                .filter(|t| {
                    !t.is_empty()
                        && t.len() <= 40
                        && t.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ')
                })
            {
                fields.insert("payoutEvery".into(), json!(every));
            }
            if let Some(minimum) = choice
                .get("minPayout")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                fields.insert("minPayout".into(), json!(minimum));
            }
            if let Some(blocks) = choice
                .get("maturityBlocks")
                .and_then(Value::as_u64)
                .filter(|v| *v > 0)
            {
                fields.insert("maturityBlocks".into(), json!(blocks));
            }
            Some(out)
        })
        .collect()
}

/// A path of the site, as external.json gives them: "/lataris/miner/".
fn site_path(value: Option<&Value>) -> Option<&str> {
    let s = text(value);
    let ok = s.starts_with('/')
        && s.len() <= 61
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'/' || b == b'-');
    ok.then_some(s)
}

/// The key of a coin in an address of the API: its ticker in lower case.
fn key_of(symbol: &str) -> Option<String> {
    let ok = !symbol.is_empty()
        && symbol.len() <= 12
        && symbol.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then(|| symbol.to_ascii_lowercase())
}

/// A number written without a fraction when it has none.
fn num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        json!(n as u64)
    } else {
        json!(n)
    }
}

// ---------------------------------------------------------------- time

/// Days since 1970-01-01 of a civil date (proleptic Gregorian calendar).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Unix time as "2026-12-21T17:46:01Z".
pub fn iso(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let rest = unix % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// Unix time of "2026-12-18T11:38:22.739691Z", the way Miningcore writes UTC times.
pub fn parse_iso(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    if !(s.ends_with('Z') || s.ends_with("+00:00")) {
        return None;
    }
    let field = |from: usize, to: usize| s.get(from..to)?.parse::<u32>().ok();
    let (year, month, day) = (field(0, 4)?, field(5, 7)?, field(8, 10)?);
    let (hour, minute, second) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let days = days_from_civil(i64::from(year), month, day);
    u64::try_from(
        days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second),
    )
    .ok()
}

// ---------------------------------------------------------------- Miningcore

/// The pools of the Miningcore answer whose latest block is less than a day old: the only
/// ones whose list of blocks is worth reading.
pub fn pools_with_a_recent_block(pools: &Value, now: u64) -> Vec<String> {
    pools
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|p| parse_iso(text(p.get("lastPoolBlockTime"))).is_some_and(|t| t + 86_400 > now))
        .filter_map(|p| p.get("id").and_then(Value::as_str))
        .filter(|id| {
            id.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(str::to_string)
        .collect()
}

/// How many blocks of a pool's list (latest first, `asked` at most) are less than a day old
/// and still in the chain.
pub fn blocks_in_a_day(list: &Value, asked: usize, now: u64) -> Day {
    let Some(blocks) = list.as_array() else {
        return Day::Unknown;
    };
    let recent = |b: &&Value| parse_iso(text(b.get("created"))).is_some_and(|t| t + 86_400 > now);
    // A full list whose oldest block is still within the day may hide more of them.
    if blocks.len() >= asked && blocks.last().is_some_and(|b| recent(&b)) {
        return Day::Unknown;
    }
    let count = blocks
        .iter()
        .filter(recent)
        .filter(|b| text(b.get("status")) != "orphaned")
        .count();
    Day::Known(count as u64)
}

/// The same value in every mode, or none.
fn shared(values: &[f64]) -> Option<f64> {
    let first = *values.first()?;
    values.iter().all(|v| *v == first).then_some(first)
}

/// One document per coin the site shows and Miningcore serves, its pools (solo, PPLNS)
/// added together and listed one by one under `modes`.
pub fn miningcore_entries(
    site: &Value,
    pools: &Value,
    days: &BTreeMap<String, Day>,
    ctx: &Context,
) -> Vec<Entry> {
    let served: BTreeMap<&str, &Value> = pools
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p.get("id")?.as_str()?, p)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for coin in site
        .get("coins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        // A coin the operator has switched off is not advertised.
        if text(coin.get("state")) != "on" {
            continue;
        }
        let listed: Vec<(&Value, &Value)> = coin
            .get("pools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|sp| Some((sp, *served.get(sp.get("id")?.as_str()?)?)))
            .collect();
        let Some((_, first)) = listed.first() else {
            continue;
        };
        let info = first.get("coin");
        let symbol = text(info.and_then(|c| c.get("symbol")));
        let Some(id) = key_of(symbol) else { continue };
        if !seen.insert(id.clone()) {
            continue;
        }

        let mut modes = Vec::new();
        let mut stratum = Vec::new();
        let (mut hashrate, mut miners) = (0.0, 0u64);
        let (mut fees, mut minimums, mut schemes) = (Vec::new(), Vec::new(), Vec::new());
        let mut last_block: Option<u64> = None;
        let mut day = Day::Known(0);
        for (site_pool, pool) in &listed {
            let pool_id = text(pool.get("id"));
            let scheme = text(
                pool.get("paymentProcessing")
                    .and_then(|p| p.get("payoutScheme")),
            )
            .to_string();
            let direct = site_pool.get("directSolo") == Some(&Value::Bool(true));
            let rate = number(pool.get("poolStats").and_then(|s| s.get("poolHashrate")));
            let connected = whole(pool.get("poolStats").and_then(|s| s.get("connectedMiners")));
            let fee = number(pool.get("poolFeePercent"));
            let minimum = number(
                pool.get("paymentProcessing")
                    .and_then(|p| p.get("minimumPayment")),
            );
            hashrate += rate;
            miners += connected;
            fees.push(fee);
            // Direct solo pays in the block itself: no balance, so no minimum.
            if !direct {
                minimums.push(minimum);
            }
            if !scheme.is_empty() && !schemes.contains(&scheme) {
                schemes.push(scheme.clone());
            }
            if let Some(t) = parse_iso(text(pool.get("lastPoolBlockTime"))) {
                last_block = Some(last_block.map_or(t, |l| l.max(t)));
                if t + 86_400 > ctx.now {
                    day = match (day, days.get(pool_id)) {
                        (Day::Known(sum), Some(Day::Known(n))) => Day::Known(sum + n),
                        _ => Day::Unknown,
                    };
                }
            }
            let mut ports = Vec::new();
            // A coin mined through another coin's connection has no port of its own.
            if site_pool.get("stratum") != Some(&Value::Bool(false)) {
                let listed_ports = pool.get("ports").and_then(Value::as_object);
                for (port, settings) in listed_ports.into_iter().flatten() {
                    if port.parse::<u16>().is_err() {
                        continue;
                    }
                    let tls = settings.get("tls") == Some(&Value::Bool(true));
                    let url = format!(
                        "{}://{}:{port}",
                        if tls { "stratum+ssl" } else { "stratum+tcp" },
                        ctx.host
                    );
                    ports.push(json!({ "url": url, "tls": tls }));
                    stratum.push(json!({ "url": url, "tls": tls, "mode": pool_id }));
                }
            }
            let mut mode = Map::new();
            mode.insert("id".into(), json!(pool_id));
            mode.insert("payout_scheme".into(), json!(scheme));
            if direct {
                mode.insert("direct_solo".into(), json!(true));
            }
            mode.insert("hashrate".into(), num(rate));
            mode.insert("miners".into(), json!(connected));
            mode.insert("fee_percent".into(), num(fee));
            if !direct && minimum > 0.0 {
                mode.insert("min_payout".into(), num(minimum));
            }
            if let Some(via) = label(site_pool.get("minedVia")) {
                mode.insert("mined_via".into(), json!(via));
            }
            mode.insert("stratum".into(), Value::Array(ports));
            mode.insert(
                "miner_url".into(),
                json!(format!(
                    "{}/api/pools/{pool_id}/miners/{{address}}",
                    ctx.homepage
                )),
            );
            modes.push(Value::Object(mode));
        }

        let mut pool = Map::new();
        pool.insert("name".into(), json!(ctx.pool_name));
        pool.insert("homepage".into(), json!(ctx.homepage));
        pool.insert("hashrate".into(), num(hashrate));
        pool.insert("miners".into(), json!(miners));
        if let Day::Known(n) = day {
            pool.insert("blocks_24h".into(), json!(n));
        }
        if let Some(t) = last_block {
            pool.insert("last_block_at".into(), json!(iso(t)));
        }
        if let Some(fee) = shared(&fees) {
            pool.insert("fee_percent".into(), num(fee));
        }
        // PPLNS first: it is the mode a tracking site compares.
        schemes.sort_by_key(|s| (s != "PPLNS", s.clone()));
        pool.insert("payout_scheme".into(), json!(schemes.join("+")));
        if let Some(minimum) = shared(&minimums).filter(|m| *m > 0.0) {
            pool.insert("min_payout".into(), num(minimum));
        }

        let stats = first.get("networkStats");
        let mut network = Map::new();
        network.insert(
            "hashrate".into(),
            num(number(stats.and_then(|s| s.get("networkHashrate")))),
        );
        network.insert(
            "height".into(),
            json!(whole(stats.and_then(|s| s.get("blockHeight")))),
        );
        network.insert(
            "difficulty".into(),
            num(number(stats.and_then(|s| s.get("networkDifficulty")))),
        );
        let reward = number(first.get("blockReward"));
        if reward > 0.0 {
            network.insert("block_reward".into(), num(reward));
        }

        let mut doc = Map::new();
        doc.insert("spec".into(), json!(SPEC));
        doc.insert("updated_at".into(), json!(iso(ctx.now)));
        doc.insert("coin".into(), json!(symbol.to_ascii_uppercase()));
        doc.insert(
            "name".into(),
            json!(label(info.and_then(|c| c.get("name")))
                .or_else(|| label(coin.get("label")))
                .unwrap_or_default()),
        );
        if let Some(algorithm) = label(info.and_then(|c| c.get("algorithm"))) {
            doc.insert("algorithm".into(), json!(algorithm));
        }
        doc.insert("pool".into(), Value::Object(pool));
        doc.insert("network".into(), Value::Object(network));
        doc.insert("stratum".into(), Value::Array(stratum));
        doc.insert("modes".into(), Value::Array(modes));
        out.push(Entry {
            id,
            doc: Value::Object(doc),
        });
    }
    out
}

// ---------------------------------------------------------------- pools beside Miningcore

/// The parts every document of a pool beside Miningcore shares.
fn beside(
    ext: &Value,
    ctx: &Context,
    algorithm: &str,
    pool: Map<String, Value>,
    network: Map<String, Value>,
    connect: Value,
) -> Option<Map<String, Value>> {
    let symbol = text(ext.get("symbol"));
    key_of(symbol)?;
    let mut doc = Map::new();
    doc.insert("spec".into(), json!(SPEC));
    doc.insert("updated_at".into(), json!(iso(ctx.now)));
    doc.insert("coin".into(), json!(symbol.to_ascii_uppercase()));
    doc.insert(
        "name".into(),
        json!(label(ext.get("label")).unwrap_or_default()),
    );
    doc.insert("algorithm".into(), json!(algorithm));
    doc.insert("pool".into(), Value::Object(pool));
    doc.insert("network".into(), Value::Object(network));
    // Not Stratum: the coin's own protocol, spoken by its project's own miner.
    doc.insert("connect".into(), json!([connect]));
    if let Some(path) = site_path(ext.get("miner")) {
        doc.insert(
            "miner_url".into(),
            json!(format!("{}{path}{{address}}", ctx.homepage)),
        );
    }
    Some(doc)
}

fn pool_part(ctx: &Context, hashrate: f64, miners: u64) -> Map<String, Value> {
    let mut pool = Map::new();
    pool.insert("name".into(), json!(ctx.pool_name));
    pool.insert("homepage".into(), json!(ctx.homepage));
    pool.insert("hashrate".into(), num(hashrate));
    pool.insert("miners".into(), json!(miners));
    pool
}

const LTR_UNIT: f64 = 100_000_000.0;

/// Lataris, from ltr-pool's `/stats` and, when it answers, the pool's own miner service.
/// `pool.miners` is the number of connections: ltr-pool counts nothing else.
pub fn lataris_entry(
    ext: &Value,
    stats: &Value,
    service: Option<&Value>,
    ctx: &Context,
) -> Option<Entry> {
    let id = key_of(text(ext.get("symbol")))?;
    let connected = whole(stats.get("workers").and_then(|w| w.get("connected")));
    let mut pool = pool_part(
        ctx,
        number(
            stats
                .get("hashrate")
                .and_then(|h| h.get("hashes_per_second")),
        ),
        connected,
    );
    pool.insert("workers".into(), json!(connected));
    let listed: Vec<u64> = stats
        .get("blocks")
        .and_then(|b| b.get("recent"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|b| whole(b.get("time")))
        .filter(|t| *t > 0)
        .collect();
    // Exact when the miner service counts them; ltr-pool itself lists only its latest blocks.
    match service
        .and_then(|s| s.get("blocks24h"))
        .and_then(Value::as_u64)
    {
        Some(n) => {
            pool.insert("blocks_24h".into(), json!(n));
        }
        None if listed.iter().any(|t| t + 86_400 <= ctx.now) || listed.is_empty() => {
            let n = listed.iter().filter(|t| *t + 86_400 > ctx.now).count();
            pool.insert("blocks_24h".into(), json!(n));
        }
        None => {}
    }
    let last = service
        .and_then(|s| s.get("lastBlock"))
        .map(|b| whole(b.get("time")))
        .filter(|t| *t > 0)
        .or_else(|| listed.iter().copied().max());
    if let Some(t) = last {
        pool.insert("last_block_at".into(), json!(iso(t)));
    }
    pool.insert(
        "fee_percent".into(),
        num(number(stats.get("fee_bps")) / 100.0),
    );
    pool.insert("payout_scheme".into(), json!("PPLNS"));
    let minimum = number(ext.get("minPayout"));
    if minimum > 0.0 {
        pool.insert("min_payout".into(), num(minimum));
    }

    let job = stats.get("job");
    let block_seconds = number(ext.get("blockSeconds"));
    let block_work = number(job.and_then(|j| j.get("block_work")));
    // Measured over the latest blocks by the miner service; otherwise what the difficulty of
    // the block being mined means at the block time the coin aims at.
    let measured = number(
        service
            .and_then(|s| s.get("network"))
            .and_then(|n| n.get("hashesPerSecond")),
    );
    let rate = if measured > 0.0 {
        measured
    } else if block_seconds > 0.0 {
        block_work / block_seconds
    } else {
        0.0
    };
    let mut network = Map::new();
    network.insert("hashrate".into(), num(rate));
    network.insert(
        "height".into(),
        json!(whole(job.and_then(|j| j.get("height")))),
    );
    if block_work > 0.0 {
        network.insert("difficulty".into(), num(block_work));
    }
    let reward = number(job.and_then(|j| j.get("coinbase_value"))) / LTR_UNIT;
    if reward > 0.0 {
        network.insert("block_reward".into(), num(reward));
    }
    if block_seconds > 0.0 {
        network.insert("block_time".into(), num(block_seconds));
    }
    let port = whole(ext.get("port"));
    let connect = json!({ "url": format!("{}:{port}", ctx.host), "protocol": "lataris-pool", "miner": "ltr-miner" });
    let algorithm = label(ext.get("algorithm")).unwrap_or_default();
    let doc = beside(ext, ctx, &algorithm, pool, network, connect)?;
    Some(Entry {
        id,
        doc: Value::Object(doc),
    })
}

/// FIZZY: one chain, two proof-of-work algorithms, each with its own difficulty and its own
/// hashrate: one document per algorithm, never added together.
pub fn fizzy_entries(
    ext: &Value,
    stats: &Value,
    node: Option<&Value>,
    ctx: &Context,
) -> Vec<Entry> {
    const ALGOS: [(&str, &str, &str); 2] = [
        ("rx", "RandomX", "randomx"),
        ("fizzy", "FIZZYHASH", "fizzyhash"),
    ];
    let Some(base) = key_of(text(ext.get("symbol"))) else {
        return Vec::new();
    };
    let block_seconds = number(ext.get("blockSeconds"));
    let blocks: Vec<&Value> = stats
        .get("blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|b| {
            b.get("accepted") == Some(&Value::Bool(true)) && text(b.get("status")) != "orphaned"
        })
        .collect();
    // The pool lists its 15 latest blocks, both algorithms together.
    let full = stats
        .get("blocks")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
        >= 15;
    let oldest_in_day = blocks
        .last()
        .is_some_and(|b| whole(b.get("time")) + 86_400 > ctx.now);
    let mut out = Vec::new();
    for (key, name, slug) in ALGOS {
        // The pool counts its miners and machines once, both algorithms together. An
        // algorithm nobody mines gets none of them; when both are mined at once the same
        // count goes to both, which is then too high: the pool says no more.
        let hashrate = number(stats.get("hashrate").and_then(|h| h.get(key)));
        let mined = hashrate > 0.0;
        let mut pool = pool_part(
            ctx,
            hashrate,
            if mined { whole(stats.get("miners")) } else { 0 },
        );
        pool.insert(
            "workers".into(),
            json!(if mined {
                whole(stats.get("workers"))
            } else {
                0
            }),
        );
        let mine: Vec<u64> = blocks
            .iter()
            .filter(|b| text(b.get("algo")) == key)
            .map(|b| whole(b.get("time")))
            .collect();
        if !(full && oldest_in_day) {
            let n = mine.iter().filter(|t| *t + 86_400 > ctx.now).count();
            pool.insert("blocks_24h".into(), json!(n));
        }
        if let Some(t) = mine.iter().copied().max().filter(|t| *t > 0) {
            pool.insert("last_block_at".into(), json!(iso(t)));
        }
        pool.insert("fee_percent".into(), num(number(stats.get("fee"))));
        pool.insert("payout_scheme".into(), json!("PPLNS"));
        let minimum = number(stats.get("payout_min"));
        if minimum > 0.0 {
            pool.insert("min_payout".into(), num(minimum));
        }
        // The node knows the difficulty of both algorithms at any time; the pool only that
        // of the algorithms it has handed out work for since the last block.
        let of_node = number(node.and_then(|n| n.get("diffs")).and_then(|d| d.get(key)));
        let difficulty = if of_node > 0.0 {
            of_node
        } else {
            number(stats.get("diffs").and_then(|d| d.get(key)))
        };
        let mut network = Map::new();
        network.insert(
            "hashrate".into(),
            num(if block_seconds > 0.0 {
                difficulty / block_seconds
            } else {
                0.0
            }),
        );
        network.insert("height".into(), json!(whole(stats.get("height"))));
        if difficulty > 0.0 {
            network.insert("difficulty".into(), num(difficulty));
        }
        if block_seconds > 0.0 {
            network.insert("block_time".into(), num(block_seconds));
        }
        let port = whole(ext.get("port"));
        let connect = json!({ "url": format!("http://{}:{port}", ctx.host), "protocol": "fizzy-pool", "miner": "fizzy_miner.py", "algo": key });
        if let Some(doc) = beside(ext, ctx, name, pool, network, connect) {
            out.push(Entry {
                id: format!("{base}-{slug}"),
                doc: Value::Object(doc),
            });
        }
    }
    out
}

/// Canary, from the `/pool/stats` of XtraPool's own pool program for it (xtrapool-canary):
/// one chain, one proof of work, two modes (PPLNS and solo) on two ports, in one document.
/// Canary's proof of work is a search for a short vector, not a hash: the pool counts
/// "tickets" (attempts that found one), so both rates are in tickets per second and say so.
pub fn canary_entry(ext: &Value, stats: &Value, ctx: &Context) -> Option<Entry> {
    two_mode_entry(
        ext,
        stats,
        ctx,
        Some("tickets/s"),
        "canary-pool",
        "canary pool-mine",
    )
}

/// Nostra, from the `/pool/stats` of XtraPool's own pool program for it (xtrapool-nostra),
/// which publishes the same document as xtrapool-canary: one chain, two modes (PPLNS and
/// solo) on two ports, in one document. Rates are hashes per second. Its miners speak HTTP
/// with a program written for this pool: the Nostra project's own miner has no pool mode.
pub fn nostra_entry(ext: &Value, stats: &Value, ctx: &Context) -> Option<Entry> {
    two_mode_entry(
        ext,
        stats,
        ctx,
        None,
        "xtrapool-nostra",
        "xtrapool-nostra-miner",
    )
}

/// Covenant Standard (CVN), from the `/pool/stats` of XtraPool's own pool program for it
/// (xtrapool-covenant), which publishes the same document as xtrapool-canary. Rates are
/// hashes per second; the miner is XMRig "CVN edition" (RandomX with CVN's own settings).
/// The network rate is the node's own estimate, which the pool passes on. A pool on a test
/// network says so (`testnet`).
pub fn covenant_entry(ext: &Value, stats: &Value, ctx: &Context) -> Option<Entry> {
    let mut entry = two_mode_entry(ext, stats, ctx, None, "stratum", "xmrig-cvn")?;
    let rate = number(stats.get("network_hashrate"));
    if rate > 0.0 {
        if let Some(network) = entry.doc.get_mut("network").and_then(Value::as_object_mut) {
            network.insert("hashrate".into(), num(rate));
        }
    }
    let on = text(stats.get("network"));
    if on.contains("testnet") || on.contains("devnet") {
        if let Some(doc) = entry.doc.as_object_mut() {
            doc.insert("testnet".into(), json!(true));
        }
    }
    Some(entry)
}

/// Internet Money (IMN): the pool is the project's own program (imoney-stratum); its
/// figures come from xtrapool-imoney-front beside it, which publishes the same document as
/// xtrapool-canary. Rates are hashes per second; the miner is the project's, for graphics
/// cards (imoney-gpu-miner). The network rate is the node's own estimate. The solo port is
/// the same program without its pool accounting: it publishes no figure, so the rate and
/// the miners are those of the PPLNS port only.
pub fn imoney_entry(ext: &Value, stats: &Value, ctx: &Context) -> Option<Entry> {
    let mut entry = two_mode_entry(ext, stats, ctx, None, "stratum", "imoney-gpu-miner")?;
    let rate = number(stats.get("network_hashrate"));
    if rate > 0.0 {
        if let Some(network) = entry.doc.get_mut("network").and_then(Value::as_object_mut) {
            network.insert("hashrate".into(), num(rate));
        }
    }
    let on = text(stats.get("network"));
    if on.contains("testnet") || on.contains("devnet") {
        if let Some(doc) = entry.doc.as_object_mut() {
            doc.insert("testnet".into(), json!(true));
        }
    }
    Some(entry)
}

/// One document for a pool program of XtraPool's own with a port per mode. `unit`: the unit
/// of its rates where they are not hashes per second.
fn two_mode_entry(
    ext: &Value,
    stats: &Value,
    ctx: &Context,
    unit: Option<&str>,
    protocol: &str,
    miner: &str,
) -> Option<Entry> {
    const MODES: [(&str, &str); 2] = [("pplns", "PPLNS"), ("solo", "SOLO")];
    let id = key_of(text(ext.get("symbol")))?;
    let mode = |key: &str| stats.get("modes").and_then(|m| m.get(key));
    let open: Vec<(&str, u64)> = MODES
        .iter()
        .map(|(key, name)| (*name, whole(mode(key).and_then(|m| m.get("port")))))
        .filter(|(_, port)| (1..65_536).contains(port))
        .collect();
    let sum = |field: &str| -> f64 {
        MODES
            .iter()
            .map(|(key, _)| number(mode(key).and_then(|m| m.get(field))))
            .sum()
    };
    let mut pool = pool_part(ctx, sum("hashrate"), sum("miners") as u64);
    if let Some(unit) = unit {
        pool.insert("hashrate_unit".into(), json!(unit));
    }
    pool.insert("workers".into(), json!(sum("workers") as u64));
    let listed = stats.get("blocks").and_then(Value::as_array);
    let kept: Vec<u64> = listed
        .into_iter()
        .flatten()
        .filter(|b| text(b.get("status")) != "orphaned")
        .map(|b| whole(b.get("time")))
        .filter(|t| *t > 0)
        .collect();
    // The pool lists its 50 latest blocks: when all of them are less than a day old, there
    // may be more, and no count is given.
    let full = listed.map_or(0, Vec::len) >= 50;
    if !(full && kept.iter().all(|t| t + 86_400 > ctx.now)) {
        let n = kept.iter().filter(|t| *t + 86_400 > ctx.now).count();
        pool.insert("blocks_24h".into(), json!(n));
    }
    if let Some(t) = kept.iter().copied().max() {
        pool.insert("last_block_at".into(), json!(iso(t)));
    }
    pool.insert("fee_percent".into(), num(number(stats.get("fee_percent"))));
    let schemes: Vec<&str> = open.iter().map(|(name, _)| *name).collect();
    pool.insert("payout_scheme".into(), json!(schemes.join("+")));
    // Amounts come as decimal text, in the coin.
    let amount = |key: &str| {
        text(stats.get(key))
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    if let Some(minimum) = amount("min_payout") {
        pool.insert("min_payout".into(), num(minimum));
    }

    let block_seconds = number(ext.get("blockSeconds"));
    let difficulty = number(stats.get("network_difficulty"));
    let mut network = Map::new();
    network.insert(
        "hashrate".into(),
        num(if block_seconds > 0.0 {
            difficulty / block_seconds
        } else {
            0.0
        }),
    );
    if let Some(unit) = unit {
        network.insert("hashrate_unit".into(), json!(unit));
    }
    network.insert("height".into(), json!(whole(stats.get("network_height"))));
    if difficulty > 0.0 {
        network.insert("difficulty".into(), num(difficulty));
    }
    if let Some(reward) = amount("block_reward") {
        network.insert("block_reward".into(), num(reward));
    }
    if block_seconds > 0.0 {
        network.insert("block_time".into(), num(block_seconds));
    }
    let connect: Vec<Value> = open
        .iter()
        .map(|(name, port)| json!({ "url": format!("{}:{port}", ctx.host), "protocol": protocol, "miner": miner, "payout_scheme": name }))
        .collect();
    let algorithm = label(ext.get("algorithm")).unwrap_or_default();
    let mut doc = beside(ext, ctx, &algorithm, pool, network, Value::Null)?;
    // One address per mode: the miner chooses by the port it connects to.
    doc.insert("connect".into(), Value::Array(connect));
    Some(Entry {
        id,
        doc: Value::Object(doc),
    })
}

/// Shear, from the document of the pool's front (xtrapool-shear-front), which carries the
/// figures of the Shear project's own pool server inside it (`shear`). One port; rates in
/// hashes per second. The pool holds no coins and pays nobody: the chain shares each block
/// among the recent shares of the whole network (the project calls it DINS) and each miner
/// claims with its own wallet, so there is no minimum payout to give. A miner is known by a
/// worker name, never an address. A front whose pool does not answer gives no document.
pub fn shear_entry(ext: &Value, stats: &Value, ctx: &Context) -> Option<Entry> {
    let id = key_of(text(ext.get("symbol")))?;
    if stats.get("up").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let sh = stats.get("shear").filter(|v| v.is_object())?;
    let mut pool = pool_part(ctx, number(sh.get("hashrate")), whole(sh.get("miners")));
    pool.insert("workers".into(), json!(whole(sh.get("connections"))));
    // Times come in milliseconds.
    let listed = sh.get("recentBlocks").and_then(Value::as_array);
    let found: Vec<u64> = listed
        .into_iter()
        .flatten()
        .map(|b| whole(b.get("foundAt")) / 1000)
        .filter(|t| *t > 0)
        .collect();
    // The pool lists its 10 latest blocks: when all of them are less than a day old, there
    // may be more, and no count is given.
    let full = listed.map_or(0, Vec::len) >= 10;
    if !(full && found.iter().all(|t| t + 86_400 > ctx.now)) {
        let n = found.iter().filter(|t| *t + 86_400 > ctx.now).count();
        pool.insert("blocks_24h".into(), json!(n));
    }
    let last = (whole(sh.get("lastFoundAt")) / 1000).max(found.iter().copied().max().unwrap_or(0));
    if last > 0 {
        pool.insert("last_block_at".into(), json!(iso(last)));
    }
    pool.insert("fee_percent".into(), num(number(stats.get("fee_percent"))));
    pool.insert("payout_scheme".into(), json!("DINS"));
    pool.insert("custody".into(), json!(false));

    // The block target is a base-2 logarithm: 2^bits hashes a block, on average.
    let bits = number(sh.get("bits"));
    let difficulty = if bits > 0.0 && bits < 64.0 {
        bits.exp2()
    } else {
        0.0
    };
    let interval = number(sh.get("targetBlockIntervalMs")) / 1000.0;
    let block_seconds = if interval > 0.0 {
        interval
    } else {
        number(ext.get("blockSeconds"))
    };
    let mut network = Map::new();
    network.insert(
        "hashrate".into(),
        num(if block_seconds > 0.0 {
            (difficulty / block_seconds).round()
        } else {
            0.0
        }),
    );
    network.insert("height".into(), json!(whole(sh.get("height"))));
    if difficulty > 0.0 {
        network.insert("difficulty".into(), num(difficulty.round()));
    }
    if block_seconds > 0.0 {
        network.insert("block_time".into(), num(block_seconds));
    }
    let port = whole(stats.get("port"));
    let port = if (1..65_536).contains(&port) {
        port
    } else {
        whole(ext.get("port"))
    };
    let connect = json!({ "url": format!("{}:{port}", ctx.host), "protocol": "shear-pool", "miner": "shear-k", "payout_scheme": "DINS" });
    let algorithm = label(ext.get("algorithm")).unwrap_or_default();
    let mut doc = beside(ext, ctx, &algorithm, pool, network, connect)?;
    // Not an address: the worker name the miner was started with.
    if let Some(path) = site_path(ext.get("miner")) {
        doc.insert(
            "miner_url".into(),
            json!(format!("{}{path}{{worker}}", ctx.homepage)),
        );
    }
    Some(Entry {
        id,
        doc: Value::Object(doc),
    })
}

// ---------------------------------------------------------------- the list

/// The list of every document, under `/api/v1/pools`.
pub fn index(entries: &[Entry], ctx: &Context) -> Value {
    let fees: Vec<f64> = entries
        .iter()
        .filter_map(|e| e.doc.get("pool")?.get("fee_percent")?.as_f64())
        .collect();
    let mut pool = Map::new();
    pool.insert("name".into(), json!(ctx.pool_name));
    pool.insert("homepage".into(), json!(ctx.homepage));
    // One figure only when every coin has the same.
    if fees.len() == entries.len() {
        if let Some(fee) = shared(&fees) {
            pool.insert("fee_percent".into(), num(fee));
        }
    }
    let coins: Vec<Value> = entries
        .iter()
        .map(|e| {
            let pool = e.doc.get("pool");
            json!({
                "id": e.id,
                "coin": e.doc.get("coin"),
                "name": e.doc.get("name"),
                "algorithm": e.doc.get("algorithm"),
                "hashrate": pool.and_then(|p| p.get("hashrate")),
                "miners": pool.and_then(|p| p.get("miners")),
                "stats_url": format!("{}/api/v1/pool/{}", ctx.homepage, e.id),
            })
        })
        .collect();
    json!({
        "spec": INDEX_SPEC,
        "updated_at": iso(ctx.now),
        "pool": pool,
        "coins": coins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(now: u64) -> Context {
        Context {
            pool_name: "XtraPool".into(),
            homepage: "https://xtrapool.net".into(),
            host: "xtrapool.net".into(),
            now,
        }
    }

    const NOW: u64 = 1_797_875_161; // 2026-12-21T17:46:01Z

    #[test]
    fn times_are_written_and_read_back() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(NOW), "2026-12-21T17:46:01Z");
        assert_eq!(iso(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(parse_iso("2026-12-21T17:46:01.8152368Z"), Some(NOW));
        assert_eq!(parse_iso("2026-12-21T17:46:01Z"), Some(NOW));
        assert_eq!(parse_iso("2000-02-29T00:00:00+00:00"), Some(951_782_400));
        for t in [1u64, 86_399, 86_400, 1_000_000_000, 4_102_444_800, NOW] {
            assert_eq!(parse_iso(&iso(t)), Some(t));
        }
        for bad in [
            "",
            "2026-12-21",
            "2026-13-21T00:00:00Z",
            "2026-12-21T17:46:01",
            "2026-12-21T17:46:01+01:00",
            "xxxx-12-21T17:46:01Z",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad}");
        }
    }

    fn mc_pool(id: &str, scheme: &str, rate: f64, miners: u64, fee: f64, last: &str) -> Value {
        json!({
            "id": id,
            "coin": { "type": "BTC", "name": "Bitcoin", "symbol": "BTC", "algorithm": "Sha256D" },
            "ports": { "3442": { "tls": false }, "23442": { "tls": true } },
            "paymentProcessing": { "minimumPayment": 0.1, "payoutScheme": scheme },
            "poolFeePercent": fee,
            "address": "bc1qpooladdressneverpublishedhere",
            "poolStats": { "connectedMiners": miners, "poolHashrate": rate },
            "networkStats": { "networkHashrate": 7.5e20, "networkDifficulty": 1.2e14, "blockHeight": 930_000 },
            "blockReward": 3.125,
            "lastPoolBlockTime": last,
            "topMiners": [{ "miner": "bc1qsomeminer", "hashrate": 1 }]
        })
    }

    fn site(state: &str) -> Value {
        json!({ "poolName": "XtraPool", "stratumHost": "xtrapool.net", "coins": [{
            "coin": "bitcoin", "label": "Bitcoin", "state": state,
            "pools": [
                { "id": "btc-solo", "scheme": "SOLO", "directSolo": true, "stratum": true },
                { "id": "btc-pplns", "scheme": "PPLNS", "directSolo": false, "stratum": true },
                { "id": "btc-gone", "scheme": "PPLNS", "directSolo": false, "stratum": true }
            ] }] })
    }

    #[test]
    fn the_pools_of_a_coin_are_added_into_one_document() {
        let pools = json!({ "pools": [
            mc_pool("btc-solo", "SOLO", 2.0e12, 3, 1.0, "2026-12-20T10:00:00Z"),
            mc_pool("btc-pplns", "PPLNS", 5.0e12, 7, 1.0, "2026-12-21T12:00:00.5Z"),
            mc_pool("ltc-pplns", "PPLNS", 9.0, 9, 1.0, "2026-12-21T12:00:00Z"),
        ] });
        assert_eq!(
            pools_with_a_recent_block(&pools, NOW),
            vec!["btc-pplns", "ltc-pplns"]
        );
        let days = BTreeMap::from([("btc-pplns".to_string(), Day::Known(2))]);
        let entries = miningcore_entries(&site("on"), &pools, &days, &ctx(NOW));
        assert_eq!(entries.len(), 1);
        let doc = &entries[0].doc;
        assert_eq!(entries[0].id, "btc");
        assert_eq!(doc["spec"], SPEC);
        assert_eq!(doc["coin"], "BTC");
        assert_eq!(doc["algorithm"], "Sha256D");
        assert_eq!(doc["pool"]["hashrate"], 7_000_000_000_000u64);
        assert_eq!(doc["pool"]["miners"], 10);
        assert_eq!(doc["pool"]["fee_percent"], 1);
        assert_eq!(doc["pool"]["payout_scheme"], "PPLNS+SOLO");
        // Direct solo has no minimum: the PPLNS one stands for the coin.
        assert_eq!(doc["pool"]["min_payout"], 0.1);
        assert_eq!(doc["pool"]["blocks_24h"], 2);
        assert_eq!(doc["pool"]["last_block_at"], "2026-12-21T12:00:00Z");
        assert_eq!(doc["network"]["height"], 930_000);
        assert_eq!(doc["network"]["block_reward"], 3.125);
        assert_eq!(doc["stratum"].as_array().unwrap().len(), 4);
        assert_eq!(
            doc["stratum"][0],
            json!({ "url": "stratum+tcp://xtrapool.net:3442", "tls": false, "mode": "btc-solo" })
        );
        assert_eq!(
            doc["stratum"][1],
            json!({ "url": "stratum+ssl://xtrapool.net:23442", "tls": true, "mode": "btc-solo" })
        );
        let modes = doc["modes"].as_array().unwrap();
        assert_eq!(modes.len(), 2);
        assert_eq!(modes[0]["direct_solo"], true);
        assert!(modes[0].get("min_payout").is_none());
        assert_eq!(
            modes[1]["miner_url"],
            "https://xtrapool.net/api/pools/btc-pplns/miners/{address}"
        );
        // Nothing about one miner, and not the pool's own address.
        let written = doc.to_string();
        assert!(!written.contains("bc1q"), "{written}");
        assert!(!written.contains("topMiners"));
    }

    #[test]
    fn a_coin_switched_off_or_not_served_is_not_listed() {
        let pools = json!({ "pools": [mc_pool("btc-pplns", "PPLNS", 5.0, 7, 1.0, "")] });
        assert!(
            miningcore_entries(&site("stopping"), &pools, &BTreeMap::new(), &ctx(NOW)).is_empty()
        );
        assert!(miningcore_entries(&site("off"), &pools, &BTreeMap::new(), &ctx(NOW)).is_empty());
        assert!(miningcore_entries(
            &site("on"),
            &json!({ "pools": [] }),
            &BTreeMap::new(),
            &ctx(NOW)
        )
        .is_empty());
        assert!(miningcore_entries(&json!({}), &pools, &BTreeMap::new(), &ctx(NOW)).is_empty());
        let one = miningcore_entries(&site("on"), &pools, &BTreeMap::new(), &ctx(NOW));
        assert_eq!(one[0].doc["pool"]["blocks_24h"], 0);
        assert!(one[0].doc["pool"].get("last_block_at").is_none());
        assert_eq!(one[0].doc["pool"]["payout_scheme"], "PPLNS");
    }

    #[test]
    fn different_fees_and_uncounted_blocks_are_left_out_rather_than_guessed() {
        let pools = json!({ "pools": [
            mc_pool("btc-solo", "SOLO", 1.0, 1, 0.5, "2026-12-21T12:00:00Z"),
            mc_pool("btc-pplns", "PPLNS", 1.0, 1, 1.0, "2026-12-21T12:00:00Z"),
        ] });
        let days = BTreeMap::from([
            ("btc-pplns".to_string(), Day::Known(2)),
            ("btc-solo".to_string(), Day::Unknown),
        ]);
        let doc = &miningcore_entries(&site("on"), &pools, &days, &ctx(NOW))[0].doc;
        assert!(doc["pool"].get("fee_percent").is_none());
        assert!(doc["pool"].get("blocks_24h").is_none());
        assert_eq!(doc["modes"][0]["fee_percent"], 0.5);
    }

    #[test]
    fn blocks_of_the_day_are_counted_only_when_the_list_can_tell() {
        let block = |created: &str, status: &str| json!({ "created": created, "status": status });
        let list = json!([
            block("2026-12-21T17:00:00Z", "pending"),
            block("2026-12-21T09:00:00Z", "orphaned"),
            block("2026-12-21T01:00:00Z", "confirmed"),
            block("2026-12-20T17:00:00Z", "confirmed"),
        ]);
        assert_eq!(blocks_in_a_day(&list, 100, NOW), Day::Known(2));
        // Four asked, four received, the oldest outside the day: the count is complete.
        assert_eq!(blocks_in_a_day(&list, 4, NOW), Day::Known(2));
        let full = json!([
            block("2026-12-21T17:00:00Z", "pending"),
            block("2026-12-21T16:00:00Z", "pending")
        ]);
        assert_eq!(blocks_in_a_day(&full, 2, NOW), Day::Unknown);
        assert_eq!(
            blocks_in_a_day(&json!({ "error": 1 }), 100, NOW),
            Day::Unknown
        );
        assert_eq!(blocks_in_a_day(&json!([]), 100, NOW), Day::Known(0));
    }

    fn ltr_ext() -> Value {
        json!({ "id": "lataris", "kind": "ltr-pool", "label": "Lataris", "symbol": "LTR", "algorithm": "RandomX-LTR",
            "stats": "/lataris/stats", "pool": "/lataris/pool", "miner": "/lataris/miner/", "port": 3341,
            "blockSeconds": 60, "minPayout": 10 })
    }

    #[test]
    fn lataris_is_read_from_the_pool_and_its_miner_service() {
        let stats = json!({ "fee_bps": 100, "hashrate": { "hashes_per_second": 41_250.5, "minutes": 10 },
            "workers": { "connected": 6 },
            "job": { "height": 6_001, "block_work": 77_400_000u64, "coinbase_value": 500_000_000u64 },
            "blocks": { "accepted": 3, "recent": [{ "height": 5_985, "time": NOW - 3_600 }, { "height": 5_868, "time": NOW - 100_000 }] } });
        let service = json!({ "network": { "hashesPerSecond": 1_290_000.0 }, "blocks24h": 3, "lastBlock": { "time": NOW - 600 } });
        let entry = lataris_entry(&ltr_ext(), &stats, Some(&service), &ctx(NOW)).unwrap();
        assert_eq!(entry.id, "ltr");
        let doc = &entry.doc;
        assert_eq!(doc["coin"], "LTR");
        assert_eq!(doc["pool"]["hashrate"], 41_250.5);
        assert_eq!(doc["pool"]["miners"], 6);
        assert_eq!(doc["pool"]["fee_percent"], 1);
        assert_eq!(doc["pool"]["min_payout"], 10);
        assert_eq!(doc["pool"]["blocks_24h"], 3);
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW - 600));
        assert_eq!(doc["network"]["hashrate"], 1_290_000);
        assert_eq!(doc["network"]["height"], 6_001);
        assert_eq!(doc["network"]["block_reward"], 5);
        assert_eq!(doc["network"]["block_time"], 60);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3341");
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/lataris/miner/{address}"
        );
        assert!(doc.get("stratum").is_none());

        // ltr-pool writes its large figures as text: read the same.
        let as_text = json!({ "fee_bps": 100, "hashrate": { "hashes_per_second": "41250.5" },
            "workers": { "connected": 6 }, "job": { "height": 6_001, "block_work": "77400000", "coinbase_value": 500_000_000u64 } });
        let read = lataris_entry(&ltr_ext(), &as_text, None, &ctx(NOW))
            .unwrap()
            .doc;
        assert_eq!(read["pool"]["hashrate"], 41_250.5);
        assert_eq!(read["network"]["difficulty"], 77_400_000);
        assert_eq!(read["network"]["hashrate"], 1_290_000);

        // Without the miner service: counted in the blocks the pool lists, network from the difficulty.
        let alone = lataris_entry(&ltr_ext(), &stats, None, &ctx(NOW))
            .unwrap()
            .doc;
        assert_eq!(alone["pool"]["blocks_24h"], 1);
        assert_eq!(alone["pool"]["last_block_at"], iso(NOW - 3_600));
        assert_eq!(alone["network"]["hashrate"], 1_290_000);

        // A pool that has just started publishes nothing that is not there.
        let empty = lataris_entry(&ltr_ext(), &json!({}), None, &ctx(NOW))
            .unwrap()
            .doc;
        assert_eq!(empty["pool"]["hashrate"], 0);
        assert_eq!(empty["pool"]["miners"], 0);
        assert_eq!(empty["pool"]["blocks_24h"], 0);
        assert!(empty["pool"].get("last_block_at").is_none());
    }

    #[test]
    fn the_operators_choices_hide_a_pool_or_change_what_it_announces() {
        let external = json!({ "pools": [
            { "id": "lataris", "symbol": "LTR", "minPayout": 10, "payoutEvery": "once a day" },
            { "id": "fizzy", "symbol": "FZY" },
            "odd"
        ] });
        let ids = |pools: &[Value]| -> Vec<String> {
            pools
                .iter()
                .filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        };
        // Without choices, or with a site.json of an earlier version: the list as it is.
        for site in [
            json!({}),
            json!({ "external": {} }),
            json!({ "external": "no" }),
            Value::Null,
        ] {
            let pools = chosen_pools(&external, &site);
            assert_eq!(ids(&pools), ["lataris", "fizzy"], "{site}");
            assert_eq!(pools[0]["minPayout"], 10);
        }
        let site = json!({ "external": {
            "lataris": { "shown": true, "minPayout": 25.5, "payoutEvery": "twice a day", "maturityBlocks": 1200 },
            "fizzy": { "shown": false }
        } });
        let pools = chosen_pools(&external, &site);
        assert_eq!(ids(&pools), ["lataris"]);
        assert_eq!(pools[0]["minPayout"], 25.5);
        assert_eq!(pools[0]["payoutEvery"], "twice a day");
        assert_eq!(pools[0]["maturityBlocks"], 1200);
        assert_eq!(pools[0]["symbol"], "LTR");
        // A choice that is not well formed changes nothing; only an explicit false hides.
        let odd = json!({ "external": {
            "lataris": { "shown": "false", "minPayout": -1, "payoutEvery": "<b>", "maturityBlocks": 0 },
            "fizzy": { "shown": 0 }
        } });
        let pools = chosen_pools(&external, &odd);
        assert_eq!(ids(&pools), ["lataris", "fizzy"]);
        assert_eq!(pools[0]["minPayout"], 10);
        assert_eq!(pools[0]["payoutEvery"], "once a day");
        assert!(pools[0].get("maturityBlocks").is_none());
    }

    #[test]
    fn canary_gets_one_document_with_both_modes() {
        let ext = json!({ "id": "canary", "kind": "canary-pool", "label": "Canary", "symbol": "CANARY", "algorithm": "Lattice PoW",
            "stats": "/canary/stats", "miner": "/canary/miner/", "port": 3344, "pplnsPort": 3344, "soloPort": 3345, "blockSeconds": 120 });
        let stats = json!({ "pool": "xtrapool-canary", "fee_percent": 1.0, "min_payout": "1.00000000", "confirmations": 110,
            "network_height": 31_000, "network_difficulty": 12_000_000.0, "block_reward": "8.75500000",
            "modes": { "pplns": { "port": 3344, "miners": 3, "workers": 5, "hashrate": 40.5 },
                       "solo": { "port": 3345, "miners": 1, "workers": 1, "hashrate": 9.5 } },
            "blocks": [
                { "height": 30_990, "mode": "pplns", "status": "pending", "time": NOW - 500, "finder": "canary1miner" },
                { "height": 30_500, "mode": "solo", "status": "orphaned", "time": NOW - 900 },
                { "height": 29_000, "mode": "solo", "status": "confirmed", "time": NOW - 90_000 }
            ] });
        let entry = canary_entry(&ext, &stats, &ctx(NOW)).unwrap();
        let doc = &entry.doc;
        assert_eq!(entry.id, "canary");
        assert_eq!(doc["coin"], "CANARY");
        assert_eq!(doc["algorithm"], "Lattice PoW");
        // Tickets per second, both modes added: one proof of work, one difficulty.
        assert_eq!(doc["pool"]["hashrate"], 50);
        assert_eq!(doc["pool"]["hashrate_unit"], "tickets/s");
        assert_eq!(doc["pool"]["miners"], 4);
        assert_eq!(doc["pool"]["workers"], 6);
        assert_eq!(doc["pool"]["blocks_24h"], 1);
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW - 500));
        assert_eq!(doc["pool"]["fee_percent"], 1);
        assert_eq!(doc["pool"]["min_payout"], 1);
        assert_eq!(doc["pool"]["payout_scheme"], "PPLNS+SOLO");
        assert_eq!(doc["network"]["hashrate"], 100_000);
        assert_eq!(doc["network"]["hashrate_unit"], "tickets/s");
        assert_eq!(doc["network"]["height"], 31_000);
        assert_eq!(doc["network"]["block_reward"], 8.755);
        assert_eq!(doc["network"]["block_time"], 120);
        assert_eq!(doc["connect"].as_array().unwrap().len(), 2);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3344");
        assert_eq!(doc["connect"][0]["payout_scheme"], "PPLNS");
        assert_eq!(doc["connect"][1]["url"], "xtrapool.net:3345");
        assert_eq!(doc["connect"][1]["payout_scheme"], "SOLO");
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/canary/miner/{address}"
        );
        // The finder of a block is one miner: not in this document.
        assert!(!doc.to_string().contains("canary1miner"));

        // A mode the pool does not offer (port 0, or absent) is not announced.
        let mut solo_only = stats.clone();
        solo_only["modes"]["pplns"] =
            json!({ "port": null, "miners": 0, "workers": 0, "hashrate": 0.0 });
        let doc = canary_entry(&ext, &solo_only, &ctx(NOW)).unwrap().doc;
        assert_eq!(doc["pool"]["payout_scheme"], "SOLO");
        assert_eq!(doc["connect"].as_array().unwrap().len(), 1);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3345");

        // Fifty blocks listed, all of today: there may be more, so no count is claimed.
        let mut busy = stats.clone();
        busy["blocks"] = Value::Array(
            (0..50)
                .map(|i| json!({ "status": "confirmed", "time": NOW - 60 * i }))
                .collect(),
        );
        let doc = canary_entry(&ext, &busy, &ctx(NOW)).unwrap().doc;
        assert!(doc["pool"].get("blocks_24h").is_none());
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW));
    }

    #[test]
    fn nostra_gets_one_document_in_hashes_per_second() {
        let ext = json!({ "id": "nostra", "kind": "nostra-pool", "label": "Nostra", "symbol": "N", "algorithm": "RandomX",
            "stats": "/nostra/stats", "miner": "/nostra/miner/", "port": 3349, "pplnsPort": 3349, "soloPort": 3350, "blockSeconds": 60,
            "projectUrl": "https://nostra.sh/", "minerDownload": "/downloads/xtrapool-nostra-miner.zip" });
        // As xtrapool-nostra 0.1.0 answers: the difficulty is text, there is no block_reward,
        // "paused" is null and a payment may be marked void.
        let stats = json!({ "pool": "xtrapool-nostra", "version": "0.1.0", "coin": "N", "network": "nostra-mainnet-1",
            "fee_percent": 1, "min_payout": "1", "confirmations": 31, "payouts": true, "paused": null, "proxy_protocol": true,
            "hashrate_unit": "H/s", "algorithm": "randomx",
            "modes": { "pplns": { "port": 3349, "miners": 2, "workers": 3, "hashrate": 4200 },
                       "solo": { "port": 3350, "miners": 1, "workers": 1, "hashrate": 800 } },
            "network_height": 20_500, "network_difficulty": "90000000", "node_peers": 8,
            "blocks_pending": 1, "blocks_confirmed": 2, "blocks_orphaned": 1,
            "owed": "12.5", "pending": "88.29195204", "paid": "170.1", "kept": "1.78", "payments_to_check": 0,
            "blocks": [
                { "height": 20_490, "hash": "aa", "mode": "pplns", "status": "pending", "time": NOW - 500, "finder": "0xminer", "worker": "rig", "reward": "89.18378994" },
                { "height": 20_100, "hash": "bb", "mode": "solo", "status": "orphaned", "time": NOW - 900 },
                { "height": 19_000, "hash": "cc", "mode": "solo", "status": "confirmed", "time": NOW - 90_000 }
            ],
            "payments": [ { "time": NOW - 100, "address": "0xminer", "amount": "5", "fee": "0.011258", "txid": "dd", "height": null, "void": true } ] });
        let entry = nostra_entry(&ext, &stats, &ctx(NOW)).unwrap();
        let doc = &entry.doc;
        // The key of a coin is its ticker: Nostra's is the single letter N.
        assert_eq!(entry.id, "n");
        assert_eq!(doc["coin"], "N");
        assert_eq!(doc["algorithm"], "RandomX");
        assert_eq!(doc["pool"]["hashrate"], 5000);
        // Hashes per second: the unit is not spelled out, as for the pools of Miningcore.
        assert!(doc["pool"].get("hashrate_unit").is_none());
        assert!(doc["network"].get("hashrate_unit").is_none());
        assert_eq!(doc["pool"]["miners"], 3);
        assert_eq!(doc["pool"]["workers"], 4);
        assert_eq!(doc["pool"]["blocks_24h"], 1);
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW - 500));
        assert_eq!(doc["pool"]["fee_percent"], 1);
        assert_eq!(doc["pool"]["min_payout"], 1);
        assert_eq!(doc["pool"]["payout_scheme"], "PPLNS+SOLO");
        // The difficulty is the count of hashes a block takes: one block a minute.
        assert_eq!(doc["network"]["hashrate"], 1_500_000);
        assert_eq!(doc["network"]["difficulty"], 90_000_000);
        assert_eq!(doc["network"]["height"], 20_500);
        assert_eq!(doc["network"]["block_time"], 60);
        assert!(doc["network"].get("block_reward").is_none());
        assert_eq!(doc["connect"].as_array().unwrap().len(), 2);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3349");
        assert_eq!(doc["connect"][0]["protocol"], "xtrapool-nostra");
        assert_eq!(doc["connect"][0]["miner"], "xtrapool-nostra-miner");
        assert_eq!(doc["connect"][0]["payout_scheme"], "PPLNS");
        assert_eq!(doc["connect"][1]["url"], "xtrapool.net:3350");
        assert_eq!(doc["connect"][1]["payout_scheme"], "SOLO");
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/nostra/miner/{address}"
        );
        // No miner's address in this document.
        assert!(!doc.to_string().contains("0xminer"));

        // The pool while its node does not answer: no height, no difficulty, still listed.
        let mut waiting = stats.clone();
        waiting["network"] = Value::Null;
        waiting["network_difficulty"] = Value::Null;
        waiting["network_height"] = json!(0);
        waiting["paused"] = json!("the node does not answer (fetch failed)");
        let doc = nostra_entry(&ext, &waiting, &ctx(NOW)).unwrap().doc;
        assert_eq!(doc["network"]["hashrate"], 0);
        assert!(doc["network"].get("difficulty").is_none());
    }

    #[test]
    fn covenant_gets_one_document_two_ports_and_says_test_network() {
        let ext = json!({ "id": "covenant", "kind": "covenant-pool", "label": "Covenant Standard", "symbol": "CVN",
            "algorithm": "RandomX (CVN)", "stats": "/covenant/stats", "miner": "/covenant/miner/", "port": 3347, "pplnsPort": 3347, "soloPort": 3348, "blockSeconds": 45,
            "minerUrl": "https://github.com/kalashnikovski/cvn_rust/releases", "network": "cvn_testnet" });
        // As xtrapool-covenant 0.2.0 answers.
        let stats = json!({ "pool": "xtrapool-covenant", "version": "0.2.0", "coin": "CVN", "network": "cvn_testnet",
            "algorithm": "randomx-cvn", "paused": null, "payouts": true, "proxy_protocol": false, "fee_percent": 1.0,
            "min_payout": "1.00000000", "confirmations": 100, "block_reward": "50.00000000",
            "modes": { "pplns": { "port": 3347, "hashrate": 5200.5, "miners": 2, "workers": 3 },
                       "solo": { "port": 3348, "hashrate": 800.0, "miners": 1, "workers": 1 } },
            "network_height": 2300, "network_difficulty": 1_200_000, "network_hashrate": 27_000,
            "blocks": [
                { "height": 2290, "hash": "aa", "time": NOW - 400, "finder": "CVN_miner", "reward": "50", "mode": "pplns", "status": "pending", "parts": 2 },
                { "height": 2100, "hash": "bb", "time": NOW - 9000, "finder": "CVN_miner", "reward": "50", "mode": "pplns", "status": "orphaned", "parts": 1 }
            ],
            "blocks_pending": 1, "blocks_confirmed": 0, "blocks_orphaned": 1,
            "owed": "0.004", "pending": "49.5", "paid": "0", "kept": "0.5", "payment_fee": "0.00100000",
            "payout_interval": 3600, "payments_to_check": 0, "payments": [], "pool_address": "CVN_pool" });
        let entry = covenant_entry(&ext, &stats, &ctx(NOW)).unwrap();
        let doc = &entry.doc;
        assert_eq!(entry.id, "cvn");
        assert_eq!(doc["coin"], "CVN");
        assert_eq!(doc["name"], "Covenant Standard");
        assert_eq!(doc["algorithm"], "RandomX (CVN)");
        assert_eq!(doc["testnet"], true);
        assert_eq!(doc["pool"]["hashrate"], 6000.5);
        assert!(doc["pool"].get("hashrate_unit").is_none());
        assert_eq!(doc["pool"]["miners"], 3);
        assert_eq!(doc["pool"]["workers"], 4);
        assert_eq!(doc["pool"]["blocks_24h"], 1);
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW - 400));
        assert_eq!(doc["pool"]["fee_percent"], 1.0);
        assert_eq!(doc["pool"]["min_payout"], 1);
        assert_eq!(doc["pool"]["payout_scheme"], "PPLNS+SOLO");
        // The node's own estimate, not the difficulty divided by the block time.
        assert_eq!(doc["network"]["hashrate"], 27_000);
        assert_eq!(doc["network"]["difficulty"], 1_200_000);
        assert_eq!(doc["network"]["height"], 2300);
        assert_eq!(doc["network"]["block_time"], 45);
        assert_eq!(doc["network"]["block_reward"], 50);
        assert_eq!(doc["connect"].as_array().unwrap().len(), 2);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3347");
        assert_eq!(doc["connect"][0]["protocol"], "stratum");
        assert_eq!(doc["connect"][0]["miner"], "xmrig-cvn");
        assert_eq!(doc["connect"][0]["payout_scheme"], "PPLNS");
        assert_eq!(doc["connect"][1]["url"], "xtrapool.net:3348");
        assert_eq!(doc["connect"][1]["payout_scheme"], "SOLO");
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/covenant/miner/{address}"
        );
        // No address in this document: neither a miner's nor the pool's.
        assert!(!doc.to_string().contains("CVN_miner"));
        assert!(!doc.to_string().contains("CVN_pool"));

        // Without the node's estimate, the difficulty over the block time; on another
        // network than a test one, no "testnet".
        let mut main = stats.clone();
        main["network"] = json!("cvn_mainnet");
        main["network_hashrate"] = json!(0);
        let doc = covenant_entry(&ext, &main, &ctx(NOW)).unwrap().doc;
        assert!(doc.get("testnet").is_none());
        assert_eq!(doc["network"]["hashrate"], 1_200_000.0 / 45.0);
    }

    #[test]
    fn imoney_gets_one_document_two_ports() {
        let ext = json!({ "id": "imoney", "kind": "imoney-pool", "label": "Internet Money", "symbol": "IMN",
            "algorithm": "Hallmark (FishHash)", "stats": "/imoney/stats", "miner": "/imoney/miner/", "port": 3351, "pplnsPort": 3351, "soloPort": 3352, "blockSeconds": 5,
            "minerUrl": "https://gitlab.com/internet-money-network/imoney/-/releases", "network": "mainnet" });
        // As xtrapool-imoney-front 0.1.0 answers.
        let stats = json!({ "pool": "xtrapool-imoney-front", "version": "0.1.0", "coin": "IMN", "network": "mainnet",
            "algorithm": "hallmark", "paused": null, "payouts": true, "proxy_protocol": false, "fee_percent": 1.0,
            "min_payout": "1.00000000", "confirmations": 30, "block_reward": "4.75000000",
            "modes": { "pplns": { "port": 3351, "hashrate": 74_000_000.5, "miners": 2, "workers": 2 },
                       "solo": { "port": 3352, "hashrate": 0, "miners": 0, "workers": 0 } },
            "solo_figures": false,
            "network_height": 9000, "network_difficulty": 1_500_000_000.0, "network_hashrate": 300_000_000.0, "node_peers": 6,
            "blocks": [
                { "height": 8990, "hash": "aa", "time": NOW - 50, "finder": "", "reward": "4.75000000", "mode": "pplns", "status": "pending", "parts": 0 },
                { "height": 8000, "hash": "bb", "time": NOW - 5000, "finder": "", "reward": "4.75000000", "mode": "pplns", "status": "confirmed", "parts": 0 }
            ],
            "blocks_pending": 1, "blocks_confirmed": 1, "blocks_orphaned": 0, "blocks_found": 2,
            "owed": "1.5", "pending": "0.00000000", "paid": "3", "payment_fee": "0.00000000",
            "payout_interval": 0, "payments_to_check": 0, "payments": [], "pool_address": "imn:qpool" });
        let entry = imoney_entry(&ext, &stats, &ctx(NOW)).unwrap();
        let doc = &entry.doc;
        assert_eq!(entry.id, "imn");
        assert_eq!(doc["coin"], "IMN");
        assert_eq!(doc["name"], "Internet Money");
        assert_eq!(doc["algorithm"], "Hallmark (FishHash)");
        assert!(doc.get("testnet").is_none());
        assert_eq!(doc["pool"]["hashrate"], 74_000_000.5);
        assert_eq!(doc["pool"]["miners"], 2);
        assert_eq!(doc["pool"]["blocks_24h"], 2);
        assert_eq!(doc["pool"]["fee_percent"], 1.0);
        assert_eq!(doc["pool"]["payout_scheme"], "PPLNS+SOLO");
        assert_eq!(doc["network"]["hashrate"], 300_000_000.0);
        assert_eq!(doc["network"]["height"], 9000);
        assert_eq!(doc["network"]["block_time"], 5);
        assert_eq!(doc["network"]["block_reward"], 4.75);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3351");
        assert_eq!(doc["connect"][0]["protocol"], "stratum");
        assert_eq!(doc["connect"][0]["miner"], "imoney-gpu-miner");
        assert_eq!(doc["connect"][1]["url"], "xtrapool.net:3352");
        assert_eq!(doc["connect"][1]["payout_scheme"], "SOLO");
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/imoney/miner/{address}"
        );
        assert!(!doc.to_string().contains("imn:qpool"));

        let mut test = stats.clone();
        test["network"] = json!("testnet");
        assert_eq!(
            imoney_entry(&ext, &test, &ctx(NOW)).unwrap().doc["testnet"],
            true
        );
    }

    #[test]
    fn shear_gets_one_document_and_no_payout() {
        let ext = json!({ "id": "shear", "kind": "shear-pool", "label": "Shear", "symbol": "SHE", "algorithm": "ShearHash v3 (RandomX)",
            "stats": "/shear/stats", "miner": "/shear/miner/", "port": 3346, "blockSeconds": 90 });
        let stats = json!({ "pool": "xtrapool-shear", "version": "0.1.0", "network": "mainnet", "port": 3346, "fee_percent": 0.5,
            "proxy_protocol": false, "front_connections": 7, "up": true,
            "shear": { "ok": true, "miners": 3, "connections": 7, "hashrate": 1500.5, "accepted": 40, "stale": 1, "refused": 0, "blocks": 2,
                "since": (NOW - 100_000) * 1000, "lastFoundAt": (NOW - 300) * 1000, "book": "shear-mainnet-q1", "height": 5600,
                "bits": 23.0, "shareBits": 16, "targetBlockIntervalMs": 90_000, "nodesOnline": 1,
                "recentBlocks": [
                    { "id": "aa", "height": 5598, "foundAt": (NOW - 300) * 1000, "foundInMs": 60_000, "status": "pending" },
                    { "id": "bb", "height": 4000, "foundAt": (NOW - 90_000) * 1000, "foundInMs": 60_000, "status": "confirmed" }
                ] } });
        let entry = shear_entry(&ext, &stats, &ctx(NOW)).unwrap();
        let doc = &entry.doc;
        assert_eq!(entry.id, "she");
        assert_eq!(doc["coin"], "SHE");
        assert_eq!(doc["algorithm"], "ShearHash v3 (RandomX)");
        assert_eq!(doc["pool"]["hashrate"], 1500.5);
        assert!(doc["pool"].get("hashrate_unit").is_none());
        assert_eq!(doc["pool"]["miners"], 3);
        assert_eq!(doc["pool"]["workers"], 7);
        assert_eq!(doc["pool"]["blocks_24h"], 1);
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW - 300));
        assert_eq!(doc["pool"]["fee_percent"], 0.5);
        assert_eq!(doc["pool"]["payout_scheme"], "DINS");
        assert_eq!(doc["pool"]["custody"], false);
        assert!(doc["pool"].get("min_payout").is_none());
        // 2^23 hashes a block, one block every 90 seconds.
        assert_eq!(doc["network"]["difficulty"], 8_388_608);
        assert_eq!(doc["network"]["hashrate"], 93_207);
        assert_eq!(doc["network"]["height"], 5600);
        assert_eq!(doc["network"]["block_time"], 90);
        assert_eq!(doc["connect"].as_array().unwrap().len(), 1);
        assert_eq!(doc["connect"][0]["url"], "xtrapool.net:3346");
        assert_eq!(doc["connect"][0]["miner"], "shear-k");
        // A worker name, not an address.
        assert_eq!(
            doc["miner_url"],
            "https://xtrapool.net/shear/miner/{worker}"
        );

        // The front answers but its pool does not: no document, the coin is not listed.
        let mut away = stats.clone();
        away["up"] = json!(false);
        away["shear"] = Value::Null;
        assert!(shear_entry(&ext, &away, &ctx(NOW)).is_none());

        // Ten blocks listed, all of today: there may be more, so no count is claimed.
        let mut busy = stats.clone();
        busy["shear"]["recentBlocks"] = Value::Array(
            (0..10u64)
                .map(|i| json!({ "status": "confirmed", "foundAt": (NOW - 60 * i) * 1000 }))
                .collect(),
        );
        busy["shear"]["lastFoundAt"] = json!(NOW * 1000);
        let doc = shear_entry(&ext, &busy, &ctx(NOW)).unwrap().doc;
        assert!(doc["pool"].get("blocks_24h").is_none());
        assert_eq!(doc["pool"]["last_block_at"], iso(NOW));
    }

    #[test]
    fn fizzy_gets_one_document_per_algorithm() {
        let ext = json!({ "id": "fizzy", "kind": "fizzy-pool", "label": "FIZZY", "symbol": "FZY",
            "stats": "/fizzy/stats", "pool": "/fizzy/node", "miner": "/fizzy/miner/", "port": 3343, "blockSeconds": 1200 });
        let stats = json!({ "fee": 1, "miners": 4, "workers": 9, "height": 812, "payout_min": 5,
            "hashrate": { "rx": 1_500.0, "fizzy": 22_000.0 }, "diffs": { "rx": 1_000_000 },
            "blocks": [
                { "accepted": true, "status": "pending", "algo": "fizzy", "time": NOW - 500, "finder": "FZYminer" },
                { "accepted": false, "status": "pending", "algo": "rx", "time": NOW - 900 },
                { "accepted": true, "status": "orphaned", "algo": "rx", "time": NOW - 1_000 },
                { "accepted": true, "status": "confirmed", "algo": "rx", "time": NOW - 90_000 }
            ] });
        let node = json!({ "diffs": { "rx": 2_400_000, "fizzy": 36_000_000 } });
        let entries = fizzy_entries(&ext, &stats, Some(&node), &ctx(NOW));
        assert_eq!(
            entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["fzy-randomx", "fzy-fizzyhash"]
        );
        let (rx, fz) = (&entries[0].doc, &entries[1].doc);
        assert_eq!(rx["coin"], "FZY");
        assert_eq!(rx["algorithm"], "RandomX");
        assert_eq!(rx["pool"]["hashrate"], 1_500);
        assert_eq!(fz["pool"]["hashrate"], 22_000);
        assert_eq!(rx["pool"]["miners"], 4);
        assert_eq!(fz["pool"]["workers"], 9);
        assert_eq!(rx["pool"]["blocks_24h"], 0);
        assert_eq!(fz["pool"]["blocks_24h"], 1);
        assert_eq!(rx["pool"]["last_block_at"], iso(NOW - 90_000));
        assert_eq!(rx["network"]["difficulty"], 2_400_000);
        assert_eq!(rx["network"]["hashrate"], 2_000);
        assert_eq!(fz["network"]["hashrate"], 30_000);
        assert_eq!(fz["connect"][0]["url"], "http://xtrapool.net:3343");
        assert_eq!(fz["connect"][0]["algo"], "fizzy");
        // The finder of a block is one miner: not in these documents.
        assert!(!fz.to_string().contains("FZYminer"));
        // Seen on the server on 21/12/2026: one miner on RandomX, and the idle algorithm
        // announced that miner too.
        let one = json!({ "miners": 1, "workers": 1, "hashrate": { "rx": 8_690.2, "fizzy": 0.0 } });
        let idle = fizzy_entries(&ext, &one, None, &ctx(NOW));
        assert_eq!(idle[0].doc["pool"]["miners"], 1);
        assert_eq!(idle[0].doc["pool"]["workers"], 1);
        assert_eq!(idle[1].doc["pool"]["hashrate"], 0);
        assert_eq!(idle[1].doc["pool"]["miners"], 0);
        assert_eq!(idle[1].doc["pool"]["workers"], 0);
        // Without the node, the pool's own difficulty where it has one.
        let alone = fizzy_entries(&ext, &stats, None, &ctx(NOW));
        assert_eq!(alone[0].doc["network"]["difficulty"], 1_000_000);
        assert!(alone[1].doc["network"].get("difficulty").is_none());
    }

    #[test]
    fn the_list_names_every_document_and_one_fee_only_when_all_agree() {
        let pools = json!({ "pools": [mc_pool("btc-pplns", "PPLNS", 5.0, 7, 1.0, "")] });
        let mut entries = miningcore_entries(&site("on"), &pools, &BTreeMap::new(), &ctx(NOW));
        entries
            .push(lataris_entry(&ltr_ext(), &json!({ "fee_bps": 100 }), None, &ctx(NOW)).unwrap());
        let list = index(&entries, &ctx(NOW));
        assert_eq!(list["spec"], INDEX_SPEC);
        assert_eq!(list["pool"]["fee_percent"], 1);
        assert_eq!(
            list["coins"][0]["stats_url"],
            "https://xtrapool.net/api/v1/pool/btc"
        );
        assert_eq!(list["coins"][1]["id"], "ltr");
        entries.push(
            lataris_entry(
                &json!({ "symbol": "ABC", "label": "Abc" }),
                &json!({ "fee_bps": 50 }),
                None,
                &ctx(NOW),
            )
            .unwrap(),
        );
        assert!(index(&entries, &ctx(NOW))["pool"]
            .get("fee_percent")
            .is_none());
        assert_eq!(index(&[], &ctx(NOW))["coins"], json!([]));
    }

    #[test]
    fn names_from_the_sources_are_kept_only_when_plain() {
        assert_eq!(
            label(Some(&json!("Bitcoin Cash"))),
            Some("Bitcoin Cash".into())
        );
        assert_eq!(
            label(Some(&json!("RandomX + FIZZYHASH"))),
            Some("RandomX + FIZZYHASH".into())
        );
        assert_eq!(label(Some(&json!("<script>"))), None);
        assert_eq!(label(Some(&json!(""))), None);
        assert_eq!(number(Some(&json!("12.5"))), 12.5);
        assert_eq!(number(Some(&json!(" 7 "))), 7.0);
        for bad in [
            json!("abc"),
            json!("-3"),
            json!("inf"),
            json!("NaN"),
            json!(-1),
            json!(null),
            json!([1]),
        ] {
            assert_eq!(number(Some(&bad)), 0.0, "{bad}");
        }
        assert_eq!(key_of("BTC"), Some("btc".into()));
        assert_eq!(key_of("B/TC"), None);
        assert_eq!(key_of(""), None);
        assert_eq!(host_name("xtrapool.net"), Some("xtrapool.net"));
        assert_eq!(host_name("a b"), None);
        assert_eq!(
            site_path(Some(&json!("/lataris/miner/"))),
            Some("/lataris/miner/")
        );
        assert_eq!(site_path(Some(&json!("//evil.example/x?"))), None);
    }
}
