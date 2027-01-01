//! The pools that run beside Miningcore (Lataris with `ltr-pool`, FIZZY with its project's
//! pool): which ones the installer declared, where each is read on this machine, and what
//! its own program says of it.
//!
//! Everything here is a read. This service cannot change those pools: their fee, their
//! payments, their node and their wallet are set where they run. What the operator can
//! change from the page (shown or not, what the website announces) is kept in this
//! service's state and written to `site.json` (see `ops::ExternalChoice`).

use crate::live;
use crate::ops::{self, Settings};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Lataris: `ltr-pool`, on this machine.
    Ltr,
    /// FIZZY: the project's pool, on another machine, read through a relay.
    Fizzy,
    /// Canary: XtraPool's own pool program for it, on another machine; its miners' ports
    /// are served here by xtrapool-relay.
    Canary,
    /// Shear: the Shear project's own pool server, on another machine; its miners' port is
    /// served here by xtrapool-relay. That pool holds no coins and pays nobody.
    Shear,
    /// Nostra: XtraPool's own pool program for it, on another machine, which publishes the
    /// same document as Canary's; its miners' ports are served here by xtrapool-relay.
    Nostra,
    /// Covenant Standard (CVN): XtraPool's own pool program for it (xtrapool-covenant), on
    /// another machine, which publishes the same document as Canary's; its miners' ports
    /// are served here by xtrapool-relay. The coin has no main network yet.
    Covenant,
    /// Internet Money (IMN): the project's own pool program (imoney-stratum), on another
    /// machine; xtrapool-imoney-front beside it publishes the same document as Canary's.
    /// Its miners' ports are served here by xtrapool-relay. The solo port publishes no figure.
    Imoney,
}

/// One pool as the installer declared it in `external.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Pool {
    pub id: String,
    pub kind: Kind,
    pub label: String,
    pub symbol: String,
    pub algorithm: String,
    /// The port miners connect to on this machine.
    pub port: u16,
    /// A second miners' port, where the pool has one per mode (Canary: solo).
    pub second_port: Option<u16>,
    /// Paths of the website: the pool's own figures, and the optional second document.
    pub stats: String,
    pub service: Option<String>,
    pub payout_every: Option<String>,
    pub min_payout: Option<f64>,
    pub maturity_blocks: Option<u64>,
    pub max_per_ip: Option<u64>,
    pub version: Option<String>,
}

fn site_path(value: Option<&Value>) -> Option<String> {
    let path = value?.as_str()?;
    let fine = path.starts_with('/')
        && path.len() <= 61
        && path[1..]
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '/' || c == '-')
        && path.len() > 1;
    fine.then(|| path.to_string())
}

/// The announced rhythm of the payments: what the website accepts to show.
pub fn valid_payout_every(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == ' ')
}

/// The pools of an `external.json` document. An entry the website would not show (unknown
/// kind, odd id, no port) is left out here too; eight pools at most, as on the site.
pub fn pools_from(doc: &Value) -> Vec<Pool> {
    let mut out: Vec<Pool> = Vec::new();
    for entry in doc
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
        let kind = match text("kind") {
            "ltr-pool" => Kind::Ltr,
            "fizzy-pool" => Kind::Fizzy,
            "canary-pool" => Kind::Canary,
            "shear-pool" => Kind::Shear,
            "nostra-pool" => Kind::Nostra,
            "covenant-pool" => Kind::Covenant,
            "imoney-pool" => Kind::Imoney,
            _ => continue,
        };
        let id = text("id");
        let id_fine = !id.is_empty()
            && id.len() <= 32
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        let label = text("label");
        let symbol = text("symbol");
        let symbol_fine = !symbol.is_empty()
            && symbol.len() <= 8
            && symbol
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        let port = entry
            .get("port")
            .and_then(Value::as_u64)
            .filter(|p| (1..65536).contains(p));
        let (Some(stats), Some(port)) = (site_path(entry.get("stats")), port) else {
            continue;
        };
        if !id_fine || label.is_empty() || label.len() > 40 || !symbol_fine {
            continue;
        }
        if out.iter().any(|p| p.id == id) {
            continue;
        }
        out.push(Pool {
            id: id.to_string(),
            kind,
            label: label.to_string(),
            symbol: symbol.to_string(),
            algorithm: text("algorithm").to_string(),
            port: port as u16,
            // Canary, Nostra: "port" is the PPLNS one where that mode is offered, else the solo one.
            second_port: entry
                .get("soloPort")
                .and_then(Value::as_u64)
                .filter(|p| (1..65536).contains(p) && *p != port)
                .map(|p| p as u16),
            stats,
            service: site_path(entry.get("pool")),
            payout_every: entry
                .get("payoutEvery")
                .and_then(Value::as_str)
                .filter(|t| valid_payout_every(t))
                .map(str::to_string),
            min_payout: entry
                .get("minPayout")
                .and_then(Value::as_f64)
                .filter(|v| *v > 0.0),
            maturity_blocks: entry
                .get("maturityBlocks")
                .and_then(Value::as_u64)
                .filter(|v| *v > 0),
            max_per_ip: entry.get("maxPerIp").and_then(Value::as_u64),
            version: entry
                .get("minerVersion")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
        if out.len() == 8 {
            break;
        }
    }
    out
}

fn read_json(path: &str) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// The pools the installer declared. A missing or unreadable file: none.
pub fn declared(settings: &Settings) -> Vec<Pool> {
    read_json(&settings.external_file)
        .map(|doc| pools_from(&doc))
        .unwrap_or_default()
}

/// Where a path of the website is read on this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// `IP:PORT`.
    pub authority: String,
    pub path: String,
    /// The name sent as `Host`: `ltr-pool` only answers to "localhost".
    pub host: String,
}

/// `http://IP:PORT/path` in two parts. Anything else is refused: these addresses are
/// local ones written by the installer, never a name to resolve nor an encrypted one.
pub fn split_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let (host, port) = authority.rsplit_once(':')?;
    let host_fine = host.parse::<std::net::Ipv4Addr>().is_ok();
    let path_fine = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/-_.".contains(c));
    (host_fine && port.parse::<u16>().is_ok_and(|p| p > 0) && path_fine)
        .then(|| (authority.to_string(), path.to_string()))
}

/// The `sources` of the public API's settings file: site path → local address.
pub fn sources_from(doc: &Value) -> BTreeMap<String, Source> {
    let mut out = BTreeMap::new();
    for (path, entry) in doc
        .get("sources")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let Some((authority, local)) = entry.get("url").and_then(Value::as_str).and_then(split_url)
        else {
            continue;
        };
        let host = entry
            .get("host")
            .and_then(Value::as_str)
            .filter(|h| {
                !h.is_empty()
                    && h.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            })
            .map(str::to_string)
            .unwrap_or_else(|| authority.clone());
        out.insert(
            path.clone(),
            Source {
                authority,
                path: local,
                host,
            },
        );
    }
    out
}

pub fn sources(settings: &Settings) -> BTreeMap<String, Source> {
    read_json(&settings.api_settings)
        .map(|doc| sources_from(&doc))
        .unwrap_or_default()
}

/// One `GET` in plain HTTP to a local address, answered within three seconds.
pub async fn get(source: &Source) -> Result<Value, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(source.authority.as_str())
            .await
            .map_err(|e| format!("injoignable : {e}"))?;
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
            source.path, source.host
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("envoi : {e}"))?;
        let mut raw = Vec::new();
        stream
            .take(4 * 1024 * 1024)
            .read_to_end(&mut raw)
            .await
            .map_err(|e| format!("lecture : {e}"))?;
        Ok::<Vec<u8>, String>(raw)
    };
    let raw = tokio::time::timeout(Duration::from_secs(3), exchange)
        .await
        .map_err(|_| "pas de réponse en 3 s".to_string())??;
    let (status, body) = ops::parse_http_response(&raw)?;
    if status != 200 {
        return Err(format!("réponse {status}"));
    }
    serde_json::from_slice(&body).map_err(|e| format!("réponse illisible : {e}"))
}

/// What a pool's programs answered just now.
#[derive(Clone, Debug)]
pub struct Reading {
    /// The pool's own figures.
    pub stats: Result<Value, String>,
    /// The second document, where the installer declared one: `xtrapool-ltr` for Lataris,
    /// the node for FIZZY.
    pub service: Option<Result<Value, String>>,
    /// Where each was asked, for the page of the node accesses.
    pub stats_from: Option<String>,
    pub service_from: Option<String>,
}

pub async fn read(pool: &Pool, sources: &BTreeMap<String, Source>) -> Reading {
    let stats_source = sources.get(&pool.stats);
    let service_source = pool.service.as_ref().and_then(|path| sources.get(path));
    let ask = |source: Option<&Source>| {
        let source = source.cloned();
        async move {
            match source {
                Some(s) => get(&s).await,
                None => Err("adresse locale inconnue (fichier de l'API publique absent ?)".into()),
            }
        }
    };
    let (stats, service) = tokio::join!(ask(stats_source), ask(service_source));
    Reading {
        stats,
        service: pool.service.as_ref().map(|_| service),
        stats_from: stats_source.map(|s| s.authority.clone()),
        service_from: service_source.map(|s| s.authority.clone()),
    }
}

/// A figure of those documents: `ltr-pool` writes its large numbers as text.
pub fn number(value: Option<&Value>) -> f64 {
    let n = match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    if n.is_finite() && n >= 0.0 {
        n
    } else {
        0.0
    }
}

fn whole(value: Option<&Value>) -> u64 {
    number(value) as u64
}

fn at<'a>(doc: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(doc, |v, key| v.get(key))
}

/// `21/12/2026 10:11 UTC` from seconds since 1970.
pub fn utc_text(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{day:02}/{month:02}/{year} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

/// The reverse of `utc_text`: `24/12/2026 09:00` (UTC) as Unix seconds. None for anything
/// else, a date that does not exist included (31/02, 25:00).
pub fn parse_utc(text: &str) -> Option<u64> {
    let (date, time) = text.trim().split_once(' ')?;
    let numbers = |part: &str, by: char, widths: &[usize]| -> Option<Vec<i64>> {
        let fields: Vec<&str> = part.split(by).collect();
        if fields.len() != widths.len() {
            return None;
        }
        fields
            .iter()
            .zip(widths)
            .map(|(f, w)| {
                (f.len() == *w && f.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| f.parse::<i64>().ok())
                    .flatten()
            })
            .collect()
    };
    let d = numbers(date, '/', &[2, 2, 4])?;
    let t = numbers(time.trim(), ':', &[2, 2])?;
    let (day, month, year, hour, minute) = (d[0], d[1], d[2], t[0], t[1]);
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || hour > 23 || minute > 59 {
        return None;
    }
    // Day count from a civil date (Howard Hinnant's algorithm).
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = u64::try_from(days * 86_400 + hour * 3600 + minute * 60).ok()?;
    // A day the month does not have comes back as another date: refused.
    (utc_text(seconds) == format!("{day:02}/{month:02}/{year} {hour:02}:{minute:02} UTC"))
        .then_some(seconds)
}

/// `3 j 14 h`, `5 h 12 min`, `12 min`.
pub fn duration_text(seconds: u64) -> String {
    let (days, hours, minutes) = (
        seconds / 86_400,
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
    );
    if days > 0 {
        format!("{days} j {hours} h")
    } else if hours > 0 {
        format!("{hours} h {minutes} min")
    } else {
        format!("{minutes} min")
    }
}

/// The line of a pool in the dashboard's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub answers: bool,
    pub height: u64,
    pub miners: u64,
    /// `2,96 kH/s`, or one part per algorithm that is mined.
    pub power: String,
    /// What is owed to the miners, where the pool says it.
    pub due: Option<String>,
}

pub fn summary(pool: &Pool, reading: &Reading) -> Summary {
    let Ok(stats) = &reading.stats else {
        return Summary::default();
    };
    match pool.kind {
        Kind::Ltr => Summary {
            answers: true,
            height: whole(at(stats, &["job", "height"])),
            miners: whole(at(stats, &["workers", "connected"])),
            power: live::hashrate_text(
                number(at(stats, &["hashrate", "hashes_per_second"])),
                "H/s",
            ),
            // ltr-pool does not hold the wallet: what is owed is in the payer's journal.
            due: None,
        },
        Kind::Fizzy => {
            let parts: Vec<String> = [("rx", "RandomX"), ("fizzy", "FIZZYHASH")]
                .iter()
                .filter_map(|(key, name)| {
                    let rate = number(at(stats, &["hashrate", key]));
                    (rate > 0.0).then(|| format!("{} {name}", live::hashrate_text(rate, "H/s")))
                })
                .collect();
            Summary {
                answers: true,
                height: whole(stats.get("height")),
                miners: whole(stats.get("miners")),
                power: if parts.is_empty() {
                    live::hashrate_text(0.0, "H/s")
                } else {
                    parts.join(" · ")
                },
                due: Some(format!(
                    "{} {} · {} en attente",
                    live::amount_text(number(stats.get("owed"))),
                    pool.symbol,
                    live::amount_text(number(stats.get("pending")))
                )),
            }
        }
        Kind::Shear => {
            // The front answers for itself even when its pool does not. A pool that reads its
            // chain again after a start gives no work for hours: said so, with how far it is.
            if stats.get("state").and_then(Value::as_str) == Some("syncing") {
                return Summary {
                    answers: true,
                    height: stats
                        .get("sync_height")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    miners: 0,
                    power: "synchronisation en cours".to_string(),
                    due: None,
                };
            }
            if stats.get("up") != Some(&Value::Bool(true)) {
                return Summary::default();
            }
            Summary {
                answers: true,
                height: whole(at(stats, &["shear", "height"])),
                miners: whole(at(stats, &["shear", "miners"])),
                power: live::hashrate_text(number(at(stats, &["shear", "hashrate"])), "H/s"),
                // This pool holds no coins: miners claim from the chain with their own wallets.
                due: None,
            }
        }
        Kind::Canary | Kind::Nostra | Kind::Covenant | Kind::Imoney => {
            let both = |field: &str| -> f64 {
                ["pplns", "solo"]
                    .iter()
                    .map(|mode| number(at(stats, &["modes", mode, field])))
                    .sum()
            };
            // Amounts come as decimal text, in the coin.
            let amount = |key: &str| {
                stats
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(|t| t.parse::<f64>().ok())
                    .unwrap_or(0.0)
            };
            Summary {
                answers: true,
                height: whole(stats.get("network_height")),
                miners: both("miners") as u64,
                // Canary: not hashes, but attempts that found a short vector, as its miner
                // counts them.
                power: if pool.kind != Kind::Canary {
                    live::hashrate_text(both("hashrate"), "H/s")
                } else {
                    tickets_text(both("hashrate"))
                },
                due: Some(format!(
                    "{} {} · {} en attente",
                    live::amount_text(amount("owed")),
                    pool.symbol,
                    live::amount_text(amount("pending"))
                )),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Ok,
    Warn,
    Bad,
}

/// One line of a pool's page: what, its value, and a remark in small print.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub remark: String,
    pub tone: Tone,
}

fn row(label: &str, value: String) -> Row {
    Row {
        label: label.to_string(),
        value,
        remark: String::new(),
        tone: Tone::Plain,
    }
}

fn remarked(label: &str, value: String, remark: String) -> Row {
    Row {
        remark,
        ..row(label, value)
    }
}

fn yes_no(label: &str, yes: bool, yes_text: &str, no_text: &str) -> Row {
    Row {
        tone: if yes { Tone::Ok } else { Tone::Warn },
        ..row(label, if yes { yes_text } else { no_text }.to_string())
    }
}

/// A rate of the Canary pool: tickets per second (attempts that found a short vector), the
/// measure of that coin's miner. `1,2 k tickets/s`.
fn tickets_text(value: f64) -> String {
    format!("{} tickets/s", live::hashrate_text(value, "").trim_end())
}

fn percent(value: f64) -> String {
    format!("{} %", live::amount_text(value))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
    /// Said under the table.
    pub note: String,
}

/// What the page of a pool shows, from what its programs answered.
pub fn sections(pool: &Pool, reading: &Reading) -> Vec<Section> {
    let empty = Value::Null;
    let stats = reading.stats.as_ref().unwrap_or(&empty);
    let service = reading
        .service
        .as_ref()
        .and_then(|s| s.as_ref().ok())
        .unwrap_or(&empty);
    let count = |v: Option<&Value>| live::count_text(whole(v));
    match pool.kind {
        Kind::Ltr => {
            let mut first = vec![
                row("Port des mineurs", pool.port.to_string()),
                row(
                    "Frais de la pool",
                    percent(number(stats.get("fee_bps")) / 100.0),
                ),
                remarked(
                    "Puissance",
                    live::hashrate_text(
                        number(at(stats, &["hashrate", "hashes_per_second"])),
                        "H/s",
                    ),
                    match whole(at(stats, &["hashrate", "minutes"])) {
                        0 => String::new(),
                        minutes => format!("estimée sur {minutes} minutes"),
                    },
                ),
                remarked(
                    "Connexions",
                    count(at(stats, &["workers", "connected"])),
                    pool.max_per_ip
                        .map(|n| format!("{n} au plus par adresse IP"))
                        .unwrap_or_default(),
                ),
                row(
                    "Blocs trouvés / acceptés / refusés",
                    format!(
                        "{} / {} / {}",
                        count(at(stats, &["blocks", "found"])),
                        count(at(stats, &["blocks", "accepted"])),
                        count(at(stats, &["blocks", "rejected"]))
                    ),
                ),
                row(
                    "Parts acceptées / refusées",
                    format!(
                        "{} / {}",
                        count(at(stats, &["shares", "accepted"])),
                        count(at(stats, &["shares", "rejected"]))
                    ),
                ),
                row(
                    "En marche depuis",
                    duration_text(whole(stats.get("uptime_secs"))),
                ),
            ];
            if let Some(version) = &pool.version {
                first.insert(1, row("Programme", format!("ltr-pool {version}")));
            }
            let mut network = vec![row("Hauteur", count(at(stats, &["job", "height"])))];
            let mut payments = Vec::new();
            match &reading.service {
                Some(Ok(_)) => {
                    let measured = number(at(service, &["network", "hashesPerSecond"]));
                    if measured > 0.0 {
                        network.push(remarked(
                            "Puissance du réseau",
                            live::hashrate_text(measured, "H/s"),
                            format!(
                                "mesurée sur {} blocs",
                                count(at(service, &["network", "blocks"]))
                            ),
                        ));
                    }
                    network.push(row(
                        "Blocs de la pool sur 24 h",
                        count(service.get("blocks24h")),
                    ));
                    let last = whole(at(service, &["lastBlock", "time"]));
                    if last > 0 {
                        network.push(remarked(
                            "Dernier bloc de la pool",
                            count(at(service, &["lastBlock", "height"])),
                            utc_text(last),
                        ));
                    }
                    payments.push(yes_no(
                        "Le nœud répond",
                        service
                            .get("nodeAnswers")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        "oui",
                        "non",
                    ));
                    let mut ledger = yes_no(
                        "Journal des paiements",
                        service
                            .get("ledgerRead")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        "lu",
                        "non lu",
                    );
                    let as_of = whole(service.get("paymentsAsOf"));
                    if as_of > 0 {
                        ledger.remark = format!("relevé du {}", utc_text(as_of));
                    }
                    payments.push(ledger);
                    let maturity = whole(service.get("maturity"));
                    if maturity > 0 {
                        payments.push(row(
                            "Maturité d'un bloc",
                            format!("{} blocs", live::count_text(maturity)),
                        ));
                    }
                }
                Some(Err(e)) => payments.push(Row {
                    tone: Tone::Bad,
                    ..remarked("Service xtrapool-ltr", "ne répond pas".into(), e.clone())
                }),
                None => payments.push(remarked(
                    "Service xtrapool-ltr",
                    "non installé".into(),
                    "sans lui : pas de chiffres par mineur ni de puissance mesurée".into(),
                )),
            }
            vec![
                Section { title: "Pool".into(), rows: first, note: String::new() },
                Section { title: "Réseau".into(), rows: network, note: String::new() },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Lecture seule. Ce qui est dû et ce qui a été envoyé se lisent dans le conteneur du portefeuille.".into(),
                },
            ]
        }
        Kind::Fizzy => {
            let text =
                |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
            let first = vec![
                row("Port des mineurs", pool.port.to_string()),
                row(
                    "Programme",
                    format!("pool FIZZY {}", text(stats.get("version"))),
                ),
                row("Frais de la pool", percent(number(stats.get("fee")))),
                row(
                    "Puissance RandomX",
                    live::hashrate_text(number(at(stats, &["hashrate", "rx"])), "H/s"),
                ),
                row(
                    "Puissance FIZZYHASH",
                    live::hashrate_text(number(at(stats, &["hashrate", "fizzy"])), "H/s"),
                ),
                row(
                    "Mineurs / machines",
                    format!(
                        "{} / {}",
                        count(stats.get("miners")),
                        count(stats.get("workers"))
                    ),
                ),
                row(
                    "Parts acceptées / périmées / invalides",
                    format!(
                        "{} / {} / {}",
                        count(at(stats, &["stats", "shares"])),
                        count(at(stats, &["stats", "stale"])),
                        count(at(stats, &["stats", "invalid"]))
                    ),
                ),
                row(
                    "Blocs trouvés / orphelins",
                    format!(
                        "{} / {}",
                        count(at(stats, &["stats", "blocks"])),
                        count(at(stats, &["stats", "orphaned"]))
                    ),
                ),
            ];
            let mut network = vec![row("Hauteur", count(stats.get("height")))];
            // The node knows the difficulty of both algorithms; the pool, of those it mines.
            let diffs = at(service, &["diffs"]).or_else(|| stats.get("diffs"));
            for (key, name) in [("rx", "RandomX"), ("fizzy", "FIZZYHASH")] {
                let value = whole(diffs.and_then(|d| d.get(key)));
                if value > 0 {
                    network.push(row(&format!("Difficulté {name}"), live::count_text(value)));
                }
            }
            match &reading.service {
                Some(Ok(_)) => {
                    let peers = service
                        .get("peers")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    network.push(Row {
                        tone: if peers == 0 { Tone::Warn } else { Tone::Plain },
                        ..row("Pairs du nœud", peers.to_string())
                    });
                    network.push(row(
                        "Transactions en attente",
                        count(service.get("mempool")),
                    ));
                    network.push(row("Version du nœud", text(service.get("version"))));
                }
                Some(Err(e)) => network.push(Row {
                    tone: Tone::Bad,
                    ..remarked("Nœud", "ne répond pas".into(), e.clone())
                }),
                None => {}
            }
            let on = stats
                .get("payouts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut switch = yes_no("Paiements", on, "activés", "suspendus");
            switch.remark = text(stats.get("payout_note"));
            let amount = |key: &str| {
                format!(
                    "{} {}",
                    live::amount_text(number(stats.get(key))),
                    pool.symbol
                )
            };
            let payments = vec![
                switch,
                row("Paiement minimum", amount("payout_min")),
                row(
                    "Confirmations avant crédit",
                    count(stats.get("confirmations")),
                ),
                row("Dû aux mineurs", amount("owed")),
                row("En attente de confirmations", amount("pending")),
                row("Déjà payé", amount("paid")),
                remarked(
                    "Frais de transaction du réseau",
                    percent(number(stats.get("tx_fee"))),
                    "retenus sur chaque paiement".into(),
                ),
            ];
            vec![
                Section {
                    title: "Pool".into(),
                    rows: first,
                    note: String::new(),
                },
                Section {
                    title: "Réseau".into(),
                    rows: network,
                    note: String::new(),
                },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Lecture seule : ces chiffres sont ceux que la pool publie.".into(),
                },
            ]
        }
        Kind::Covenant => {
            let text =
                |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
            // Amounts come as decimal text, in the coin.
            let amount = |key: &str| {
                format!(
                    "{} {}",
                    live::amount_text(text(stats.get(key)).parse::<f64>().unwrap_or(0.0)),
                    pool.symbol
                )
            };
            let network_name = text(stats.get("network"));
            let test = network_name.contains("testnet") || network_name.contains("devnet");
            let mut first = vec![
                row(
                    "Programme",
                    format!("xtrapool-covenant {}", text(stats.get("version"))),
                ),
                Row {
                    tone: if test { Tone::Warn } else { Tone::Plain },
                    ..remarked(
                        "Réseau",
                        network_name,
                        if test {
                            "réseau d'essai : ces pièces n'ont aucune valeur".into()
                        } else {
                            String::new()
                        },
                    )
                },
            ];
            for (key, name) in [("pplns", "PPLNS"), ("solo", "Solo")] {
                let mode = at(stats, &["modes", key]);
                let port = whole(mode.and_then(|m| m.get("port")));
                if port == 0 {
                    first.push(row(&format!("Mode {name}"), "fermé".into()));
                    continue;
                }
                first.push(remarked(
                    &format!("Mode {name}"),
                    format!(
                        "port {port} · {}",
                        live::hashrate_text(number(mode.and_then(|m| m.get("hashrate"))), "H/s")
                    ),
                    format!(
                        "{} mineur(s), {} machine(s)",
                        count(mode.and_then(|m| m.get("miners"))),
                        count(mode.and_then(|m| m.get("workers")))
                    ),
                ));
            }
            first.push(row(
                "Frais de la pool",
                percent(number(stats.get("fee_percent"))),
            ));
            first.push(row(
                "Blocs en attente / confirmés / orphelins",
                format!(
                    "{} / {} / {}",
                    count(stats.get("blocks_pending")),
                    count(stats.get("blocks_confirmed")),
                    count(stats.get("blocks_orphaned"))
                ),
            ));
            let paused = text(stats.get("paused"));
            first.push(Row {
                remark: paused.clone(),
                ..yes_no(
                    "Travail donné aux mineurs",
                    paused.is_empty(),
                    "oui",
                    "non : pool en pause",
                )
            });
            first.push(row("Adresse de la pool", text(stats.get("pool_address"))));
            let network = vec![
                row("Hauteur", count(stats.get("network_height"))),
                row(
                    "Difficulté",
                    live::count_text(number(stats.get("network_difficulty")) as u64),
                ),
                row(
                    "Puissance du réseau",
                    live::hashrate_text(number(stats.get("network_hashrate")), "H/s"),
                ),
                row("Récompense d'un bloc", amount("block_reward")),
            ];
            let on = stats
                .get("payouts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let to_check = whole(stats.get("payments_to_check"));
            let every = whole(stats.get("payout_interval"));
            let payments = vec![
                Row {
                    remark: if on {
                        String::new()
                    } else {
                        "la pool a démarré sans sa clé : sur sa machine, install-pool.sh".into()
                    },
                    ..yes_no("Paiements", on, "activés", "suspendus")
                },
                row("Paiement minimum", amount("min_payout")),
                row(
                    "Passage du payeur",
                    if every == 0 {
                        "—".to_string()
                    } else {
                        format!(
                            "toutes les {} minutes",
                            live::count_text(every.div_ceil(60))
                        )
                    },
                ),
                remarked(
                    "Frais du réseau par paiement",
                    amount("payment_fee"),
                    "partagés entre les mineurs payés, au prorata".into(),
                ),
                row(
                    "Confirmations avant crédit",
                    count(stats.get("confirmations")),
                ),
                row("Dû aux mineurs", amount("owed")),
                row("En attente de confirmations", amount("pending")),
                row("Déjà payé", amount("paid")),
                row("Gardé par la pool (frais)", amount("kept")),
                Row {
                    tone: if to_check == 0 {
                        Tone::Plain
                    } else {
                        Tone::Bad
                    },
                    ..remarked(
                        "Paiements à vérifier",
                        to_check.to_string(),
                        if to_check == 0 {
                            String::new()
                        } else {
                            "réponse du nœud perdue pendant un envoi : voir le journal de la pool (PAYMENT TO CHECK)".into()
                        },
                    )
                },
            ];
            vec![
                Section {
                    title: "Pool".into(),
                    rows: first,
                    note: "La pool est le programme de XtraPool (xtrapool-covenant), à côté du nœud CVN. Les mineurs utilisent XMRig « édition CVN »."
                        .into(),
                },
                Section {
                    title: "Réseau".into(),
                    rows: network,
                    note: String::new(),
                },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Lecture seule : ces chiffres sont ceux que la pool publie. Les frais du réseau sont retenus sur chaque paiement.".into(),
                },
            ]
        }
        Kind::Imoney => {
            let text =
                |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
            // Amounts come as decimal text, in the coin.
            let amount = |key: &str| {
                format!(
                    "{} {}",
                    live::amount_text(text(stats.get(key)).parse::<f64>().unwrap_or(0.0)),
                    pool.symbol
                )
            };
            let network_name = text(stats.get("network"));
            let test = network_name.contains("testnet") || network_name.contains("devnet");
            let mut first = vec![
                row(
                    "Programme",
                    format!(
                        "imoney-stratum (pool du projet) ; chiffres : xtrapool-imoney-front {}",
                        text(stats.get("version"))
                    ),
                ),
                Row {
                    tone: if test { Tone::Warn } else { Tone::Plain },
                    ..remarked(
                        "Réseau",
                        network_name,
                        if test {
                            "réseau d'essai : ces pièces n'ont aucune valeur".into()
                        } else {
                            String::new()
                        },
                    )
                },
            ];
            for (key, name) in [("pplns", "PPLNS"), ("solo", "Solo")] {
                let mode = at(stats, &["modes", key]);
                let port = whole(mode.and_then(|m| m.get("port")));
                if port == 0 {
                    first.push(row(&format!("Mode {name}"), "fermé".into()));
                    continue;
                }
                first.push(remarked(
                    &format!("Mode {name}"),
                    format!(
                        "port {port} · {}",
                        live::hashrate_text(number(mode.and_then(|m| m.get("hashrate"))), "H/s")
                    ),
                    format!(
                        "{} mineur(s), {} machine(s)",
                        count(mode.and_then(|m| m.get("miners"))),
                        count(mode.and_then(|m| m.get("workers")))
                    ),
                ));
            }
            first.push(row(
                "Frais de la pool",
                percent(number(stats.get("fee_percent"))),
            ));
            first.push(row(
                "Blocs en attente / confirmés / orphelins",
                format!(
                    "{} / {} / {}",
                    count(stats.get("blocks_pending")),
                    count(stats.get("blocks_confirmed")),
                    count(stats.get("blocks_orphaned"))
                ),
            ));
            let paused = text(stats.get("paused"));
            first.push(Row {
                remark: paused.clone(),
                ..yes_no(
                    "Travail donné aux mineurs",
                    paused.is_empty(),
                    "oui",
                    "non : pool en pause",
                )
            });
            first.push(row("Adresse de la pool", text(stats.get("pool_address"))));
            let network = vec![
                row("Hauteur", count(stats.get("network_height"))),
                row(
                    "Difficulté",
                    live::count_text(number(stats.get("network_difficulty")) as u64),
                ),
                row(
                    "Puissance du réseau",
                    live::hashrate_text(number(stats.get("network_hashrate")), "H/s"),
                ),
                row("Récompense d'un bloc", amount("block_reward")),
            ];
            let on = stats
                .get("payouts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let to_check = whole(stats.get("payments_to_check"));
            let every = whole(stats.get("payout_interval"));
            let payments = vec![
                Row {
                    remark: if on {
                        String::new()
                    } else {
                        "la pool ne répond pas : sur sa machine, imnctl status".into()
                    },
                    ..yes_no("Paiements", on, "activés", "suspendus")
                },
                row("Paiement minimum", amount("min_payout")),
                row(
                    "Passage du payeur",
                    if every == 0 {
                        "—".to_string()
                    } else {
                        format!(
                            "toutes les {} minutes",
                            live::count_text(every.div_ceil(60))
                        )
                    },
                ),
                remarked(
                    "Frais du réseau par paiement",
                    amount("payment_fee"),
                    "payés par la pool : le programme du projet ne les retient pas aux mineurs"
                        .into(),
                ),
                row(
                    "Confirmations avant crédit",
                    count(stats.get("confirmations")),
                ),
                row("Dû aux mineurs", amount("owed")),
                row("Déjà payé", amount("paid")),
                Row {
                    tone: if to_check == 0 {
                        Tone::Plain
                    } else {
                        Tone::Bad
                    },
                    ..remarked(
                        "Paiements à vérifier",
                        to_check.to_string(),
                        if to_check == 0 {
                            String::new()
                        } else {
                            "réponse du nœud perdue pendant un envoi : voir le journal de la pool (PAYMENT TO CHECK)".into()
                        },
                    )
                },
            ];
            vec![
                Section {
                    title: "Pool".into(),
                    rows: first,
                    note: "La pool est le programme du projet Internet Money (imoney-stratum), à côté de son nœud ; xtrapool-imoney-front en publie les chiffres. Le port solo ne publie aucun chiffre : il reste à 0. Les mineurs utilisent imoney-gpu-miner (cartes graphiques)."
                        .into(),
                },
                Section {
                    title: "Réseau".into(),
                    rows: network,
                    note: String::new(),
                },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Lecture seule : ces chiffres sont ceux que la pool publie. Elle paie seule, au-dessus du paiement minimum. Ses frais restent sur son adresse.".into(),
                },
            ]
        }
        Kind::Canary | Kind::Nostra => {
            let nostra = pool.kind == Kind::Nostra;
            let rate = |value: f64| {
                if nostra {
                    live::hashrate_text(value, "H/s")
                } else {
                    tickets_text(value)
                }
            };
            let text =
                |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
            // Amounts come as decimal text, in the coin.
            let amount = |key: &str| {
                format!(
                    "{} {}",
                    live::amount_text(text(stats.get(key)).parse::<f64>().unwrap_or(0.0)),
                    pool.symbol
                )
            };
            let mut first = vec![row(
                "Programme",
                format!(
                    "xtrapool-{} {}",
                    if nostra { "nostra" } else { "canary" },
                    text(stats.get("version"))
                ),
            )];
            // Nostra's pool gives the name its node gives, and none while that node has not
            // answered it yet.
            let network_name = text(stats.get("network"));
            if nostra && network_name.is_empty() {
                first.push(Row {
                    tone: Tone::Warn,
                    ..remarked(
                        "Réseau",
                        "inconnu".into(),
                        "le nœud n'a pas encore répondu à la pool".into(),
                    )
                });
            } else if network_name
                != if nostra {
                    "nostra-mainnet-1"
                } else {
                    "mainnet"
                }
            {
                first.push(Row {
                    tone: Tone::Bad,
                    ..remarked(
                        "Réseau",
                        network_name,
                        "ce n'est pas le réseau principal".into(),
                    )
                });
            }
            if nostra {
                first.push(row(
                    "Preuve de travail",
                    match text(stats.get("algorithm")).as_str() {
                        "randomx" => "RandomX".to_string(),
                        "scrypt" => "scrypt".to_string(),
                        _ => "—".to_string(),
                    },
                ));
            }
            for (key, name) in [("pplns", "PPLNS"), ("solo", "Solo")] {
                let mode = at(stats, &["modes", key]);
                let port = whole(mode.and_then(|m| m.get("port")));
                if port == 0 {
                    first.push(row(&format!("Mode {name}"), "fermé".into()));
                    continue;
                }
                first.push(remarked(
                    &format!("Mode {name}"),
                    format!(
                        "port {port} · {}",
                        rate(number(mode.and_then(|m| m.get("hashrate"))))
                    ),
                    format!(
                        "{} mineur(s), {} machine(s)",
                        count(mode.and_then(|m| m.get("miners"))),
                        count(mode.and_then(|m| m.get("workers")))
                    ),
                ));
            }
            first.push(row(
                "Frais de la pool",
                percent(number(stats.get("fee_percent"))),
            ));
            first.push(row(
                "Blocs en attente / confirmés / orphelins",
                format!(
                    "{} / {} / {}",
                    count(stats.get("blocks_pending")),
                    count(stats.get("blocks_confirmed")),
                    count(stats.get("blocks_orphaned"))
                ),
            ));
            let paused = text(stats.get("paused"));
            first.push(Row {
                remark: paused.clone(),
                ..yes_no(
                    "Travail donné aux mineurs",
                    paused.is_empty(),
                    "oui",
                    "non : pool en pause",
                )
            });
            first.push(row(
                "Ligne PROXY (adresse des mineurs)",
                if stats.get("proxy_protocol") == Some(&Value::Bool(true)) {
                    "attendue du relais"
                } else {
                    "non attendue"
                }
                .to_string(),
            ));
            let mut network = vec![
                row("Hauteur", count(stats.get("network_height"))),
                row(
                    "Difficulté",
                    live::count_text(number(stats.get("network_difficulty")) as u64),
                ),
            ];
            if nostra {
                // That pool does not publish the reward of the next block.
                network.push(row("Pairs du nœud", count(stats.get("node_peers"))));
            } else {
                network.push(row("Récompense du prochain bloc", amount("block_reward")));
            }
            let on = stats
                .get("payouts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let to_check = whole(stats.get("payments_to_check"));
            let payments = vec![
                Row {
                    remark: if on {
                        String::new()
                    } else {
                        if nostra {
                            "la pool n'a pas pu ouvrir son portefeuille : voir son journal (payouts: OFF)"
                        } else {
                            "la pool a démarré sans le mot de passe du portefeuille"
                        }
                        .into()
                    },
                    ..yes_no("Paiements", on, "activés", "suspendus")
                },
                row("Paiement minimum", amount("min_payout")),
                row(
                    "Confirmations avant crédit",
                    count(stats.get("confirmations")),
                ),
                row("Dû aux mineurs", amount("owed")),
                row("En attente de confirmations", amount("pending")),
                row("Déjà payé", amount("paid")),
                row("Gardé par la pool (frais)", amount("kept")),
                Row {
                    tone: if to_check == 0 {
                        Tone::Plain
                    } else {
                        Tone::Bad
                    },
                    ..remarked(
                        "Paiements à vérifier",
                        to_check.to_string(),
                        if to_check == 0 {
                            String::new()
                        } else if nostra {
                            "la pool ne sait pas si un paiement est parti : voir son journal (PAYMENT TO CHECK), puis trancher avec register.mjs".into()
                        } else {
                            "réponse du nœud perdue pendant un envoi : voir le journal de la pool (PAYMENT TO CHECK)".into()
                        },
                    )
                },
            ];
            vec![
                Section {
                    title: "Pool".into(),
                    rows: first,
                    note: if nostra {
                        "Les mineurs passent par le programme de XtraPool (xtrapool-nostra-miner), que le site propose en téléchargement."
                    } else {
                        "Les puissances sont en tickets par seconde, la mesure du mineur de Canary."
                    }
                    .into(),
                },
                Section {
                    title: "Réseau".into(),
                    rows: network,
                    note: String::new(),
                },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Lecture seule : ces chiffres sont ceux que la pool publie. Les frais du réseau sont retenus sur chaque paiement.".into(),
                },
            ]
        }
        Kind::Shear => {
            let text =
                |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
            let sh = |key: &str| at(stats, &["shear", key]);
            let mut first = vec![row(
                "Programme",
                format!(
                    "serveur de pool du projet Shear {} · relais local xtrapool-shear {}",
                    text(stats.get("sentinel")),
                    text(stats.get("version"))
                ),
            )];
            let network_name = text(stats.get("network"));
            if network_name != "mainnet" {
                first.push(Row {
                    tone: Tone::Bad,
                    ..remarked(
                        "Réseau",
                        network_name,
                        "ce n'est pas le réseau principal".into(),
                    )
                });
            }
            first.push(remarked(
                "Port des mineurs",
                pool.port.to_string(),
                "un seul port : le partage entre mineurs est fait par la chaîne".into(),
            ));
            first.push(remarked(
                "Frais de la pool",
                percent(number(stats.get("fee_percent"))),
                "prélevés par la chaîne sur chaque part minée ici".into(),
            ));
            first.push(remarked(
                "Puissance",
                live::hashrate_text(number(sh("hashrate")), "H/s"),
                "estimée sur les parts des dix dernières minutes".into(),
            ));
            first.push(remarked(
                "Machines connectées",
                count(sh("miners")),
                format!("{} connexion(s)", count(sh("connections"))),
            ));
            first.push(row(
                "Parts acceptées / périmées / refusées",
                format!(
                    "{} / {} / {}",
                    count(sh("accepted")),
                    count(sh("stale")),
                    count(sh("refused"))
                ),
            ));
            first.push(remarked(
                "Blocs trouvés",
                count(sh("blocks")),
                "depuis le dernier démarrage de la pool".into(),
            ));
            first.push(remarked(
                "En marche depuis",
                duration_text(whole(sh("uptimeMs")) / 1000),
                "les chiffres repartent de zéro à chaque démarrage".into(),
            ));
            first.push(row(
                "Nœuds au même niveau que la pool",
                count(sh("nodesOnline")),
            ));
            let bits = number(sh("bits"));
            let per_block = if bits > 0.0 && bits < 64.0 {
                bits.exp2()
            } else {
                0.0
            };
            let seconds = number(sh("targetBlockIntervalMs")) / 1000.0;
            let floor = number(sh("shareBits"));
            let network = vec![
                row("Hauteur", count(sh("height"))),
                remarked(
                    "Difficulté",
                    format!("{} bits", live::amount_text((bits * 100.0).round() / 100.0)),
                    format!(
                        "{} hachages par bloc en moyenne",
                        live::count_text(per_block as u64)
                    ),
                ),
                remarked(
                    "Puissance du réseau",
                    if seconds > 0.0 {
                        live::hashrate_text(per_block / seconds, "H/s")
                    } else {
                        "—".to_string()
                    },
                    "estimée : difficulté divisée par la durée visée d'un bloc".into(),
                ),
                remarked(
                    "Part la plus petite",
                    if floor > 0.0 && floor < 64.0 {
                        format!("{} hachages", live::count_text(floor.exp2() as u64))
                    } else {
                        "—".to_string()
                    },
                    "fixée par la chaîne, pas par la pool".into(),
                ),
            ];
            let payments = vec![
                remarked(
                    "Paiements aux mineurs",
                    "aucun".into(),
                    "la pool ne détient aucun fonds : chaque mineur réclame avec son portefeuille".into(),
                ),
                remarked(
                    "Frais de la pool",
                    "à réclamer".into(),
                    "avec Continuum, à partir du fichier pool-fee-shares.ndjson de la machine de la pool".into(),
                ),
            ];
            vec![
                Section {
                    title: "Pool".into(),
                    rows: first,
                    note: "Une machine envoie peu de parts, de grande taille : la puissance affichée varie beaucoup sur une petite pool.".into(),
                },
                Section {
                    title: "Réseau".into(),
                    rows: network,
                    note: String::new(),
                },
                Section {
                    title: "Paiements".into(),
                    rows: payments,
                    note: "Le fichier des frais se garde comme un portefeuille : sans une de ses lignes, les frais de cette part ne sont à personne.".into(),
                },
            ]
        }
    }
}

/// Where the settings this page cannot change are made: (what, where).
pub fn elsewhere(pool: &Pool) -> Vec<(&'static str, &'static str)> {
    match pool.kind {
        Kind::Ltr => vec![
            ("Frais de la pool", "Fichier /etc/lataris/pool.env de ce serveur, puis redémarrage du service lataris-pool."),
            ("Paiements aux mineurs", "Dans le conteneur du portefeuille : payout.conf et ltr-payout.sh (Paiements_pool_Lataris.md)."),
            ("Port des mineurs, relais du site", "installation/install.sh. Son option --no-lataris retire le relais : la pool n'est alors plus lue du tout."),
        ],
        Kind::Fizzy => vec![
            ("Frais, paiement minimum, paiements", "Sur la machine de la pool : installation/fizzy/install-pool.sh (--fee, --payout)."),
            ("Port des mineurs, relais vers la pool", "installation/install.sh : --fizzy-port, --fizzy-upstream. Son option --no-fizzy ferme le port des mineurs."),
        ],
        Kind::Canary => vec![
            ("Frais, paiement minimum, confirmations, ports, modes", "Sur la machine de la pool : installation/canary/install-pool.sh (--fee, --min-payout, --confirmations, --pplns-port, --solo-port), puis installation/install.sh sur ce serveur, qui relit les ports."),
            ("Relais des mineurs, limite par adresse", "installation/install.sh : --canary-upstream, --canary-max-per-address. Son option --no-canary ferme les ports des mineurs."),
        ],
        Kind::Nostra => vec![
            ("Frais, paiement minimum, confirmations, ports, modes", "Sur la machine de la pool : installation/nostra/linux/install-pool.sh (--fee, --min-payout, --confirmations, --pplns-port, --solo-port), puis installation/install.sh sur ce serveur, qui relit les ports."),
            ("Relais des mineurs, limite par adresse, mineur à télécharger", "installation/install.sh : --nostra-upstream, --nostra-max-per-address. Son option --no-nostra ferme les ports des mineurs et retire le téléchargement."),
            ("Paiement à vérifier, paiement à annuler", "Sur la machine de la pool, pool arrêtée : /opt/nostra-pool/pool/register.mjs (show, sent, not-sent, void)."),
        ],
        Kind::Covenant => vec![
            ("Frais, paiement minimum, passage du payeur, confirmations, ports", "Sur la machine de la pool : installation/covenant/linux/install-pool.sh (--fee, --min-payout, --pay-minutes, --confirmations, --pplns-port, --solo-port), puis installation/install.sh sur ce serveur, qui relit les ports."),
            ("Relais des mineurs, limite par adresse", "installation/install.sh : --covenant-upstream, --covenant-max-per-address. Son option --no-covenant ferme les ports des mineurs."),
            ("Clé de la pool", "Sur la machine de la pool seulement (/etc/xtrapool-covenant/pool.key) : jamais sur ce serveur."),
        ],
        Kind::Imoney => vec![
            ("Frais, paiement minimum, ports, port solo", "Sur la machine de la pool : installation/imoney/install-pool.sh (--fee, --min-payout, --port, --solo-port), puis installation/install.sh sur ce serveur, qui relit les ports."),
            ("Relais des mineurs, limite par adresse", "installation/install.sh : --imoney-upstream, --imoney-max-per-address. Son option --no-imoney ferme les ports des mineurs."),
            ("Clé de la pool", "Sur la machine de la pool seulement (/var/lib/imoney-pool/pool-key.hex, non chiffrée) : jamais sur ce serveur. Copie : imnctl backup."),
        ],
        Kind::Shear => vec![
            ("Frais, étiquette des frais, port", "Sur la machine de la pool : installation/shear/install-pool.sh (--fee, --fee-tag, --port), puis installation/install.sh sur ce serveur, qui relit le port."),
            ("Réclamer les frais", "Sur la machine de la pool : shearctl fees export ; puis, dans le portefeuille Continuum, onglet Flux, « Import mined shares » et « Claim »."),
            ("Relais des mineurs, limite par adresse", "installation/install.sh : --shear-upstream, --shear-max-per-address. Son option --no-shear ferme le port des mineurs."),
        ],
    }
}

/// Where the pool runs, for the page of the node accesses.
pub fn place(pool: &Pool) -> (&'static str, &'static str) {
    match pool.kind {
        Kind::Ltr => ("Ce serveur", "nœud et portefeuille : conteneur"),
        Kind::Fizzy => ("Autre machine", "nœud, portefeuille et pool"),
        Kind::Canary => (
            "Autre machine",
            "nœud, portefeuille et pool ; ici, le relais des mineurs",
        ),
        Kind::Shear => (
            "Autre machine",
            "nœud et pool, sans portefeuille ; ici, le relais des mineurs",
        ),
        Kind::Nostra => (
            "Autre machine",
            "nœud, portefeuille et pool ; ici, le relais des mineurs",
        ),
        Kind::Covenant => (
            "Autre machine",
            "nœud, pool et clé de la pool ; ici, le relais des mineurs",
        ),
        Kind::Imoney => (
            "Autre machine",
            "nœud, pool du projet et clé de la pool ; ici, le relais des mineurs",
        ),
    }
}

/// What sets the pool's port and addresses, in a few words.
pub fn set_by(pool: &Pool) -> &'static str {
    match pool.kind {
        Kind::Ltr => "/etc/lataris/pool.env et installation/install.sh",
        Kind::Fizzy => "installation/install.sh : --fizzy-port, --fizzy-upstream",
        Kind::Canary => "la pool elle-même (install-pool.sh), relue par installation/install.sh : --canary-upstream",
        Kind::Shear => "la pool elle-même (install-pool.sh), relue par installation/install.sh : --shear-upstream",
        Kind::Nostra => "la pool elle-même (install-pool.sh), relue par installation/install.sh : --nostra-upstream",
        Kind::Covenant => "la pool elle-même (install-pool.sh), relue par installation/install.sh : --covenant-upstream",
        Kind::Imoney => "la pool elle-même (install-pool.sh), relue par installation/install.sh : --imoney-upstream",
    }
}

/// Where the public API listens on this machine, from its settings file.
pub fn api_listen(settings: &Settings) -> Option<String> {
    let doc = read_json(&settings.api_settings)?;
    let listen = doc.get("listen")?.as_str()?;
    listen
        .parse::<std::net::SocketAddr>()
        .is_ok()
        .then(|| listen.to_string())
}

/// The systemd units of a pool on this machine.
pub fn units(pool: &Pool) -> &'static [&'static str] {
    match pool.kind {
        Kind::Ltr => &["lataris-pool.service", "xtrapool-ltr.service"],
        Kind::Fizzy => &[],
        Kind::Canary => &["xtrapool-relay-canary.service"],
        Kind::Shear => &["xtrapool-relay-shear.service"],
        Kind::Nostra => &["xtrapool-relay-nostra.service"],
        Kind::Covenant => &["xtrapool-relay-covenant.service"],
        Kind::Imoney => &["xtrapool-relay-imoney.service"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_typed_in_the_page_is_read_back_as_the_same_instant() {
        assert_eq!(parse_utc("01/01/1970 00:00"), Some(0));
        assert_eq!(parse_utc("24/12/2026 09:00"), Some(1_798_102_800));
        assert_eq!(parse_utc(" 29/02/2028 23:59 "), Some(1_835_481_540));
        for seconds in [0u64, 951_782_400, 1_798_102_800, 4_102_444_740] {
            let text = utc_text(seconds);
            assert_eq!(
                parse_utc(text.trim_end_matches(" UTC")),
                Some(seconds),
                "{text}"
            );
        }
        for bad in [
            "",
            "24/12/2026",
            "24/12/2026 9:00",
            "24-12-2026 09:00",
            "31/02/2026 09:00",
            "29/02/2027 09:00",
            "24/13/2026 09:00",
            "00/12/2026 09:00",
            "24/12/2026 24:00",
            "24/12/2026 09:60",
            "24/12/26 09:00",
            "24/12/2026 09:00 UTC",
            "+4/12/2026 09:00",
        ] {
            assert_eq!(parse_utc(bad), None, "{bad}");
        }
    }
    use serde_json::json;

    fn external() -> Value {
        json!({ "pools": [
            { "id": "lataris", "kind": "ltr-pool", "label": "Lataris", "symbol": "LTR",
              "algorithm": "RandomX-LTR", "stats": "/lataris/stats", "port": 3341,
              "blockSeconds": 60, "maxPerIp": 4, "payoutEvery": "once a day", "minPayout": 10,
              "maturityBlocks": 1000, "miner": "/lataris/miner/", "pool": "/lataris/pool",
              "minerVersion": "0.1.1" },
            { "id": "fizzy", "kind": "fizzy-pool", "label": "FIZZY", "symbol": "FZY",
              "algorithm": "RandomX + FIZZYHASH", "stats": "/fizzy/stats", "pool": "/fizzy/node",
              "miner": "/fizzy/miner/", "port": 3343, "blockSeconds": 1200 },
            { "id": "odd", "kind": "something-else", "label": "Odd", "symbol": "ODD",
              "stats": "/odd/stats", "port": 3999 },
            { "id": "Bad Id", "kind": "ltr-pool", "label": "Bad", "symbol": "BAD",
              "stats": "/bad/stats", "port": 3998 },
            { "id": "away", "kind": "ltr-pool", "label": "Away", "symbol": "AWY",
              "stats": "https://example.org/stats", "port": 3997 },
            { "id": "lataris", "kind": "ltr-pool", "label": "Twice", "symbol": "LTR",
              "stats": "/lataris/stats", "port": 3341 }
        ] })
    }

    // The documents below are what the two pools answered on the server on 21/12/2026,
    // cut down to the fields read here.
    fn ltr_stats() -> Value {
        json!({ "blocks": { "accepted": 29, "found": 29, "recent": [], "rejected": 0 },
            "fee_bps": 100,
            "hashrate": { "estimate": true, "hashes_per_second": "2959", "minutes": 10 },
            "job": { "height": 10999 }, "network": "main",
            "shares": { "accepted": 77871, "rejected": 527 }, "uptime_secs": 311901,
            "workers": { "connected": 1 } })
    }

    fn ltr_service() -> Value {
        json!({ "blocks": 29, "blocks24h": 4, "lastBlock": { "height": 10425, "time": 1797847899u64 },
            "ledgerRead": true, "maturity": 1000,
            "network": { "blocks": 60, "hashesPerSecond": 1237958.5666314678, "height": 10997 },
            "nodeAnswers": true, "paymentsAsOf": 1797837331u64 })
    }

    fn fizzy_stats() -> Value {
        json!({ "name": "FIZZY pool", "version": "2.1.0", "height": 90,
            "hashrate": { "fizzy": 0.0, "rx": 11200.485 }, "miners": 1, "workers": 1,
            "fee": 1.0, "payout_min": 1.0, "confirmations": 10, "tx_fee": 2.0,
            "payouts": true, "payout_note": "", "diffs": { "rx": 21011223 },
            "stats": { "shares": 3057, "stale": 9, "invalid": 0, "blocks": 50, "orphaned": 0 },
            "owed": 0.0, "pending": 494.66578288, "paid": 1927.58714704 })
    }

    fn fizzy_node() -> Value {
        json!({ "height": 72, "diffs": { "fizzy": 3723419, "rx": 7923696 }, "mempool": 1,
            "peers": [], "version": "2.1.0" })
    }

    fn reading(stats: Value, service: Option<Value>) -> Reading {
        Reading {
            stats: Ok(stats),
            service: service.map(Ok),
            stats_from: None,
            service_from: None,
        }
    }

    fn value_of<'a>(sections: &'a [Section], title: &str, label: &str) -> &'a Row {
        sections
            .iter()
            .find(|s| s.title == title)
            .and_then(|s| s.rows.iter().find(|r| r.label == label))
            .unwrap_or_else(|| panic!("no row « {label} » in « {title} »"))
    }

    #[test]
    fn only_the_pools_the_website_would_show_are_kept() {
        let pools = pools_from(&external());
        assert_eq!(
            pools.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["lataris", "fizzy"]
        );
        let ltr = &pools[0];
        assert_eq!(
            (ltr.kind, ltr.port, ltr.max_per_ip),
            (Kind::Ltr, 3341, Some(4))
        );
        assert_eq!(ltr.service.as_deref(), Some("/lataris/pool"));
        assert_eq!(ltr.payout_every.as_deref(), Some("once a day"));
        assert_eq!(
            (ltr.min_payout, ltr.maturity_blocks),
            (Some(10.0), Some(1000))
        );
        assert_eq!(pools[1].kind, Kind::Fizzy);
        assert_eq!(pools[1].payout_every, None);
        assert!(pools_from(&json!({})).is_empty());
        assert!(pools_from(&json!({ "pools": "no" })).is_empty());
    }

    #[test]
    fn only_local_plain_addresses_are_read() {
        assert_eq!(
            split_url("http://127.0.0.1:47351/stats"),
            Some(("127.0.0.1:47351".into(), "/stats".into()))
        );
        assert_eq!(
            split_url("http://10.8.0.2:8656/pool/stats").unwrap().1,
            "/pool/stats"
        );
        for refused in [
            "https://127.0.0.1:47351/stats",
            "http://example.org:80/stats",
            "http://127.0.0.1/stats",
            "http://127.0.0.1:0/stats",
            "http://127.0.0.1:80/stats?x=1",
            "http://127.0.0.1:80/a b",
            "file:///etc/passwd",
        ] {
            assert_eq!(split_url(refused), None, "{refused}");
        }
        let sources = sources_from(&json!({ "sources": {
            "/lataris/stats": { "url": "http://127.0.0.1:47351/stats", "host": "localhost" },
            "/fizzy/stats": { "url": "http://10.8.0.2:8656/pool/stats" },
            "/odd": { "url": "https://example.org/" },
            "/host": { "url": "http://127.0.0.1:1/x", "host": "a\r\nb" }
        } }));
        assert_eq!(sources["/lataris/stats"].host, "localhost");
        assert_eq!(sources["/fizzy/stats"].host, "10.8.0.2:8656");
        assert!(!sources.contains_key("/odd"));
        // A host that could break the request line is not sent.
        assert_eq!(sources["/host"].host, "127.0.0.1:1");
    }

    #[test]
    fn lataris_is_read_as_its_programs_answer() {
        let pool = &pools_from(&external())[0];
        let both = reading(ltr_stats(), Some(ltr_service()));
        let line = summary(pool, &both);
        assert_eq!((line.answers, line.height, line.miners), (true, 10999, 1));
        // ltr-pool writes this figure as text.
        assert_eq!(line.power, "3 kH/s");
        assert_eq!(line.due, None);
        let page = sections(pool, &both);
        assert_eq!(value_of(&page, "Pool", "Frais de la pool").value, "1 %");
        assert_eq!(value_of(&page, "Pool", "Programme").value, "ltr-pool 0.1.1");
        assert_eq!(
            value_of(&page, "Pool", "Connexions").remark,
            "4 au plus par adresse IP"
        );
        assert_eq!(
            value_of(&page, "Pool", "En marche depuis").value,
            "3 j 14 h"
        );
        assert_eq!(
            value_of(&page, "Réseau", "Puissance du réseau").value,
            "1,2 MH/s"
        );
        let last = value_of(&page, "Réseau", "Dernier bloc de la pool");
        assert_eq!(
            (last.value.as_str(), last.remark.as_str()),
            ("10\u{202f}425", "21/12/2026 10:11 UTC")
        );
        assert_eq!(
            value_of(&page, "Paiements", "Le nœud répond").tone,
            Tone::Ok
        );
        assert_eq!(
            value_of(&page, "Paiements", "Journal des paiements").remark,
            "relevé du 21/12/2026 07:15 UTC"
        );

        // Without the miner service, or when it does not answer, the pool is still shown.
        let alone = sections(pool, &reading(ltr_stats(), None));
        assert_eq!(
            value_of(&alone, "Paiements", "Service xtrapool-ltr").value,
            "non installé"
        );
        let silent = Reading {
            service: Some(Err("injoignable".into())),
            ..reading(ltr_stats(), None)
        };
        let row = value_of(
            &sections(pool, &silent),
            "Paiements",
            "Service xtrapool-ltr",
        )
        .clone();
        assert_eq!((row.value.as_str(), row.tone), ("ne répond pas", Tone::Bad));

        let down = Reading {
            stats: Err("injoignable".into()),
            ..reading(json!({}), None)
        };
        assert_eq!(summary(pool, &down), Summary::default());
    }

    #[test]
    fn shear_is_read_through_its_front() {
        let declared = json!({ "pools": [
            { "id": "shear", "kind": "shear-pool", "label": "Shear", "symbol": "SHE", "algorithm": "ShearHash v3 (RandomX)",
              "stats": "/shear/stats", "miner": "/shear/miner/", "port": 3346, "blockSeconds": 90 }
        ] });
        let pools = pools_from(&declared);
        assert_eq!(
            (pools[0].kind, pools[0].port, pools[0].second_port),
            (Kind::Shear, 3346, None)
        );
        assert_eq!(units(&pools[0]), ["xtrapool-relay-shear.service"]);
        let pool = &pools[0];
        let stats = json!({ "pool": "xtrapool-shear", "version": "0.1.0", "sentinel": "11.3.1", "network": "mainnet", "port": 3346,
            "fee_percent": 0.5, "proxy_protocol": false, "front_connections": 7, "up": true,
            "shear": { "ok": true, "miners": 3, "connections": 7, "hashrate": 1500.0, "accepted": 40, "stale": 1, "refused": 2,
                "blocks": 5, "uptimeMs": 7_500_000, "height": 5600, "bits": 23.0, "shareBits": 16,
                "targetBlockIntervalMs": 90000, "nodesOnline": 1, "recentBlocks": [] } });
        let read = reading(stats.clone(), None);
        let line = summary(pool, &read);
        assert_eq!((line.answers, line.height, line.miners), (true, 5600, 3));
        assert_eq!(line.power, "1,5 kH/s");
        // No coins held: nothing is owed by this pool.
        assert_eq!(line.due, None);
        let shown = sections(pool, &read);
        let value = |section: usize, label: &str| {
            shown[section]
                .rows
                .iter()
                .find(|r| r.label == label)
                .map(|r| r.value.clone())
                .unwrap_or_default()
        };
        assert_eq!(shown.len(), 3);
        assert_eq!(
            value(0, "Programme"),
            "serveur de pool du projet Shear 11.3.1 · relais local xtrapool-shear 0.1.0"
        );
        assert_eq!(value(0, "Port des mineurs"), "3346");
        assert_eq!(value(0, "Frais de la pool"), "0,5 %");
        assert_eq!(
            value(0, "Parts acceptées / périmées / refusées"),
            "40 / 1 / 2"
        );
        assert_eq!(value(0, "En marche depuis"), "2 h 5 min");
        assert_eq!(value(1, "Hauteur"), live::count_text(5600));
        assert_eq!(value(1, "Difficulté"), "23 bits");
        assert_eq!(value(1, "Puissance du réseau"), "93,2 kH/s");
        assert_eq!(
            value(1, "Part la plus petite"),
            format!("{} hachages", live::count_text(65_536))
        );
        assert_eq!(value(2, "Paiements aux mineurs"), "aucun");
        // On the main network, no "Réseau" warning row.
        assert!(shown[0].rows.iter().all(|r| r.label != "Réseau"));

        // The front answers, its pool does not: the pool is shown as not answering.
        let mut away = stats.clone();
        away["up"] = json!(false);
        away["shear"] = Value::Null;
        assert_eq!(
            summary(pool, &reading(away.clone(), None)),
            Summary::default()
        );

        // The pool reads its chain again: said so, with the block it has reached.
        let mut syncing = away;
        syncing["state"] = json!("syncing");
        syncing["sync_height"] = json!(4864);
        let said = summary(pool, &reading(syncing, None));
        assert_eq!(
            (
                said.answers,
                said.height,
                said.miners,
                said.power.as_str(),
                said.due
            ),
            (true, 4864, 0, "synchronisation en cours", None)
        );

        // Another network is said in red.
        let mut test_net = stats.clone();
        test_net["network"] = json!("regtest");
        let shown = sections(pool, &reading(test_net, None));
        let row = shown[0].rows.iter().find(|r| r.label == "Réseau").unwrap();
        assert_eq!((row.value.as_str(), row.tone), ("regtest", Tone::Bad));
    }

    #[test]
    fn covenant_is_read_as_its_pool_answers() {
        let declared = json!({ "pools": [
            { "id": "covenant", "kind": "covenant-pool", "label": "Covenant Standard", "symbol": "CVN",
              "algorithm": "RandomX (CVN)", "stats": "/covenant/stats", "miner": "/covenant/miner/", "port": 3347,
              "pplnsPort": 3347, "soloPort": 3348, "blockSeconds": 45, "network": "cvn_testnet" }
        ] });
        let pools = pools_from(&declared);
        assert_eq!(pools.len(), 1);
        assert_eq!(
            (pools[0].kind, pools[0].port, pools[0].second_port),
            (Kind::Covenant, 3347, Some(3348))
        );
        assert_eq!(units(&pools[0]), ["xtrapool-relay-covenant.service"]);

        // As xtrapool-covenant 0.2.0 answers.
        let stats = json!({ "pool": "xtrapool-covenant", "version": "0.2.0", "coin": "CVN", "network": "cvn_testnet",
            "algorithm": "randomx-cvn", "paused": null, "payouts": true, "proxy_protocol": false, "fee_percent": 1.0,
            "min_payout": "1.00000000", "confirmations": 100, "block_reward": "50.00000000",
            "modes": { "pplns": { "port": 3347, "hashrate": 5200.0, "miners": 2, "workers": 3 },
                       "solo": { "port": 3348, "hashrate": 800.0, "miners": 1, "workers": 1 } },
            "network_height": 2300, "network_difficulty": 1_200_000, "network_hashrate": 27_000.0,
            "blocks": [], "blocks_pending": 4, "blocks_confirmed": 1, "blocks_orphaned": 0,
            "owed": "0.40000000", "pending": "198.00000000", "paid": "49.49900000", "kept": "0.50000000",
            "payments_to_check": 0, "payments": [], "payment_fee": "0.00100000", "payout_interval": 3600,
            "pool_address": "CVN_282d9a6bfe41102078ed58a01e3aef12bf0a97998071a91c" });
        let reading = Reading {
            stats: Ok(stats),
            service: None,
            stats_from: Some("http://192.168.0.51:8661/pool/stats".into()),
            service_from: None,
        };
        let line = summary(&pools[0], &reading);
        assert!(line.answers);
        assert_eq!((line.height, line.miners), (2300, 3));
        assert_eq!(line.power, live::hashrate_text(6000.0, "H/s"));
        let due = line.due.unwrap();
        assert!(
            due.contains("CVN") && due.contains("198") && due.contains("en attente"),
            "{due}"
        );
        let page = sections(&pools[0], &reading);
        assert_eq!(
            value_of(&page, "Pool", "Programme").value,
            "xtrapool-covenant 0.2.0"
        );
        let network = value_of(&page, "Pool", "Réseau");
        assert_eq!(network.value, "cvn_testnet");
        assert_eq!(network.tone, Tone::Warn);
        assert!(value_of(&page, "Pool", "Mode PPLNS")
            .value
            .starts_with("port 3347"));
        assert!(value_of(&page, "Pool", "Mode Solo")
            .value
            .starts_with("port 3348"));
        assert_eq!(
            value_of(&page, "Pool", "Travail donné aux mineurs").value,
            "oui"
        );
        assert_eq!(value_of(&page, "Paiements", "Paiements").value, "activés");
        assert_eq!(
            value_of(&page, "Paiements", "Passage du payeur").value,
            "toutes les 60 minutes"
        );
        assert!(value_of(&page, "Paiements", "Gardé par la pool (frais)")
            .value
            .ends_with("CVN"));
        assert!(!elsewhere(&pools[0]).is_empty());
    }

    #[test]
    fn imoney_is_read_as_its_front_answers() {
        let declared = json!({ "pools": [
            { "id": "imoney", "kind": "imoney-pool", "label": "Internet Money", "symbol": "IMN",
              "algorithm": "Hallmark (FishHash)", "stats": "/imoney/stats", "miner": "/imoney/miner/", "port": 3351,
              "pplnsPort": 3351, "soloPort": 3352, "blockSeconds": 5, "network": "mainnet" }
        ] });
        let pools = pools_from(&declared);
        assert_eq!(pools.len(), 1);
        assert_eq!(
            (pools[0].kind, pools[0].port, pools[0].second_port),
            (Kind::Imoney, 3351, Some(3352))
        );
        assert_eq!(units(&pools[0]), ["xtrapool-relay-imoney.service"]);

        // As xtrapool-imoney-front 0.1.0 answers.
        let stats = json!({ "pool": "xtrapool-imoney-front", "version": "0.1.0", "coin": "IMN", "network": "mainnet",
            "algorithm": "hallmark", "paused": null, "payouts": true, "proxy_protocol": false, "fee_percent": 1.0,
            "min_payout": "1.00000000", "confirmations": 30, "block_reward": "4.75000000",
            "modes": { "pplns": { "port": 3351, "hashrate": 74000000.0, "miners": 2, "workers": 2 },
                       "solo": { "port": 3352, "hashrate": 0, "miners": 0, "workers": 0 } },
            "solo_figures": false,
            "network_height": 9000, "network_difficulty": 1500000000.0, "network_hashrate": 300000000.0,
            "blocks": [], "blocks_pending": 4, "blocks_confirmed": 12, "blocks_orphaned": 1,
            "owed": "3.50000000", "pending": "0.00000000", "paid": "49.00000000",
            "payments_to_check": 0, "payments": [], "payment_fee": "0.00000000", "payout_interval": 0,
            "pool_address": "imn:qptqwdekzxdnd226twexdtvl0n7zf40p8cf4l309fdfvnflqcmr8y90lhae" });
        let reading = Reading {
            stats: Ok(stats),
            service: None,
            stats_from: Some("http://192.168.0.52:8662/pool/stats".into()),
            service_from: None,
        };
        let line = summary(&pools[0], &reading);
        assert!(line.answers);
        assert_eq!((line.height, line.miners), (9000, 2));
        assert_eq!(line.power, live::hashrate_text(74000000.0, "H/s"));
        let page = sections(&pools[0], &reading);
        assert!(value_of(&page, "Pool", "Programme")
            .value
            .contains("xtrapool-imoney-front 0.1.0"));
        let network = value_of(&page, "Pool", "Réseau");
        assert_eq!(network.value, "mainnet");
        assert_eq!(network.tone, Tone::Plain);
        assert!(value_of(&page, "Pool", "Mode PPLNS")
            .value
            .starts_with("port 3351"));
        assert!(value_of(&page, "Pool", "Mode Solo")
            .value
            .starts_with("port 3352"));
        assert_eq!(value_of(&page, "Paiements", "Paiements").value, "activés");
        assert!(value_of(&page, "Paiements", "Dû aux mineurs")
            .value
            .ends_with("IMN"));
        assert!(!elsewhere(&pools[0]).is_empty());
    }

    #[test]
    fn nostra_is_read_as_its_pool_answers() {
        let declared = json!({ "pools": [
            { "id": "nostra", "kind": "nostra-pool", "label": "Nostra", "symbol": "N", "algorithm": "RandomX",
              "stats": "/nostra/stats", "miner": "/nostra/miner/", "port": 3349, "pplnsPort": 3349, "soloPort": 3350,
              "blockSeconds": 60, "projectUrl": "https://nostra.sh/", "minerDownload": "/downloads/xtrapool-nostra-miner.zip" }
        ] });
        let pools = pools_from(&declared);
        assert_eq!(
            (pools[0].kind, pools[0].port, pools[0].second_port),
            (Kind::Nostra, 3349, Some(3350))
        );
        assert_eq!(units(&pools[0]), ["xtrapool-relay-nostra.service"]);
        let pool = &pools[0];
        // As xtrapool-nostra 0.1.0 answers: the difficulty is text, there is no block_reward.
        let stats = json!({ "pool": "xtrapool-nostra", "version": "0.1.0", "coin": "N", "network": "nostra-mainnet-1",
            "fee_percent": 1, "min_payout": "1", "confirmations": 31, "payouts": true, "paused": null, "proxy_protocol": true,
            "hashrate_unit": "H/s", "algorithm": "randomx",
            "modes": { "pplns": { "port": 3349, "miners": 2, "workers": 3, "hashrate": 4200 },
                       "solo": { "port": 3350, "miners": 1, "workers": 1, "hashrate": 800 } },
            "network_height": 20500, "network_difficulty": "90000000", "node_peers": 8,
            "blocks_pending": 1, "blocks_confirmed": 2, "blocks_orphaned": 1,
            "owed": "12.5", "pending": "88.29195204", "paid": "170.1", "kept": "1.78", "payments_to_check": 0 });
        let read = reading(stats.clone(), None);
        let line = summary(pool, &read);
        assert_eq!((line.answers, line.height, line.miners), (true, 20500, 3));
        // Hashes per second, both modes added.
        assert_eq!(line.power, "5 kH/s");
        assert_eq!(line.due.as_deref(), Some("12,5 N · 88,29195204 en attente"));
        let page = sections(pool, &read);
        assert_eq!(
            value_of(&page, "Pool", "Programme").value,
            "xtrapool-nostra 0.1.0"
        );
        assert_eq!(
            value_of(&page, "Pool", "Preuve de travail").value,
            "RandomX"
        );
        assert_eq!(
            value_of(&page, "Pool", "Mode PPLNS").value,
            "port 3349 · 4,2 kH/s"
        );
        assert_eq!(
            value_of(&page, "Pool", "Mode Solo").remark,
            "1 mineur(s), 1 machine(s)"
        );
        assert_eq!(
            value_of(&page, "Pool", "Travail donné aux mineurs").tone,
            Tone::Ok
        );
        // On the main network, nothing is said of the network.
        assert!(page[0].rows.iter().all(|r| r.label != "Réseau"));
        assert_eq!(
            value_of(&page, "Réseau", "Difficulté").value,
            "90\u{202f}000\u{202f}000"
        );
        assert_eq!(value_of(&page, "Réseau", "Pairs du nœud").value, "8");
        assert!(page[1]
            .rows
            .iter()
            .all(|r| r.label != "Récompense du prochain bloc"));
        assert_eq!(value_of(&page, "Paiements", "Paiements").tone, Tone::Ok);
        assert_eq!(
            value_of(&page, "Paiements", "Dû aux mineurs").value,
            "12,5 N"
        );
        assert_eq!(
            value_of(&page, "Paiements", "Confirmations avant crédit").value,
            "31"
        );

        // The pool while its node does not answer, without its wallet, with a payment to check.
        let mut trouble = stats.clone();
        trouble["network"] = Value::Null;
        trouble["paused"] = json!("the node does not answer (fetch failed)");
        trouble["payouts"] = json!(false);
        trouble["payments_to_check"] = json!(1);
        trouble["algorithm"] = Value::Null;
        let page = sections(pool, &reading(trouble, None));
        assert_eq!(value_of(&page, "Pool", "Réseau").value, "inconnu");
        assert_eq!(value_of(&page, "Pool", "Réseau").tone, Tone::Warn);
        assert_eq!(value_of(&page, "Pool", "Preuve de travail").value, "—");
        let work = value_of(&page, "Pool", "Travail donné aux mineurs");
        assert_eq!(work.tone, Tone::Warn);
        assert_eq!(work.remark, "the node does not answer (fetch failed)");
        assert_eq!(value_of(&page, "Paiements", "Paiements").tone, Tone::Warn);
        let check = value_of(&page, "Paiements", "Paiements à vérifier");
        assert_eq!(check.tone, Tone::Bad);
        assert!(check.remark.contains("register.mjs"));

        // Another network than the main one is said in red.
        let mut local = stats.clone();
        local["network"] = json!("nostra-local");
        let page = sections(pool, &reading(local, None));
        assert_eq!(value_of(&page, "Pool", "Réseau").value, "nostra-local");
        assert_eq!(value_of(&page, "Pool", "Réseau").tone, Tone::Bad);
    }

    #[test]
    fn canary_is_read_as_its_pool_answers() {
        let declared = json!({ "pools": [
            { "id": "canary", "kind": "canary-pool", "label": "Canary", "symbol": "CANARY", "algorithm": "Lattice PoW",
              "stats": "/canary/stats", "miner": "/canary/miner/", "port": 3344, "pplnsPort": 3344, "soloPort": 3345, "blockSeconds": 120 },
            { "id": "solo-only", "kind": "canary-pool", "label": "Solo only", "symbol": "CNY",
              "stats": "/canary2/stats", "port": 3345, "pplnsPort": 0, "soloPort": 3345 }
        ] });
        let pools = pools_from(&declared);
        // Both miners' ports are known: the second one is reserved too.
        assert_eq!(
            (pools[0].kind, pools[0].port, pools[0].second_port),
            (Kind::Canary, 3344, Some(3345))
        );
        assert_eq!((pools[1].port, pools[1].second_port), (3345, None));
        assert_eq!(units(&pools[0]), ["xtrapool-relay-canary.service"]);
        let pool = &pools[0];
        let stats = json!({ "pool": "xtrapool-canary", "version": "0.1.1", "network": "mainnet", "fee_percent": 1.0,
            "min_payout": "1.00000000", "confirmations": 110, "payouts": true, "paused": null, "proxy_protocol": true,
            "network_height": 31000, "network_difficulty": 12000000.0, "block_reward": "8.75500000",
            "modes": { "pplns": { "port": 3344, "miners": 3, "workers": 5, "hashrate": 1240.5 },
                       "solo": { "port": 3345, "miners": 1, "workers": 1, "hashrate": 9.5 } },
            "blocks_pending": 2, "blocks_confirmed": 14, "blocks_orphaned": 1,
            "owed": "12.50000000", "pending": "17.33400000", "paid": "120.00000000", "kept": "1.22570000",
            "payments_to_check": 0 });
        let read = reading(stats.clone(), None);
        let line = summary(pool, &read);
        assert_eq!((line.answers, line.height, line.miners), (true, 31000, 4));
        // Both modes added; tickets per second, never H/s.
        assert_eq!(line.power, "1,2 k tickets/s");
        assert_eq!(line.due.as_deref(), Some("12,5 CANARY · 17,334 en attente"));
        let page = sections(pool, &read);
        assert_eq!(
            value_of(&page, "Pool", "Programme").value,
            "xtrapool-canary 0.1.1"
        );
        assert_eq!(
            value_of(&page, "Pool", "Mode PPLNS").value,
            "port 3344 · 1,2 k tickets/s"
        );
        assert_eq!(
            value_of(&page, "Pool", "Mode PPLNS").remark,
            "3 mineur(s), 5 machine(s)"
        );
        assert_eq!(
            value_of(&page, "Pool", "Mode Solo").value,
            "port 3345 · 10 tickets/s"
        );
        assert_eq!(
            value_of(&page, "Pool", "Blocs en attente / confirmés / orphelins").value,
            "2 / 14 / 1"
        );
        assert_eq!(
            value_of(&page, "Pool", "Travail donné aux mineurs").tone,
            Tone::Ok
        );
        assert_eq!(
            value_of(&page, "Pool", "Ligne PROXY (adresse des mineurs)").value,
            "attendue du relais"
        );
        assert!(page[0].rows.iter().all(|r| r.label != "Réseau"));
        assert_eq!(
            value_of(&page, "Réseau", "Difficulté").value,
            "12\u{202f}000\u{202f}000"
        );
        assert_eq!(
            value_of(&page, "Réseau", "Récompense du prochain bloc").value,
            "8,755 CANARY"
        );
        assert_eq!(value_of(&page, "Paiements", "Paiements").tone, Tone::Ok);
        assert_eq!(
            value_of(&page, "Paiements", "Dû aux mineurs").value,
            "12,5 CANARY"
        );
        assert_eq!(
            value_of(&page, "Paiements", "Gardé par la pool (frais)").value,
            "1,2257 CANARY"
        );
        assert_eq!(
            value_of(&page, "Paiements", "Paiements à vérifier").tone,
            Tone::Plain
        );

        // A pool in trouble says so: paused, payouts off, a payment to check, a closed mode,
        // and a chain that is not the main one.
        let mut bad = stats;
        bad["paused"] = json!("the node has no peers connected");
        bad["payouts"] = json!(false);
        bad["payments_to_check"] = json!(1);
        bad["network"] = json!("devnet");
        bad["modes"]["solo"] = json!({ "port": null, "miners": 0, "workers": 0, "hashrate": 0.0 });
        let page = sections(pool, &reading(bad, None));
        let work = value_of(&page, "Pool", "Travail donné aux mineurs");
        assert_eq!(
            (work.tone, work.remark.as_str()),
            (Tone::Warn, "the node has no peers connected")
        );
        assert_eq!(value_of(&page, "Pool", "Mode Solo").value, "fermé");
        assert_eq!(value_of(&page, "Pool", "Réseau").tone, Tone::Bad);
        assert_eq!(value_of(&page, "Paiements", "Paiements").tone, Tone::Warn);
        assert_eq!(
            value_of(&page, "Paiements", "Paiements à vérifier").tone,
            Tone::Bad
        );
        // Nothing answered: an empty line, as for the other pools.
        let silent = Reading {
            stats: Err("no answer".into()),
            service: None,
            stats_from: None,
            service_from: None,
        };
        assert!(!summary(pool, &silent).answers);
    }

    #[test]
    fn fizzy_is_read_as_its_pool_and_node_answer() {
        let pool = &pools_from(&external())[1];
        let both = reading(fizzy_stats(), Some(fizzy_node()));
        let line = summary(pool, &both);
        assert_eq!((line.height, line.miners), (90, 1));
        // Only the algorithm that is mined is named.
        assert_eq!(line.power, "11,2 kH/s RandomX");
        assert_eq!(line.due.as_deref(), Some("0 FZY · 494,66578288 en attente"));
        let page = sections(pool, &both);
        assert_eq!(
            value_of(&page, "Pool", "Programme").value,
            "pool FIZZY 2.1.0"
        );
        assert_eq!(
            value_of(&page, "Pool", "Puissance FIZZYHASH").value,
            "0 H/s"
        );
        // Both difficulties come from the node; the pool only has the one it mines.
        assert_eq!(
            value_of(&page, "Réseau", "Difficulté FIZZYHASH").value,
            "3\u{202f}723\u{202f}419"
        );
        assert_eq!(value_of(&page, "Réseau", "Pairs du nœud").tone, Tone::Warn);
        assert_eq!(value_of(&page, "Paiements", "Paiements").value, "activés");
        assert_eq!(
            value_of(&page, "Paiements", "Déjà payé").value,
            "1\u{202f}927,58714704 FZY"
        );

        let mut paused = fizzy_stats();
        paused["payouts"] = json!(false);
        paused["payout_note"] = json!("wallet locked");
        let page = sections(pool, &reading(paused, None));
        let switch = value_of(&page, "Paiements", "Paiements");
        assert_eq!(
            (switch.value.as_str(), switch.remark.as_str(), switch.tone),
            ("suspendus", "wallet locked", Tone::Warn)
        );
        assert_eq!(
            value_of(&page, "Réseau", "Difficulté RandomX").value,
            "21\u{202f}011\u{202f}223"
        );

        let idle = json!({ "hashrate": { "rx": 0.0, "fizzy": 0.0 } });
        assert_eq!(summary(pool, &reading(idle, None)).power, "0 H/s");
    }

    #[test]
    fn dates_and_durations_read_well() {
        assert_eq!(utc_text(0), "01/01/1970 00:00 UTC");
        assert_eq!(utc_text(1_709_164_799), "28/02/2024 23:59 UTC");
        assert_eq!(utc_text(1_709_164_800), "29/02/2024 00:00 UTC");
        assert_eq!(utc_text(1_797_847_899), "21/12/2026 10:11 UTC");
        assert_eq!(duration_text(59), "0 min");
        assert_eq!(duration_text(3 * 3600 + 12 * 60), "3 h 12 min");
        assert_eq!(duration_text(311_901), "3 j 14 h");
        assert!(valid_payout_every("once a day"));
        for refused in [
            "",
            "Once a day",
            "once/day",
            "every <b>day</b>",
            &"a".repeat(41),
        ] {
            assert!(!valid_payout_every(refused), "{refused}");
        }
    }
}
