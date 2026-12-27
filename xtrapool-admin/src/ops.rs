//! Side effects: settings and state files, the read-only database queries, and the
//! apply / health-check / rollback sequence around a Miningcore restart.

use crate::rules::{generate, CoinState, Expected, Model};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn default_listen() -> String {
    "127.0.0.1:4100".into()
}
fn default_api() -> String {
    "http://127.0.0.1:4000".into()
}
/// Miningcore may need up to 90 seconds to get its mining ports back after a restart
/// while miners were connected (measured: 64 s), so the check has to wait longer.
fn default_health_timeout() -> u64 {
    150
}
fn default_pool_name() -> String {
    "XtraPool".into()
}

/// The service's own settings file (JSON).
#[derive(Deserialize, Clone)]
pub struct Settings {
    /// Address to listen on. Keep it on loopback and put an HTTPS proxy in front.
    #[serde(default = "default_listen")]
    pub listen: String,
    /// Argon2id hash produced by `xtrapool-admin hash-password`.
    pub password_hash: String,
    /// Set to true behind HTTPS so the session cookie is never sent in clear.
    #[serde(default)]
    pub cookie_secure: bool,
    /// Operator-maintained Miningcore configuration with every coin enabled.
    pub miningcore_base_config: String,
    /// Configuration file Miningcore actually runs with (generated here).
    pub miningcore_config: String,
    /// Program and arguments that restart Miningcore. Never built from user input.
    pub restart_command: Vec<String>,
    #[serde(default = "default_api")]
    pub miningcore_api: String,
    #[serde(default = "default_health_timeout")]
    pub health_timeout_secs: u64,
    /// Where this service remembers the pool name and the state of each coin.
    pub state_file: String,
    /// Public settings file read by the website.
    pub site_file: String,
    #[serde(default)]
    pub coin_labels: BTreeMap<String, String>,
    #[serde(default = "default_pool_name")]
    pub default_pool_name: String,
    /// Public host name miners connect to, shown on the website (optional: the site
    /// falls back to its own host name).
    #[serde(default)]
    pub stratum_host: Option<String>,
    /// Optional read-only PostgreSQL account for this service. When absent, the
    /// account found in the Miningcore configuration is used.
    #[serde(default)]
    pub database: Option<Database>,
    /// Where the node accesses typed in the administration page are kept. Defaults to
    /// `nodes.json` next to the state file. Contains RPC passwords.
    #[serde(default)]
    pub nodes_file: Option<String>,
    /// Where the pools of the coins added from the administration page are kept. Defaults
    /// to `pools.json` next to the state file.
    #[serde(default)]
    pub pools_file: Option<String>,
    /// Miningcore's list of coin definitions.
    #[serde(default = "default_coins_file")]
    pub coins_file: String,
    /// Where the coins defined from the administration page are kept. Defaults to
    /// `coins.custom.json` next to the configuration generated for Miningcore, which must
    /// be able to read it.
    #[serde(default)]
    pub custom_coins_file: Option<String>,
    /// PKCS#12 file (certificate and private key) of the encrypted mining ports. Default:
    /// `stratum-tls.pfx` next to the configuration generated for Miningcore, which must
    /// be able to read it.
    #[serde(default)]
    pub stratum_tls_pfx: Option<String>,
    /// PostgreSQL account allowed to suspend and resume the payments (the operator
    /// function of Miningcore's payout control, and nothing else). Without it the page
    /// shows the state of the payments but cannot change it.
    #[serde(default)]
    pub payout_database: Option<Database>,
    /// Miningcore's log file. Default: the one its reference configuration names
    /// (`logging.logBaseDirectory` and `logging.logFile`).
    #[serde(default)]
    pub miningcore_log: Option<String>,
    /// The list of the pools that run beside Miningcore (Lataris, FIZZY), written by the
    /// installer for the website. Read only; a missing file means no such pool.
    #[serde(default = "default_external_file")]
    pub external_file: String,
    /// The settings of the public API, written by the installer: where each of those
    /// pools is read on this machine. Read only.
    #[serde(default = "default_api_settings")]
    pub api_settings: String,
}

fn default_external_file() -> String {
    "/var/www/xtrapool/external.json".into()
}
fn default_api_settings() -> String {
    "/etc/xtrapool/api.json".into()
}

fn default_coins_file() -> String {
    "/opt/miningcore/coins.json".into()
}

/// PostgreSQL account used for the read-only queries of this service.
#[derive(Deserialize, Clone)]
pub struct Database {
    #[serde(default = "default_db_host")]
    pub host: String,
    #[serde(default = "default_db_port")]
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub password: Option<String>,
    pub database: String,
}

fn default_db_host() -> String {
    "127.0.0.1".into()
}
fn default_db_port() -> u16 {
    5432
}

impl Settings {
    pub fn load(path: &str) -> Result<Settings, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("lecture de {path} : {e}"))?;
        let settings: Settings =
            serde_json::from_str(&text).map_err(|e| format!("{path} invalide : {e}"))?;
        if settings.restart_command.is_empty() {
            return Err("restart_command est vide".into());
        }
        if !settings.password_hash.starts_with("$argon2") {
            return Err("password_hash n'est pas un hachage Argon2".into());
        }
        api_authority(&settings.miningcore_api)?;
        Ok(settings)
    }

    /// Display name of a coin: the one set in the settings, else the one recorded when
    /// the coin was added from the page, else its identifier with a capital.
    pub fn label(&self, model: &Model, coin: &str) -> String {
        self.coin_labels
            .get(coin)
            .or_else(|| model.labels.get(coin))
            .cloned()
            .unwrap_or_else(|| {
                let mut chars = coin.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
    }
}

/// What the operator last applied.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct State {
    #[serde(rename = "poolName")]
    pub pool_name: String,
    /// Host name shown to miners, when the operator set one from the page. Without it
    /// the site shows `stratum_host` of the settings file.
    #[serde(
        rename = "stratumHost",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub stratum_host: Option<String>,
    pub coins: BTreeMap<String, CoinState>,
    /// What the operator chose for the pools that run beside Miningcore, by pool id. A
    /// pool without an entry is shown, with the values the installer wrote.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external: BTreeMap<String, ExternalChoice>,
    /// The message the operator wrote for the news ticker of the website.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<Notice>,
    /// E-mail address of the operator, shown in the footer of the website.
    #[serde(
        rename = "contactEmail",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub contact_email: Option<String>,
    /// Links shown on the page of each coin of the website, by coin (or by the id of a pool
    /// that runs beside Miningcore). An entry, even empty, is what the operator applied.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, CoinLinks>,
}

/// The project's website, a block explorer and its source code, for one coin.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct CoinLinks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explorer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl CoinLinks {
    pub fn is_empty(&self) -> bool {
        self.website.is_none() && self.explorer.is_none() && self.source.is_none()
    }
}

/// An address fit for a link of the website: `https://`, a host name with a dot, then at
/// most a path; 200 characters, no space, quote, bracket or brace.
pub fn valid_link(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    text.len() <= 200
        && host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && rest[host.len()..]
            .chars()
            .all(|c| c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c))
}

/// An e-mail address plain enough to be shown and put in a `mailto:` link: letters,
/// digits and `. _ % + -` before the `@`, a host name with a dot after it, 254 characters
/// at most. Not a check that the mailbox exists.
pub fn valid_email(text: &str) -> bool {
    let Some((local, host)) = text.split_once('@') else {
        return false;
    };
    let plain = |c: char, extra: &str| c.is_ascii_alphanumeric() || extra.contains(c);
    text.len() <= 254
        && (1..=64).contains(&local.len())
        && local.chars().all(|c| plain(c, "._%+-"))
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && host.contains('.')
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label.chars().all(|c| plain(c, "-"))
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// A message of the operator in the news ticker of the website.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Notice {
    /// Given to the website. Unticked, the text stays here for a later use.
    pub shown: bool,
    pub text: String,
    #[serde(default)]
    pub level: NoticeLevel,
    /// Unix time after which the website stops showing it. None: until it is unticked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoticeLevel {
    #[default]
    Info,
    Warn,
}

pub const NOTICE_MAX_CHARS: usize = 200;

/// One line of plain text, 1 to 200 characters.
pub fn valid_notice_text(text: &str) -> bool {
    (1..=NOTICE_MAX_CHARS).contains(&text.chars().count()) && !text.chars().any(char::is_control)
}

impl Notice {
    /// Whether the website is to show it at `now` (Unix seconds).
    pub fn live(&self, now: u64) -> bool {
        self.shown && self.until.is_none_or(|until| until > now)
    }
}

/// The operator's choices for one pool that runs beside Miningcore. They only change what
/// the website and the public API say: the pool itself keeps running as it is.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct ExternalChoice {
    /// Listed on the website and in the public API.
    pub shown: bool,
    /// What the website announces for the payments, in place of the installer's values.
    #[serde(
        rename = "payoutEvery",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub payout_every: Option<String>,
    #[serde(rename = "minPayout", default, skip_serializing_if = "Option::is_none")]
    pub min_payout: Option<f64>,
    #[serde(
        rename = "maturityBlocks",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub maturity_blocks: Option<u64>,
}

impl Default for ExternalChoice {
    fn default() -> Self {
        ExternalChoice {
            shown: true,
            payout_every: None,
            min_payout: None,
            maturity_blocks: None,
        }
    }
}

impl State {
    /// The host name the public site gives miners to connect to.
    pub fn shown_stratum_host(&self, settings: &Settings) -> Option<String> {
        self.stratum_host
            .clone()
            .or_else(|| settings.stratum_host.clone())
    }
}

/// Base configuration and the model derived from it.
pub fn load_base(settings: &Settings) -> Result<(Value, Model), String> {
    let path = &settings.miningcore_base_config;
    let text = std::fs::read_to_string(path).map_err(|e| format!("lecture de {path} : {e}"))?;
    let mut base: Value = serde_json::from_str(&crate::rules::strip_json_comments(&text))
        .map_err(|e| format!("{path} n'est pas un JSON valide : {e}"))?;
    // Coins added from the administration page come after those of the reference file.
    let added = crate::coins::load_added(settings)?;
    crate::coins::merge_added(&mut base, &added.pools)?;
    // A pool of a coin defined from the page needs Miningcore to read that definition.
    crate::define::attach(&mut base, settings)?;
    let mut model = Model::from_base(&base)?;
    model.labels = added.labels;
    Ok((base, model))
}

/// Saved state, completed with any coin that appeared in the base configuration
/// since (new coins start active) and trimmed of coins that left it.
pub fn load_state(settings: &Settings, model: &Model) -> Result<State, String> {
    let mut state = match std::fs::read_to_string(&settings.state_file) {
        Ok(text) => serde_json::from_str::<State>(&text)
            .map_err(|e| format!("{} invalide : {e}", settings.state_file))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => State {
            pool_name: settings.default_pool_name.clone(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        },
        Err(e) => return Err(format!("lecture de {} : {e}", settings.state_file)),
    };
    state.coins.retain(|coin, _| model.coins.contains(coin));
    for coin in &model.coins {
        state.coins.entry(coin.clone()).or_insert(CoinState::On);
    }
    Ok(state)
}

/// Writes through a temporary file and a rename, so a reader never sees half a file.
pub fn write_atomic(path: &str, contents: &str) -> Result<(), String> {
    let target = Path::new(path);
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("chemin de fichier invalide")?;
    let tmp = target.with_file_name(format!(".{name}.tmp"));
    std::fs::write(&tmp, contents).map_err(|e| format!("écriture de {} : {e}", tmp.display()))?;
    std::fs::rename(&tmp, target).map_err(|e| format!("remplacement de {path} : {e}"))
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Public file for the website: pool name, which coins are listed, and for each pool
/// whether it can be mined directly, through a parent pool, or not at all right now.
/// It holds nothing secret: only what the website shows anyway.
pub fn site_json(settings: &Settings, model: &Model, state: &State) -> String {
    site_json_at(settings, model, state, payouts_flag(settings), unix_now())
}

// What is known of Miningcore's payout switch: 0 not read yet, 1 payments run, 2 suspended.
static PAYOUTS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Records what the payout switch of Miningcore was just read as, for the website's file.
pub fn set_payouts_flag(paused: bool) {
    PAYOUTS.store(
        if paused { 2 } else { 1 },
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// What the website's file on disk says of the payout switch, if it says anything.
pub fn site_payouts_flag(settings: &Settings) -> Option<bool> {
    let text = std::fs::read_to_string(&settings.site_file).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["payoutsPaused"].as_bool()
}

/// The payout switch as last read; before any reading, what the file on disk already says,
/// so that rewriting the file never drops what a miner is being told.
pub fn payouts_flag(settings: &Settings) -> Option<bool> {
    match PAYOUTS.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => site_payouts_flag(settings),
    }
}

/// `site_json` with the two things it does not find in the state: whether Miningcore's
/// payments are suspended (None: not known, the key is left out) and the time.
pub fn site_json_at(
    settings: &Settings,
    model: &Model,
    state: &State,
    payouts_paused: Option<bool>,
    now: u64,
) -> String {
    let coins: Vec<Value> = model
        .coins
        .iter()
        .map(|coin| {
            let pools: Vec<Value> = model
                .pools_of(coin)
                .map(|pool| {
                    let own = model.effective(pool, &state.coins).ok();
                    // An auxiliary pool is mined through its parent while the parent
                    // is merged-mining; it has no port of its own.
                    let via = model.parent_of(&pool.id).filter(|parent| {
                        model.effective(parent, &state.coins).map(|e| e.merged).unwrap_or(false)
                    });
                    json!({
                        "id": pool.id,
                        "scheme": pool.scheme,
                        "directSolo": pool.direct_solo,
                        "stratum": own.map(|e| e.stratum).unwrap_or(false),
                        "ports": if own.map(|e| e.stratum).unwrap_or(false) {
                            pool.ports.iter().map(|(_, port)| *port).collect::<Vec<u16>>()
                        } else {
                            Vec::new()
                        },
                        "mergedWith": if own.map(|e| e.merged).unwrap_or(false) { pool.merged_aux.clone() } else { None },
                        "mergedParam": if own.map(|e| e.merged).unwrap_or(false) { pool.merged_param.clone() } else { None },
                        "minedVia": via.map(|parent| parent.id.clone()),
                    })
                })
                .collect();
            json!({
                "coin": coin,
                "label": settings.label(model, coin),
                "state": state.coins[coin],
                "pools": pools,
            })
        })
        .collect();
    let mut doc = json!({
        "poolName": state.pool_name,
        "stratumHost": state.shown_stratum_host(settings),
        "tlsFingerprint": crate::tls::fingerprint(settings),
        "updated": unix_now(),
        "coins": coins,
        // Pools beside Miningcore: only what the operator changed from the page.
        "external": state.external,
    });
    // The news ticker of the website: the operator's message while it is to be shown, and
    // whether the payments of the pools Miningcore serves are suspended.
    if let Some(notice) = state.notice.as_ref().filter(|n| n.live(now)) {
        doc["notice"] =
            json!({ "text": notice.text, "level": notice.level, "until": notice.until });
    }
    let links: BTreeMap<&String, &CoinLinks> =
        state.links.iter().filter(|(_, l)| !l.is_empty()).collect();
    if !links.is_empty() {
        doc["links"] = json!(links);
    }
    if let Some(email) = &state.contact_email {
        doc["contactEmail"] = json!(email);
    }
    if let Some(paused) = payouts_paused {
        doc["payoutsPaused"] = json!(paused);
    }
    serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n"
}

/// Saves a state that leaves Miningcore's configuration as it is (a choice about a pool
/// beside Miningcore): the state file, then the website's file. Nothing is restarted.
pub fn save_site_only(settings: &Settings, model: &Model, wanted: &State) -> Result<(), String> {
    let state_text = serde_json::to_string_pretty(wanted).unwrap_or_default() + "\n";
    write_atomic(&settings.state_file, &state_text)
        .and_then(|_| write_atomic(&settings.site_file, &site_json(settings, model, wanted)))
}

pub fn config_text(config: &Value) -> String {
    serde_json::to_string_pretty(config).unwrap_or_default() + "\n"
}

// ---------------------------------------------------------------- database

/// What is still owed for a draining coin.
#[derive(Clone, Debug, Default)]
pub struct DrainInfo {
    pub pending_blocks: i64,
    pub payable_balances: i64,
    /// Sum of balances below the minimum payment: they never pay out by themselves.
    pub dust: Vec<(String, String)>,
}

impl DrainInfo {
    pub fn complete(&self) -> bool {
        self.pending_blocks == 0 && self.payable_balances == 0
    }
}

pub fn pg_config(own: Option<&Database>, base: &Value) -> Result<tokio_postgres::Config, String> {
    let mut config = tokio_postgres::Config::new();
    config
        .connect_timeout(Duration::from_secs(5))
        .application_name("xtrapool-admin");
    if let Some(db) = own {
        config
            .host(&db.host)
            .port(db.port)
            .user(&db.user)
            .dbname(&db.database);
        if let Some(password) = &db.password {
            config.password(password);
        }
        return Ok(config);
    }
    let pg = base
        .get("persistence")
        .and_then(|p| p.get("postgres"))
        .ok_or("persistence.postgres absent de la configuration de base")?;
    let text = |key: &str| pg.get(key).and_then(Value::as_str).map(str::to_string);
    config
        .host(text("host").as_deref().unwrap_or("127.0.0.1"))
        .port(pg.get("port").and_then(Value::as_u64).unwrap_or(5432) as u16)
        .user(
            text("user")
                .as_deref()
                .ok_or("persistence.postgres.user absent")?,
        )
        .dbname(
            text("database")
                .as_deref()
                .ok_or("persistence.postgres.database absent")?,
        );
    if let Some(password) = text("password") {
        config.password(password);
    }
    Ok(config)
}

/// Reads, without writing anything, what the pool still owes for one coin.
/// Direct SOLO pools are skipped: the block already paid the miner.
pub async fn drain_info(
    own: Option<&Database>,
    base: &Value,
    model: &Model,
    coin: &str,
) -> Result<DrainInfo, String> {
    let config = pg_config(own, base)?;
    let work = async {
        let (client, connection) = config
            .connect(tokio_postgres::NoTls)
            .await
            .map_err(|e| format!("connexion à la base : {e}"))?;
        let driver = tokio::spawn(connection);
        let mut info = DrainInfo::default();
        for pool in model.pools_of(coin).filter(|p| !p.direct_solo) {
            let row = client
                .query_one(
                    "SELECT count(*) FROM blocks WHERE poolid = $1 AND status = 'pending'",
                    &[&pool.id],
                )
                .await
                .map_err(|e| format!("lecture des blocs : {e}"))?;
            info.pending_blocks += row.get::<_, i64>(0);
            let row = client
                .query_one(
                    "SELECT count(*) FILTER (WHERE amount >= ($2::text)::numeric), \
                            coalesce(sum(amount) FILTER (WHERE amount > 0 AND amount < ($2::text)::numeric), 0)::text \
                     FROM balances WHERE poolid = $1",
                    &[&pool.id, &pool.min_payment],
                )
                .await
                .map_err(|e| format!("lecture des soldes : {e}"))?;
            info.payable_balances += row.get::<_, i64>(0);
            let dust: String = row.get(1);
            if dust.trim_end_matches('0').trim_end_matches('.') != "0" && dust != "0" {
                info.dust.push((pool.id.clone(), dust));
            }
        }
        drop(client);
        let _ = driver.await;
        Ok::<DrainInfo, String>(info)
    };
    tokio::time::timeout(Duration::from_secs(10), work)
        .await
        .map_err(|_| "la base n'a pas répondu en 10 s".to_string())?
}

// ---------------------------------------------------------------- Miningcore

/// `host:port` of a plain `http://host:port` address. The Miningcore API is only
/// ever reached on loopback, so nothing else is supported.
pub fn api_authority(api: &str) -> Result<&str, String> {
    let rest = api
        .strip_prefix("http://")
        .ok_or("miningcore_api doit commencer par http:// (accès local uniquement)")?;
    let authority = rest.trim_end_matches('/');
    if authority.is_empty() || authority.contains('/') || !authority.contains(':') {
        return Err("miningcore_api doit avoir la forme http://hôte:port".into());
    }
    Ok(authority)
}

/// Splits a raw HTTP/1.1 response into status code and decoded body. Handles the two
/// framings Miningcore's web server uses: `Content-Length` and chunked.
pub fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("réponse HTTP incomplète")?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| "en-têtes HTTP illisibles")?;
    let mut body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or("ligne d'état HTTP illisible")?;
    let chunked = lines.any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    if !chunked {
        return Ok((status, body.to_vec()));
    }
    let mut decoded = Vec::new();
    loop {
        let end = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("bloc HTTP tronqué")?;
        let size_text =
            std::str::from_utf8(&body[..end]).map_err(|_| "taille de bloc illisible")?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "taille de bloc illisible")?;
        body = &body[end + 2..];
        if size == 0 {
            return Ok((status, decoded));
        }
        if body.len() < size + 2 {
            return Err("bloc HTTP tronqué".into());
        }
        decoded.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

/// Minimal `GET` on the local Miningcore API. A full HTTP client would pull in far
/// more code than this one loopback request justifies.
pub async fn api_get(settings: &Settings, path: &str) -> Result<Value, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let authority = api_authority(&settings.miningcore_api)?;
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(authority)
            .await
            .map_err(|e| format!("API Miningcore injoignable : {e}"))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("envoi à l'API : {e}"))?;
        let mut raw = Vec::new();
        // Bounded read: the pool list is a few kilobytes.
        stream
            .take(4 * 1024 * 1024)
            .read_to_end(&mut raw)
            .await
            .map_err(|e| format!("lecture de l'API : {e}"))?;
        Ok::<Vec<u8>, String>(raw)
    };
    let raw = tokio::time::timeout(Duration::from_secs(3), exchange)
        .await
        .map_err(|_| "l'API Miningcore n'a pas répondu en 3 s".to_string())??;
    let (status, body) = parse_http_response(&raw)?;
    if status != 200 {
        return Err(format!("l'API Miningcore a répondu {status}"));
    }
    serde_json::from_slice(&body).map_err(|e| format!("réponse de l'API illisible : {e}"))
}

/// Pool ids Miningcore currently serves on its public API.
pub async fn api_pools(settings: &Settings) -> Result<BTreeSet<String>, String> {
    let body = api_get(settings, "/api/pools").await?;
    Ok(body
        .get("pools")
        .and_then(Value::as_array)
        .map(|pools| {
            pools
                .iter()
                .filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

pub async fn port_open(listen: &str, port: u16) -> bool {
    let host = match listen {
        "*" | "0.0.0.0" | "" => "127.0.0.1",
        "::" | "[::]" => "::1",
        other => other,
    };
    matches!(
        tokio::time::timeout(
            Duration::from_secs(1),
            tokio::net::TcpStream::connect((host, port))
        )
        .await,
        Ok(Ok(_))
    )
}

/// One health probe: the API lists exactly the expected pools and every expected
/// mining port accepts a connection.
async fn healthy(settings: &Settings, expected: &Expected) -> Result<(), String> {
    let want: BTreeSet<String> = expected.enabled_pools.iter().cloned().collect();
    let have = api_pools(settings).await?;
    if have != want {
        return Err(format!("pools servies {have:?}, attendues {want:?}"));
    }
    for (listen, port) in &expected.stratum_ports {
        if !port_open(listen, *port).await {
            return Err(format!("le port de minage {port} n'est pas ouvert"));
        }
    }
    Ok(())
}

async fn wait_healthy(settings: &Settings, expected: &Expected) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(settings.health_timeout_secs);
    loop {
        let last = match healthy(settings, expected).await {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        if Instant::now() >= deadline {
            return Err(format!("{last} (après {} s)", settings.health_timeout_secs));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn restart(settings: &Settings) -> Result<(), String> {
    let (program, args) = settings
        .restart_command
        .split_first()
        .ok_or("restart_command est vide")?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), command.output())
        .await
        .map_err(|_| "la commande de redémarrage n'a pas rendu la main en 120 s".to_string())?
        .map_err(|e| format!("lancement de {program} : {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    // What the command says is the only clue the administrator gets (a refused
    // permission, a unit that does not exist): show its first line.
    let said = String::from_utf8_lossy(&output.stderr);
    let reason: String = said
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .trim_end_matches('.')
        .chars()
        .take(200)
        .collect();
    Err(if reason.is_empty() {
        format!("la commande de redémarrage a échoué ({})", output.status)
    } else {
        format!(
            "la commande de redémarrage a échoué ({}) : {reason}",
            output.status
        )
    })
}

/// Restarts Miningcore on the configuration in place, on the administrator's request,
/// then waits until it serves what that configuration declares.
pub async fn restart_only(settings: &Settings, expected: &Expected) -> Outcome {
    let started = Instant::now();
    let mut out = Outcome::default();
    match restart(settings).await {
        Err(e) => out.steps.push(format!("Redémarrage refusé : {e}.")),
        Ok(()) => {
            out.restarted = true;
            match wait_healthy(settings, expected).await {
                Ok(()) => {
                    out.ok = true;
                    out.steps.push(format!(
                        "Miningcore redémarré : {} pool(s) servie(s), {} port(s) de minage ouvert(s).",
                        expected.enabled_pools.len(),
                        expected.stratum_ports.len()
                    ));
                }
                Err(e) => out.steps.push(format!(
                    "Miningcore a été relancé mais ne sert pas ce qui est attendu : {e}. Sa configuration n'a pas été modifiée ; voir son journal."
                )),
            }
        }
    }
    out.seconds = started.elapsed().as_secs_f64();
    out
}

/// Result of an apply, in the order things happened.
#[derive(Debug, Default)]
pub struct Outcome {
    pub ok: bool,
    pub restarted: bool,
    pub rolled_back: bool,
    pub seconds: f64,
    pub steps: Vec<String>,
}

/// Waits until Miningcore's API no longer answers, once its configuration was removed.
async fn wait_stopped(settings: &Settings) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if api_pools(settings).await.is_err() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("Miningcore répond encore après 30 s".into());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Applies a new state.
///
/// 1. generate the configuration; if the file on disk is already identical, only the
///    state and the public site file are written (a pool rename needs no restart);
/// 2. otherwise keep the current file as `<config>.previous`, write the new one,
///    restart Miningcore and wait until it serves exactly what is expected;
/// 3. if it does not, put the previous file back, restart again, and leave the saved
///    state untouched.
pub async fn apply(
    settings: &Settings,
    base: &Value,
    model: &Model,
    previous: &State,
    wanted: &State,
) -> Outcome {
    let before = Target {
        base,
        model,
        state: previous,
    };
    let after = Target {
        base,
        model,
        state: wanted,
    };
    apply_change(settings, &before, &after).await
}

/// A reference configuration, the pools it declares and the state of its coins.
pub struct Target<'a> {
    pub base: &'a Value,
    pub model: &'a Model,
    pub state: &'a State,
}

/// Same as `apply`, for a change that also alters the reference configuration (a coin
/// added from the page): going back means returning to `before`, pools included.
pub async fn apply_change(settings: &Settings, before: &Target<'_>, after: &Target<'_>) -> Outcome {
    let started = Instant::now();
    let mut out = Outcome::default();
    let finish = |mut out: Outcome| {
        out.seconds = started.elapsed().as_secs_f64();
        out
    };
    let (base, model, wanted) = (after.base, after.model, after.state);

    if model.pools.is_empty() {
        // No coin declared (new installation, or the last coin was just removed): there
        // is nothing for Miningcore to run. If it still has a configuration, take it away
        // and stop it; then keep the name of the pool and the website file.
        if let Ok(text) = std::fs::read_to_string(&settings.miningcore_config) {
            let previous_path = format!("{}.previous", settings.miningcore_config);
            let removed = write_atomic(&previous_path, &text).and_then(|_| {
                std::fs::remove_file(&settings.miningcore_config).map_err(|e| e.to_string())
            });
            if let Err(e) = removed {
                out.steps.push(format!(
                    "Retrait de la configuration de Miningcore impossible : {e}. Rien n'a été changé."
                ));
                return finish(out);
            }
            out.steps
                .push("Configuration de Miningcore retirée : plus aucune monnaie.".into());
            out.restarted = true;
            let stopped = match restart(settings).await {
                Ok(()) => wait_stopped(settings).await,
                Err(e) => Err(e),
            };
            match stopped {
                Ok(()) => out.steps.push("Miningcore est à l'arrêt.".into()),
                Err(e) => {
                    out.steps
                        .push(format!("Arrêt de Miningcore non constaté : {e}."));
                    out.rolled_back = true;
                    match write_atomic(&settings.miningcore_config, &text) {
                        Ok(()) => {
                            out.steps.push("Configuration précédente rétablie.".into());
                            let back =
                                match generate(before.base, before.model, &before.state.coins) {
                                    Ok((_, expected)) => match restart(settings).await {
                                        Ok(()) => wait_healthy(settings, &expected).await,
                                        Err(e) => Err(e),
                                    },
                                    Err(e) => Err(e),
                                };
                            match back {
                                Ok(()) => out.steps.push("Miningcore est revenu à l'état précédent.".into()),
                                Err(e) => out.steps.push(format!(
                                    "Miningcore n'est PAS revenu à l'état précédent : {e}. Intervention manuelle nécessaire."
                                )),
                            }
                        }
                        Err(e) => out.steps.push(format!(
                            "Retour arrière impossible : {e}. Intervention manuelle nécessaire."
                        )),
                    }
                    return finish(out);
                }
            }
        }
        let state_text = serde_json::to_string_pretty(wanted).unwrap_or_default() + "\n";
        match write_atomic(&settings.state_file, &state_text)
            .and_then(|_| write_atomic(&settings.site_file, &site_json(settings, model, wanted)))
        {
            Ok(()) => {
                out.steps
                    .push("État et réglages du site enregistrés.".into());
                out.ok = true;
            }
            Err(e) => out
                .steps
                .push(format!("Enregistrement de l'état impossible : {e}.")),
        }
        return finish(out);
    }

    let (config, expected) = match generate(base, model, &wanted.coins) {
        Ok(v) => v,
        Err(e) => {
            out.steps.push(format!("Refusé : {e}."));
            return finish(out);
        }
    };
    let new_text = config_text(&config);
    let current_text = std::fs::read_to_string(&settings.miningcore_config).ok();
    let save = |out: &mut Outcome| -> bool {
        let state_text = serde_json::to_string_pretty(wanted).unwrap_or_default() + "\n";
        let saved = write_atomic(&settings.state_file, &state_text)
            .and_then(|_| write_atomic(&settings.site_file, &site_json(settings, model, wanted)));
        match saved {
            Ok(()) => {
                out.steps
                    .push("État et réglages du site enregistrés.".into());
                true
            }
            Err(e) => {
                out.steps
                    .push(format!("Enregistrement de l'état impossible : {e}."));
                false
            }
        }
    };

    if current_text.as_deref() == Some(new_text.as_str()) {
        out.steps
            .push("Configuration Miningcore inchangée : pas de redémarrage.".into());
        out.ok = save(&mut out);
        return finish(out);
    }

    let previous_path = format!("{}.previous", settings.miningcore_config);
    if let Some(text) = &current_text {
        if let Err(e) = write_atomic(&previous_path, text) {
            out.steps.push(format!(
                "Sauvegarde de la configuration impossible : {e}. Rien n'a été changé."
            ));
            return finish(out);
        }
    }
    if let Err(e) = write_atomic(&settings.miningcore_config, &new_text) {
        out.steps.push(format!(
            "Écriture de la configuration impossible : {e}. Rien n'a été changé."
        ));
        return finish(out);
    }
    out.steps.push("Nouvelle configuration écrite.".into());

    out.restarted = true;
    let result = match restart(settings).await {
        Ok(()) => wait_healthy(settings, &expected).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => {
            out.steps.push(format!(
                "Miningcore redémarré : {} pool(s) servie(s), {} port(s) de minage ouvert(s).",
                expected.enabled_pools.len(),
                expected.stratum_ports.len()
            ));
            out.ok = save(&mut out);
            finish(out)
        }
        Err(e) => {
            out.steps.push(format!("Échec après redémarrage : {e}."));
            out.rolled_back = true;
            let Some(text) = current_text else {
                // Miningcore had no configuration before (first coin of a new
                // installation): take the refused one away, so that it is not left
                // running pools this service does not know about.
                match std::fs::remove_file(&settings.miningcore_config) {
                    Ok(()) => {
                        out.steps.push("Configuration refusée retirée (il n'y en avait aucune avant).".into());
                        match restart(settings).await {
                            Ok(()) => out.steps.push("Miningcore relancé sans configuration : il reste à l'arrêt, comme avant.".into()),
                            Err(e) => out.steps.push(format!("Relance de Miningcore : {e}. Sans configuration, il ne mine rien.")),
                        }
                    }
                    Err(e) => out.steps.push(format!(
                        "Retrait de la configuration refusée impossible : {e}. Intervention manuelle nécessaire."
                    )),
                }
                return finish(out);
            };
            if let Err(e) = write_atomic(&settings.miningcore_config, &text) {
                out.steps.push(format!(
                    "Retour arrière impossible : {e}. Intervention manuelle nécessaire."
                ));
                return finish(out);
            }
            out.steps.push("Configuration précédente rétablie.".into());
            let back = match generate(before.base, before.model, &before.state.coins) {
                Ok((_, expected_before)) => match restart(settings).await {
                    Ok(()) => wait_healthy(settings, &expected_before).await,
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            };
            match back {
                Ok(()) => out.steps.push("Miningcore est revenu à l'état précédent.".into()),
                Err(e) => out.steps.push(format!(
                    "Miningcore n'est PAS revenu à l'état précédent : {e}. Intervention manuelle nécessaire."
                )),
            }
            finish(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_address_must_be_plain_local_http() {
        assert_eq!(api_authority("http://127.0.0.1:4000"), Ok("127.0.0.1:4000"));
        assert_eq!(
            api_authority("http://127.0.0.1:4000/"),
            Ok("127.0.0.1:4000")
        );
        assert!(api_authority("https://pool.example:443").is_err());
        assert!(api_authority("http://127.0.0.1").is_err());
        assert!(api_authority("http://127.0.0.1:4000/api").is_err());
    }

    #[test]
    fn response_with_content_length() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 12\r\n\r\n{\"pools\":[]}";
        assert_eq!(
            parse_http_response(raw),
            Ok((200, b"{\"pools\":[]}".to_vec()))
        );
    }

    #[test]
    fn chunked_response_is_reassembled() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"poo\r\n7;x=1\r\nls\":[]}\r\n0\r\n\r\n";
        assert_eq!(
            parse_http_response(raw),
            Ok((200, b"{\"pools\":[]}".to_vec()))
        );
    }

    #[test]
    fn broken_responses_are_refused() {
        assert!(parse_http_response(b"HTTP/1.1 200 OK\r\n").is_err());
        assert!(parse_http_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc"
        )
        .is_err());
        assert_eq!(
            parse_http_response(b"HTTP/1.1 503 Busy\r\n\r\n").map(|r| r.0),
            Ok(503)
        );
    }

    #[test]
    fn drain_is_complete_only_when_nothing_is_owed() {
        let mut info = DrainInfo::default();
        assert!(info.complete());
        info.dust.push(("btc-pplns".into(), "0.0004".into()));
        assert!(
            info.complete(),
            "dust below the minimum payment never pays by itself"
        );
        info.payable_balances = 1;
        assert!(!info.complete());
        info.payable_balances = 0;
        info.pending_blocks = 2;
        assert!(!info.complete());
    }
}
