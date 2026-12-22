//! What the dashboard shows of the running pool: figures read from Miningcore's public
//! API and from its database, the balance of each pool wallet, the payout switch kept in
//! the database, the state of the Miningcore service and the end of its log.
//!
//! Everything here is a read, except `set_paused`, which flips the payout switch through
//! the function Miningcore's own schema provides for an operator.

use crate::coins::CoinDef;
use crate::nodes::{self, Family, NodeAccess};
use crate::ops::{self, Database, Settings};
use crate::rules::Model;
use serde_json::Value;
use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

// ------------------------------------------------------------------ Miningcore API

/// One pool as Miningcore's public API describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PoolLive {
    pub miners: u64,
    pub hashrate: f64,
    pub height: u64,
    pub peers: u64,
}

/// Reads the figures of every served pool out of the body of `/api/pools`.
pub fn pools_from_api(body: &Value) -> BTreeMap<String, PoolLive> {
    let mut out = BTreeMap::new();
    for pool in body
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = pool.get("id").and_then(Value::as_str) else {
            continue;
        };
        let stat = |group: &str, key: &str| pool.get(group).and_then(|g| g.get(key));
        out.insert(
            id.to_string(),
            PoolLive {
                miners: stat("poolStats", "connectedMiners")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                hashrate: stat("poolStats", "poolHashrate")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                height: stat("networkStats", "blockHeight")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                peers: stat("networkStats", "connectedPeers")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            },
        );
    }
    out
}

pub async fn pools(settings: &Settings) -> Result<BTreeMap<String, PoolLive>, String> {
    Ok(pools_from_api(&ops::api_get(settings, "/api/pools").await?))
}

/// A number the French way: a narrow space between thousands, a comma for decimals.
fn french(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let digits: Vec<char> = whole.chars().collect();
    let mut grouped = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) && *c != '-' && digits[i - 1] != '-' {
            grouped.push('\u{202f}');
        }
        grouped.push(*c);
    }
    let part = part.trim_end_matches('0');
    if part.is_empty() {
        grouped
    } else {
        format!("{grouped},{part}")
    }
}

/// A hashrate with its unit prefix (`52,1 kH/s`). `unit` is `H/s`, or `Sol/s` for the
/// Equihash family.
pub fn hashrate_text(value: f64, unit: &str) -> String {
    let steps = ["", "k", "M", "G", "T", "P", "E"];
    let mut scaled = value.max(0.0);
    let mut step = 0;
    while scaled >= 1000.0 && step + 1 < steps.len() {
        scaled /= 1000.0;
        step += 1;
    }
    let decimals = if scaled >= 100.0 || step == 0 { 0 } else { 1 };
    format!("{} {}{unit}", french(scaled, decimals), steps[step])
}

/// An amount of coins: up to 8 decimals, no trailing zero.
pub fn amount_text(value: f64) -> String {
    french(value, 8)
}

pub fn count_text(value: u64) -> String {
    french(value as f64, 0)
}

// ------------------------------------------------------------------ database

async fn connect(config: tokio_postgres::Config) -> Result<tokio_postgres::Client, String> {
    let (client, connection) = config
        .connect(tokio_postgres::NoTls)
        .await
        .map_err(|e| format!("connexion à la base : {e}"))?;
    tokio::spawn(connection);
    Ok(client)
}

async fn within<T>(
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(Duration::from_secs(8), work)
        .await
        .map_err(|_| "la base n'a pas répondu en 8 s".to_string())?
}

/// A block found by a pool.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundBlock {
    pub pool: String,
    pub height: i64,
    /// `pending`, `confirmed` or `orphaned`.
    pub status: String,
    /// From 0 to 1 while the block is pending.
    pub progress: f64,
    pub reward: f64,
    pub found: String,
}

/// What the database says the pools owe and found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ledger {
    /// Sum of the balances of each pool: what it owes its miners.
    pub due: BTreeMap<String, f64>,
    /// Blocks of each pool that wait for their confirmations.
    pub pending: BTreeMap<String, i64>,
    pub blocks: Vec<FoundBlock>,
}

pub async fn ledger(own: Option<&Database>, base: &Value) -> Result<Ledger, String> {
    let config = ops::pg_config(own, base)?;
    within(async {
        let client = connect(config).await?;
        let read = |e: tokio_postgres::Error| format!("lecture de la base : {e}");
        let mut ledger = Ledger::default();
        for row in client
            .query(
                "SELECT poolid, sum(amount)::float8 FROM balances WHERE amount > 0 GROUP BY poolid",
                &[],
            )
            .await
            .map_err(read)?
        {
            ledger.due.insert(row.get(0), row.get(1));
        }
        for row in client
            .query(
                "SELECT poolid, count(*) FROM blocks WHERE status = 'pending' GROUP BY poolid",
                &[],
            )
            .await
            .map_err(read)?
        {
            ledger.pending.insert(row.get(0), row.get(1));
        }
        for row in client
            .query(
                "SELECT poolid, blockheight, status, confirmationprogress::float8, \
                        coalesce(reward, 0)::float8, \
                        to_char(created AT TIME ZONE 'UTC', 'DD/MM HH24:MI') \
                 FROM blocks ORDER BY created DESC LIMIT 8",
                &[],
            )
            .await
            .map_err(read)?
        {
            ledger.blocks.push(FoundBlock {
                pool: row.get(0),
                height: row.get(1),
                status: row.get(2),
                progress: row.get(3),
                reward: row.get(4),
                found: row.get(5),
            });
        }
        Ok(ledger)
    })
    .await
}

// ------------------------------------------------------------------ payout switch

/// The payout switch Miningcore keeps in its database (`miningcore_payout_control`).
#[derive(Clone, Debug, PartialEq)]
pub struct PayoutControl {
    pub paused: bool,
    pub revision: i64,
    /// Reason recorded with the last change, and when (UTC).
    pub incident: String,
    pub changed: String,
    /// Batches of payments Miningcore started and did not close.
    pub outstanding: i64,
}

fn control_config(settings: &Settings, base: &Value) -> Result<tokio_postgres::Config, String> {
    ops::pg_config(
        settings
            .payout_database
            .as_ref()
            .or(settings.database.as_ref()),
        base,
    )
}

pub async fn payout_control(settings: &Settings, base: &Value) -> Result<PayoutControl, String> {
    let config = control_config(settings, base)?;
    within(async {
        let client = connect(config).await?;
        let row = client
            .query_one(
                "SELECT s.paused, s.revision, coalesce(e.incident, ''), \
                        coalesce(to_char(e.occurred AT TIME ZONE 'UTC', 'DD/MM/YYYY HH24:MI'), ''), \
                        (SELECT count(*) FROM miningcore_payout_control.batches WHERE completed IS NULL) \
                 FROM miningcore_payout_control.state s \
                 LEFT JOIN miningcore_payout_control.events e ON e.revision = s.revision \
                 WHERE s.id = 1",
                &[],
            )
            .await
            .map_err(|e| format!("lecture du contrôle des paiements : {e}"))?;
        Ok(PayoutControl {
            paused: row.get(0),
            revision: row.get(1),
            incident: row.get(2),
            changed: row.get(3),
            outstanding: row.get(4),
        })
    })
    .await
}

/// The reason kept with a change of the switch: 1 to 200 characters, as the database
/// function requires, and nothing but plain text.
pub fn valid_reason(reason: &str) -> bool {
    let trimmed = reason.trim();
    (1..=200).contains(&trimmed.chars().count()) && !trimmed.chars().any(char::is_control)
}

/// Suspends (`stop`) or resumes the payments of every pool. `revision` is the one the
/// administrator saw: the database refuses the change if it moved meanwhile. Needs the
/// account of the `payout_database` setting, the only one allowed to do it.
pub async fn set_paused(
    settings: &Settings,
    base: &Value,
    stop: bool,
    revision: i64,
    reason: &str,
) -> Result<i64, String> {
    let Some(account) = settings.payout_database.as_ref() else {
        return Err("aucun compte de base n'est réglé pour cela (payout_database) ; relancer la mise à jour : sudo installation/install.sh".into());
    };
    let config = ops::pg_config(Some(account), base)?;
    let reason = reason.trim().to_string();
    within(async {
        let client = connect(config).await?;
        let row = client
            .query_one(
                "SELECT miningcore_payout_control.set_paused($1, $2, $3)",
                &[&stop, &revision, &reason],
            )
            .await
            .map_err(|e| {
                let text = e
                    .as_db_error()
                    .map(|d| d.message().to_string())
                    .unwrap_or_else(|| e.to_string());
                if text.contains("revision changed") {
                    "l'état des paiements a changé entre-temps ; relire la page".to_string()
                } else if text.contains("outstanding wallet batches") {
                    "un lot de paiements n'est pas clos : la reprise demande la procédure du fork (docs/emergency-wallet-stop.md)".to_string()
                } else {
                    format!("refusé par la base : {text}")
                }
            })?;
        Ok(row.get::<_, i64>(0))
    })
    .await
}

// ------------------------------------------------------------------ wallets

/// What is needed to ask the wallet of one coin for its balance.
#[derive(Clone, Debug)]
pub struct WalletQuery {
    pub family: Family,
    pub node: NodeAccess,
    /// Kaspa family: the gRPC service name of the wallet service.
    pub wallet_service: String,
    /// Number of smallest units in one coin, for the families that count in them.
    pub unit: f64,
}

/// Number of smallest units in one coin, read in Miningcore's list (Monero family);
/// 10¹² when the list does not say.
pub fn smallest_unit(coins_json: &Value, coin: &str) -> f64 {
    coins_json
        .get(coin)
        .and_then(|c| c.get("smallestUnit"))
        .and_then(Value::as_f64)
        .filter(|u| *u >= 1.0)
        .unwrap_or(1e12)
}

pub fn wallet_query(
    settings: &Settings,
    base: &Value,
    model: &Model,
    defs: &BTreeMap<String, CoinDef>,
    coin: &str,
) -> Option<WalletQuery> {
    let node = nodes::read_node(base, model, coin)?;
    let family = crate::coins::family_of(defs, coin);
    let unit = match family {
        Family::Cryptonote => std::fs::read_to_string(&settings.coins_file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|list| smallest_unit(&list, coin))
            .unwrap_or(1e12),
        // Sompi and zatoshi: 10⁸ in one coin.
        Family::Kaspa | Family::Zecnero => 1e8,
        Family::Bitcoin => 1.0,
    };
    Some(WalletQuery {
        family,
        node,
        wallet_service: nodes::kaspa_services(base, model, coin).1,
        unit,
    })
}

/// What the pool wallet can spend now, in coins. A read: nothing is signed nor sent.
pub async fn wallet_balance(query: &WalletQuery) -> Result<f64, String> {
    let work = async {
        match query.family {
            Family::Bitcoin => {
                let (_, reply) = nodes::rpc(&query.node, "getbalance", "[]").await?;
                reply.get("result").and_then(Value::as_f64).ok_or_else(|| {
                    let (_, said) = nodes::rpc_error(&reply);
                    if said.is_empty() {
                        "le nœud ne donne pas le solde de son portefeuille".to_string()
                    } else {
                        format!("le nœud ne donne pas le solde de son portefeuille ({said})")
                    }
                })
            }
            Family::Cryptonote => {
                let wallet = query.node.wallet.as_ref().ok_or("pas de portefeuille")?;
                nodes::monero_unlocked_balance(wallet)
                    .await
                    .map(|atomic| atomic / query.unit)
            }
            Family::Kaspa => {
                let wallet = query.node.wallet.as_ref().ok_or("pas de portefeuille")?;
                crate::kaspa::wallet_available(&wallet.host, wallet.port, &query.wallet_service)
                    .await
                    .map(|sompi| sompi as f64 / query.unit)
            }
            Family::Zecnero => {
                let wallet = query.node.wallet.as_ref().ok_or("pas de portefeuille")?;
                crate::zecnero::wallet_spendable(wallet)
                    .await
                    .map(|zat| zat / query.unit)
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(4), work)
        .await
        .map_err(|_| "pas de réponse en 4 s".to_string())?
}

// ------------------------------------------------------------------ service

/// What systemd says of the Miningcore service.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServiceStatus {
    pub active: String,
    pub since: String,
    pub memory: Option<u64>,
}

/// The unit the restart command names, when that command is `systemctl restart UNIT`.
pub fn systemd_unit(restart_command: &[String]) -> Option<(&str, &str)> {
    let (program, args) = restart_command.split_first()?;
    if !program.ends_with("systemctl") {
        return None;
    }
    let at = args.iter().position(|a| a == "restart")?;
    args.get(at + 1)
        .map(|unit| (program.as_str(), unit.as_str()))
}

pub fn parse_service_status(text: &str) -> ServiceStatus {
    let mut status = ServiceStatus::default();
    let mut sub = String::new();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ActiveState", v)) => status.active = v.trim().to_string(),
            Some(("SubState", v)) => sub = v.trim().to_string(),
            Some(("ActiveEnterTimestamp", v)) => status.since = v.trim().to_string(),
            Some(("MemoryCurrent", v)) => status.memory = v.trim().parse().ok(),
            _ => {}
        }
    }
    if !sub.is_empty() && sub != status.active {
        status.active = format!("{} ({sub})", status.active);
    }
    status
}

/// Asks systemd for the state of the Miningcore unit. `None` when Miningcore is not
/// restarted through systemctl, or when systemctl does not answer.
pub async fn service_status(settings: &Settings) -> Option<ServiceStatus> {
    let (program, unit) = systemd_unit(&settings.restart_command)?;
    let mut command = tokio::process::Command::new(program);
    command
        .args([
            "show",
            unit,
            "--property=ActiveState,SubState,ActiveEnterTimestamp,MemoryCurrent",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .ok()?
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_service_status(&String::from_utf8_lossy(&output.stdout)))
}

/// Asks systemd for the state of any unit of this machine. Reading a unit's state needs
/// no privilege. `None` when systemctl does not answer or does not know the unit.
pub async fn unit_status(unit: &str) -> Option<ServiceStatus> {
    let mut command = tokio::process::Command::new("systemctl");
    command
        .args([
            "show",
            unit,
            "--property=LoadState,ActiveState,SubState,ActiveEnterTimestamp,MemoryCurrent",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    // systemd answers for a unit it has never heard of, with "LoadState=not-found".
    let known = !text
        .lines()
        .any(|line| line.trim() == "LoadState=not-found");
    (output.status.success() && known).then(|| parse_service_status(&text))
}

pub fn memory_text(bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1024.0 {
        format!("{} Go", french(mib / 1024.0, 1))
    } else {
        format!("{} Mo", french(mib, 0))
    }
}

// ------------------------------------------------------------------ log

/// How much of the end of the log file is read.
const LOG_TAIL_BYTES: u64 = 512 * 1024;
pub const LOG_LINES: usize = 200;
const LOG_LINE_CHARS: usize = 600;

#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// `I`, `W`, `E`… as Miningcore writes it; the level of the line above for a
    /// continuation line (a stack trace).
    pub level: char,
    pub text: String,
}

/// Where Miningcore writes its log: the `miningcore_log` setting, else the file its
/// reference configuration names.
pub fn log_path(settings: &Settings, base: &Value) -> Option<String> {
    if let Some(path) = &settings.miningcore_log {
        return Some(path.clone());
    }
    let logging = base.get("logging")?;
    let file = logging.get("logFile").and_then(Value::as_str)?;
    Some(
        match logging.get("logBaseDirectory").and_then(Value::as_str) {
            Some(dir) if !dir.is_empty() => format!("{}/{file}", dir.trim_end_matches('/')),
            _ => file.to_string(),
        },
    )
}

/// Every text kept under a key that names a password or a token, anywhere in a
/// configuration: what must never be shown, even if Miningcore wrote it in its log.
pub fn secrets(config: &Value) -> Vec<String> {
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    let key = key.to_lowercase();
                    let secret =
                        key.contains("password") || key.contains("token") || key.contains("secret");
                    match inner {
                        Value::String(text) if secret && text.len() >= 4 => out.push(text.clone()),
                        _ => walk(inner, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(config, &mut out);
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out.dedup();
    out
}

/// Level of a line Miningcore wrote: `[date time] [L] …`.
fn level_of(line: &str) -> Option<char> {
    let rest = line.strip_prefix('[')?;
    let (_, rest) = rest.split_once("] [")?;
    let mut chars = rest.chars();
    let level = chars.next()?;
    (chars.next() == Some(']') && level.is_ascii_uppercase()).then_some(level)
}

/// Miningcore writes one line per request its API receives. This service asks that API
/// each time a page is read, and so does the website: those lines would bury the rest.
fn is_api_request(line: &str) -> bool {
    line.contains("] [Diagnostics] Request ")
}

/// The last entries of a log, newest first; the lines of one entry (a message and what
/// follows it, a stack trace for instance) stay in their order. `pools`: keep only the
/// entries that name one of these pools (empty: all). `min_level`: `W` keeps warnings and
/// errors, `E` errors only. `max`: number of lines, at most.
pub fn filter_log(
    text: &str,
    pools: &[String],
    min_level: Option<char>,
    secrets: &[String],
    max: usize,
) -> Vec<LogLine> {
    let rank = |level: char| match level {
        'E' | 'F' => 2,
        'W' => 1,
        _ => 0,
    };
    let floor = min_level.map(rank).unwrap_or(0);
    let mut entries: Vec<Vec<LogLine>> = Vec::new();
    let mut level = 'I';
    let mut entry_kept = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let first = match level_of(line) {
            Some(found) => {
                level = found;
                true
            }
            None => false,
        };
        if first {
            entry_kept = rank(level) >= floor
                && !is_api_request(line)
                && (pools.is_empty() || pools.iter().any(|p| line.contains(&format!("[{p}]"))));
        }
        if !entry_kept {
            continue;
        }
        let mut shown: String = line.chars().take(LOG_LINE_CHARS).collect();
        for secret in secrets {
            if shown.contains(secret.as_str()) {
                shown = shown.replace(secret.as_str(), "•••");
            }
        }
        let shown = LogLine { level, text: shown };
        match entries.last_mut() {
            Some(entry) if !first => entry.push(shown),
            _ => entries.push(vec![shown]),
        }
    }
    let mut out = Vec::new();
    for entry in entries.into_iter().rev() {
        if out.len() + entry.len() > max && !out.is_empty() {
            break;
        }
        out.extend(entry.into_iter().take(max));
    }
    out
}

/// The end of Miningcore's log file. The first line read may be cut: it is dropped.
pub fn read_log_tail(path: &str) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| format!("{path} : {e}"))?;
    let size = file.metadata().map_err(|e| format!("{path} : {e}"))?.len();
    let start = size.saturating_sub(LOG_TAIL_BYTES);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| format!("{path} : {e}"))?;
    let mut raw = Vec::new();
    file.take(LOG_TAIL_BYTES)
        .read_to_end(&mut raw)
        .map_err(|e| format!("{path} : {e}"))?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    Ok(if start > 0 {
        text.split_once('\n')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_default()
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn figures_are_read_from_the_api_body() {
        let body = json!({"pools": [
            {"id": "zmr-pplns",
             "poolStats": {"connectedMiners": 4, "poolHashrate": 52100.4},
             "networkStats": {"blockHeight": 5204, "connectedPeers": 8}},
            {"id": "btc-solo"}
        ]});
        let pools = pools_from_api(&body);
        assert_eq!(
            pools["zmr-pplns"],
            PoolLive {
                miners: 4,
                hashrate: 52100.4,
                height: 5204,
                peers: 8
            }
        );
        assert_eq!(pools["btc-solo"], PoolLive::default());
        assert!(pools_from_api(&json!({})).is_empty());
    }

    #[test]
    fn numbers_are_written_the_french_way() {
        assert_eq!(hashrate_text(0.0, "H/s"), "0 H/s");
        assert_eq!(hashrate_text(999.0, "H/s"), "999 H/s");
        assert_eq!(hashrate_text(52_100.0, "H/s"), "52,1 kH/s");
        assert_eq!(hashrate_text(410e12, "H/s"), "410 TH/s");
        assert_eq!(hashrate_text(1500.0, "Sol/s"), "1,5 kSol/s");
        assert_eq!(amount_text(0.2114), "0,2114");
        assert_eq!(amount_text(5.59904098), "5,59904098");
        assert_eq!(amount_text(0.0), "0");
        assert_eq!(amount_text(12345.5), "12\u{202f}345,5");
        assert_eq!(count_text(3_562_018), "3\u{202f}562\u{202f}018");
        assert_eq!(memory_text(559 * 1024 * 1024), "559 Mo");
        assert_eq!(memory_text(1126 * 1024 * 1024), "1,1 Go");
    }

    #[test]
    fn the_reason_of_a_payout_change_is_plain_text_of_1_to_200_characters() {
        assert!(valid_reason("reprise des paiements"));
        assert!(!valid_reason("   "));
        assert!(!valid_reason("a\nb"));
        assert!(valid_reason(&"é".repeat(200)));
        assert!(!valid_reason(&"é".repeat(201)));
    }

    #[test]
    fn the_unit_is_the_one_systemctl_restarts() {
        let command = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(
            systemd_unit(&command(&[
                "/usr/bin/systemctl",
                "restart",
                "miningcore.service"
            ])),
            Some(("/usr/bin/systemctl", "miningcore.service"))
        );
        assert_eq!(systemd_unit(&command(&["/home/lab/restart.sh"])), None);
        assert_eq!(systemd_unit(&command(&["systemctl", "restart"])), None);
    }

    #[test]
    fn systemd_properties_are_read() {
        let status = parse_service_status(
            "ActiveState=active\nSubState=running\nActiveEnterTimestamp=Wed 2026-12-16 21:40:02 UTC\nMemoryCurrent=586153984\n",
        );
        assert_eq!(status.active, "active (running)");
        assert_eq!(status.since, "Wed 2026-12-16 21:40:02 UTC");
        assert_eq!(status.memory, Some(586153984));
        assert_eq!(
            parse_service_status("MemoryCurrent=[not set]\n").memory,
            None
        );
    }

    #[test]
    fn the_log_file_is_the_one_of_the_reference_configuration() {
        let settings: Settings = serde_json::from_value(json!({
            "password_hash": "$argon2id$x", "miningcore_base_config": "b", "miningcore_config": "c",
            "restart_command": ["r"], "state_file": "s", "site_file": "p"
        }))
        .unwrap();
        let base = json!({"logging": {"logFile": "miningcore.log", "logBaseDirectory": "/var/log/miningcore/"}});
        assert_eq!(
            log_path(&settings, &base).as_deref(),
            Some("/var/log/miningcore/miningcore.log")
        );
        assert_eq!(log_path(&settings, &json!({})), None);
        let mut own = settings.clone();
        own.miningcore_log = Some("/tmp/x.log".into());
        assert_eq!(log_path(&own, &base).as_deref(), Some("/tmp/x.log"));
    }

    const LOG: &str = "[2026-12-16 20:37:39.2986] [I] [StatsRecorder] Performing Stats GC \n\
[2026-12-16 20:37:40.0001] [W] [zmr-pplns] Daemon is slow\n\
[2026-12-16 20:37:41.0001] [E] [PayoutManager] [zmr-solo] Payment failed token=abcd1234\n\
   at Miningcore.Something()\n\
[2026-12-16 20:37:49.8090] [I] [zmr-solo] Pool Offline \n";

    #[test]
    fn the_log_is_shown_newest_first_and_filtered() {
        let all = filter_log(LOG, &[], None, &[], 200);
        assert_eq!(all.len(), 5);
        assert!(all[0].text.contains("Pool Offline"));
        assert!(
            all[1].text.contains("Payment failed"),
            "an entry keeps its lines in order"
        );
        assert_eq!(all[2].level, 'E', "a continuation keeps the level above");
        assert!(all[2].text.contains("at Miningcore"));

        let warnings = filter_log(LOG, &[], Some('W'), &[], 200);
        assert_eq!(warnings.len(), 3);
        let errors = filter_log(LOG, &[], Some('E'), &[], 200);
        assert_eq!(errors.len(), 2);

        let solo = filter_log(LOG, &["zmr-solo".to_string()], None, &[], 200);
        assert_eq!(
            solo.len(),
            3,
            "the error, its continuation and the last line"
        );
        assert!(filter_log(LOG, &["btc-solo".to_string()], None, &[], 200).is_empty());

        assert_eq!(filter_log(LOG, &[], None, &[], 1).len(), 1);
        assert_eq!(
            filter_log(LOG, &[], None, &[], 2).len(),
            1,
            "an entry is shown whole or not at all"
        );
        assert_eq!(filter_log(LOG, &[], None, &[], 3).len(), 3);

        let noisy = format!(
            "{LOG}[2026-12-16 20:38:00.0000] [I] [Diagnostics] Request starting HTTP/1.1 GET http://127.0.0.1:4000/api/pools - - -\n"
        );
        assert_eq!(
            filter_log(&noisy, &[], None, &[], 200).len(),
            5,
            "the requests received by the API are left out"
        );
    }

    #[test]
    fn a_secret_of_the_configuration_is_never_shown() {
        let config = json!({"pools": [{"daemons": [
            {"host": "n", "password": "abcd1234"},
            {"category": "wallet", "password": "x"}
        ], "paymentProcessing": {"walletPassword": "motdepasse"}}],
            "persistence": {"postgres": {"password": "dbsecret"}}});
        let found = secrets(&config);
        assert!(found.contains(&"abcd1234".to_string()));
        assert!(found.contains(&"motdepasse".to_string()));
        assert!(found.contains(&"dbsecret".to_string()));
        assert!(
            !found.contains(&"x".to_string()),
            "too short to be told from ordinary text"
        );
        let shown = filter_log(LOG, &[], Some('E'), &found, 200);
        assert!(shown.iter().all(|l| !l.text.contains("abcd1234")));
        assert!(shown.iter().any(|l| l.text.contains("token=•••")));
    }

    #[test]
    fn the_smallest_unit_comes_from_the_list_of_miningcore() {
        let list =
            json!({"monero": {"smallestUnit": 1000000000000u64}, "other": {"smallestUnit": 100}});
        assert_eq!(smallest_unit(&list, "monero"), 1e12);
        assert_eq!(smallest_unit(&list, "other"), 100.0);
        assert_eq!(smallest_unit(&list, "absent"), 1e12);
    }

    /// Lab only (`cargo test -- --ignored live_wallets --nocapture`): the balance of the
    /// wallets of the lab, to compare with what their own programs say.
    #[tokio::test]
    #[ignore]
    async fn live_wallets() {
        let wallet = |port: u16| crate::nodes::WalletAccess {
            host: "127.0.0.1".into(),
            port,
            password: None,
        };
        let bitcoin = WalletQuery {
            family: Family::Bitcoin,
            node: NodeAccess {
                host: "127.0.0.1".into(),
                port: 18443,
                user: "poolrpc".into(),
                password: "test-only-regtest-rpc".into(),
                ..NodeAccess::default()
            },
            wallet_service: String::new(),
            unit: 1.0,
        };
        println!("bitcoin: {:?}", wallet_balance(&bitcoin).await);
        let monero = WalletQuery {
            family: Family::Cryptonote,
            node: NodeAccess {
                wallet: Some(wallet(28082)),
                ..NodeAccess::default()
            },
            wallet_service: String::new(),
            unit: 1e12,
        };
        println!("monero: {:?}", wallet_balance(&monero).await);
        let kaspa = WalletQuery {
            family: Family::Kaspa,
            node: NodeAccess {
                wallet: Some(wallet(8082)),
                ..NodeAccess::default()
            },
            wallet_service: "kaspawalletd.kaspawalletd".into(),
            unit: 1e8,
        };
        println!("kaspa: {:?}", wallet_balance(&kaspa).await);
        let mut closed = kaspa.clone();
        closed.node.wallet = Some(wallet(8099));
        println!("kaspa, closed port: {:?}", wallet_balance(&closed).await);
    }
}
