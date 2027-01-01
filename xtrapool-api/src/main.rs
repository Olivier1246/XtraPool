//! xtrapool-api: the pool's public figures, every coin in one format, read-only.
//!
//! The service keeps one copy of its documents and renews it once a minute from what the
//! pool's programs already publish on this machine: the list of pools of Miningcore's API,
//! and the statistics of the pools that run beside it. A request from outside is answered
//! from that copy: it never reaches Miningcore, a database, a node or a wallet, whatever
//! its rate. The service only answers `GET`, has no setting that can be changed from
//! outside, and writes nothing.

mod fetch;
mod model;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use model::{Context, Day, Entry};

/// Seconds between two readings of the sources.
const REFRESH_SECS: u64 = 60;
/// How long the documents of a source that stopped answering are still served, with the
/// time of their last reading in `updated_at`.
const KEEP_SECS: u64 = 600;
/// Blocks asked of Miningcore for one pool, to count those of the last 24 hours.
const BLOCKS_ASKED: usize = 100;
/// Pools whose blocks are read in one round, at most.
const MAX_BLOCK_LISTS: usize = 40;

/// Where one document of a pool beside Miningcore is read on this machine.
#[derive(Clone, Debug)]
struct Source {
    url: String,
    /// The `Host` header that program answers to, when it is not its address.
    host: Option<String>,
}

#[derive(Debug)]
struct Settings {
    listen: String,
    /// "https://xtrapool.net"; when absent, https:// and the name miners connect to.
    homepage: Option<String>,
    miningcore: String,
    site_file: PathBuf,
    external_file: PathBuf,
    /// Path of the site (as external.json names it) to where it is read locally.
    sources: BTreeMap<String, Source>,
}

fn settings_from(text: &str) -> Result<Settings, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("settings: {e}"))?;
    let need = |key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| format!("settings: \"{key}\" is missing"))
    };
    let miningcore = need("miningcore")?;
    fetch::split_url(&miningcore)?;
    let homepage = match v.get("homepage").and_then(Value::as_str) {
        None | Some("") => None,
        Some(h) => Some(homepage_checked(h)?),
    };
    let mut sources = BTreeMap::new();
    for (path, source) in v
        .get("sources")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let url = source
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("settings: source {path} has no url"))?;
        fetch::split_url(url)?;
        let host = match source.get("host").and_then(Value::as_str) {
            None => None,
            Some(h) => Some(
                model::host_name(h)
                    .ok_or_else(|| format!("settings: source {path}: host is not a name"))?
                    .to_string(),
            ),
        };
        sources.insert(
            path.clone(),
            Source {
                url: url.to_string(),
                host,
            },
        );
    }
    Ok(Settings {
        listen: need("listen")?,
        homepage,
        miningcore,
        site_file: need("site_file")?.into(),
        external_file: need("external_file")?.into(),
        sources,
    })
}

/// "https://xtrapool.net": a scheme and a host name, nothing else.
fn homepage_checked(homepage: &str) -> Result<String, String> {
    let trimmed = homepage.trim_end_matches('/');
    let host = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .and_then(model::host_name);
    match host {
        Some(_) => Ok(trimmed.to_string()),
        None => Err(format!("settings: homepage {homepage} is not https://NAME")),
    }
}

/// What is served: every body is written once, when the sources are read.
#[derive(Default)]
struct Snapshot {
    list: String,
    docs: BTreeMap<String, String>,
}

/// The documents of one source, and when they were read.
struct Group {
    read_at: u64,
    entries: Vec<Entry>,
}

type Shared = Arc<RwLock<Option<Arc<Snapshot>>>>;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

async fn read_json(path: &std::path::Path) -> Option<Value> {
    let text = tokio::fs::read_to_string(path).await.ok()?;
    serde_json::from_str(&text).ok()
}

/// The pools of the site file: ids of the coins shown.
fn shown_pools(site: &Value) -> BTreeSet<String> {
    site.get("coins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("state").and_then(Value::as_str) == Some("on"))
        .flat_map(|c| {
            c.get("pools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter_map(|p| p.get("id").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

async fn miningcore_group(
    settings: &Settings,
    site: &Value,
    ctx: &Context,
) -> Result<Vec<Entry>, String> {
    let base = settings.miningcore.trim_end_matches('/');
    let pools = fetch::get_json(&format!("{base}/api/pools"), None).await?;
    let shown = shown_pools(site);
    let mut days = BTreeMap::new();
    for id in model::pools_with_a_recent_block(&pools, ctx.now)
        .into_iter()
        .filter(|id| shown.contains(id))
        .take(MAX_BLOCK_LISTS)
    {
        let url = format!("{base}/api/pools/{id}/blocks?page=0&pageSize={BLOCKS_ASKED}");
        let day = match fetch::get_json(&url, None).await {
            Ok(list) => model::blocks_in_a_day(&list, BLOCKS_ASKED, ctx.now),
            Err(_) => Day::Unknown,
        };
        days.insert(id, day);
    }
    Ok(model::miningcore_entries(site, &pools, &days, ctx))
}

async fn source_json(settings: &Settings, path: Option<&str>) -> Result<Value, String> {
    let path = path.ok_or("no path")?;
    let source = settings
        .sources
        .get(path)
        .ok_or_else(|| format!("{path}: not in the settings"))?;
    fetch::get_json(&source.url, source.host.as_deref()).await
}

async fn external_group(
    settings: &Settings,
    ext: &Value,
    ctx: &Context,
) -> Result<Vec<Entry>, String> {
    let path = |key: &str| ext.get(key).and_then(Value::as_str);
    let stats = source_json(settings, path("stats")).await?;
    // The second document only sharpens the figures: the pool is listed without it.
    let second = source_json(settings, path("pool")).await.ok();
    Ok(match ext.get("kind").and_then(Value::as_str) {
        Some("ltr-pool") => model::lataris_entry(ext, &stats, second.as_ref(), ctx)
            .into_iter()
            .collect(),
        Some("fizzy-pool") => model::fizzy_entries(ext, &stats, second.as_ref(), ctx),
        Some("canary-pool") => model::canary_entry(ext, &stats, ctx).into_iter().collect(),
        Some("nostra-pool") => model::nostra_entry(ext, &stats, ctx).into_iter().collect(),
        Some("covenant-pool") => model::covenant_entry(ext, &stats, ctx)
            .into_iter()
            .collect(),
        Some("imoney-pool") => model::imoney_entry(ext, &stats, ctx).into_iter().collect(),
        Some("shear-pool") => model::shear_entry(ext, &stats, ctx).into_iter().collect(),
        _ => Vec::new(),
    })
}

/// Keeps the result of a reading, or what the source said last if that is recent enough.
fn settle(
    groups: &mut BTreeMap<String, Group>,
    key: &str,
    result: Result<Vec<Entry>, String>,
    at: u64,
    failing: &mut BTreeSet<String>,
) {
    match result {
        Ok(entries) => {
            if failing.remove(key) {
                eprintln!("xtrapool-api: {key} answers again");
            }
            groups.insert(
                key.to_string(),
                Group {
                    read_at: at,
                    entries,
                },
            );
        }
        Err(why) => {
            if failing.insert(key.to_string()) {
                eprintln!("xtrapool-api: {key} not read: {why}");
            }
            if groups.get(key).is_some_and(|g| g.read_at + KEEP_SECS < at) {
                groups.remove(key);
            }
        }
    }
}

async fn refresh(
    settings: &Settings,
    groups: &mut BTreeMap<String, Group>,
    failing: &mut BTreeSet<String>,
) -> Snapshot {
    let at = now();
    let site = read_json(&settings.site_file).await.unwrap_or(Value::Null);
    let external = read_json(&settings.external_file)
        .await
        .unwrap_or(Value::Null);
    let host = site
        .get("stratumHost")
        .and_then(Value::as_str)
        .and_then(model::host_name)
        .map(str::to_string);
    let homepage = settings
        .homepage
        .clone()
        .or_else(|| host.as_ref().map(|h| format!("https://{h}")));
    let (Some(host), Some(homepage)) = (host, homepage) else {
        if failing.insert("site".into()) {
            eprintln!(
                "xtrapool-api: {} gives no connection name yet: nothing is published",
                settings.site_file.display()
            );
        }
        groups.clear();
        return snapshot_of(
            &[],
            &Context {
                pool_name: String::new(),
                homepage: String::new(),
                host: String::new(),
                now: at,
            },
        );
    };
    failing.remove("site");
    let pool_name = site
        .get("poolName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| {
            !n.is_empty()
                && n.chars().count() <= 40
                && n.chars().all(|c| c.is_alphanumeric() || " .-_".contains(c))
        })
        .unwrap_or("Mining pool")
        .to_string();
    let ctx = Context {
        pool_name,
        homepage,
        host,
        now: at,
    };

    let result = miningcore_group(settings, &site, &ctx).await;
    settle(groups, "miningcore", result, at, failing);
    // A pool the operator hid in the administration is left out like one taken off the list.
    let listed = model::chosen_pools(&external, &site);
    let mut keys = BTreeSet::from(["miningcore".to_string()]);
    for ext in &listed {
        let Some(id) = ext.get("id").and_then(Value::as_str) else {
            continue;
        };
        let key = format!("beside:{id}");
        let result = external_group(settings, ext, &ctx).await;
        settle(groups, &key, result, at, failing);
        keys.insert(key);
    }
    // A pool taken off the site is taken off the API.
    groups.retain(|key, _| keys.contains(key));

    // Miningcore's coins first, then the pools beside it in the order of their names.
    let mut seen = BTreeSet::new();
    let entries: Vec<Entry> = groups
        .get("miningcore")
        .into_iter()
        .chain(
            groups
                .iter()
                .filter(|(key, _)| key.as_str() != "miningcore")
                .map(|(_, g)| g),
        )
        .flat_map(|g| g.entries.iter())
        .filter(|e| seen.insert(e.id.clone()))
        .cloned()
        .collect();
    snapshot_of(&entries, &ctx)
}

fn snapshot_of(entries: &[Entry], ctx: &Context) -> Snapshot {
    Snapshot {
        list: model::index(entries, ctx).to_string(),
        docs: entries
            .iter()
            .map(|e| (e.id.clone(), e.doc.to_string()))
            .collect(),
    }
}

// ---------------------------------------------------------------- answers

fn answer(status: StatusCode, body: String, max_age: u64) -> Response {
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if let Ok(value) = HeaderValue::from_str(&format!("public, max-age={max_age}")) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    response
}

fn problem(status: StatusCode, message: &str) -> Response {
    let mut response = answer(status, json!({ "error": message }).to_string(), 5);
    if status == StatusCode::SERVICE_UNAVAILABLE {
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
    }
    response
}

async fn about() -> Response {
    answer(
        StatusCode::OK,
        json!({
            "name": "xtrapool-api",
            "version": 1,
            "read_only": true,
            "routes": ["/api/v1/pools", "/api/v1/pool/{id}"],
            "spec": model::SPEC,
            "refreshed_every_seconds": REFRESH_SECS,
        })
        .to_string(),
        3600,
    )
}

async fn list(State(shared): State<Shared>) -> Response {
    match shared.read().await.as_ref() {
        Some(snapshot) => answer(StatusCode::OK, snapshot.list.clone(), REFRESH_SECS),
        None => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "starting: no reading of the pool yet",
        ),
    }
}

async fn one(State(shared): State<Shared>, Path(id): Path<String>) -> Response {
    let guard = shared.read().await;
    let Some(snapshot) = guard.as_ref() else {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "starting: no reading of the pool yet",
        );
    };
    match snapshot.docs.get(&id.to_ascii_lowercase()) {
        Some(doc) => answer(StatusCode::OK, doc.clone(), REFRESH_SECS),
        None => problem(StatusCode::NOT_FOUND, "no such coin: see /api/v1/pools"),
    }
}

async fn unknown() -> Response {
    problem(StatusCode::NOT_FOUND, "no such route: see /api/v1")
}

fn router(shared: Shared) -> Router {
    Router::new()
        .route("/api/v1", get(about))
        .route("/api/v1/", get(about))
        .route("/api/v1/pools", get(list))
        .route("/api/v1/pool/{id}", get(one))
        .fallback(unknown)
        .with_state(shared)
}

fn usage() -> ! {
    eprintln!("usage: xtrapool-api serve SETTINGS.json\n       xtrapool-api check SETTINGS.json");
    std::process::exit(2);
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, path) = match args.as_slice() {
        [command, path] if command == "serve" || command == "check" => (command.as_str(), path),
        _ => usage(),
    };
    let settings = match std::fs::read_to_string(path)
        .map_err(|e| format!("{path}: {e}"))
        .and_then(|t| settings_from(&t))
    {
        Ok(settings) => settings,
        Err(why) => {
            eprintln!("xtrapool-api: {why}");
            std::process::exit(1);
        }
    };
    if command == "check" {
        // One reading, printed: what the service would publish now.
        let snapshot = refresh(&settings, &mut BTreeMap::new(), &mut BTreeSet::new()).await;
        println!("{}", snapshot.list);
        return;
    }
    let listener = match tokio::net::TcpListener::bind(&settings.listen).await {
        Ok(listener) => listener,
        Err(why) => {
            eprintln!("xtrapool-api: cannot listen on {}: {why}", settings.listen);
            std::process::exit(1);
        }
    };
    let shared: Shared = Arc::new(RwLock::new(None));
    let published = shared.clone();
    tokio::spawn(async move {
        let mut groups = BTreeMap::new();
        let mut failing = BTreeSet::new();
        loop {
            let snapshot = refresh(&settings, &mut groups, &mut failing).await;
            *published.write().await = Some(Arc::new(snapshot));
            tokio::time::sleep(Duration::from_secs(REFRESH_SECS)).await;
        }
    });
    let stop = async {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        match term.as_mut() {
            Some(term) => {
                tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            }
            None => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    };
    if let Err(why) = axum::serve(listener, router(shared))
        .with_graceful_shutdown(stop)
        .await
    {
        eprintln!("xtrapool-api: {why}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = r#"{
        "listen": "127.0.0.1:4103", "miningcore": "http://127.0.0.1:4000",
        "site_file": "/var/lib/xtrapool-admin/public/site.json",
        "external_file": "/var/www/xtrapool/external.json",
        "sources": { "/lataris/stats": { "url": "http://127.0.0.1:47351/stats", "host": "localhost" },
                     "/fizzy/stats": { "url": "http://10.8.0.2:8656/pool/stats" } } }"#;

    #[test]
    fn settings_are_read_and_checked() {
        let s = settings_from(SETTINGS).unwrap();
        assert_eq!(s.listen, "127.0.0.1:4103");
        assert_eq!(s.homepage, None);
        assert_eq!(
            s.sources["/lataris/stats"].host.as_deref(),
            Some("localhost")
        );
        assert_eq!(s.sources["/fizzy/stats"].host, None);
        let with = SETTINGS.replacen('{', r#"{ "homepage": "https://xtrapool.net/", "#, 1);
        assert_eq!(
            settings_from(&with).unwrap().homepage.as_deref(),
            Some("https://xtrapool.net")
        );
        for (from, to) in [
            (
                r#""miningcore": "http://127.0.0.1:4000""#,
                r#""miningcore": "https://example.org/""#,
            ),
            (r#""listen": "127.0.0.1:4103","#, ""),
            (
                r#""url": "http://10.8.0.2:8656/pool/stats""#,
                r#""url": "ftp://10.8.0.2/x""#,
            ),
            (r#""host": "localhost""#, r#""host": "a b""#),
        ] {
            assert!(SETTINGS.contains(from), "{from}");
            assert!(settings_from(&SETTINGS.replace(from, to)).is_err(), "{to}");
        }
        let bad_home = SETTINGS.replacen('{', r#"{ "homepage": "javascript:alert(1)", "#, 1);
        assert!(settings_from(&bad_home).is_err());
    }

    #[test]
    fn only_the_pools_of_coins_shown_are_read() {
        let site = json!({ "coins": [
            { "state": "on", "pools": [{ "id": "btc-solo" }, { "id": "btc-pplns" }] },
            { "state": "stopping", "pools": [{ "id": "ltc-pplns" }] },
        ] });
        assert_eq!(
            shown_pools(&site),
            BTreeSet::from(["btc-pplns".to_string(), "btc-solo".to_string()])
        );
        assert!(shown_pools(&json!(null)).is_empty());
    }

    #[test]
    fn a_source_that_stops_answering_is_kept_ten_minutes_then_dropped() {
        let mut groups = BTreeMap::new();
        let mut failing = BTreeSet::new();
        let entry = Entry {
            id: "btc".into(),
            doc: json!({ "coin": "BTC" }),
        };
        settle(
            &mut groups,
            "miningcore",
            Ok(vec![entry]),
            1_000,
            &mut failing,
        );
        assert_eq!(groups["miningcore"].read_at, 1_000);
        settle(
            &mut groups,
            "miningcore",
            Err("down".into()),
            1_000 + KEEP_SECS,
            &mut failing,
        );
        assert_eq!(groups["miningcore"].entries.len(), 1);
        assert!(failing.contains("miningcore"));
        settle(
            &mut groups,
            "miningcore",
            Err("down".into()),
            1_001 + KEEP_SECS,
            &mut failing,
        );
        assert!(groups.is_empty());
        settle(
            &mut groups,
            "miningcore",
            Ok(Vec::new()),
            2_000,
            &mut failing,
        );
        assert!(failing.is_empty());
    }

    async fn body_of(response: Response) -> (StatusCode, Value, String) {
        let status = response.status();
        let cache = response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap(), cache)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn answers_come_from_the_copy_and_from_nowhere_else() {
        let shared: Shared = Arc::new(RwLock::new(None));
        let (status, body, _) = body_of(list(State(shared.clone())).await).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body["error"].as_str().unwrap().contains("starting"));

        let ctx = Context {
            pool_name: "XtraPool".into(),
            homepage: "https://xtrapool.net".into(),
            host: "xtrapool.net".into(),
            now: 1_797_875_161,
        };
        let entries = vec![Entry {
            id: "btc".into(),
            doc: json!({ "coin": "BTC", "pool": { "hashrate": 5, "miners": 1 } }),
        }];
        *shared.write().await = Some(Arc::new(snapshot_of(&entries, &ctx)));

        let (status, body, cache) = body_of(list(State(shared.clone())).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["coins"][0]["stats_url"],
            "https://xtrapool.net/api/v1/pool/btc"
        );
        assert_eq!(cache, "public, max-age=60");
        // The key is not case-sensitive.
        let (status, body, _) = body_of(one(State(shared.clone()), Path("BTC".into())).await).await;
        assert_eq!((status, &body["coin"]), (StatusCode::OK, &json!("BTC")));
        let (status, _, _) =
            body_of(one(State(shared.clone()), Path("../admin".into())).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, body, _) = body_of(about().await).await;
        assert_eq!((status, &body["read_only"]), (StatusCode::OK, &json!(true)));
    }
}
