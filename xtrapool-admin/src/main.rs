//! xtrapool-admin — administration page for a Miningcore-based pool.
//!
//! `xtrapool-admin serve SETTINGS.json`   run the service
//! `xtrapool-admin hash-password`         read a password on stdin, print its hash
//!
//! The service listens on loopback, behind an HTTPS reverse proxy. It never talks
//! to miners and never touches wallets: it edits the Miningcore configuration,
//! restarts Miningcore, checks the result and rolls back when the check fails.

mod coins;
mod define;
mod external;
mod kaspa;
mod live;
mod nodes;
mod ops;
mod rules;
mod tls;
mod zecnero;

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Form, Path, Query, Request, State as AxumState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use nodes::Family;
use ops::{CoinLinks, DrainInfo, ExternalChoice, Notice, NoticeLevel, Outcome, Settings, State};
use rules::{next_state, CoinState, Model};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

const SESSION_COOKIE: &str = "xp_admin";
const SESSION_LIFETIME: Duration = Duration::from_secs(8 * 3600);
const LOGIN_WINDOW: Duration = Duration::from_secs(300);
const LOGIN_MAX_FAILURES: usize = 5;

struct Session {
    csrf: String,
    expires: Instant,
}

struct App {
    settings: Settings,
    sessions: Mutex<HashMap<String, Session>>,
    login_failures: Mutex<Vec<Instant>>,
    /// One apply at a time: two overlapping restarts would fight each other.
    apply_lock: tokio::sync::Mutex<()>,
}

type Shared = Arc<App>;

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Section of the side menu a page belongs to, from its title.
fn section_of(title: &str) -> &'static str {
    let t = title.to_lowercase();
    if t.contains("tableau de bord") {
        "dash"
    } else if t.contains("miningcore") || t.contains("paiements") {
        "core"
    } else if t.contains("nœud") {
        "nodes"
    } else if t.contains("réglages de la pool") {
        "settings"
    } else if t.contains("monnaie") || t.contains("difficult") {
        "coins"
    } else {
        ""
    }
}

/// One dark theme, the colours of the public site. No script anywhere: the pages are
/// plain forms, and the content security policy forbids scripts.
const STYLE: &str = r#":root{color-scheme:dark;--bg:#0f1419;--panel:#171e26;--ink:#e6edf3;--muted:#9fadbc;--line:#28323f;--field:#56657a;--accent:#3ddc97;--accent-hi:#7af0bd;--accent-ink:#06281b;--ok:#4ecb8f;--warn:#e5b454;--bad:#ff8a80;--mono:ui-monospace,"SF Mono","Cascadia Mono","Roboto Mono",Consolas,monospace}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",sans-serif}
a{color:var(--accent)} a:hover{color:var(--accent-hi)}
:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.shell{display:flex;flex-wrap:wrap;max-width:82rem;margin:0 auto;min-height:100vh}
.side{flex:1 1 13rem;max-width:15.5rem;padding:1.5rem 1rem;border-right:1px solid var(--line);display:flex;flex-direction:column;gap:1.25rem}
.brand{padding:0 .85rem;font-weight:800;font-size:1.35rem;letter-spacing:-.02em} .brand small{display:block;font-weight:400;font-size:.8rem;color:var(--muted);letter-spacing:0}
.side nav{display:flex;flex-direction:column;gap:2px}
.side nav a{display:block;padding:.65rem .85rem;border-radius:8px;color:var(--muted);text-decoration:none;font-weight:600}
.side nav a:hover{color:var(--ink)} .side nav a[aria-current=page]{background:var(--panel);color:var(--ink)}
.side .foot{padding:0 .85rem;font-size:.9rem}
main{flex:999 1 35rem;min-width:0;padding:1.75rem 2rem 2.5rem}
main.alone{max-width:28rem;margin:4rem auto;flex:none}
main>*+*{margin-top:1.4rem}
h1{font-size:1.75rem;line-height:1.2;margin:0;letter-spacing:-.02em} h2{font-size:1.2rem;margin:1.6rem 0 .5rem} p{margin:.6rem 0}
header{display:flex;justify-content:space-between;align-items:center;gap:.75rem 1rem;flex-wrap:wrap} header p{margin:0}
table{border-collapse:separate;border-spacing:0;width:100%;background:var(--panel);border:1px solid var(--line);border-radius:10px;overflow:clip}
th,td{text-align:left;padding:.75rem .85rem;border-bottom:1px solid var(--line);vertical-align:middle}
thead th{font-size:.75rem;color:var(--muted);font-weight:600;text-transform:uppercase;letter-spacing:.04em}
tbody tr:last-child td,tbody tr:last-child th{border-bottom:0} tbody th{font-weight:600}
.scroll{overflow-x:auto}
input[type=text],input[type=password],select{font:inherit;min-height:2.75rem;padding:.45rem .7rem;width:18rem;max-width:100%;border-radius:8px;border:1px solid var(--field);background:var(--bg);color:var(--ink)}
td input[type=text]{width:100%;min-width:5.5rem} input.wide{width:100%}
input[type=checkbox]{width:1.25rem;height:1.25rem;accent-color:var(--accent);vertical-align:middle}
label{color:var(--muted);font-size:.9rem} label input,label select{margin-top:.3rem;color:var(--ink)}
button,.btn{display:inline-flex;align-items:center;justify-content:center;font:inherit;font-weight:700;min-height:2.75rem;padding:.4rem 1.1rem;border-radius:8px;border:1px solid var(--accent);background:var(--accent);color:var(--accent-ink);cursor:pointer;text-decoration:none}
button:hover,.btn:hover{background:var(--accent-hi);border-color:var(--accent-hi);color:var(--accent-ink)}
button.ghost,.btn.ghost{background:transparent;color:var(--ink);border-color:var(--field);font-weight:600}
button.ghost:hover,.btn.ghost:hover{background:var(--panel);color:var(--ink);border-color:var(--muted)}
button.warn{background:transparent;color:var(--warn);border-color:var(--warn)} button.warn:hover{background:var(--panel);color:var(--warn);border-color:var(--warn)}
.note{border:1px solid var(--line);border-left:4px solid var(--accent);border-radius:8px;padding:.7rem 1rem;background:var(--panel)}
.note.bad{border-left-color:var(--bad)} .note.ok{border-left-color:var(--ok)} .note.warn{border-left-color:var(--warn)}
.note ol,.note ul{margin:.2rem 0;padding-left:1.2rem}
.muted{color:var(--muted);font-size:.875rem} .row{display:flex;gap:.75rem 1rem;align-items:center;flex-wrap:wrap}
.num{font-family:var(--mono);font-variant-numeric:tabular-nums} code{font-family:var(--mono);font-size:.9em;overflow-wrap:anywhere}
.ok-t{color:var(--ok);font-weight:600} .warn-t{color:var(--warn);font-weight:600} .bad-t{color:var(--bad);font-weight:600}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(12rem,1fr));gap:.9rem}
.tile,.card{background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:1rem 1.15rem}
.tile{display:flex;flex-direction:column;gap:.15rem} .tile .label{color:var(--muted);font-size:.85rem} .tile .value{font-size:1.3rem;font-weight:700} .tile .value.num{font-size:1.75rem;line-height:1.2}
.kv tbody th{font-weight:400;color:var(--muted);width:46%}
.card>h2:first-child{margin-top:0} .card table{background:transparent;border:0;border-radius:0} .card th:first-child,.card td:first-child{padding-left:0}
.cols{display:grid;grid-template-columns:repeat(auto-fit,minmax(19rem,1fr));gap:1.1rem;align-items:start} .cols>*{min-width:0}
.grid3{display:grid;grid-template-columns:repeat(auto-fit,minmax(13rem,1fr));gap:.9rem}
.coin{display:flex;align-items:center;gap:.65rem} .coin small{display:block;color:var(--muted);font-weight:400;font-size:.78rem}
.badge{width:2rem;height:2rem;border-radius:50%;flex:none;display:inline-flex;align-items:center;justify-content:center;font-size:.6rem;font-weight:800;background:#8fa3ba;color:#0b1420}
.tag{display:inline-block;border:1px solid var(--field);border-radius:999px;padding:0 .5rem;font-size:.72rem;color:var(--muted);font-weight:600;white-space:nowrap}
.badge.k-bitcoin{background:#f7931a;color:#1a1205} .badge.k-litecoin{background:#5b84c4;color:#08111f} .badge.k-dogecoin{background:#d9bd4a;color:#1c1703} .badge.k-monero{background:#ff7a33;color:#1f0c02} .badge.k-ravencoin{background:#7d8ff5;color:#0a0d24} .badge.k-kaspa{background:#4fd1b5;color:#04201a} .badge.k-zcash{background:#f4c542;color:#1d1602}
.badge.c0{background:#e58fb0;color:#2a0916} .badge.c1{background:#9ad17a;color:#0e2105} .badge.c2{background:#c8a2f0;color:#1d0b33} .badge.c3{background:#f0a45d;color:#261203} .badge.c4{background:#7cc7e8;color:#06202c} .badge.c5{background:#d6d06a;color:#211f03}
h1 .badge{width:2.75rem;height:2.75rem;font-size:.75rem;vertical-align:middle;margin-right:.5rem}
fieldset{border:1px solid var(--line);border-radius:10px;margin:1rem 0;padding:.4rem 1.1rem .8rem;background:var(--panel)} legend{padding:0 .4rem;font-weight:600}
form.node{border-top:1px solid var(--line);margin-top:1.5rem;padding-top:.2rem}
table.edit{table-layout:fixed} table.edit td,table.edit th{vertical-align:top;padding:.75rem .6rem} table.edit button{width:100%;padding:.4rem .5rem} .cell{display:flex;flex-direction:column;gap:.5rem} label.cap{display:flex;flex-direction:column;gap:.2rem;font-size:.75rem} label.cap input[type=text],label.cap input[type=password]{width:100%;min-width:0;margin-top:0;font-size:.9rem;min-height:2.5rem;padding:.35rem .55rem} label.cap.check{flex-direction:row;align-items:center;gap:.45rem;min-height:2.5rem;font-size:.85rem;color:var(--ink)} .seen{margin-top:.6rem;font-weight:400;font-size:.85rem}
details.card summary{cursor:pointer;font-weight:600}
.log{background:#0b0f14;border:1px solid var(--line);border-radius:10px;padding:.9rem 1rem;font:.8rem/1.7 var(--mono);overflow-x:auto} .log div{white-space:pre-wrap;overflow-wrap:anywhere} .log .W{color:var(--warn)} .log .E,.log .F{color:var(--bad)}
@media (max-width:40rem){.side{max-width:none;border-right:0;border-bottom:1px solid var(--line)} main{padding:1.25rem 1rem 2rem}}"#;

/// The frame of every page. `nav`: with the side menu (every page but the login).
/// `refresh`: the browser reads the page again after that many seconds.
fn shell(title: &str, body: &str, nav: bool, refresh: Option<u32>) -> Html<String> {
    let reload = refresh
        .map(|s| format!(r#"<meta http-equiv="refresh" content="{s}">"#))
        .unwrap_or_default();
    let framed = if nav {
        let current = section_of(title);
        let item = |key: &str, href: &str, label: &str| {
            format!(
                r#"<a href="{href}"{}>{label}</a>"#,
                if key == current {
                    r#" aria-current="page""#
                } else {
                    ""
                }
            )
        };
        format!(
            r#"<div class="shell"><aside class="side"><div class="brand">XtraPool<small>Administration</small></div>
<nav aria-label="Sections">{}{}{}{}{}{}</nav>
<div class="foot"><a href="/">Voir le site public</a></div></aside>
<main>{body}</main></div>"#,
            item("dash", "/admin/", "Tableau de bord"),
            item("coins", "/admin/coins", "Monnaies"),
            item("", "/admin/miningcore#paiements", "Paiements"),
            item("nodes", "/admin/nodes", "Accès aux nœuds"),
            item("core", "/admin/miningcore", "Miningcore"),
            item("settings", "/admin/settings", "Réglages de la pool"),
        )
    } else {
        format!(r#"<main class="alone">{body}</main>"#)
    };
    Html(format!(
        r#"<!doctype html>
<html lang="fr"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">{reload}
<title>{title}</title>
<style>{STYLE}</style></head><body>{framed}</body></html>"#
    ))
}

fn page(title: &str, body: &str) -> Html<String> {
    shell(title, body, true, None)
}

fn message_page(status: StatusCode, title: &str, class: &str, text: &str) -> Response {
    // A refused login is shown without the menu: the visitor is not connected.
    let connected = !matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS
    );
    let back = if connected {
        r#"<a href="/admin/">Retour au tableau de bord</a>"#
    } else {
        r#"<a href="/admin/login">Retour</a>"#
    };
    let body = format!(
        r#"<h1>{}</h1><div class="note {class}">{}</div><p>{back}</p>"#,
        esc(title),
        esc(text)
    );
    (status, shell(title, &body, connected, None)).into_response()
}

/// The coloured disc that stands for a coin, with its symbol: the colours of the site.
fn badge(coin: &str, symbol: &str) -> String {
    let class = match coin {
        "bitcoin" | "litecoin" | "dogecoin" | "monero" | "ravencoin" | "kaspa" | "zcash" => {
            format!("k-{coin}")
        }
        other => format!("c{}", other.bytes().map(u32::from).sum::<u32>() % 6),
    };
    let shown: String = symbol.chars().take(4).collect();
    format!(
        r#"<span class="badge {class}" aria-hidden="true">{}</span>"#,
        esc(&shown.to_uppercase())
    )
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

/// Returns the CSRF token of a valid session, dropping expired ones on the way.
fn session_csrf(app: &App, headers: &HeaderMap) -> Option<String> {
    let token = cookie_value(headers, SESSION_COOKIE)?;
    let mut sessions = app.sessions.lock().ok()?;
    let now = Instant::now();
    sessions.retain(|_, s| s.expires > now);
    sessions.get(&token).map(|s| s.csrf.clone())
}

fn csrf_ok(expected: &str, form: &HashMap<String, String>) -> bool {
    form.get("csrf")
        .map(|given| bool::from(given.as_bytes().ct_eq(expected.as_bytes())))
        .unwrap_or(false)
}

fn session_cookie(app: &App, value: &str, max_age: u64) -> String {
    let secure = if app.settings.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    format!("{SESSION_COOKIE}={value}; Path=/admin; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    response
}

// ------------------------------------------------------------------ login

/// Argon2 works in a 19 MiB buffer that glibc keeps in the process heap after it is
/// freed (measured: 21 MB resident instead of 2 MB). Ask glibc to return free heap
/// pages to the system so the idle service stays small.
fn release_hash_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim takes no pointer and only releases memory that is already
    // free; it is safe to call at any time from any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

async fn login_form() -> Html<String> {
    shell(
        "Administration — connexion",
        r#"<h1>Administration de la pool</h1>
<form method="post" action="/admin/login">
<p><label>Mot de passe<br><input type="password" name="password" autofocus required autocomplete="current-password"></label></p>
<p><button type="submit">Se connecter</button></p></form>"#,
        false,
        None,
    )
}

/// What a typed password is worth.
enum PasswordCheck {
    Right,
    Wrong,
    /// Too many wrong passwords in the last minutes: not even looked at.
    Blocked,
}

/// Checks the administrator's password, for the login and for the changes that ask for
/// it again. Wrong passwords count together, whatever asked for them.
fn password_check(app: &App, password: &str) -> PasswordCheck {
    {
        let mut failures = app.login_failures.lock().unwrap();
        let now = Instant::now();
        failures.retain(|t| now.duration_since(*t) < LOGIN_WINDOW);
        if failures.len() >= LOGIN_MAX_FAILURES {
            return PasswordCheck::Blocked;
        }
    }
    // Verified on the service's single thread on purpose: a check blocks the service
    // for a few tens of milliseconds, which is acceptable for a single-operator page,
    // and it keeps Argon2's 19 MiB work buffer in the main heap where it can be
    // handed back to the system right after the check (see release_hash_memory).
    let valid = PasswordHash::new(&app.settings.password_hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false);
    release_hash_memory();
    if valid {
        PasswordCheck::Right
    } else {
        app.login_failures.lock().unwrap().push(Instant::now());
        PasswordCheck::Wrong
    }
}

async fn login(
    AxumState(app): AxumState<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    match password_check(
        &app,
        form.get("password").map(String::as_str).unwrap_or_default(),
    ) {
        PasswordCheck::Blocked => {
            return message_page(
                StatusCode::TOO_MANY_REQUESTS,
                "Trop de tentatives",
                "bad",
                "Trop d'échecs de connexion. Réessayez dans quelques minutes.",
            )
        }
        PasswordCheck::Wrong => {
            return message_page(
                StatusCode::UNAUTHORIZED,
                "Connexion refusée",
                "bad",
                "Mot de passe incorrect.",
            )
        }
        PasswordCheck::Right => {}
    }
    let token = random_token();
    app.sessions.lock().unwrap().insert(
        token.clone(),
        Session {
            csrf: random_token(),
            expires: Instant::now() + SESSION_LIFETIME,
        },
    );
    let cookie = session_cookie(&app, &token, SESSION_LIFETIME.as_secs());
    ([(header::SET_COOKIE, cookie)], Redirect::to("/admin/")).into_response()
}

async fn logout(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(csrf) = session_csrf(&app, &headers) {
        if csrf_ok(&csrf, &form) {
            if let Some(token) = cookie_value(&headers, SESSION_COOKIE) {
                app.sessions.lock().unwrap().remove(&token);
            }
        }
    }
    (
        [(header::SET_COOKIE, session_cookie(&app, "", 0))],
        Redirect::to("/admin/login"),
    )
        .into_response()
}

// ------------------------------------------------------------------ pages

/// Everything a page needs, re-read on every request so manual edits show up.
struct View {
    base: Value,
    model: Model,
    state: State,
    db: Option<ops::Database>,
}

fn load_view(app: &App) -> Result<View, String> {
    let (mut base, model) = ops::load_base(&app.settings)?;
    // Node accesses typed in the administration page override the reference configuration.
    nodes::apply_nodes(&mut base, &model, &nodes::load_nodes(&app.settings)?);
    let state = ops::load_state(&app.settings, &model)?;
    Ok(View {
        base,
        model,
        state,
        db: app.settings.database.clone(),
    })
}

/// A host name or an IPv4 address, as a miner types it before the port: labels of
/// letters, digits and hyphens separated by dots, 253 characters at most.
fn valid_stratum_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

fn valid_pool_name(name: &str) -> bool {
    let count = name.chars().count();
    (1..=40).contains(&count)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
}

fn drain_text(info: &Result<DrainInfo, String>) -> String {
    match info {
        Err(e) => format!("État des paiements inconnu : {}", esc(e)),
        Ok(i) if i.complete() => {
            let mut text = String::from(
                "Plus rien à payer : la monnaie s'éteindra au prochain changement appliqué.",
            );
            for (pool, dust) in &i.dust {
                text.push_str(&format!(
                    "<br>Reliquat sous le paiement minimum, pool {} : {}.",
                    esc(pool),
                    esc(dust)
                ));
            }
            text
        }
        Ok(i) => format!(
            "Encore {} bloc(s) en attente de maturité et {} solde(s) à payer.",
            i.pending_blocks, i.payable_balances
        ),
    }
}

async fn drain_infos(view: &View) -> BTreeMap<String, Result<DrainInfo, String>> {
    let mut infos = BTreeMap::new();
    for (coin, state) in &view.state.coins {
        if *state == CoinState::Drain {
            infos.insert(
                coin.clone(),
                ops::drain_info(view.db.as_ref(), &view.base, &view.model, coin).await,
            );
        }
    }
    infos
}

/// Symbol of a coin (`ZMR`), from Miningcore's list; its identifier when the list lacks it.
fn symbol_of(defs: &BTreeMap<String, coins::CoinDef>, coin: &str) -> String {
    defs.get(coin)
        .map(|d| d.symbol.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| coin.to_uppercase())
}

/// Unit of the hashrate Miningcore publishes for a coin: solutions per second for the
/// Equihash family, hashes per second for the others.
fn hash_unit(defs: &BTreeMap<String, coins::CoinDef>, coin: &str) -> &'static str {
    match defs.get(coin) {
        Some(def) if def.listed_as == "equihash" => "Sol/s",
        _ => "H/s",
    }
}

/// The time of day, UTC, of this reading.
fn utc_clock() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

/// The figures of one coin, summed over its pools.
#[derive(Default)]
struct CoinLive {
    served: usize,
    pools: usize,
    miners: u64,
    hashrate: f64,
    height: u64,
    peers: u64,
    due: f64,
    pending: i64,
}

fn coin_live(
    model: &Model,
    coin: &str,
    live: &BTreeMap<String, live::PoolLive>,
    ledger: &live::Ledger,
) -> CoinLive {
    let mut out = CoinLive::default();
    for pool in model.pools_of(coin) {
        out.pools += 1;
        if let Some(stats) = live.get(&pool.id) {
            out.served += 1;
            out.miners += stats.miners;
            out.hashrate += stats.hashrate;
            out.height = out.height.max(stats.height);
            out.peers = out.peers.max(stats.peers);
        }
        out.due += ledger.due.get(&pool.id).copied().unwrap_or(0.0);
        out.pending += ledger.pending.get(&pool.id).copied().unwrap_or(0);
    }
    out
}

/// How long the dashboard waits before the browser reads it again.
const DASHBOARD_REFRESH_SECS: u32 = 30;

async fn dashboard(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let added = coins::load_added(&app.settings).unwrap_or_default();
    let defs = coins::load_coin_defs(&app.settings).unwrap_or_default();
    let infos = drain_infos(&view).await;

    // Does the file Miningcore runs with match what this service would generate?
    let in_sync = rules::generate(&view.base, &view.model, &view.state.coins)
        .map(|(config, _)| {
            std::fs::read_to_string(&app.settings.miningcore_config)
                .ok()
                .as_deref()
                == Some(ops::config_text(&config).as_str())
        })
        .unwrap_or(false);
    let no_coin = view.model.pools.is_empty();

    // The pools that run beside Miningcore are asked while the rest is read.
    let ext_readings = read_external(&app.settings);
    // Every reading at once: the page must not wait for them one after the other.
    let (served, ledger, control) = tokio::join!(
        live::pools(&app.settings),
        live::ledger(view.db.as_ref(), &view.base),
        live::payout_control(&app.settings, &view.base),
    );
    let mut asked = Vec::new();
    for coin in &view.model.coins {
        if view.state.coins[coin] == CoinState::Off || !view.model.has_custodial(coin) {
            continue;
        }
        if let Some(wallet) =
            live::wallet_query(&app.settings, &view.base, &view.model, &defs, coin)
        {
            asked.push((
                coin.clone(),
                tokio::spawn(async move { live::wallet_balance(&wallet).await }),
            ));
        }
    }
    let mut balances: Vec<(String, Result<f64, String>)> = Vec::new();
    for (coin, task) in asked {
        let answer = task
            .await
            .unwrap_or_else(|e| Err(format!("lecture interrompue : {e}")));
        balances.push((coin, answer));
    }

    let empty_live = BTreeMap::new();
    let live_pools = served.as_ref().unwrap_or(&empty_live);
    let empty_ledger = live::Ledger::default();
    let book = ledger.as_ref().unwrap_or(&empty_ledger);

    let mut alerts: Vec<String> = Vec::new();
    if no_coin {
        alerts.push("Aucune monnaie n'est encore déclarée : Miningcore n'a rien à faire tourner. Commencer par « Ajouter une monnaie ».".into());
    } else {
        if let Err(e) = &served {
            alerts.push(format!("Miningcore ne répond pas : {}.", esc(e)));
        }
        if !in_sync {
            alerts.push("Le fichier de configuration de Miningcore ne correspond pas à l'état enregistré ici (premier lancement ou modification manuelle). Appliquer un changement le régénérera.".into());
        }
    }
    match &control {
        Ok(c) if c.paused => alerts.push(
            r#"Les paiements sont suspendus : les blocs sont crédités aux mineurs, mais rien n'est payé. <a href="/admin/miningcore#paiements">Reprendre</a>"#.into(),
        ),
        Ok(c) if c.outstanding > 0 => alerts.push(format!(
            "{} lot(s) de paiements non clos dans la base : voir le journal de Miningcore.",
            c.outstanding
        )),
        _ => {}
    }
    if let Err(e) = &ledger {
        if !no_coin {
            alerts.push(format!("Base de données illisible : {}.", esc(e)));
        }
    }

    let mut rows = String::new();
    let mut total_miners = 0u64;
    let mut total_pending = 0i64;
    for coin in &view.model.coins {
        let state = view.state.coins[coin];
        let label = app.settings.label(&view.model, coin);
        let figures = coin_live(&view.model, coin, live_pools, book);
        total_miners += figures.miners;
        total_pending += figures.pending;
        let symbol = symbol_of(&defs, coin);
        let schemes: Vec<String> = view
            .model
            .pools_of(coin)
            .map(|p| {
                if p.direct_solo {
                    "solo direct".to_string()
                } else {
                    p.scheme.to_lowercase()
                }
            })
            .collect();
        let family = coins::family_of(&defs, coin);
        let node = match state {
            CoinState::Off => {
                r#"<span class="muted">Minage arrêté, aucun paiement</span>"#.to_string()
            }
            CoinState::Drain => format!(
                r#"<span class="warn-t">En extinction</span><div class="muted">{}</div>"#,
                infos.get(coin).map(drain_text).unwrap_or_default()
            ),
            CoinState::On if served.is_err() => r#"<span class="muted">—</span>"#.to_string(),
            CoinState::On if figures.served < figures.pools => {
                alerts.push(format!(
                    "{} : {} pool(s) sur {} servie(s) par Miningcore.",
                    esc(&label),
                    figures.served,
                    figures.pools
                ));
                format!(
                    r#"<span class="bad-t">{} pool(s) sur {} servie(s)</span>"#,
                    figures.served, figures.pools
                )
            }
            CoinState::On => {
                let few = if family == Family::Cryptonote { 2 } else { 1 };
                let class = if figures.peers < few {
                    alerts.push(if figures.peers == 0 {
                        format!("{} : le nœud n'a aucun pair.", esc(&label))
                    } else {
                        format!(
                            "{} : le nœud n'a qu'un pair. Les paiements de cette famille ne partent qu'avec deux pairs au moins.",
                            esc(&label)
                        )
                    });
                    "warn-t"
                } else {
                    "ok-t"
                };
                format!(
                    r#"<span class="{class}">{} pair(s)</span><div class="muted num">hauteur {}</div>"#,
                    figures.peers,
                    live::count_text(figures.height)
                )
            }
        };
        let is_added = added
            .pools
            .iter()
            .any(|p| p.get("coin").and_then(Value::as_str) == Some(coin.as_str()));
        let encrypted = if is_added && tls::enabled(&added, coin) {
            r#"<span class="ok-t">Ouvert</span>"#
        } else {
            r#"<span class="muted">—</span>"#
        };
        let edit = if is_added {
            format!(
                r#"<a href="/admin/coins/edit?coin={}">Régler</a>"#,
                esc(coin)
            )
        } else {
            String::new()
        };
        let live_cells = if state == CoinState::On && served.is_ok() {
            format!(
                r#"<td class="num">{}</td><td class="num">{}</td>"#,
                figures.miners,
                live::hashrate_text(figures.hashrate, hash_unit(&defs, coin))
            )
        } else {
            r#"<td class="muted">—</td><td class="muted">—</td>"#.to_string()
        };
        let due = if ledger.is_ok() {
            format!("{} {}", live::amount_text(figures.due), esc(&symbol))
        } else {
            "—".to_string()
        };
        rows.push_str(&format!(
            r#"<tr><td><input type="checkbox" name="coin_{coin}" value="on" aria-label="{label} active"{checked}></td>
<th scope="row"><div class="coin">{badge}<div>{label}<small>{schemes}</small></div></div></th>
<td>{node}</td>{live_cells}<td class="num">{due}</td><td>{encrypted}</td><td>{edit}</td></tr>"#,
            coin = esc(coin),
            label = esc(&label),
            checked = if state == CoinState::On { " checked" } else { "" },
            badge = badge(coin, &symbol),
            schemes = esc(&schemes.join(" · ")),
        ));
    }

    // The pools beside Miningcore, in the same list: what their own programs answer. The
    // box only shows or hides them on the website; this service cannot stop them.
    let ext_readings = collect_external(ext_readings).await;
    let mut ext_miners = 0u64;
    for (pool, reading) in &ext_readings {
        let line = external::summary(pool, reading);
        ext_miners += line.miners;
        let shown = view.state.external.get(&pool.id).is_none_or(|c| c.shown);
        let (word, place) = match pool.kind {
            external::Kind::Ltr => ("La pool répond", "ltr-pool, sur ce serveur"),
            external::Kind::Fizzy => ("Le relais répond", "pool du projet, sur une autre machine"),
            external::Kind::Canary => ("La pool répond", "xtrapool-canary, sur une autre machine"),
            external::Kind::Nostra => ("La pool répond", "xtrapool-nostra, sur une autre machine"),
            external::Kind::Covenant => {
                ("La pool répond", "xtrapool-covenant, sur une autre machine")
            }
            external::Kind::Imoney => (
                "La pool répond",
                "pool du projet et xtrapool-imoney-front, sur une autre machine",
            ),
            external::Kind::Shear => (
                "La pool répond",
                "pool du projet Shear, sur une autre machine",
            ),
        };
        let node = match &reading.stats {
            Ok(_) => format!(
                r#"<span class="ok-t">{word}</span><div class="muted num">hauteur {}</div>"#,
                live::count_text(line.height)
            ),
            Err(e) => {
                alerts.push(format!(
                    "{} : la pool ne répond pas ({}).",
                    esc(&pool.label),
                    esc(e)
                ));
                format!(
                    r#"<span class="bad-t">Ne répond pas</span><div class="muted">{}</div>"#,
                    esc(e)
                )
            }
        };
        let live_cells = if line.answers {
            format!(
                r#"<td class="num">{}</td><td class="num">{}</td>"#,
                line.miners,
                esc(&line.power)
            )
        } else {
            r#"<td class="muted">—</td><td class="muted">—</td>"#.to_string()
        };
        let due = match &line.due {
            Some(text) => format!(r#"<td class="num">{}</td>"#, esc(text)),
            None if line.answers => {
                r#"<td class="muted">se lit dans le conteneur</td>"#.to_string()
            }
            None => r#"<td class="muted">—</td>"#.to_string(),
        };
        rows.push_str(&format!(
            r#"<tr><td><input type="checkbox" name="ext_{id}" value="on" aria-label="{label} affichée sur le site"{checked}></td>
<th scope="row"><div class="coin">{badge}<div>{label} <span class="tag">à côté de Miningcore</span><small>{place}</small></div></div></th>
<td>{node}</td>{live_cells}{due}<td><span class="muted">—</span></td><td><a href="/admin/external/{id}">Voir</a></td></tr>"#,
            id = esc(&pool.id),
            label = esc(&pool.label),
            checked = if shown { " checked" } else { "" },
            badge = badge(&pool.id, &pool.symbol),
        ));
    }
    total_miners += ext_miners;

    // Pool wallets: what each can spend now, against what the pool owes.
    let mut wallet_rows = String::new();
    for (coin, answer) in &balances {
        let label = app.settings.label(&view.model, coin);
        let symbol = symbol_of(&defs, coin);
        let due = coin_live(&view.model, coin, live_pools, book).due;
        let spendable = match answer {
            Ok(amount) => {
                if ledger.is_ok() && *amount < due {
                    alerts.push(format!(
                        "{} : le portefeuille de la pool ne couvre pas ce qui est dû aux mineurs ({} dépensables pour {} dus). Les paiements attendent.",
                        esc(&label),
                        live::amount_text(*amount),
                        live::amount_text(due)
                    ));
                }
                format!(
                    r#"<td class="num">{} {}</td>"#,
                    live::amount_text(*amount),
                    esc(&symbol)
                )
            }
            Err(e) => format!(
                r#"<td class="warn-t">Illisible<div class="muted">{}</div></td>"#,
                esc(e)
            ),
        };
        wallet_rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th>{spendable}<td class="num">{}</td></tr>"#,
            esc(&label),
            if ledger.is_ok() {
                format!("{} {}", live::amount_text(due), esc(&symbol))
            } else {
                "—".to_string()
            }
        ));
    }

    let mut block_rows = String::new();
    for block in &book.blocks {
        let state = match block.status.as_str() {
            "confirmed" => r#"<span class="ok-t">Crédité</span>"#.to_string(),
            "orphaned" => r#"<span class="bad-t">Orphelin</span>"#.to_string(),
            "pending" => format!(
                r#"<span class="warn-t">En attente, {:.0} %</span>"#,
                (block.progress * 100.0).clamp(0.0, 100.0)
            ),
            other => esc(other),
        };
        block_rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td class="num">{}</td><td class="num">{}</td><td>{state}</td><td class="num">{}</td></tr>"#,
            esc(&block.pool),
            live::count_text(block.height.max(0) as u64),
            esc(&block.found),
            // Miningcore writes the reward of a block when it credits it.
            if block.reward > 0.0 {
                live::amount_text(block.reward)
            } else {
                "—".to_string()
            },
        ));
    }

    let version = define::miningcore_version(&app.settings)
        .map(|v| format!("xtrapool-{v} · "))
        .unwrap_or_default();
    let core_tile = match &served {
        _ if no_coin => r#"<div class="value muted">À l'arrêt</div><div class="muted">aucune monnaie déclarée</div>"#.to_string(),
        Ok(pools) => format!(
            r#"<div class="value ok-t">Actif</div><div class="muted">{version}{} pool(s) servie(s)</div>"#,
            pools.len()
        ),
        Err(_) => r#"<div class="value bad-t">Ne répond pas</div>"#.to_string(),
    };
    let pay_tile = match &control {
        Ok(c) if c.paused => r#"<div class="value warn-t">Suspendus</div>"#.to_string(),
        Ok(_) => r#"<div class="value ok-t">En marche</div>"#.to_string(),
        Err(e) => format!(
            r#"<div class="value muted">État inconnu</div><div class="muted">{}</div>"#,
            esc(e)
        ),
    };
    let alerts_html: String = alerts
        .iter()
        .map(|a| format!(r#"<div class="note warn" role="status"><strong class="warn-t">À voir</strong> · {a}</div>"#))
        .collect();

    let fixed = query.get("fixe").is_some_and(|v| v == "1");
    let reading = if fixed {
        r#"relecture automatique arrêtée · <a href="/admin/">la reprendre</a>"#.to_string()
    } else {
        format!(
            r#"la page se relit toutes les {DASHBOARD_REFRESH_SECS} s · <a href="/admin/?fixe=1">arrêter</a> (à faire avant de cocher ou décocher une monnaie)"#
        )
    };
    let blocks_table = if block_rows.is_empty() {
        r#"<p class="muted">Aucun bloc trouvé pour l'instant.</p>"#.to_string()
    } else {
        format!(
            r#"<div class="scroll"><table><thead><tr><th scope="col">Pool</th><th scope="col">Hauteur</th><th scope="col">Trouvé (UTC)</th><th scope="col">État</th><th scope="col">Récompense</th></tr></thead><tbody>{block_rows}</tbody></table></div>"#
        )
    };
    let wallets_table = if wallet_rows.is_empty() {
        r#"<p class="muted">Aucune pool ne détient de récompenses pour l'instant.</p>"#.to_string()
    } else {
        format!(
            r#"<div class="scroll"><table><thead><tr><th scope="col">Monnaie</th><th scope="col">Dépensable</th><th scope="col">Dû aux mineurs</th></tr></thead><tbody>{wallet_rows}</tbody></table></div>
<p class="muted">Lu auprès du portefeuille de chaque monnaie, sans rien signer ni envoyer.</p>"#
        )
    };
    let ext_note = if ext_readings.is_empty() {
        ""
    } else {
        r#"<p class="muted">Pour les pools à côté de Miningcore, la case ne fait qu'afficher ou masquer la pool sur le site et dans l'API publique : le port des mineurs reste ouvert et la pool continue de tourner. Leurs frais et leurs paiements ne se règlent pas ici.</p>"#
    };
    let ext_marker = if ext_readings.is_empty() {
        ""
    } else {
        r#"<input type="hidden" name="ext_present" value="1">"#
    };
    let coins_table = if view.model.coins.is_empty() && ext_readings.is_empty() {
        String::new()
    } else {
        format!(
            r#"<section><div class="row" style="justify-content:space-between"><h2 style="margin:0">Monnaies</h2>
<span class="muted">Décocher une monnaie la retire du site et arrête son minage ; ce qui est dû continue d'être payé.</span></div>
<form method="post" action="/admin/preview"><input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="pool_name" value="{name}"><input type="hidden" name="stratum_host" value="{host}">{ext_marker}
<div class="scroll" style="margin-top:.75rem"><table style="min-width:54rem"><thead><tr><th scope="col">Active</th><th scope="col">Monnaie</th><th scope="col">Nœud ou pool</th><th scope="col">Mineurs</th><th scope="col">Puissance</th><th scope="col">Dû aux mineurs</th><th scope="col">Chiffré</th><th scope="col"><br></th></tr></thead><tbody>{rows}</tbody></table></div>
{ext_note}
<p><button type="submit" class="ghost">Vérifier les changements</button></p></form></section>"#,
            csrf = esc(&csrf),
            name = esc(&view.state.pool_name),
            host = esc(&view
                .state
                .shown_stratum_host(&app.settings)
                .unwrap_or_default()),
        )
    };

    let body = format!(
        r#"<header><div><h1>Tableau de bord</h1><p class="muted">Lu à <span class="num">{clock}</span> UTC · {reading}</p></div>
<div class="row"><a class="btn ghost" href="/admin/{again}">Actualiser</a><a class="btn" href="/admin/coins/new">Ajouter une monnaie</a>
<form method="post" action="/admin/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit" class="ghost">Se déconnecter</button></form></div></header>
<section class="tiles" aria-label="État général">
<div class="tile"><span class="label">Miningcore</span>{core_tile}<a href="/admin/miningcore">État et journal</a></div>
<div class="tile"><span class="label">Paiements</span>{pay_tile}<a href="/admin/miningcore#paiements">Suspendre ou reprendre</a></div>
<div class="tile"><span class="label">Mineurs connectés</span><div class="value num">{total_miners}</div><span class="muted">sur {coin_count} monnaie(s), {pool_count} pool(s){ext_tile}</span></div>
<div class="tile"><span class="label">Blocs en attente</span><div class="value num">{total_pending}</div><span class="muted">à créditer après leurs confirmations</span></div>
</section>
{alerts_html}
{coins_table}
<section class="cols"><div><h2 style="margin-top:0">Derniers blocs</h2>{blocks_table}</div>
<div><h2 style="margin-top:0">Portefeuilles de la pool</h2>{wallets_table}</div></section>"#,
        clock = utc_clock(),
        again = if fixed { "?fixe=1" } else { "" },
        csrf = esc(&csrf),
        ext_tile = if ext_readings.is_empty() {
            String::new()
        } else {
            format!(" · dont {ext_miners} sur les pools à côté de Miningcore")
        },
        coin_count = view.model.coins.len(),
        pool_count = view.model.pools.len(),
    );
    shell(
        "Tableau de bord",
        &body,
        true,
        (!fixed).then_some(DASHBOARD_REFRESH_SECS),
    )
    .into_response()
}

/// The pool name, the host name shown to miners and the message of the website's ticker.
async fn settings_page(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    // The states of the coins travel with the form, unchanged: only the two names are asked.
    let kept: String = view
        .model
        .coins
        .iter()
        .filter(|coin| view.state.coins[*coin] == CoinState::On)
        .map(|coin| {
            format!(
                r#"<input type="hidden" name="coin_{}" value="on">"#,
                esc(coin)
            )
        })
        .collect();
    let notice = view.state.notice.as_ref();
    let now = ops::unix_now();
    let body = format!(
        r#"<header><h1>Réglages de la pool</h1>
<form method="post" action="/admin/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit" class="ghost">Se déconnecter</button></form></header>
<form method="post" action="/admin/preview" class="card">
<input type="hidden" name="csrf" value="{csrf}">{kept}
<h2>Nom de la pool</h2>
<p><input type="text" name="pool_name" value="{name}" maxlength="40" required>
<span class="muted">Affiché sur le site. Le changer ne redémarre rien.</span></p>
<h2>Adresse de connexion des mineurs</h2>
<p><input type="text" name="stratum_host" value="{stratum_host}" maxlength="253"></p>
<p class="muted">Nom ou adresse IP que le site donne aux mineurs, devant le port de minage. Le changer ne redémarre rien et ne coupe aucun mineur : c'est un affichage. Ce nom doit pointer vers ce serveur (DNS) ; ce service ne le vérifie pas. Champ vidé : retour au nom donné à l'installation{installed}.</p>
<h2 id="contact">Adresse e-mail de contact</h2>
<input type="hidden" name="contact_present" value="1">
<p><input type="text" name="contact_email" value="{contact_email}" maxlength="254" placeholder="contact@exemple.org"></p>
<p class="muted">Affichée au pied de chaque page du site, avec un lien pour écrire. Elle devient publique. Champ vide : rien n'est affiché. La changer ne redémarre rien.</p>
{links_block}
<h2 id="bandeau">Bandeau du site</h2>
<p class="muted">Le site affiche de lui-même les pools hors ligne, les paiements suspendus et, sur sa page d'accueil, les derniers blocs trouvés. Ce message s'y ajoute, sur toutes les pages. L'enregistrer ne redémarre rien.</p>
<input type="hidden" name="notice_present" value="1">
<p><label><input type="checkbox" name="notice_on" value="on"{notice_on}> Afficher un message</label>{notice_now}</p>
<p><label>Message (en anglais, comme le site ; 200 caractères au plus, sur une ligne)<br>
<input type="text" name="notice_text" value="{notice_text}" maxlength="200" style="width:100%"></label></p>
<p class="row"><label>Importance<br><select name="notice_level"><option value="info"{level_info}>Information (bleu)</option><option value="warn"{level_warn}>Avertissement (jaune)</option></select></label>
<label>Afficher jusqu'au (facultatif, heure UTC)<br><input type="text" name="notice_until" value="{notice_until}" maxlength="16" placeholder="JJ/MM/AAAA HH:MM"></label></p>
<p class="muted">Passé cette date, le message disparaît du site sans intervention. Champ vide : il reste jusqu'à ce que la case soit décochée. Il est <span class="num">{clock}</span> UTC.</p>
<p><button type="submit">Vérifier les changements</button></p>
</form>"#,
        contact_email = esc(view.state.contact_email.as_deref().unwrap_or_default()),
        links_block = links_block(&app.settings, &view),
        notice_on = if notice.is_some_and(|n| n.shown) {
            " checked"
        } else {
            ""
        },
        notice_now = match notice {
            Some(n) if n.shown && !n.live(now) =>
                r#" <span class="tag warn">date passée : il n'est plus affiché</span>"#,
            Some(n) if n.shown => r#" <span class="tag ok">affiché sur le site</span>"#,
            _ => "",
        },
        notice_text = esc(notice.map(|n| n.text.as_str()).unwrap_or_default()),
        level_info = if notice.is_none_or(|n| n.level == NoticeLevel::Info) {
            " selected"
        } else {
            ""
        },
        level_warn = if notice.is_some_and(|n| n.level == NoticeLevel::Warn) {
            " selected"
        } else {
            ""
        },
        notice_until = notice
            .and_then(|n| n.until)
            .map(|u| external::utc_text(u).trim_end_matches(" UTC").to_string())
            .unwrap_or_default(),
        clock = external::utc_text(now).trim_end_matches(" UTC"),
        csrf = esc(&csrf),
        name = esc(&view.state.pool_name),
        stratum_host = esc(&view
            .state
            .shown_stratum_host(&app.settings)
            .unwrap_or_default()),
        installed = match &app.settings.stratum_host {
            Some(host) => format!(" (<code>{}</code>)", esc(host)),
            None => String::new(),
        },
    );
    page("Réglages de la pool", &body).into_response()
}

/// Reads the form and computes the state it asks for. Used by both the preview and
/// the apply step, so what is applied is always recomputed on the server.
async fn wanted_state(
    app: &App,
    view: &View,
    form: &HashMap<String, String>,
) -> Result<State, String> {
    let name = form
        .get("pool_name")
        .map(|n| n.trim().to_string())
        .unwrap_or_default();
    if !valid_pool_name(&name) {
        return Err(
            "Nom de pool invalide : 1 à 40 caractères, lettres, chiffres, espaces, tirets, points."
                .into(),
        );
    }
    let stratum_host = wanted_stratum_host(&app.settings, &view.state, form)?;
    let mut coins = BTreeMap::new();
    for coin in &view.model.coins {
        let ticked = form
            .get(&format!("coin_{coin}"))
            .map(|v| v == "on")
            .unwrap_or(false);
        let previous = view.state.coins[coin];
        let complete = if previous == CoinState::Drain && !ticked {
            // Unknown counts as "not finished": never turn a coin off on a failed read.
            ops::drain_info(view.db.as_ref(), &view.base, &view.model, coin)
                .await
                .map(|i| i.complete())
                .unwrap_or(false)
        } else {
            false
        };
        coins.insert(
            coin.clone(),
            next_state(previous, ticked, view.model.has_custodial(coin), complete),
        );
    }
    if !coins.is_empty() && !coins.values().any(|s| *s == CoinState::On) {
        return Err("Au moins une monnaie doit rester active.".into());
    }
    // The pools beside Miningcore: only a form that lists them can show or hide one.
    let mut external = view.state.external.clone();
    if form.get("ext_present").is_some_and(|v| v == "1") {
        for pool in external::declared(&app.settings) {
            let ticked = form
                .get(&format!("ext_{}", pool.id))
                .is_some_and(|v| v == "on");
            if ticked != external.get(&pool.id).is_none_or(|c| c.shown) {
                external.entry(pool.id).or_default().shown = ticked;
            }
        }
        external.retain(|_, choice| *choice != ExternalChoice::default());
    }
    let notice = wanted_notice(&view.state, form, ops::unix_now())?;
    let contact_email = wanted_contact(&view.state, form)?;
    let links = wanted_links(&app.settings, view, form)?;
    Ok(State {
        pool_name: name,
        stratum_host,
        coins,
        external,
        notice,
        contact_email,
        links,
    })
}

/// The coins that have a page on the website, with their display name: those Miningcore
/// serves, then the pools that run beside it. The key is the one of the page's address.
fn link_rows(settings: &Settings, view: &View) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = view
        .model
        .coins
        .iter()
        .map(|coin| (coin.clone(), settings.label(&view.model, coin)))
        .collect();
    for pool in external::declared(settings) {
        if !rows.iter().any(|(key, _)| *key == pool.id) {
            rows.push((pool.id, pool.label));
        }
    }
    rows
}

/// What is offered for a coin nothing was applied for yet: the website, the explorer and
/// the source code that Miningcore's list of coins gives, or, for a pool beside Miningcore,
/// the repository of the miner the installer named. Offered in the form, published only
/// once the operator applies it.
fn suggested_links(settings: &Settings, key: &str) -> CoinLinks {
    let text = |value: &serde_json::Value| -> Option<String> {
        value
            .as_str()
            .map(|v| v.trim().to_string())
            .filter(|v| ops::valid_link(v))
    };
    let read = |path: &str| -> Option<serde_json::Value> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    };
    let mut files = vec![settings.coins_file.clone()];
    if let Some(custom) = &settings.custom_coins_file {
        files.push(custom.clone());
    }
    let mut links = CoinLinks::default();
    for doc in files.iter().filter_map(|path| read(path)) {
        let def = &doc[key];
        if !def.is_object() {
            continue;
        }
        links = CoinLinks {
            website: text(&def["website"]),
            // The list gives the address of a block: the explorer is the site it is on.
            explorer: def["explorerBlockLink"]
                .as_str()
                .and_then(|link| link.strip_prefix("https://"))
                .and_then(|rest| rest.split('/').next())
                .map(|host| format!("https://{host}/"))
                .filter(|v| ops::valid_link(v)),
            source: text(&def["github"]),
        };
    }
    if links.is_empty() {
        if let Some(doc) = read(&settings.external_file) {
            let pool = doc["pools"]
                .as_array()
                .and_then(|pools| pools.iter().find(|p| p["id"] == key));
            // `https://github.com/OWNER/REPO/releases…` → the repository itself.
            links.source = pool
                .and_then(|p| p["minerUrl"].as_str())
                .and_then(|url| url.strip_prefix("https://github.com/"))
                .map(|rest| rest.split('/').take(2).collect::<Vec<_>>())
                .filter(|parts| parts.len() == 2 && parts.iter().all(|p| !p.is_empty()))
                .map(|parts| format!("https://github.com/{}/{}", parts[0], parts[1]))
                .filter(|v| ops::valid_link(v));
        }
    }
    links
}

const LINK_FIELDS: [(&str, &str); 3] = [
    ("w", "site du projet"),
    ("e", "explorateur"),
    ("s", "code source"),
];

/// The table of links of the page « Réglages de la pool ».
fn links_block(settings: &Settings, view: &View) -> String {
    let rows = link_rows(settings, view);
    if rows.is_empty() {
        return String::new();
    }
    let mut offered = false;
    let lines: String = rows
        .iter()
        .map(|(key, label)| {
            let (links, applied) = match view.state.links.get(key) {
                Some(links) => (links.clone(), true),
                None => (suggested_links(settings, key), false),
            };
            let proposed = !applied && !links.is_empty();
            offered |= proposed;
            let cell = |field: &str, value: &Option<String>| {
                format!(
                    r#"<td><input type="text" name="link_{field}_{key}" value="{}" maxlength="200" placeholder="https://…" aria-label="{} : {field}"></td>"#,
                    esc(value.as_deref().unwrap_or_default()),
                    esc(label),
                    key = esc(key),
                )
            };
            format!(
                "<tr><th scope=\"row\">{}{}</th>{}{}{}</tr>",
                esc(label),
                if proposed { r#" <span class="tag warn">proposé</span>"# } else { "" },
                cell("w", &links.website),
                cell("e", &links.explorer),
                cell("s", &links.source),
            )
        })
        .collect();
    format!(
        r#"<h2 id="liens">Liens des monnaies</h2>
<input type="hidden" name="links_present" value="1">
<p class="muted">Affichés sur la page de chaque monnaie du site, sous son titre : le site du projet, un explorateur de blocs et le code source (GitHub ou autre). Adresses en <code>https://</code> ; champ vide : pas de lien. Les enregistrer ne redémarre rien.</p>
<div class="scroll"><table><thead><tr><th>Monnaie</th><th>Site du projet</th><th>Explorateur</th><th>Code source</th></tr></thead><tbody>{lines}</tbody></table></div>{note}"#,
        note = if offered {
            r#"<p class="muted">« proposé » : rien n'est encore enregistré pour cette monnaie. Les adresses affichées viennent de la liste des monnaies de Miningcore, ou de la page du mineur donnée à l'installation : à vérifier, corriger ou vider. Elles n'apparaissent sur le site qu'une fois ce formulaire appliqué.</p>"#
        } else {
            ""
        },
    )
}

/// The links the form asks for. Only the form that shows them can change them; it then
/// decides for every coin it lists, an emptied line included.
fn wanted_links(
    settings: &Settings,
    view: &View,
    form: &HashMap<String, String>,
) -> Result<BTreeMap<String, CoinLinks>, String> {
    if form.get("links_present").is_none_or(|v| v != "1") {
        return Ok(view.state.links.clone());
    }
    let mut wanted = BTreeMap::new();
    for (key, label) in link_rows(settings, view) {
        let read = |field: &str, name: &str| -> Result<Option<String>, String> {
            let typed = form
                .get(&format!("link_{field}_{key}"))
                .map(|v| v.trim())
                .unwrap_or_default();
            if typed.is_empty() {
                Ok(None)
            } else if ops::valid_link(typed) {
                Ok(Some(typed.to_string()))
            } else {
                Err(format!(
                    "Liens de {label} : {name} invalide. Attendu une adresse en https://, de 200 caractères au plus, sans espace."
                ))
            }
        };
        let links = CoinLinks {
            website: read("w", LINK_FIELDS[0].1)?,
            explorer: read("e", LINK_FIELDS[1].1)?,
            source: read("s", LINK_FIELDS[2].1)?,
        };
        wanted.insert(key, links);
    }
    Ok(wanted)
}

/// One line saying which links a coin gets.
fn links_text(links: Option<&CoinLinks>) -> String {
    let Some(links) = links.filter(|l| !l.is_empty()) else {
        return "aucun lien".to_string();
    };
    [&links.website, &links.explorer, &links.source]
        .iter()
        .zip(LINK_FIELDS)
        .filter_map(|(value, (_, name))| value.as_ref().map(|v| format!("{name} {}", esc(v))))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The contact address the form asks for. Like the message of the ticker, only the form
/// that shows the field can change it. Emptied: no address.
fn wanted_contact(
    current: &State,
    form: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    if form.get("contact_present").is_none_or(|v| v != "1") {
        return Ok(current.contact_email.clone());
    }
    let typed = form
        .get("contact_email")
        .map(|v| v.trim())
        .unwrap_or_default();
    if typed.is_empty() {
        return Ok(None);
    }
    if !ops::valid_email(typed) {
        return Err("Adresse e-mail de contact invalide : attendu une adresse de la forme nom@domaine.tld, sans espace ni accent.".into());
    }
    Ok(Some(typed.to_string()))
}

/// The message of the website's ticker the form asks for. Only the form that shows its
/// fields can change it: any other one (the list of coins, an older page) keeps it.
fn wanted_notice(
    current: &State,
    form: &HashMap<String, String>,
    now: u64,
) -> Result<Option<Notice>, String> {
    if form.get("notice_present").is_none_or(|v| v != "1") {
        return Ok(current.notice.clone());
    }
    let field = |name: &str| form.get(name).map(|v| v.trim()).unwrap_or_default();
    let shown = field("notice_on") == "on";
    let text = field("notice_text");
    if text.is_empty() {
        return if shown {
            Err("Bandeau du site : le message est vide. Écrire un message ou décocher « Afficher un message ».".into())
        } else {
            Ok(None)
        };
    }
    if !ops::valid_notice_text(text) {
        return Err(
            "Bandeau du site : message invalide (200 caractères au plus, sur une seule ligne)."
                .into(),
        );
    }
    let level = match field("notice_level") {
        "info" | "" => NoticeLevel::Info,
        "warn" => NoticeLevel::Warn,
        _ => return Err("Bandeau du site : importance inconnue.".into()),
    };
    let until = match field("notice_until") {
        "" => None,
        typed => Some(external::parse_utc(typed).ok_or(
            "Bandeau du site : date de fin illisible. Format attendu : JJ/MM/AAAA HH:MM, heure UTC (par exemple 24/12/2026 09:00).",
        )?),
    };
    let wanted = Notice {
        shown,
        text: text.to_string(),
        level,
        until,
    };
    // A date already past is refused when it is being set, not when another field of the
    // page is changed while an old message is still there.
    if shown && !wanted.live(now) && current.notice.as_ref() != Some(&wanted) {
        return Err(format!(
            "Bandeau du site : la date de fin est déjà passée (il est {}). Le message ne serait pas affiché.",
            external::utc_text(now)
        ));
    }
    Ok(Some(wanted))
}

/// One line saying what the website's ticker will carry of the operator's message.
fn notice_text(notice: Option<&Notice>) -> String {
    match notice {
        Some(n) if n.shown => format!(
            "« {} » ({}, {})",
            esc(&n.text),
            match n.level {
                NoticeLevel::Info => "information",
                NoticeLevel::Warn => "avertissement",
            },
            match n.until {
                Some(until) => format!("jusqu'au {}", external::utc_text(until)),
                None => "sans date de fin".to_string(),
            }
        ),
        Some(n) => format!("« {} » gardé ici, non affiché", esc(&n.text)),
        None => "aucun message".to_string(),
    }
}

/// The host name the form asks for. A form without the field (an older page still open)
/// keeps the one in place; an empty field, or the name given at installation, goes back
/// to the settings file.
fn wanted_stratum_host(
    settings: &ops::Settings,
    current: &State,
    form: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    let Some(typed) = form.get("stratum_host").map(|h| h.trim()) else {
        return Ok(current.stratum_host.clone());
    };
    if typed.is_empty() || settings.stratum_host.as_deref() == Some(typed) {
        return Ok(None);
    }
    if !valid_stratum_host(typed) {
        return Err(
            "Adresse de connexion invalide : un nom d'hôte ou une adresse IPv4, sans « http:// », sans port ni espace (par exemple pool.example.org)."
                .into(),
        );
    }
    Ok(Some(typed.to_string()))
}

fn changes(app: &App, view: &View, wanted: &State) -> Vec<String> {
    let mut list = Vec::new();
    if wanted.pool_name != view.state.pool_name {
        list.push(format!(
            "Nom de la pool : « {} » → « {} »",
            esc(&view.state.pool_name),
            esc(&wanted.pool_name)
        ));
    }
    let (before, after) = (
        view.state.shown_stratum_host(&app.settings),
        wanted.shown_stratum_host(&app.settings),
    );
    if before != after {
        list.push(format!(
            "Adresse de connexion des mineurs : « {} » → « {} »",
            esc(before.as_deref().unwrap_or("aucune")),
            esc(after.as_deref().unwrap_or("aucune"))
        ));
    }
    let link_labels: BTreeMap<String, String> =
        link_rows(&app.settings, view).into_iter().collect();
    for (key, links) in &wanted.links {
        let before = view.state.links.get(key);
        if before != Some(links) && !(before.is_none() && links.is_empty()) {
            list.push(format!(
                "Liens de {} : {} → {}",
                esc(link_labels.get(key).unwrap_or(key)),
                links_text(before),
                links_text(Some(links))
            ));
        }
    }
    if wanted.contact_email != view.state.contact_email {
        let shown = |e: &Option<String>| match e {
            Some(e) => format!("« {} »", esc(e)),
            None => "aucune".to_string(),
        };
        list.push(format!(
            "Adresse e-mail de contact du site : {} → {}",
            shown(&view.state.contact_email),
            shown(&wanted.contact_email)
        ));
    }
    if wanted.notice != view.state.notice {
        list.push(format!(
            "Bandeau du site : {} → {}",
            notice_text(view.state.notice.as_ref()),
            notice_text(wanted.notice.as_ref())
        ));
    }
    for coin in &view.model.coins {
        let (before, after) = (view.state.coins[coin], wanted.coins[coin]);
        if before != after {
            list.push(format!(
                "{} : {} → {}",
                esc(&app.settings.label(&view.model, coin)),
                before.label_fr(),
                after.label_fr()
            ));
        }
    }
    for pool in external::declared(&app.settings) {
        let shown = |state: &State| state.external.get(&pool.id).is_none_or(|c| c.shown);
        let word = |on: bool| {
            if on {
                "affichée sur le site"
            } else {
                "masquée sur le site"
            }
        };
        if shown(&view.state) != shown(wanted) {
            list.push(format!(
                "{} : {} → {} (la pool continue de tourner)",
                esc(&pool.label),
                word(shown(&view.state)),
                word(shown(wanted))
            ));
        }
    }
    list
}

async fn preview(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let wanted = match wanted_state(&app, &view, &form).await {
        Ok(w) => w,
        Err(e) => return message_page(StatusCode::BAD_REQUEST, "Changement refusé", "bad", &e),
    };
    let list = changes(&app, &view, &wanted);
    let restart_needed = match rules::generate(&view.base, &view.model, &wanted.coins) {
        Ok((config, _)) => {
            std::fs::read_to_string(&app.settings.miningcore_config)
                .ok()
                .as_deref()
                != Some(ops::config_text(&config).as_str())
        }
        Err(e) => return message_page(StatusCode::BAD_REQUEST, "Changement refusé", "bad", &e),
    };
    if list.is_empty() && !restart_needed {
        return message_page(
            StatusCode::OK,
            "Aucun changement",
            "ok",
            "L'état demandé est déjà en place.",
        );
    }
    let mut hidden = format!(
        r#"<input type="hidden" name="csrf" value="{}"><input type="hidden" name="pool_name" value="{}"><input type="hidden" name="stratum_host" value="{}">"#,
        esc(&csrf),
        esc(&wanted.pool_name),
        esc(wanted.stratum_host.as_deref().unwrap_or_default())
    );
    for coin in &view.model.coins {
        if form
            .get(&format!("coin_{coin}"))
            .map(|v| v == "on")
            .unwrap_or(false)
        {
            hidden.push_str(&format!(
                r#"<input type="hidden" name="coin_{}" value="on">"#,
                esc(coin)
            ));
        }
    }
    if form.get("ext_present").is_some_and(|v| v == "1") {
        hidden.push_str(r#"<input type="hidden" name="ext_present" value="1">"#);
        for pool in external::declared(&app.settings) {
            if form
                .get(&format!("ext_{}", pool.id))
                .is_some_and(|v| v == "on")
            {
                hidden.push_str(&format!(
                    r#"<input type="hidden" name="ext_{}" value="on">"#,
                    esc(&pool.id)
                ));
            }
        }
    }
    if form.get("links_present").is_some_and(|v| v == "1") {
        hidden.push_str(r#"<input type="hidden" name="links_present" value="1">"#);
        let mut fields: Vec<(&String, &String)> = form
            .iter()
            .filter(|(name, _)| name.starts_with("link_"))
            .collect();
        fields.sort();
        for (name, value) in fields {
            hidden.push_str(&format!(
                r#"<input type="hidden" name="{}" value="{}">"#,
                esc(name),
                esc(value.trim())
            ));
        }
    }
    if form.get("contact_present").is_some_and(|v| v == "1") {
        hidden.push_str(&format!(
            r#"<input type="hidden" name="contact_present" value="1"><input type="hidden" name="contact_email" value="{}">"#,
            esc(form.get("contact_email").map(|v| v.trim()).unwrap_or_default())
        ));
    }
    if form.get("notice_present").is_some_and(|v| v == "1") {
        hidden.push_str(r#"<input type="hidden" name="notice_present" value="1">"#);
        for name in ["notice_on", "notice_text", "notice_level", "notice_until"] {
            if let Some(value) = form.get(name) {
                hidden.push_str(&format!(
                    r#"<input type="hidden" name="{name}" value="{}">"#,
                    esc(value.trim())
                ));
            }
        }
    }
    let items: String = list.iter().map(|c| format!("<li>{c}</li>")).collect();
    let warning = if restart_needed {
        r#"<div class="note bad"><strong>Miningcore sera redémarré.</strong> Tous les mineurs, toutes monnaies confondues, seront déconnectés : environ une minute si des mineurs sont connectés, quelques secondes sinon. Si Miningcore ne repart pas correctement, la configuration précédente sera rétablie automatiquement.</div>"#
    } else {
        r#"<div class="note ok">Aucun redémarrage nécessaire.</div>"#
    };
    let body = format!(
        r#"<h1>Changements à appliquer</h1><ul>{items}</ul>{warning}
<form method="post" action="/admin/apply">{hidden}
<p class="row"><button type="submit">Appliquer</button> <a href="/admin/">Annuler</a></p></form>"#
    );
    page("Changements à appliquer", &body).into_response()
}

fn outcome_page(outcome: &Outcome) -> Response {
    let (title, class) = if outcome.ok {
        ("Changements appliqués", "ok")
    } else if outcome.rolled_back {
        ("Échec : retour à l'état précédent", "bad")
    } else {
        ("Changements non appliqués", "bad")
    };
    let steps: String = outcome
        .steps
        .iter()
        .map(|s| format!("<li>{}</li>", esc(s)))
        .collect();
    let body = format!(
        r#"<h1>{title}</h1><div class="note {class}"><ol>{steps}</ol></div>
<p class="muted">Durée : {:.1} s{}</p><p><a href="/admin/">Retour</a></p>"#,
        outcome.seconds,
        if outcome.restarted {
            " (redémarrage de Miningcore compris)"
        } else {
            ""
        }
    );
    let status = if outcome.ok {
        StatusCode::OK
    } else {
        StatusCode::CONFLICT
    };
    (status, page(title, &body)).into_response()
}

async fn apply(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let wanted = match wanted_state(&app, &view, &form).await {
        Ok(w) => w,
        Err(e) => return message_page(StatusCode::BAD_REQUEST, "Changement refusé", "bad", &e),
    };
    let outcome = ops::apply(&app.settings, &view.base, &view.model, &view.state, &wanted).await;
    eprintln!(
        "apply: ok={} restarted={} rolled_back={} {:.1}s {:?}",
        outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds, wanted.coins
    );
    outcome_page(&outcome)
}

/// The ports and local addresses of the pools that run beside Miningcore, for the page
/// of the node accesses. Shown for information: nothing of it is set from here.
async fn external_ports_section(settings: &Settings) -> String {
    let readings = collect_external(read_external(settings)).await;
    let api = external::api_listen(settings);
    if readings.is_empty() && api.is_none() {
        return String::new();
    }
    let answer = |from: &Option<String>, what: &str, ok: bool| match from {
        Some(address) => format!(
            r#"<div><span class="num">{}</span> <span class="muted">{what}</span> · <span class="{}">{}</span></div>"#,
            esc(address),
            if ok { "ok-t" } else { "bad-t" },
            if ok { "répond" } else { "ne répond pas" }
        ),
        None => format!(r#"<div class="muted">{what} : adresse inconnue</div>"#),
    };
    let mut rows = String::new();
    for (pool, reading) in &readings {
        let (stats_word, service_word) = match pool.kind {
            external::Kind::Ltr => ("statistiques de ltr-pool", "service xtrapool-ltr"),
            external::Kind::Fizzy => ("relais vers la pool", "relais vers le nœud"),
            external::Kind::Canary => ("chiffres de la pool", "second document"),
            external::Kind::Shear => ("chiffres de la pool", "second document"),
            external::Kind::Nostra => ("chiffres de la pool", "second document"),
            external::Kind::Covenant => ("chiffres de la pool", "second document"),
            external::Kind::Imoney => ("chiffres de la pool", "second document"),
        };
        let mut read_on = answer(&reading.stats_from, stats_word, reading.stats.is_ok());
        if let Some(service) = &reading.service {
            read_on.push_str(&answer(
                &reading.service_from,
                service_word,
                service.is_ok(),
            ));
        }
        let (place, detail) = external::place(pool);
        rows.push_str(&format!(
            r#"<tr><th scope="row"><div class="coin">{badge}<div><a href="/admin/external/{id}">{label}</a><small>{algorithm}</small></div></div></th>
<td><span class="num">{port}</span><div class="muted">ouvert aux mineurs</div></td><td>{read_on}</td><td>{place}<div class="muted">{detail}</div></td><td class="muted">{set_by}</td></tr>"#,
            badge = badge(&pool.id, &pool.symbol),
            id = esc(&pool.id),
            label = esc(&pool.label),
            algorithm = esc(&pool.algorithm),
            port = match pool.second_port {
                Some(second) => format!("{} · {second}", pool.port),
                None => pool.port.to_string(),
            },
            set_by = esc(external::set_by(pool)),
        ));
    }
    if let Some(listen) = api {
        // Its address is written at every installation, also where it is not served.
        let answers = tokio::time::timeout(
            Duration::from_secs(1),
            tokio::net::TcpStream::connect(listen.as_str()),
        )
        .await
        .is_ok_and(|connected| connected.is_ok());
        rows.push_str(&format!(
            r#"<tr><th scope="row"><div class="coin">{badge}<div>API publique<small>xtrapool-api</small></div></div></th>
<td class="muted">aucun</td><td><span class="num">{}</span> · <span class="{}">{}</span></td><td>Ce serveur</td><td class="muted">installation/install.sh</td></tr>"#,
            esc(&listen),
            if answers { "ok-t" } else { "muted" },
            if answers { "répond" } else { "ne répond pas (non servie ?)" },
            badge = badge("api", "API"),
        ));
    }
    let reserved: Vec<String> = readings.iter().map(|(p, _)| p.port.to_string()).collect();
    let note = if reserved.is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="muted">Ports réservés à ces pools : {}. Une monnaie de Miningcore ne peut pas les prendre, même pendant que la pool est arrêtée.</p>"#,
            reserved.join(", ")
        )
    };
    format!(
        r#"<section><div class="row" style="justify-content:space-between"><h2 style="margin:0">Pools à côté de Miningcore</h2><span class="tag">pour information, rien ne se modifie ici</span></div>
<div class="scroll" style="margin-top:.75rem"><table style="min-width:54rem"><thead><tr><th scope="col">Pool</th><th scope="col">Port des mineurs</th><th scope="col">Lue sur</th><th scope="col">Où elle tourne</th><th scope="col">Se règle par</th></tr></thead><tbody>{rows}</tbody></table></div>{note}</section>"#
    )
}

/// The pool beside Miningcore an address names, or the page that says there is none.
fn external_pool(app: &App, id: &str) -> Result<external::Pool, Box<Response>> {
    external::declared(&app.settings)
        .into_iter()
        .find(|pool| pool.id == id)
        .ok_or_else(|| {
            Box::new(message_page(
                StatusCode::NOT_FOUND,
                "Pool inconnue",
                "bad",
                "Cette pool n'est pas dans la liste écrite par l'installation.",
            ))
        })
}

/// One pool that runs beside Miningcore: what its programs answer, read only, and what
/// the website says of it.
async fn external_page(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let pool = match external_pool(&app, &id) {
        Ok(pool) => pool,
        Err(page) => return *page,
    };
    let reading = external::read(&pool, &external::sources(&app.settings)).await;
    let line = external::summary(&pool, &reading);
    let choice = view
        .state
        .external
        .get(&pool.id)
        .cloned()
        .unwrap_or_default();

    let state_tile = match &reading.stats {
        Ok(_) => r#"<div class="value ok-t">Répond</div>"#.to_string(),
        Err(e) => format!(
            r#"<div class="value bad-t">Ne répond pas</div><div class="muted">{}</div>"#,
            esc(e)
        ),
    };
    let figure = |text: String| {
        if line.answers {
            text
        } else {
            "—".to_string()
        }
    };
    let miners_label = match pool.kind {
        external::Kind::Ltr => "Connexions",
        external::Kind::Fizzy => "Mineurs connectés",
        external::Kind::Canary => "Mineurs connectés",
        external::Kind::Shear => "Machines connectées",
        external::Kind::Nostra => "Mineurs connectés",
        external::Kind::Covenant => "Mineurs connectés",
        external::Kind::Imoney => "Mineurs connectés",
    };

    let mut cards = String::new();
    if line.answers {
        for section in external::sections(&pool, &reading) {
            let rows: String = section
                .rows
                .iter()
                .map(|row| {
                    let class = match row.tone {
                        external::Tone::Plain => "num",
                        external::Tone::Ok => "ok-t",
                        external::Tone::Warn => "warn-t",
                        external::Tone::Bad => "bad-t",
                    };
                    let remark = if row.remark.is_empty() {
                        String::new()
                    } else {
                        format!(r#"<div class="muted">{}</div>"#, esc(&row.remark))
                    };
                    format!(
                        r#"<tr><th scope="row">{}</th><td><span class="{class}">{}</span>{remark}</td></tr>"#,
                        esc(&row.label),
                        esc(&row.value)
                    )
                })
                .collect();
            let note = if section.note.is_empty() {
                String::new()
            } else {
                format!(r#"<p class="muted">{}</p>"#, esc(&section.note))
            };
            cards.push_str(&format!(
                r#"<div class="card"><h2>{}</h2><table class="kv"><tbody>{rows}</tbody></table>{note}</div>"#,
                esc(&section.title)
            ));
        }
    }
    let units = external::units(&pool);
    if !units.is_empty() {
        let mut rows = String::new();
        for unit in units {
            let cell = match live::unit_status(unit).await {
                Some(status) => format!(
                    r#"<span class="{}">{}</span><div class="muted">depuis {}</div>"#,
                    if status.active.starts_with("active") {
                        "ok-t"
                    } else {
                        "warn-t"
                    },
                    esc(&status.active),
                    esc(&status.since)
                ),
                None => r#"<span class="muted">absent de ce serveur, ou état illisible</span>"#
                    .to_string(),
            };
            rows.push_str(&format!(
                r#"<tr><th scope="row"><code>{}</code></th><td>{cell}</td></tr>"#,
                esc(unit)
            ));
        }
        cards.push_str(&format!(
            r#"<div class="card"><h2>Services sur ce serveur</h2><table class="kv"><tbody>{rows}</tbody></table><p class="muted">État lu auprès de systemd. Cette page ne peut ni les arrêter ni les redémarrer.</p></div>"#
        ));
    }

    let announced = if pool.kind == external::Kind::Ltr {
        let installed = |value: Option<String>| {
            value
                .map(|v| format!("valeur de l'installation : {}", esc(&v)))
                .unwrap_or_else(|| "aucune valeur d'installation".to_string())
        };
        format!(
            r#"<p class="muted">Ce que le site annonce aux mineurs. Ces trois valeurs ne changent rien aux paiements réels : elles doivent seulement dire ce que fait le payeur. Un champ vidé reprend la valeur de l'installation.</p>
<div class="grid3">
<label>Rythme des paiements (en anglais, minuscules)<input type="text" name="payout_every" maxlength="40" value="{every}"><span class="muted">{every_hint}</span></label>
<label>Paiement minimum annoncé ({symbol})<input type="text" name="min_payout" inputmode="decimal" value="{minimum}"><span class="muted">{minimum_hint}</span></label>
<label>Maturité annoncée (blocs)<input type="text" name="maturity_blocks" inputmode="numeric" value="{maturity}"><span class="muted">{maturity_hint}</span></label>
</div>"#,
            symbol = esc(&pool.symbol),
            every = esc(choice
                .payout_every
                .as_deref()
                .or(pool.payout_every.as_deref())
                .unwrap_or_default()),
            every_hint = installed(pool.payout_every.clone()),
            minimum = choice
                .min_payout
                .or(pool.min_payout)
                .map(live::amount_text)
                .unwrap_or_default(),
            minimum_hint = installed(pool.min_payout.map(live::amount_text)),
            maturity = choice
                .maturity_blocks
                .or(pool.maturity_blocks)
                .map(|v| v.to_string())
                .unwrap_or_default(),
            maturity_hint = installed(pool.maturity_blocks.map(|v| v.to_string())),
        )
    } else {
        r#"<p class="muted">Cette pool publie elle-même son paiement minimum et ses confirmations : il n'y a rien d'autre à annoncer ici.</p>"#.to_string()
    };
    let elsewhere: String = external::elsewhere(&pool)
        .iter()
        .map(|(what, place)| {
            format!(
                r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#,
                esc(what),
                esc(place)
            )
        })
        .collect();
    let title = format!("Monnaie {}", pool.label);
    let body = format!(
        r#"<header><div><h1>{badge}{label}</h1><p class="muted"><a href="/admin/">Tableau de bord</a> · pool à côté de Miningcore · {algorithm} · lu à <span class="num">{clock}</span> UTC</p></div>
<div class="row"><a class="btn ghost" href="/admin/external/{id}">Actualiser</a></div></header>
<section class="tiles" aria-label="État">
<div class="tile"><span class="label">Pool</span>{state_tile}</div>
<div class="tile"><span class="label">Puissance</span><div class="value num">{power}</div></div>
<div class="tile"><span class="label">{miners_label}</span><div class="value num">{miners}</div></div>
<div class="tile"><span class="label">Hauteur</span><div class="value num">{height}</div></div>
</section>
<section class="cols">{cards}</section>
<section class="card"><div class="row" style="justify-content:space-between"><h2 style="margin:0">Affichage sur le site</h2><span class="{shown_class}">{shown_text}</span></div>
<form method="post" action="/admin/external/{id}"><input type="hidden" name="csrf" value="{csrf}">
<p><label class="cap check"><input type="checkbox" name="shown" value="on"{checked}> Afficher {label} sur le site public et dans l'API publique</label></p>
<p class="muted">Décochée, la pool disparaît du site et de l'API publique ; le port des mineurs reste ouvert et la pool continue de tourner.</p>
{announced}
<p><button type="submit">Enregistrer</button></p></form></section>
<section class="card"><h2>Se règle ailleurs</h2><table class="kv"><tbody>{elsewhere}</tbody></table></section>"#,
        badge = badge(&pool.id, &pool.symbol),
        label = esc(&pool.label),
        algorithm = esc(&pool.algorithm),
        clock = utc_clock(),
        id = esc(&pool.id),
        power = esc(&figure(line.power.clone())),
        miners = figure(live::count_text(line.miners)),
        height = figure(live::count_text(line.height)),
        shown_class = if choice.shown { "ok-t" } else { "warn-t" },
        shown_text = if choice.shown {
            "Affichée"
        } else {
            "Masquée"
        },
        csrf = esc(&csrf),
        checked = if choice.shown { " checked" } else { "" },
    );
    page(&title, &body).into_response()
}

/// What the form of a pool's page asks for, checked: the choice to keep. A value equal
/// to the installer's is not kept, so that a later installation is followed again.
fn external_choice(
    pool: &external::Pool,
    form: &HashMap<String, String>,
) -> Result<ExternalChoice, String> {
    let typed = |name: &str| form.get(name).map(|v| v.trim()).unwrap_or_default();
    let mut choice = ExternalChoice {
        shown: typed("shown") == "on",
        ..ExternalChoice::default()
    };
    if pool.kind != external::Kind::Ltr {
        return Ok(choice);
    }
    let every = typed("payout_every");
    if !every.is_empty() {
        if !external::valid_payout_every(every) {
            return Err("Rythme des paiements : 40 caractères au plus, lettres minuscules sans accent, chiffres et espaces (exemple : once a day).".into());
        }
        if pool.payout_every.as_deref() != Some(every) {
            choice.payout_every = Some(every.to_string());
        }
    }
    let minimum = typed("min_payout")
        .replace(['\u{202f}', '\u{a0}', ' '], "")
        .replace(',', ".");
    if !minimum.is_empty() {
        let value = minimum
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1e9)
            .ok_or("Paiement minimum annoncé : nombre positif attendu.")?;
        if pool.min_payout != Some(value) {
            choice.min_payout = Some(value);
        }
    }
    let maturity = typed("maturity_blocks").replace(['\u{202f}', '\u{a0}', ' '], "");
    if !maturity.is_empty() {
        let value = maturity
            .parse::<u64>()
            .ok()
            .filter(|v| (1..=1_000_000).contains(v))
            .ok_or("Maturité annoncée : nombre entier de blocs attendu, de 1 à 1 000 000.")?;
        if pool.maturity_blocks != Some(value) {
            choice.maturity_blocks = Some(value);
        }
    }
    Ok(choice)
}

async fn external_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let pool = match external_pool(&app, &id) {
        Ok(pool) => pool,
        Err(page) => return *page,
    };
    let choice = match external_choice(&pool, &form) {
        Ok(choice) => choice,
        Err(e) => {
            return message_page(
                StatusCode::BAD_REQUEST,
                "Changement refusé",
                "bad",
                &format!("{e} Rien n'a été changé."),
            )
        }
    };
    let mut wanted = view.state.clone();
    if choice == ExternalChoice::default() {
        wanted.external.remove(&pool.id);
    } else {
        wanted.external.insert(pool.id.clone(), choice.clone());
    }
    let back = format!(
        r#"<p><a href="/admin/external/{}">Retour à {}</a></p>"#,
        esc(&pool.id),
        esc(&pool.label)
    );
    if wanted == view.state {
        let body = format!(
            r#"<h1>Aucun changement</h1><div class="note ok">La saisie est identique à ce qui est en place.</div>{back}"#
        );
        return page("Aucun changement", &body).into_response();
    }
    // Miningcore's configuration is not concerned: only the state and the website's file.
    match ops::save_site_only(&app.settings, &view.model, &wanted) {
        Ok(()) => {
            eprintln!("external: {} {:?}", pool.id, choice);
            let body = format!(
                r#"<h1>Changements appliqués</h1><div class="note ok">{} : {} sur le site et dans l'API publique. Miningcore n'a pas été redémarré, et la pool elle-même n'a pas été touchée. Le site en tient compte à sa prochaine lecture, l'API publique en une minute environ.</div>{back}"#,
                esc(&pool.label),
                if choice.shown {
                    "affichée"
                } else {
                    "masquée"
                },
            );
            page("Changements appliqués", &body).into_response()
        }
        Err(e) => message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Changements non appliqués",
            "bad",
            &format!("Enregistrement impossible : {e}."),
        ),
    }
}

/// The access to the node and to the wallet of every coin, as one list. Each line is its
/// own form: its fields name it through their `form` attribute, so that a line is
/// checked and applied alone.
async fn nodes_page(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    // Without Miningcore's list, the family is read from the shape of the pools alone.
    let defs = coins::load_coin_defs(&app.settings).unwrap_or_default();
    let served = live::pools(&app.settings).await;
    let empty = BTreeMap::new();
    let live_pools = served.as_ref().unwrap_or(&empty);
    let no_ledger = live::Ledger::default();
    let mut rows = String::new();
    for coin in &view.model.coins {
        let node = nodes::read_node(&view.base, &view.model, coin).unwrap_or_default();
        let family = family_for(&defs, coin, &node);
        let pools: Vec<&str> = view.model.pools_of(coin).map(|p| p.id.as_str()).collect();
        let label = app.settings.label(&view.model, coin);
        let form_id = format!("n-{}", esc(coin));
        let port = |port: u16| {
            if port == 0 {
                String::new()
            } else {
                port.to_string()
            }
        };
        // One field of the line: a caption, and an input tied to the form of the line.
        let text = |caption: &str, name: &str, value: &str, extra: &str| {
            format!(
                r#"<label class="cap">{caption}<input type="text" form="{form_id}" name="{name}" value="{value}" {extra}></label>"#
            )
        };
        let secret = |caption: &str, name: &str| {
            format!(
                r#"<label class="cap">{caption}<input type="password" form="{form_id}" name="{name}" placeholder="inchangé si vide" maxlength="256" autocomplete="new-password"></label>"#
            )
        };
        let tls = |caption: &str| {
            format!(
                r#"<label class="cap check"><input type="checkbox" form="{form_id}" name="ssl" value="on"{}> {caption}</label>"#,
                if node.ssl { " checked" } else { "" }
            )
        };
        let host_extra = r#"required maxlength="253""#;
        let port_extra = r#"required inputmode="numeric" maxlength="5" class="num""#;
        let node_port_caption = if family == Family::Kaspa {
            "Port gRPC"
        } else {
            "Port RPC"
        };
        let node_cell = format!(
            "{}{}",
            text("Adresse (nom ou IP)", "host", &esc(&node.host), host_extra),
            text(node_port_caption, "port", &port(node.port), port_extra),
        );
        let (login_cell, wallet_cell, options_cell) = match &node.wallet {
            Some(wallet) => {
                let wallet_secret = match family {
                    Family::Zecnero => secret("Jeton du service", "wallet_token"),
                    Family::Kaspa => secret("Mot de passe du portefeuille", "wallet_password"),
                    _ => String::new(),
                };
                (
                    r#"<span class="muted">Sans identifiant : joignable par ce serveur seulement</span>"#.to_string(),
                    format!(
                        "{}{}{wallet_secret}",
                        text("Adresse (nom ou IP)", "wallet_host", &esc(&wallet.host), host_extra),
                        text("Port", "wallet_port", &port(wallet.port), port_extra),
                    ),
                    if family == Family::Cryptonote {
                        tls("Nœud en TLS")
                    } else {
                        r#"<span class="muted">—</span>"#.to_string()
                    },
                )
            }
            None => (
                format!(
                    "{}{}",
                    text(
                        "Identifiant RPC",
                        "user",
                        &esc(&node.user),
                        r#"required maxlength="128" autocomplete="off""#
                    ),
                    secret("Mot de passe RPC", "password"),
                ),
                r#"<span class="muted">Celui du nœud</span>"#.to_string(),
                format!(
                    "{}{}",
                    tls("Connexion chiffrée (TLS)"),
                    text(
                        "Annonce des blocs par ZMQ",
                        "zmq",
                        &esc(node.zmq.as_deref().unwrap_or_default()),
                        r#"placeholder="tcp://adresse:port" maxlength="270""#
                    ),
                ),
            ),
        };
        let figures = coin_live(&view.model, coin, live_pools, &no_ledger);
        let seen = if view.state.coins[coin] != CoinState::On {
            format!(
                r#"<span class="muted">{}</span>"#,
                view.state.coins[coin].label_fr()
            )
        } else if served.is_err() {
            r#"<span class="muted">Miningcore ne répond pas</span>"#.to_string()
        } else if figures.served < figures.pools {
            format!(
                r#"<span class="bad-t">{} pool(s) sur {} servie(s)</span>"#,
                figures.served, figures.pools
            )
        } else {
            format!(
                r#"<span class="{}">{} pair(s)</span><div class="muted num">hauteur {}</div>"#,
                if figures.peers == 0 { "warn-t" } else { "ok-t" },
                figures.peers,
                live::count_text(figures.height)
            )
        };
        rows.push_str(&format!(
            r#"<tr><th scope="row"><div class="coin">{badge}<div>{label}<small>{pools}</small></div></div><div class="seen">{seen}</div></th>
<td><div class="cell">{node_cell}</div></td><td><div class="cell">{login_cell}</div></td><td><div class="cell">{wallet_cell}</div></td><td><div class="cell">{options_cell}</div></td>
<td><form id="{form_id}" method="post" action="/admin/nodes"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}"><button type="submit">Appliquer</button></form></td></tr>"#,
            badge = badge(coin, &symbol_of(&defs, coin)),
            label = esc(&label),
            pools = esc(&pools.join(" · ")),
            csrf = esc(&csrf),
            coin = esc(coin),
        ));
    }
    let ext_section = external_ports_section(&app.settings).await;
    let list = if rows.is_empty() {
        r#"<div class="note">Aucune monnaie n'est encore déclarée.</div>"#.to_string()
    } else {
        format!(
            r#"<div class="scroll"><table class="edit" style="min-width:58rem"><thead><tr><th scope="col" style="width:16%">Monnaie</th><th scope="col" style="width:18%">Nœud</th><th scope="col" style="width:18%">Identification</th><th scope="col" style="width:18%">Portefeuille</th><th scope="col" style="width:18%">Options</th><th scope="col" style="width:12%"><br></th></tr></thead><tbody>{rows}</tbody></table></div>"#
        )
    };
    let body = format!(
        r#"<header><div><h1>Accès aux nœuds</h1><p class="muted">Où Miningcore joint le nœud et le portefeuille de chaque monnaie. Chaque ligne se modifie et s'applique seule. Les mots de passe et les jetons ne sont jamais affichés : un champ laissé vide garde celui en place.</p></div></header>
<div class="note warn"><strong class="warn-t">« Appliquer » interroge d'abord le nœud et le portefeuille de la ligne.</strong> S'ils ne répondent pas, rien n'est changé et aucun mineur n'est coupé. Sinon Miningcore est redémarré, ce qui déconnecte tous les mineurs, de quelques secondes à une minute environ ; en cas d'échec, l'accès précédent est rétabli. Saisie identique : rien n'est redémarré.</div>
{list}
{ext_section}
<details class="card"><summary>Ce qu'il faut savoir par famille de monnaie</summary>
<p class="muted"><strong>Bitcoin, Litecoin, Dogecoin et leurs familles.</strong> Le portefeuille de la pool est celui du nœud : le réglage vaut pour les deux. Avec une connexion chiffrée, le certificat du nœud doit être reconnu par ce serveur.</p>
<p class="muted"><strong>Monero et sa famille.</strong> Le portefeuille est un service à part, et ni lui ni le nœud ne peuvent être protégés par leur option <code>--rpc-login</code> : Miningcore ne sait pas s'y identifier. Ils ne doivent être joignables que par ce serveur.</p>
<p class="muted"><strong>Kaspa et sa famille.</strong> Le portefeuille est aussi un service à part ; Miningcore joint les deux programmes sans identifiant, et envoie le mot de passe du portefeuille au service de portefeuille à chaque paiement. Ils ne doivent être joignables que par ce serveur. Les noms des services gRPC ne se changent pas ici.</p>
<p class="muted"><strong>Zecnero.</strong> Le portefeuille est un service à part (<code>zecnero-wallet serve</code>) ; Miningcore joint le nœud sans identifiant (<code>enable_cookie_auth = false</code>) et le service de portefeuille avec son jeton. Le port du nœud permet de l'arrêter, le service de portefeuille peut dépenser les fonds de la pool : ils ne doivent être joignables que par ce serveur.</p></details>"#
    );
    page("Accès aux nœuds", &body).into_response()
}

async fn nodes_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let refused =
        |text: &str| message_page(StatusCode::BAD_REQUEST, "Accès au nœud refusé", "bad", text);
    let loaded = ops::load_base(&app.settings).and_then(|(base, model)| {
        let saved = nodes::load_nodes(&app.settings)?;
        let state = ops::load_state(&app.settings, &model)?;
        Ok((base, model, saved, state))
    });
    let (raw_base, model, saved, state) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let coin = form.get("coin").cloned().unwrap_or_default();
    if !model.coins.contains(&coin) {
        return refused("Monnaie inconnue.");
    }
    let mut current_base = raw_base.clone();
    nodes::apply_nodes(&mut current_base, &model, &saved);
    let current = nodes::read_node(&current_base, &model, &coin);
    let defs = coins::load_coin_defs(&app.settings).unwrap_or_default();
    let family = family_for(
        &defs,
        &coin,
        current.as_ref().unwrap_or(&Default::default()),
    );
    let node = match nodes::from_form(&form, current.as_ref(), family) {
        Ok(n) => n,
        Err(e) => return refused(&e),
    };
    if current.as_ref() == Some(&node) {
        return message_page(
            StatusCode::OK,
            "Aucun changement",
            "ok",
            "L'accès saisi est identique à l'accès en place. Rien n'a été modifié.",
        );
    }
    let probed = match family {
        Family::Bitcoin => match nodes::probe(&node).await {
            Ok(text) => {
                let (held, shielded) = nodes::held_addresses(&current_base, &model, &coin);
                bitcoin_wallet_check(&node, &held, &shielded)
                    .await
                    .map(|()| text)
            }
            Err(e) => Err(e),
        },
        Family::Cryptonote => {
            let address = nodes::pool_address(&current_base, &model, &coin).unwrap_or_default();
            monero_access_check(&node, &address)
                .await
                .map(|steps| steps.join(" "))
        }
        Family::Kaspa => {
            let address = nodes::pool_address(&current_base, &model, &coin).unwrap_or_default();
            let services = nodes::kaspa_services(&current_base, &model, &coin);
            kaspa_access_check(&node, &services, &address)
                .await
                .map(|(steps, _)| steps.join(" "))
        }
        Family::Zecnero => {
            let address = nodes::pool_address(&current_base, &model, &coin).unwrap_or_default();
            zecnero::access_check(&node, &address)
                .await
                .map(|steps| steps.join(" "))
        }
    };
    let probe_step = match probed {
        Ok(text) => text,
        Err(e) => {
            return refused(&format!(
                "Rien n'a été changé et Miningcore n'a pas été redémarré : {e}."
            ))
        }
    };
    let mut wanted_nodes = saved.clone();
    wanted_nodes.insert(coin.clone(), node);
    let mut new_base = raw_base;
    nodes::apply_nodes(&mut new_base, &model, &wanted_nodes);
    // Saved first so that the file and the running configuration cannot disagree after a
    // crash; put back if Miningcore does not come up with the new access.
    if let Err(e) = nodes::save_nodes(&app.settings, &wanted_nodes) {
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    let mut outcome = ops::apply(&app.settings, &new_base, &model, &state, &state).await;
    if !outcome.ok {
        match nodes::save_nodes(&app.settings, &saved) {
            Ok(()) => outcome
                .steps
                .push("Accès au nœud précédent rétabli.".to_string()),
            Err(e) => outcome.steps.push(format!(
                "ATTENTION : accès précédent non rétabli dans le fichier ({e})."
            )),
        }
    }
    outcome.steps.insert(0, probe_step);
    eprintln!(
        "nodes: coin={coin} ok={} restarted={} rolled_back={} {:.1}s",
        outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds
    );
    outcome_page(&outcome)
}

// ------------------------------------------------------------------ add a coin

/// Family of a declared coin: the one of its definition; for a coin Miningcore's list does
/// not hold, a separate wallet service means the Monero family, as before families were
/// read from the list.
fn family_for(
    defs: &BTreeMap<String, coins::CoinDef>,
    coin: &str,
    node: &nodes::NodeAccess,
) -> Family {
    match defs.get(coin) {
        Some(def) => def.family,
        None if node.wallet.is_some() => Family::Cryptonote,
        None => Family::Bitcoin,
    }
}

/// Bitcoin-like node about to replace the one in place: its wallet must hold the addresses
/// where the pools of the coin keep rewards before paying them. Miningcore only writes a
/// warning in its log when it does not, and payments would then fail.
async fn bitcoin_wallet_check(
    node: &nodes::NodeAccess,
    held: &[String],
    shielded: &[String],
) -> Result<(), String> {
    for address in held {
        if nodes::address_info(node, address).await?.owned == Some(false) {
            return Err(format!(
                "l'adresse de la pool {address} n'appartient pas au portefeuille de ce nœud ; la pool ne pourrait plus payer les mineurs"
            ));
        }
    }
    for address in shielded {
        if !nodes::shielded_address_owned(node, address).await? {
            return Err(format!(
                "l'adresse protégée de la pool {address} n'appartient pas au portefeuille de ce nœud ; la pool ne pourrait plus payer les mineurs"
            ));
        }
    }
    Ok(())
}

/// Questions asked to a Kaspa-family node and to its wallet service before Miningcore is
/// touched: the node must be ready, the wallet service must hold the pool address and
/// accept the wallet password. Returns what was found and the network the node names.
async fn kaspa_access_check(
    node: &nodes::NodeAccess,
    (node_service, wallet_service): &(String, String),
    pool_address: &str,
) -> Result<(Vec<String>, String), String> {
    let wallet = node
        .wallet
        .as_ref()
        .ok_or("service de portefeuille non renseigné")?;
    let state = kaspa::node_state(&node.host, node.port, node_service).await?;
    kaspa::node_ready(&state)?;
    let mut steps = vec![format!(
        "Nœud joint : logiciel « {} », réseau « {} », {} pair(s), index UTXO actif.",
        state.version, state.network, state.peers
    )];
    let held = kaspa::wallet_addresses(&wallet.host, wallet.port, wallet_service).await?;
    if !held.iter().any(|a| a == pool_address) {
        return Err(format!(
            "l'adresse de la pool n'est pas une adresse du portefeuille tenu par le service de portefeuille ({} adresse(s) connue(s) de lui). Miningcore refuse de démarrer la pool dans ce cas",
            held.len()
        ));
    }
    let version = kaspa::wallet_version(&wallet.host, wallet.port, wallet_service).await;
    steps.push(format!(
        "Service de portefeuille joint{} : l'adresse de la pool est l'une des siennes.",
        if version.is_empty() {
            String::new()
        } else {
            format!(" (version {version})")
        }
    ));
    let password = wallet.password.as_deref().unwrap_or_default();
    kaspa::wallet_password_check(&wallet.host, wallet.port, wallet_service, password).await?;
    steps.push("Mot de passe du portefeuille : accepté par le service de portefeuille.".into());
    Ok((steps, state.network))
}

/// The checks of a Kaspa-family coin before it is added.
async fn kaspa_checks(
    new: &coins::NewCoin,
    prefixes: &kaspa::Prefixes,
) -> Result<Vec<String>, String> {
    let services = new
        .services
        .as_ref()
        .ok_or("noms de service non renseignés")?;
    // The addresses first: a typing mistake is told apart from a wallet that lacks the address.
    let state = kaspa::node_state(&new.node.host, new.node.port, &services.0).await?;
    kaspa::check_address(&new.address, prefixes, &state.network)?;
    if let Some(fee_address) = &new.fee_address {
        kaspa::check_address(fee_address, prefixes, &state.network)?;
    }
    let (mut steps, _) = kaspa_access_check(&new.node, services, &new.address).await?;
    steps.push(if new.fee_address.is_some() {
        "Adresse de la pool et adresse des frais : valides pour ce réseau.".to_string()
    } else {
        "Adresse de la pool : valide pour ce réseau.".to_string()
    });
    Ok(steps)
}

/// Questions asked to a Monero-family node and to its wallet service before Miningcore is
/// touched: both must answer, and the wallet opened by the service must be the pool's.
async fn monero_access_check(
    node: &nodes::NodeAccess,
    pool_address: &str,
) -> Result<Vec<String>, String> {
    let wallet = node
        .wallet
        .as_ref()
        .ok_or("service de portefeuille non renseigné")?;
    let state = nodes::monero_probe(node).await?;
    let network = if state.nettype.is_empty() {
        String::new()
    } else {
        format!("réseau « {} », ", state.nettype)
    };
    let mut steps = vec![format!("Nœud joint : {network}hauteur {}.", state.height)];
    let held = nodes::monero_wallet_address(wallet).await?;
    if held != pool_address {
        return Err(format!(
            "l'adresse de la pool doit être l'adresse principale du portefeuille ouvert par le service de portefeuille, qui est {held}"
        ));
    }
    steps.push(
        "Service de portefeuille joint : l'adresse de la pool est l'adresse principale de son portefeuille."
            .to_string(),
    );
    Ok(steps)
}

/// The checks of a Monero-family coin before it is added.
async fn monero_checks(new: &coins::NewCoin) -> Result<Vec<String>, String> {
    let mut steps = monero_access_check(&new.node, &new.address).await?;
    let wallet = new
        .node
        .wallet
        .as_ref()
        .ok_or("service de portefeuille non renseigné")?;
    let network = nodes::monero_probe(&new.node).await?.nettype;
    let mut addresses = vec![("Adresse de la pool", &new.address)];
    if let Some(fee_address) = &new.fee_address {
        addresses.push(("Adresse des frais", fee_address));
    }
    for (label, address) in addresses {
        match nodes::monero_validate(wallet, address).await? {
            Some(info) => {
                if !network.is_empty() && !info.nettype.is_empty() && info.nettype != network {
                    return Err(format!(
                        "l'adresse {address} est une adresse du réseau « {} », alors que le nœud est sur « {network} »",
                        info.nettype
                    ));
                }
                steps.push(format!("{label} : valide."));
            }
            None => steps.push(format!(
                "{label} : non vérifiée, le service de portefeuille ne sait pas valider une adresse."
            )),
        }
    }
    Ok(steps)
}

/// The checks of a Zecnero coin before it is added: the addresses are unified addresses
/// of the node's network, the wallet can pay the fee address, and node and wallet service
/// pass the checks of an access change.
async fn zecnero_checks(new: &coins::NewCoin) -> Result<Vec<String>, String> {
    let wallet = new
        .node
        .wallet
        .as_ref()
        .ok_or("service de portefeuille non renseigné")?;
    // The addresses first: a typing mistake is told apart from a wallet that lacks the address.
    if !zecnero::unified_address(&new.node, &new.address).await? {
        return Err(
            "l'adresse de la pool n'est pas une adresse unifiée du réseau de ce nœud".into(),
        );
    }
    let mut steps = zecnero::access_check(&new.node, &new.address).await?;
    if let Some(fee_address) = &new.fee_address {
        if !zecnero::unified_address(&new.node, fee_address).await? {
            return Err(
                "l'adresse des frais n'est pas une adresse unifiée du réseau de ce nœud".into(),
            );
        }
        let check = zecnero::wallet_address(wallet, fee_address).await?;
        if !check.payable {
            return Err(format!(
                "le portefeuille ne pourrait pas payer l'adresse des frais ({})",
                if check.reason.is_empty() {
                    "raison non précisée"
                } else {
                    &check.reason
                }
            ));
        }
        steps.push(
            "Adresse de la pool et adresse des frais : adresses unifiées de ce réseau.".into(),
        );
    } else {
        steps.push("Adresse de la pool : adresse unifiée de ce réseau.".into());
    }
    Ok(steps)
}

/// The "add a coin" pages. Without a coin in `values`: the choice of the coin. With one:
/// the form of its family. `values` refills what was typed when the form comes back with
/// an error; the RPC password is never sent back.
fn coin_form(
    csrf: &str,
    defs: &BTreeMap<String, coins::CoinDef>,
    model: &Model,
    values: &HashMap<String, String>,
    error: Option<&str>,
) -> Response {
    let value = |name: &str| esc(values.get(name).map(String::as_str).unwrap_or_default());
    let or = |name: &str, default: &str| match values.get(name) {
        Some(v) => esc(v),
        None => default.to_string(),
    };
    let checked = |name: &str| {
        if values.contains_key(name) {
            " checked"
        } else {
            ""
        }
    };
    let error = error
        .map(|e| format!(r#"<div class="note bad">{}</div>"#, esc(e)))
        .unwrap_or_default();
    let chosen = values
        .get("coin")
        .and_then(|id| defs.get(id).map(|def| (id, def)))
        .filter(|(id, _)| !model.coins.contains(id));

    let Some((coin, def)) = chosen else {
        // First step: which coin.
        let mut choices: Vec<(&String, &coins::CoinDef)> = defs
            .iter()
            .filter(|(id, _)| !model.coins.contains(id))
            .collect();
        choices.sort_by_key(|(id, def)| (def.name.to_lowercase(), id.to_string()));
        // `listed_as`: the family as Miningcore names it; `None` for the coins defined here.
        let group = |listed_as: Option<&str>, label: &str| {
            let mut options = String::new();
            for (id, def) in choices.iter().filter(|(_, d)| match listed_as {
                Some(family) => !d.defined_here && d.listed_as == family,
                None => d.defined_here,
            }) {
                options.push_str(&format!(
                    r#"<option value="{id}">{name} ({symbol}) — {id}</option>"#,
                    id = esc(id),
                    name = esc(&def.name),
                    symbol = esc(&def.symbol),
                ));
            }
            if options.is_empty() {
                String::new()
            } else {
                format!(r#"<optgroup label="{label}">{options}</optgroup>"#)
            }
        };
        let body = format!(
            r#"<header><h1>Ajouter une monnaie</h1><p><a href="/admin/">Retour</a></p></header>
{error}
<div class="note">Monnaies proposées : celles des familles « bitcoin » (Bitcoin, Litecoin, Dogecoin et leurs dérivés), « progpow » (Ravencoin, Firo et leurs dérivés), « cryptonote » (Monero et ses dérivés), « kaspa » (Kaspa et ses dérivés) et « zecnero » de Miningcore, minées séparément. Le minage fusionné n'est pas créé ici.<br>
Essayées sur le laboratoire : Bitcoin, Litecoin, Dogecoin, Ravencoin, Monero, Kaspa et Zecnero. Zecnero demande la version xtrapool-4 de Miningcore : avant elle, il n'est pas dans cette liste.<br>
Une monnaie absente de cette liste mais qui fonctionne comme l'une d'elles se déclare d'abord dans <a href="/admin/coins/define">Définir une monnaie</a>.</div>
<form method="get" action="/admin/coins/new">
<p><label>Monnaie<br><select name="coin" required><option value="">— choisir —</option>{defined}{bitcoin}{progpow}{equihash}{cryptonote}{kaspa}{zecnero}</select></label></p>
<p class="row"><button type="submit">Continuer</button></p>
</form>"#,
            defined = group(None, "Monnaies définies ici"),
            bitcoin = group(Some("bitcoin"), "Famille Bitcoin"),
            progpow = group(Some("progpow"), "Famille Ravencoin (progpow)"),
            cryptonote = group(Some("cryptonote"), "Famille Monero (cryptonote)"),
            kaspa = group(Some("kaspa"), "Famille Kaspa"),
            zecnero = group(Some("zecnero"), "Zecnero"),
            equihash = group(Some("equihash"), "Famille Zcash (equihash)"),
        );
        return page("Ajouter une monnaie", &body).into_response();
    };

    let mode = |prefix: &str, title: &str, extra: &str| {
        format!(
            r#"<fieldset><legend><label class="row"><input type="checkbox" name="{prefix}" value="on"{on}> {title}</label></legend>
<p><label>Port de minage (1024 à 65535)<br><input type="text" name="{prefix}_port" value="{port}" inputmode="numeric" maxlength="5"></label></p>
<p><label>Difficulté de départ<br><input type="text" name="{prefix}_diff" value="{diff}" inputmode="decimal" maxlength="20"></label></p>
<p><label>Difficulté minimale (ajustement automatique)<br><input type="text" name="{prefix}_mindiff" value="{mindiff}" inputmode="decimal" maxlength="20"></label></p>
<p><label>Paiement minimum, en unités de la monnaie<br><input type="text" name="{prefix}_minpay" value="{minpay}" inputmode="decimal" maxlength="20"></label></p>{extra}</fieldset>"#,
            on = checked(prefix),
            port = value(&format!("{prefix}_port")),
            diff = value(&format!("{prefix}_diff")),
            mindiff = value(&format!("{prefix}_mindiff")),
            minpay = value(&format!("{prefix}_minpay")),
        )
    };
    let direct_solo = if coin == "bitcoin" {
        format!(
            r#"<p><label class="row"><input type="checkbox" name="direct_solo" value="on"{}> Solo direct : le bloc paie le mineur directement, la pool ne détient rien</label></p>"#,
            checked("direct_solo")
        )
    } else {
        String::new()
    };
    let pplns_example = if def.family == Family::Kaspa {
        "0.5"
    } else {
        "2"
    };
    let solo = mode("solo", "Mode solo", &direct_solo);
    let pplns = mode(
        "pplns",
        "Mode PPLNS",
        &format!(
            r#"<p><label>Fenêtre PPLNS (facteur)<br><input type="text" name="pplns_factor" value="{}" inputmode="decimal" maxlength="10"></label>
<span class="muted">{} est la valeur de l'exemple {}.</span></p>"#,
            or("pplns_factor", pplns_example),
            pplns_example.replace('.', ","),
            if def.family == Family::Zecnero {
                "Monero de Miningcore"
            } else {
                "de Miningcore pour cette famille"
            },
        ),
    );
    let (note, access, address_label, address_hint, mining_hint) = match def.family {
        Family::Bitcoin => (
            "« Vérifier et ajouter » interroge d'abord le nœud et lui fait contrôler les adresses ; au moindre refus, rien n'est changé.".to_string(),
            format!(
                r#"<h2>Nœud de la monnaie</h2>
<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Identifiant RPC<br><input type="text" name="user" value="{user}" required maxlength="128" autocomplete="off"></label></p>
<p><label>Mot de passe RPC<br><input type="password" name="password" required maxlength="256" autocomplete="new-password"></label></p>
<p><label class="row"><input type="checkbox" name="ssl" value="on"{ssl}> Connexion chiffrée (TLS), certificat vérifié</label></p>
<p><label>Annonce des blocs par ZMQ (facultatif)<br><input type="text" name="zmq" value="{zmq}" placeholder="tcp://adresse:port" maxlength="270"></label></p>"#,
                host = value("host"),
                port = value("port"),
                user = value("user"),
                ssl = checked("ssl"),
                zmq = value("zmq"),
            ),
            "Adresse de la pool (une adresse du portefeuille du nœud)",
            "Deux formes sont acceptées : adresse classique d'une clé (P2PKH) ou adresse bech32 d'une clé (P2WPKH). Le nœud dit laquelle.",
            if def.listed_as == "equihash" {
                r#"<p class="muted">Valeurs de l'exemple Zcash de Miningcore : difficulté de départ 0,1 (minimale 0,01) sur un port, 12,8 (minimale 6,4) sur un port à haute difficulté.</p>"#
            } else {
                ""
            },
        ),
        Family::Cryptonote => (
            "« Vérifier et ajouter » interroge d'abord le nœud et le service de portefeuille ; au moindre refus, rien n'est changé.<br>
<strong>Le nœud et le service de portefeuille doivent être lancés sans identifiant</strong> (sans <code>--rpc-login</code>) : Miningcore ne sait pas s'identifier auprès des programmes de cette famille. Ils ne doivent être joignables que par ce serveur.".to_string(),
            format!(
                r#"<h2>Nœud de la monnaie</h2>
<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label class="row"><input type="checkbox" name="ssl" value="on"{ssl}> Connexion chiffrée (TLS) vers le nœud, certificat vérifié</label></p>
<h2>Service de portefeuille</h2>
<p class="muted">Programme séparé du nœud (pour Monero : <code>monero-wallet-rpc</code>), qui tient ouvert le portefeuille de la pool.</p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label></p>"#,
                host = value("host"),
                port = value("port"),
                ssl = checked("ssl"),
                wallet_host = value("wallet_host"),
                wallet_port = value("wallet_port"),
            ),
            "Adresse de la pool (l'adresse principale du portefeuille ouvert par le service)",
            "Miningcore exige exactement cette adresse : ni sous-adresse, ni adresse intégrée.",
            r#"<p class="muted">Pour cette famille, les difficultés sont des nombres entiers, de 1 à 42 524 428. Une difficulté de 1 vaut un seul hachage : avec une difficulté de départ trop basse, un mineur envoie plus de parts que Miningcore n'en traite et sa connexion est coupée. Valeurs de l'exemple Monero de Miningcore : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes, 200 000 (100 000) pour de grosses machines.</p>"#,
        ),
        Family::Kaspa => (
            "« Vérifier et ajouter » interroge d'abord le nœud et le service de portefeuille ; au moindre refus, rien n'est changé.<br>
Le nœud doit être lancé avec son index UTXO (pour Kaspa : option <code>--utxoindex</code>), être synchronisé et connecté au réseau.<br>
<strong>Miningcore joint le nœud et le service de portefeuille sans identifiant</strong>, et envoie le mot de passe du portefeuille au service de portefeuille à chaque paiement : ces deux programmes ne doivent être joignables que par ce serveur.".to_string(),
            format!(
                r#"<h2>Nœud de la monnaie</h2>
<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port gRPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label>
<span class="muted">Pour Kaspa : 16110 sur le réseau principal.</span></p>
<h2>Service de portefeuille</h2>
<p class="muted">Programme séparé du nœud (pour Kaspa : <code>kaspawallet start-daemon</code>), qui tient le portefeuille de la pool.</p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label>
<span class="muted">Pour Kaspa : 8082.</span></p>
<p><label>Mot de passe du portefeuille<br><input type="password" name="wallet_password" required maxlength="256" autocomplete="new-password"></label>
<span class="muted">Celui choisi à la création du portefeuille. Il est vérifié auprès du service de portefeuille, puis écrit dans la configuration de Miningcore, qui en a besoin pour signer les paiements.</span></p>
<h2>Noms des services gRPC</h2>
<p class="muted">À ne changer que pour une monnaie dérivée dont les programmes ont été renommés : ces noms se lisent dans ses fichiers de protocole (<code>.proto</code>). Les valeurs proposées sont celles de Kaspa.</p>
<p><label>Service du nœud<br><input type="text" name="node_service" value="{node_service}" required maxlength="100"></label></p>
<p><label>Service du portefeuille<br><input type="text" name="wallet_service" value="{wallet_service}" required maxlength="100"></label></p>"#,
                host = value("host"),
                port = value("port"),
                wallet_host = value("wallet_host"),
                wallet_port = value("wallet_port"),
                node_service = or("node_service", kaspa::NODE_SERVICE),
                wallet_service = or("wallet_service", kaspa::WALLET_SERVICE),
            ),
            "Adresse de la pool (une adresse du portefeuille tenu par le service de portefeuille)",
            "Avec son préfixe, par exemple « kaspa:… ». Pour Kaspa, le portefeuille en donne une par <code>kaspawallet new-address</code>.",
            r#"<p class="muted">Valeurs de l'exemple Kaspa de Miningcore : difficulté de départ 4 (minimale 2) sur un port, 256 (minimale 128) sur un port à haute difficulté.</p>"#,
        ),
        Family::Zecnero => (
            "« Vérifier et ajouter » interroge d'abord le nœud et le service de portefeuille ; au moindre refus, rien n'est changé.<br>
<strong>Le nœud est joint sans identifiant</strong> : <code>zecnerod</code> n'en a pas de fixe, il doit tourner avec <code>enable_cookie_auth = false</code>. Son port RPC permet de l'arrêter, et le service de portefeuille peut dépenser les fonds de la pool : <strong>ces deux ports ne doivent être joignables que par ce serveur</strong> (pare-feu de la machine du nœud).<br>
Chaque bloc paie l'adresse de minage réglée dans le nœud (<code>miner_address</code>) : ce doit être celle du portefeuille de la pool.".to_string(),
            format!(
                r#"<h2>Nœud de la monnaie</h2>
<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label>
<span class="muted">8732 sur le réseau principal.</span></p>
<h2>Service de portefeuille</h2>
<p class="muted">Programme séparé du nœud (<code>zecnero-wallet serve</code>), qui tient ouvert le portefeuille de la pool, protège les pièces minées et paie les mineurs.</p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label>
<span class="muted">8735 sur le réseau principal.</span></p>
<p><label>Jeton du service de portefeuille<br><input type="password" name="wallet_token" required maxlength="256" autocomplete="new-password"></label>
<span class="muted">Le contenu du fichier <code>.rpc-token</code> créé à côté du portefeuille. Il est vérifié auprès du service, puis écrit dans la configuration de Miningcore. Qui le détient peut dépenser les fonds de la pool.</span></p>"#,
                host = value("host"),
                port = value("port"),
                wallet_host = value("wallet_host"),
                wallet_port = value("wallet_port"),
            ),
            "Adresse de la pool (l'adresse unifiée du portefeuille ouvert par le service)",
            "Elle commence par « nu1 » et se lit avec <code>zecnero-wallet unified-address</code>. Ce n'est pas l'adresse de minage (« N1… »), qui va dans <code>zecnerod.toml</code>. L'adresse des frais, s'il y en a, est aussi une adresse unifiée. Les mineurs se connectent avec leur propre adresse unifiée.",
            r#"<p class="muted">Les difficultés sont des nombres entiers, de 1 à 42 524 428, comme pour la famille Monero : une difficulté de 1 vaut un seul hachage, et une difficulté de départ trop basse fait envoyer au mineur plus de parts que Miningcore n'en traite. Valeurs de l'exemple Monero de Miningcore, RandomX aussi : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes. Les blocs sont crédités après 30 confirmations (réglable ensuite, page « Difficultés »).</p>"#,
        ),
    };
    let body = format!(
        r#"<header><h1>Ajouter une monnaie</h1><p><a href="/admin/">Retour</a></p></header>
{error}
<div class="note">{note}<br>
Si tous les contrôles passent, Miningcore est redémarré, ce qui <strong>déconnecte tous les mineurs, de quelques secondes à une minute environ</strong>, puis contrôlé ; en cas d'échec, la monnaie n'est pas ajoutée et l'état précédent est rétabli.</div>
<style>fieldset{{border:1px solid #8885;margin:1rem 0;padding:.2rem 1rem}}</style>
<form method="post" action="/admin/coins/new">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<h2>Monnaie</h2>
<p>{name} ({symbol}) — {coin} · <a href="/admin/coins/new">changer de monnaie</a></p>
{access}
<h2>Adresses</h2>
<p><label>{address_label}<br><input type="text" name="address" value="{address}" required maxlength="{address_max}" autocomplete="off"></label><br>
<span class="muted">{address_hint}</span></p>
{shielded}
<p><label>Frais de la pool, en %<br><input type="text" name="fee_percent" value="{fee_percent}" required inputmode="decimal" maxlength="8"></label></p>
<p><label>Adresse qui reçoit les frais (obligatoire si les frais ne sont pas nuls)<br><input type="text" name="fee_address" value="{fee_address}" maxlength="{address_max}" autocomplete="off"></label></p>
<h2>Minage</h2>
<p><label>Adresse d'écoute des ports de minage<br><input type="text" name="listen" value="{listen}" required maxlength="253"></label>
<span class="muted">« * » : toutes les adresses de ce serveur.</span></p>
{mining_hint}{solo}{pplns}
<h2>Ports chiffrés (TLS)</h2>
<p><label><input type="checkbox" name="tls"{tls}> Ouvrir aussi un port chiffré à côté de chaque port de minage</label>
<span class="muted">Son numéro est celui du port de minage plus 20000 (3333 → 23333). Il est à ouvrir lui aussi dans le pare-feu du serveur. Demande le certificat créé par <code>sudo installation/install.sh</code>. Se change ensuite dans « Difficultés et ports chiffrés ».</span></p>
<p class="muted">Les difficultés se modifient ensuite sans retirer la monnaie, dans « Difficultés et ports chiffrés ».</p>
<p class="row"><button type="submit">Vérifier et ajouter</button></p>
</form>"#,
        csrf = esc(csrf),
        tls = checked("tls"),
        coin = esc(coin),
        name = esc(&def.name),
        symbol = esc(&def.symbol),
        address = value("address"),
        shielded = if def.shielded {
            format!(
                r#"<p><label>Adresse protégée de la pool (adresse « z » du portefeuille du nœud)<br><input type="text" name="shielded_address" value="{}" required maxlength="110" autocomplete="off"></label><br>
<span class="muted">Miningcore refuse de démarrer la pool sans elle : il y fait passer les récompenses avant de payer les mineurs. Sur le nœud de Zcash : <code>z_getnewaddress sapling</code>.</span></p>"#,
                value("shielded_address")
            )
        } else {
            String::new()
        },
        fee_percent = value("fee_percent"),
        fee_address = value("fee_address"),
        // A unified address is longer than the addresses of the other families.
        address_max = if def.family == Family::Zecnero {
            512
        } else {
            110
        },
        listen = or("listen", "*"),
    );
    page("Ajouter une monnaie", &body).into_response()
}

async fn coin_new_page(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let loaded = ops::load_base(&app.settings)
        .and_then(|(_, model)| Ok((model, coins::load_coin_defs(&app.settings)?)));
    match loaded {
        Ok((model, defs)) => {
            // Only the choice of the coin travels in the address of the page.
            let mut values = HashMap::new();
            let mut error = None;
            if let Some(coin) = query.get("coin").filter(|c| !c.is_empty()) {
                if defs.contains_key(coin) && !model.coins.contains(coin) {
                    values.insert("coin".to_string(), coin.clone());
                } else {
                    error = Some(
                        "Monnaie inconnue, d'une famille non prise en charge, ou déjà déclarée.",
                    );
                }
            }
            coin_form(&csrf, &defs, &model, &values, error)
        }
        Err(e) => message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Configuration illisible",
            "bad",
            &e,
        ),
    }
}

/// (pool, port) of every mining port declared, for the checks of an encrypted port.
fn used_ports(model: &Model) -> Vec<(String, u16)> {
    model
        .pools
        .iter()
        .flat_map(|pool| pool.ports.iter().map(|(_, port)| (pool.id.clone(), *port)))
        .collect()
}

/// The part of a form that opens or closes the encrypted ports of a coin.
fn tls_fieldset(app: &Shared, added: &coins::Added, coin: &str, clear_ports: &[u32]) -> String {
    let twins = |ports: &[u32]| {
        ports
            .iter()
            .map(|p| format!("{p} → {}", p + tls::PORT_OFFSET))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !tls::available(&app.settings) {
        return format!(
            r#"<fieldset><legend>Ports chiffrés (TLS)</legend><p class="muted">Le certificat des ports chiffrés n'est pas en place sur ce serveur (<code>{}</code>). Il est créé par la mise à jour : <code>sudo installation/install.sh</code>. Les ports chiffrés pourront ensuite s'ouvrir ici.</p></fieldset>"#,
            esc(&tls::pfx_path(&app.settings))
        );
    }
    let fingerprint = match tls::fingerprint(&app.settings) {
        Some(hex) => format!(
            " Empreinte SHA-256 du certificat, qu'un mineur peut exiger (<code>--tls-fingerprint</code> pour XMRig) : <code>{hex}</code>."
        ),
        None => String::new(),
    };
    format!(
        r#"<fieldset><legend>Ports chiffrés (TLS)</legend>
<input type="hidden" name="tls_form" value="1">
<p><label><input type="checkbox" name="tls"{checked}> Ouvrir un port chiffré à côté de chaque port de minage</label></p>
<p class="muted">Chaque port chiffré porte le numéro de son port de minage plus {offset} ({twins}) et suit ses difficultés. Les ports actuels restent ouverts : rien ne change pour les mineurs en place. <strong>Ces ports sont aussi à ouvrir dans le pare-feu du serveur</strong> (<code>ufw allow PORT/tcp</code>).<br>
Le certificat est privé : un mineur chiffre sa connexion (option <code>--tls</code> de XMRig), mais ne vérifie l'identité de la pool que s'il exige l'empreinte du certificat.{fingerprint}</p></fieldset>"#,
        checked = if tls::enabled(added, coin) {
            " checked"
        } else {
            ""
        },
        offset = tls::PORT_OFFSET,
        twins = twins(clear_ports),
    )
}

/// The pool beside Miningcore that a port belongs to, by the installer's list: such a
/// port stays reserved even while that pool is stopped.
fn reserved_port(settings: &Settings, port: u16) -> Option<String> {
    external::declared(settings)
        .into_iter()
        .find(|pool| pool.port == port || pool.second_port == Some(port))
        .map(|pool| pool.label)
}

/// Asks every pool beside Miningcore at once; the answers are awaited where they are used.
fn read_external(
    settings: &Settings,
) -> Vec<(external::Pool, tokio::task::JoinHandle<external::Reading>)> {
    let sources = Arc::new(external::sources(settings));
    external::declared(settings)
        .into_iter()
        .map(|pool| {
            let (asked, sources) = (pool.clone(), sources.clone());
            (
                pool,
                tokio::spawn(async move { external::read(&asked, &sources).await }),
            )
        })
        .collect()
}

async fn collect_external(
    asked: Vec<(external::Pool, tokio::task::JoinHandle<external::Reading>)>,
) -> Vec<(external::Pool, external::Reading)> {
    let mut out = Vec::new();
    for (pool, task) in asked {
        let reading = task.await.unwrap_or_else(|e| external::Reading {
            stats: Err(format!("lecture interrompue : {e}")),
            service: None,
            stats_from: None,
            service_from: None,
        });
        out.push((pool, reading));
    }
    out
}

/// True when nothing on this server listens on the port yet.
fn port_is_free(listen: &str, port: u16) -> bool {
    let address = if listen == "*" { "0.0.0.0" } else { listen };
    std::net::TcpListener::bind((address, port)).is_ok()
}

async fn coin_new_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let loaded = ops::load_base(&app.settings).and_then(|(base, model)| {
        let state = ops::load_state(&app.settings, &model)?;
        Ok((
            base,
            model,
            state,
            coins::load_added(&app.settings)?,
            nodes::load_nodes(&app.settings)?,
            coins::load_coin_defs(&app.settings)?,
        ))
    });
    let (base, model, state, added, saved_nodes, defs) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    // The form comes back with what was typed, minus the password.
    let mut typed = form.clone();
    typed.remove("password");
    typed.remove("wallet_password");
    typed.remove("csrf");
    let back = |text: &str| coin_form(&csrf, &defs, &model, &typed, Some(text));

    let family = coins::family_of(
        &defs,
        form.get("coin").map(String::as_str).unwrap_or_default(),
    );
    let mut new = match nodes::from_form(&form, None, family)
        .and_then(|node| coins::from_form(&form, &defs, &model, node))
    {
        Ok(n) => n,
        Err(e) => return back(&e),
    };
    for mode in new.solo.iter().chain(new.pplns.iter()) {
        if let Some(owner) = reserved_port(&app.settings, mode.port) {
            return back(&format!(
                "Le port {} est celui de la pool {owner}, qui tourne à côté de Miningcore. Rien n'a été changé.",
                mode.port
            ));
        }
        if !port_is_free(&new.listen, mode.port) {
            return back(&format!(
                "Le port {} est déjà utilisé sur ce serveur. Rien n'a été changé.",
                mode.port
            ));
        }
    }

    // Everything the node can refuse is asked before Miningcore is touched.
    let unchanged = "Rien n'a été changé et Miningcore n'a pas été redémarré";
    let mut first_steps = Vec::new();
    if new.family == Family::Cryptonote {
        match monero_checks(&new).await {
            Ok(steps) => first_steps = steps,
            Err(e) => return back(&format!("{unchanged} : {e}.")),
        }
    } else if new.family == Family::Zecnero {
        match zecnero_checks(&new).await {
            Ok(steps) => first_steps = steps,
            Err(e) => return back(&format!("{unchanged} : {e}.")),
        }
    } else if new.family == Family::Kaspa {
        let prefixes = defs
            .get(&new.coin)
            .and_then(|d| d.prefixes.clone())
            .unwrap_or_default();
        match kaspa_checks(&new, &prefixes).await {
            Ok(steps) => first_steps = steps,
            Err(e) => return back(&format!("{unchanged} : {e}.")),
        }
    } else {
        match nodes::probe(&new.node).await {
            Ok(text) => first_steps.push(text),
            Err(e) => return back(&format!("{unchanged} : {e}.")),
        }
        let info = match nodes::address_info(&new.node, &new.address).await {
            Ok(i) => i,
            Err(e) => return back(&format!("{unchanged} : {e}.")),
        };
        let Some(kind) = info.kind else {
            return back(&format!(
            "{unchanged} : l'adresse de la pool est d'une forme que Miningcore ne sait pas payer correctement (adresse de script ou taproot). Utiliser une adresse classique d'une clé (P2PKH) ou bech32 d'une clé (P2WPKH)."
        ));
        };
        let holds_rewards = new.pplns.is_some() || (new.solo.is_some() && !new.direct_solo);
        match info.owned {
        Some(true) => first_steps
            .push("Adresse de la pool : valide, détenue par le portefeuille du nœud.".to_string()),
        Some(false) if holds_rewards => {
            return back(&format!(
                "{unchanged} : l'adresse de la pool n'appartient pas au portefeuille du nœud. Les récompenses y arriveraient sans que la pool puisse payer les mineurs."
            ))
        }
        Some(false) => first_steps.push(
            "Adresse de la pool : valide, mais hors du portefeuille du nœud (accepté en solo direct seul)."
                .to_string(),
        ),
        None => first_steps.push(
            "Adresse de la pool : valide (le nœud ne dit pas si son portefeuille la détient)."
                .to_string(),
        ),
    }
        if let Some(fee_address) = &new.fee_address {
            match nodes::address_info(&new.node, fee_address).await {
                Ok(_) => first_steps.push("Adresse des frais : valide.".to_string()),
                Err(e) => return back(&format!("{unchanged} : {e}.")),
            }
        }
        new.address_kind = kind;
        if let Some(shielded) = &new.shielded_address {
            match nodes::shielded_address_owned(&new.node, shielded).await {
                Ok(true) => first_steps
                    .push("Adresse protégée de la pool : tenue par le portefeuille du nœud.".to_string()),
                Ok(false) => {
                    return back(&format!(
                        "{unchanged} : l'adresse protégée de la pool n'appartient pas au portefeuille du nœud ; la pool ne pourrait pas payer."
                    ))
                }
                Err(e) => return back(&format!("{unchanged} : {e}.")),
            }
        }
    }

    let prefix = coins::pool_prefix(&defs, &new.coin);
    let mut pools = coins::build_pools(&new, &prefix);
    if form.get("tls").is_some_and(|v| v == "on") {
        if !tls::available(&app.settings) {
            return back(&format!(
                "{unchanged} : le certificat des ports chiffrés n'est pas en place sur ce serveur. Lancer d'abord la mise à jour (sudo installation/install.sh), ou décocher « Ports chiffrés »."
            ));
        }
        let mut twins = coins::Added {
            pools,
            ..Default::default()
        };
        let pfx = tls::pfx_path(&app.settings);
        if let Err(e) = tls::set(&mut twins, &new.coin, Some(&pfx), &used_ports(&model)) {
            return back(&format!("{unchanged} : {e}"));
        }
        for (pool, _, port) in tls::ports(&twins, &new.coin) {
            if let Some(owner) = u16::try_from(port)
                .ok()
                .and_then(|p| reserved_port(&app.settings, p))
            {
                return back(&format!(
                    "{unchanged} : pool {pool}, le port chiffré {port} est celui de la pool {owner}, qui tourne à côté de Miningcore."
                ));
            }
            if !u16::try_from(port).is_ok_and(|p| port_is_free(&new.listen, p)) {
                return back(&format!(
                    "{unchanged} : pool {pool}, le port chiffré {port} est déjà utilisé sur ce serveur."
                ));
            }
            first_steps.push(format!("Port chiffré {port} ouvert pour la pool {pool}."));
        }
        pools = twins.pools;
    }
    let mut new_base = base.clone();
    // A coin defined from the page: Miningcore must read its definition from now on.
    if let Err(e) = coins::merge_added(&mut new_base, &pools)
        .and_then(|_| define::attach(&mut new_base, &app.settings))
    {
        return back(&format!("{unchanged} : {e}."));
    }
    let mut wanted_added = added.clone();
    wanted_added.pools.extend(pools);
    if let Some(def) = defs.get(&new.coin) {
        wanted_added
            .labels
            .insert(new.coin.clone(), def.name.clone());
    }
    let mut new_model = match Model::from_base(&new_base) {
        Ok(m) => m,
        Err(e) => return back(&format!("{unchanged} : {e}.")),
    };
    new_model.labels = wanted_added.labels.clone();
    // An access left over in the nodes file for a coin of the same name must not replace
    // the one just typed.
    let mut wanted_nodes = saved_nodes.clone();
    wanted_nodes.remove(&new.coin);
    let mut old_base = base.clone();
    nodes::apply_nodes(&mut old_base, &model, &saved_nodes);
    nodes::apply_nodes(&mut new_base, &new_model, &wanted_nodes);
    let mut wanted_state = state.clone();
    wanted_state.coins.insert(new.coin.clone(), CoinState::On);

    // Saved first so that the files and the running configuration cannot disagree after a
    // crash; put back if Miningcore does not come up with the new coin.
    let saved = coins::save_added(&app.settings, &wanted_added).and_then(|_| {
        if wanted_nodes != saved_nodes {
            nodes::save_nodes(&app.settings, &wanted_nodes)
        } else {
            Ok(())
        }
    });
    if let Err(e) = saved {
        let _ = coins::save_added(&app.settings, &added);
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    let before = ops::Target {
        base: &old_base,
        model: &model,
        state: &state,
    };
    let after = ops::Target {
        base: &new_base,
        model: &new_model,
        state: &wanted_state,
    };
    let mut outcome = ops::apply_change(&app.settings, &before, &after).await;
    if outcome.ok {
        outcome.steps.push(format!(
            "Monnaie ajoutée : {}.",
            app.settings.label(&new_model, &new.coin)
        ));
    } else {
        let restored = coins::save_added(&app.settings, &added).and_then(|_| {
            if wanted_nodes != saved_nodes {
                nodes::save_nodes(&app.settings, &saved_nodes)
            } else {
                Ok(())
            }
        });
        match restored {
            Ok(()) => outcome.steps.push("La monnaie n'a pas été ajoutée.".to_string()),
            Err(e) => outcome.steps.push(format!(
                "ATTENTION : la monnaie est restée enregistrée alors que Miningcore l'a refusée ({e})."
            )),
        }
    }
    for (i, step) in first_steps.into_iter().enumerate() {
        outcome.steps.insert(i, step);
    }
    eprintln!(
        "add coin: coin={} ok={} restarted={} rolled_back={} {:.1}s",
        new.coin, outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds
    );
    outcome_page(&outcome)
}

// ------------------------------------------------------------------ remove a coin

/// Coins that were added from the page, in the order of the configuration.
fn added_coins(model: &Model, added: &coins::Added) -> Vec<String> {
    model
        .coins
        .iter()
        .filter(|coin| {
            added
                .pools
                .iter()
                .any(|p| p.get("coin").and_then(Value::as_str) == Some(coin.as_str()))
        })
        .cloned()
        .collect()
}

async fn coin_remove_page(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let loaded = load_view(&app).and_then(|view| Ok((coins::load_added(&app.settings)?, view)));
    let (added, view) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let mut forms = String::new();
    for coin in added_coins(&view.model, &added) {
        let pools: Vec<&str> = view.model.pools_of(&coin).map(|p| p.id.as_str()).collect();
        let owed = ops::drain_info(view.db.as_ref(), &view.base, &view.model, &coin).await;
        let (status, removable) = match &owed {
            Ok(info) if info.complete() => {
                let dust = if info.dust.is_empty() {
                    String::new()
                } else {
                    format!(" {}", drain_text(&owed))
                };
                (
                    format!("La pool ne doit plus rien pour cette monnaie.{dust}"),
                    true,
                )
            }
            Ok(_) => (
                format!("Retrait impossible pour l'instant. {}", drain_text(&owed)),
                false,
            ),
            Err(e) => (
                format!(
                    "Retrait impossible : ce qui reste dû n'a pas pu être lu ({}).",
                    esc(e)
                ),
                false,
            ),
        };
        let button = if removable {
            format!(
                r#"<p><label class="row"><input type="checkbox" name="confirm" value="on" required> Je confirme le retrait de {label}</label></p>
<p class="row"><button type="submit">Retirer cette monnaie</button></p>"#,
                label = esc(&app.settings.label(&view.model, &coin)),
            )
        } else {
            String::new()
        };
        forms.push_str(&format!(
            r#"<form method="post" action="/admin/coins/remove" class="node">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<h2>{label}</h2><p class="muted">Pools : {pools} — état : {state}</p><p>{status}</p>{button}</form>"#,
            csrf = esc(&csrf),
            coin = esc(&coin),
            label = esc(&app.settings.label(&view.model, &coin)),
            pools = esc(&pools.join(", ")),
            state = view.state.coins[&coin].label_fr(),
        ));
    }
    if forms.is_empty() {
        forms = "<p>Aucune monnaie n'a été ajoutée depuis cette page.</p>".to_string();
    }
    let body = format!(
        r#"<header><h1>Retirer une monnaie</h1><p><a href="/admin/">Retour</a></p></header>
<div class="note">Seules les monnaies ajoutées depuis cette page peuvent être retirées ici, et seulement quand la pool ne doit plus rien à leurs mineurs.
Pour arrêter une monnaie sans la retirer, il suffit de la décocher sur la page principale.<br>
Retirer une monnaie supprime ses pools de la configuration et redémarre Miningcore, ce qui <strong>déconnecte tous les mineurs, de quelques secondes à une minute environ</strong>.
L'historique (parts, blocs, paiements) reste dans la base de données.</div>
<style>form.node{{border-top:1px solid #8885;margin-top:1.5rem;padding-top:.2rem}}</style>
{forms}"#
    );
    page("Retirer une monnaie", &body).into_response()
}

async fn coin_remove_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let refused = |text: &str| message_page(StatusCode::BAD_REQUEST, "Retrait refusé", "bad", text);
    let loaded = load_view(&app).and_then(|view| {
        Ok((
            coins::load_added(&app.settings)?,
            nodes::load_nodes(&app.settings)?,
            view,
        ))
    });
    let (added, saved_nodes, view) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let coin = form.get("coin").cloned().unwrap_or_default();
    if !added_coins(&view.model, &added).contains(&coin) {
        return refused("Cette monnaie n'a pas été ajoutée depuis cette page : elle ne peut pas être retirée ici.");
    }
    if !form.contains_key("confirm") {
        return refused("Case de confirmation non cochée. Rien n'a été changé.");
    }
    // Unknown counts as "something is owed": never remove a coin on a failed read.
    match ops::drain_info(view.db.as_ref(), &view.base, &view.model, &coin).await {
        Ok(info) if info.complete() => {}
        Ok(_) => {
            return refused("La pool doit encore des récompenses pour cette monnaie (blocs en attente ou soldes à payer). Rien n'a été changé.")
        }
        Err(e) => {
            return refused(&format!(
                "Ce qui reste dû n'a pas pu être lu ({e}). Rien n'a été changé."
            ))
        }
    }

    let mut wanted_added = added.clone();
    wanted_added
        .pools
        .retain(|p| p.get("coin").and_then(Value::as_str) != Some(coin.as_str()));
    wanted_added.labels.remove(&coin);
    let mut wanted_nodes = saved_nodes.clone();
    wanted_nodes.remove(&coin);
    // Saved first, as for the other changes; put back if Miningcore does not come up.
    let save = |added: &coins::Added, nodes_now: &nodes::Nodes| {
        coins::save_added(&app.settings, added).and_then(|_| {
            if wanted_nodes != saved_nodes {
                nodes::save_nodes(&app.settings, nodes_now)
            } else {
                Ok(())
            }
        })
    };
    if let Err(e) = save(&wanted_added, &wanted_nodes) {
        let _ = save(&added, &saved_nodes);
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    let after = load_view(&app);
    let mut outcome = match &after {
        Ok(new_view) => {
            let before = ops::Target {
                base: &view.base,
                model: &view.model,
                state: &view.state,
            };
            let after = ops::Target {
                base: &new_view.base,
                model: &new_view.model,
                state: &new_view.state,
            };
            ops::apply_change(&app.settings, &before, &after).await
        }
        Err(e) => {
            let mut outcome = Outcome::default();
            outcome.steps.push(format!("Refusé : {e}."));
            outcome
        }
    };
    if outcome.ok {
        outcome.steps.push(format!(
            "Monnaie retirée : {}.",
            app.settings.label(&view.model, &coin)
        ));
    } else {
        match save(&added, &saved_nodes) {
            Ok(()) => outcome.steps.push("La monnaie n'a pas été retirée.".to_string()),
            Err(e) => outcome.steps.push(format!(
                "ATTENTION : la monnaie est restée retirée des fichiers alors que le changement a échoué ({e})."
            )),
        }
    }
    eprintln!(
        "remove coin: coin={coin} ok={} restarted={} rolled_back={} {:.1}s",
        outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds
    );
    outcome_page(&outcome)
}

// ------------------------------------------------------------------ difficulties

/// A difficulty as it is typed: `25000`, not `25000.0`.
fn difficulty_text(value: f64) -> String {
    format!("{value}")
}

/// The coins of the pool, with the way to each one's settings.
async fn coins_page(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
    if session_csrf(&app, &headers).is_none() {
        return Redirect::to("/admin/login").into_response();
    }
    let loaded = load_view(&app).and_then(|view| {
        Ok((
            coins::load_added(&app.settings)?,
            coins::load_coin_defs(&app.settings)?,
            view,
        ))
    });
    let (added, defs, view) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let from_page = added_coins(&view.model, &added);
    let mut rows = String::new();
    for coin in &view.model.coins {
        let symbol = symbol_of(&defs, coin);
        let pools: Vec<String> = view
            .model
            .pools_of(coin)
            .map(|p| {
                let ports: Vec<String> = p.ports.iter().map(|(_, port)| port.to_string()).collect();
                format!(
                    "{} <span class=\"muted num\">{}</span>",
                    esc(&p.id),
                    esc(&ports.join(", "))
                )
            })
            .collect();
        let fee = match coins::fee_of(&added, coin) {
            Ok((percent, _)) if from_page.contains(coin) => format!("{percent} %"),
            _ => "—".to_string(),
        };
        let action = if from_page.contains(coin) {
            format!(
                r#"<a href="/admin/coins/edit?coin={}">Régler</a>"#,
                esc(coin)
            )
        } else {
            r#"<span class="muted">Écrite dans la configuration de référence</span>"#.to_string()
        };
        rows.push_str(&format!(
            r#"<tr><th scope="row"><div class="coin">{badge}<div>{label}</div></div></th><td>{state}</td><td>{pools}</td><td class="num">{fee}</td><td>{action}</td></tr>"#,
            badge = badge(coin, &symbol),
            label = esc(&app.settings.label(&view.model, coin)),
            state = view.state.coins[coin].label_fr(),
            pools = pools.join("<br>"),
        ));
    }
    let table = if rows.is_empty() {
        r#"<div class="note">Aucune monnaie n'est encore déclarée. Commencer par « Ajouter une monnaie ».</div>"#.to_string()
    } else {
        format!(
            r#"<div class="scroll"><table><thead><tr><th scope="col">Monnaie</th><th scope="col">État</th><th scope="col">Pools et ports</th><th scope="col">Frais</th><th scope="col"><br></th></tr></thead><tbody>{rows}</tbody></table></div>
<p class="muted">Une monnaie se coche ou se décoche sur le tableau de bord. « Régler » ouvre ses frais, ses paiements minimums, ses ports, ses difficultés et ses ports chiffrés.</p>"#
        )
    };
    let body = format!(
        r#"<header><h1>Monnaies</h1><div class="row"><a class="btn" href="/admin/coins/new">Ajouter une monnaie</a></div></header>
{table}
<p class="row"><a href="/admin/coins/define">Définir une monnaie absente de la liste de Miningcore</a> · <a href="/admin/coins/remove">Retirer une monnaie</a></p>"#
    );
    page("Monnaies", &body).into_response()
}

/// Every setting of one coin added from the page that changes without removing it: fee,
/// minimum payments, ports, difficulties, confirmations, encrypted ports.
async fn coin_edit_page(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let loaded = load_view(&app).and_then(|view| {
        Ok((
            coins::load_added(&app.settings)?,
            coins::load_coin_defs(&app.settings)?,
            view,
        ))
    });
    let (added, defs, view) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let coin = query.get("coin").cloned().unwrap_or_default();
    if !added_coins(&view.model, &added).contains(&coin) {
        return message_page(
            StatusCode::NOT_FOUND,
            "Monnaie non réglable ici",
            "bad",
            "Cette monnaie n'a pas été ajoutée depuis l'administration, ou n'existe pas : ses réglages ne se modifient pas ici.",
        );
    }
    let family = coins::family_of(&defs, &coin);
    let symbol = symbol_of(&defs, &coin);
    let label = app.settings.label(&view.model, &coin);
    let ports = coins::port_difficulties(&added, &coin);
    let clear_ports: Vec<u32> = ports.iter().filter_map(|p| p.port.parse().ok()).collect();
    let encrypted = tls::enabled(&added, &coin);

    // Fee and minimum payments.
    let mut money = String::new();
    match coins::fee_of(&added, &coin) {
        Ok((percent, address)) => money.push_str(&format!(
            r#"<div class="grid3"><p><label>Frais de la pool, en %<br><input type="text" class="num" name="fee_percent" value="{percent}" required inputmode="decimal" maxlength="8"></label></p>{minimums}</div>
<p><label>Adresse qui reçoit les frais (obligatoire si les frais ne sont pas nuls)<br><input type="text" class="num wide" name="fee_address" value="{address}" maxlength="512" autocomplete="off"></label></p>
<p class="muted">L'adresse des frais est vérifiée auprès du nœud de la monnaie avant tout redémarrage. Les frais changés valent pour les blocs crédités ensuite. Un mineur qui mine avec l'adresse des frais n'a pas de ligne de paiement sur le site.</p>"#,
            address = esc(&address),
            minimums = coins::min_payments(&added, &coin)
                .iter()
                .map(|(pool, amount)| format!(
                    r#"<p><label>Paiement minimum, pool {} ({})<br><input type="text" class="num" name="{}" value="{amount}" required inputmode="decimal" maxlength="20"></label></p>"#,
                    esc(pool),
                    esc(&symbol),
                    esc(&coins::min_payment_field(pool)),
                ))
                .collect::<String>(),
        )),
        Err(e) => money.push_str(&format!(r#"<p class="muted">{}</p>"#, esc(&e))),
    }
    let tx_fees = coins::tx_fees_choice(
        &defs,
        &added,
        &coin,
        define::miningcore_version(&app.settings),
    );
    let tx_fees_help = match tx_fees {
        coins::TxFeesChoice::EqualParts => Some(
            "Cochée, Miningcore demande au portefeuille de retirer les frais de chaque transaction de paiement des montants envoyés, à parts égales entre ses destinataires : un mineur reçoit son solde moins sa part des frais, et le site affiche comme payé le solde entier. Le solo direct n'est pas concerné : le bloc y paie le mineur sans transaction de paiement.",
        ),
        coins::TxFeesChoice::Proportional => Some(
            "Cochée, Miningcore retire des montants envoyés les frais réels de la transaction de paiement et ceux des transactions qui ont protégé les pièces minées depuis le paiement précédent, au prorata de ce qui est payé à chacun. Le portefeuille n'annonce ses frais qu'une fois la transaction construite : le montant est calculé sur les frais attendus, puis ajusté quand la transaction est définitive (un trop-perçu reste dans le solde du mineur, un manque est reporté sur le paiement suivant). Le site affiche comme payé ce qui quitte le solde, frais compris.",
        ),
        _ => None,
    };
    if let Some(help) = tx_fees_help {
        money.push_str(&format!(
            r#"<input type="hidden" name="{form}" value="1">
<p><label><input type="checkbox" name="{name}"{checked}> Faire payer aux mineurs les frais des transactions de paiement</label></p>
<p class="muted">Décochée, la pool paie ces frais : son portefeuille doit garder une réserve en plus des sommes dues, et avec des frais de pool à 0 % les paiements sont refusés faute de fonds.<br>
{help}</p>"#,
            form = coins::TX_FEES_FORM_FIELD,
            name = coins::MINERS_PAY_TX_FEES_FIELD,
            checked = if coins::miners_pay_tx_fees(&added, &coin) {
                " checked"
            } else {
                ""
            },
        ));
    } else if tx_fees == coins::TxFeesChoice::NeedsUpgrade {
        money.push_str(r#"<p class="muted">Frais des transactions de paiement : pour les faire payer aux mineurs, cette monnaie demande la version xtrapool-6 de Miningcore (mise à jour : <code>sudo installation/install.sh --upgrade-miningcore</code>). En attendant, la pool les paie.</p>"#);
    }

    // Ports and difficulties: one row per clear port.
    let mut port_rows = String::new();
    for port in &ports {
        let floor = match port.min_difficulty {
            Some(min) => format!(
                r#"<input type="text" class="num" name="{}" value="{}" required inputmode="decimal" maxlength="20" aria-label="Difficulté minimale, pool {}">"#,
                esc(&coins::difficulty_field("mindiff", &port.pool, &port.port)),
                esc(&difficulty_text(min)),
                esc(&port.pool),
            ),
            None => r#"<span class="muted">pas d'ajustement</span>"#.to_string(),
        };
        let twin = match port.port.parse::<u32>() {
            Ok(n) if encrypted => (n + tls::PORT_OFFSET).to_string(),
            _ => "—".to_string(),
        };
        port_rows.push_str(&format!(
            r#"<tr><th scope="row">{pool}</th>
<td><input type="text" class="num" name="{port_name}" value="{number}" required inputmode="numeric" maxlength="5" aria-label="Port de minage, pool {pool}"></td>
<td><input type="text" class="num" name="{diff_name}" value="{diff}" required inputmode="decimal" maxlength="20" aria-label="Difficulté de départ, pool {pool}"></td>
<td>{floor}</td><td class="num muted">{twin}</td></tr>"#,
            pool = esc(&port.pool),
            port_name = esc(&coins::port_field(&port.pool, &port.port)),
            number = esc(&port.port),
            diff_name = esc(&coins::difficulty_field("diff", &port.pool, &port.port)),
            diff = esc(&difficulty_text(port.difficulty)),
        ));
    }
    let hint = match family {
        Family::Zecnero => "Difficultés : nombres entiers, de 1 à 42 524 428, comme pour la famille Monero. Une difficulté de 1 vaut un seul hachage : à sa connexion, un mineur envoie autant de parts par seconde que son nombre de hachages par seconde divisé par la difficulté de départ. Trop basse, il en envoie plus que Miningcore n'en traite et sa connexion est coupée.",
        Family::Cryptonote => "Difficultés, famille Monero : nombres entiers, de 1 à 42 524 428. Une difficulté de 1 vaut un seul hachage : à sa connexion, un mineur envoie autant de parts par seconde que son nombre de hachages par seconde divisé par la difficulté de départ. Trop basse, il en envoie plus que Miningcore n'en traite et sa connexion est coupée. Valeurs de l'exemple Monero de Miningcore : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes, 200 000 (100 000) pour de grosses machines.",
        Family::Bitcoin => "À sa connexion, un mineur envoie d'autant plus de parts par seconde que la difficulté de départ est basse : la choisir d'après les machines attendues.",
        Family::Kaspa => "À sa connexion, un mineur envoie d'autant plus de parts par seconde que la difficulté de départ est basse : la choisir d'après les machines attendues. Valeurs de l'exemple Kaspa de Miningcore : 4 (minimale 2) sur un port, 256 (minimale 128) sur un port à haute difficulté.",
    };
    let confirmations = if family == Family::Zecnero {
        format!(
            r#"<fieldset><legend>Confirmations avant de créditer un bloc</legend>
<p><label>Nombre de confirmations (de {min} à {max})<br><input type="text" class="num" name="{name}" value="{value}" inputmode="numeric" maxlength="5"></label></p>
<p class="muted">Un bloc trouvé est crédité aux mineurs à ce nombre de confirmations. Jamais moins de {min} : le réseau peut encore défaire un bloc qui en a 20. Repère pour des blocs de moins de 2 minutes : 30.<br>
Les pièces d'un bloc ne peuvent être protégées, donc dépensées, que 100 blocs après lui : d'ici là les paiements partent de ce que le portefeuille de la pool peut déjà dépenser, et attendent s'il n'y en a pas assez. <strong>Si un bloc déjà crédité devenait orphelin, la perte serait pour la pool.</strong></p></fieldset>"#,
            min = zecnero::MIN_CONFIRMATIONS,
            max = coins::MAX_CREDIT_CONFIRMATIONS,
            name = coins::CREDIT_CONFIRMATIONS_FIELD,
            value = coins::zecnero_confirmations(&added, &coin),
        )
    } else {
        credit_confirmations_fieldset(&app, &defs, &added, &coin)
    };
    let access = match nodes::read_node(&view.base, &view.model, &coin) {
        Some(node) => {
            let wallet = match &node.wallet {
                Some(w) => format!(
                    r#"<div><span class="muted">Service de portefeuille</span><br><span class="num">{}:{}</span></div>"#,
                    esc(&w.host),
                    w.port
                ),
                None => r#"<div><span class="muted">Portefeuille</span><br>celui du nœud</div>"#
                    .to_string(),
            };
            format!(
                r#"<div class="grid3"><div><span class="muted">Nœud</span><br><span class="num">{}:{}</span></div>{wallet}</div>"#,
                esc(&node.host),
                node.port
            )
        }
        None => String::new(),
    };
    let pools: Vec<String> = view.model.pools_of(&coin).map(|p| esc(&p.id)).collect();
    let body = format!(
        r#"<header><div><p class="muted"><a href="/admin/coins">Monnaies</a> / réglages</p><h1>{badge}{label}</h1></div>
<p class="muted">État : {state} · pools : {pools}</p></header>
<div class="note warn"><strong class="warn-t">Appliquer redémarre Miningcore.</strong> Tous les mineurs, toutes monnaies confondues, sont déconnectés, de quelques secondes à une minute environ. Si Miningcore ne repart pas correctement, les réglages précédents sont rétablis. Si rien n'a changé, rien n'est redémarré.</div>
<form method="post" action="/admin/coins/edit">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<section class="card"><h2>Frais et paiements</h2>{money}</section>
<section class="card" style="margin-top:1.1rem"><h2>Ports de minage et difficultés</h2>
<div class="scroll"><table style="min-width:44rem"><thead><tr><th scope="col">Pool</th><th scope="col">Port</th><th scope="col">Difficulté de départ</th><th scope="col">Difficulté minimale</th><th scope="col">Port chiffré</th></tr></thead><tbody>{port_rows}</tbody></table></div>
<p class="muted">Changer un port coupe les mineurs réglés sur l'ancien : il n'y a pas de redirection, et le nouveau port est à ouvrir dans le pare-feu du serveur. Ports de 1024 à 65535.<br>
La difficulté de départ est celle qu'un mineur reçoit à sa connexion ; l'ajustement automatique la fait ensuite varier pour chaque mineur, sans descendre sous la difficulté minimale.<br>{hint}</p></section>
{confirmations}
{tls}
<section class="card"><div class="row" style="justify-content:space-between"><h2 style="margin:0">Nœud et portefeuille</h2><a href="/admin/nodes">Modifier l'accès</a></div>{access}</section>
<p class="row" style="justify-content:space-between;margin-top:1.2rem"><a href="/admin/coins/remove" style="color:var(--bad)">Retirer cette monnaie…</a>
<span class="row"><a class="btn ghost" href="/admin/coins">Annuler</a><button type="submit">Vérifier et appliquer</button></span></p>
</form>"#,
        badge = badge(&coin, &symbol),
        label = esc(&label),
        state = view.state.coins[&coin].label_fr(),
        pools = pools.join(", "),
        csrf = esc(&csrf),
        coin = esc(&coin),
        tls = tls_fieldset(&app, &added, &coin, &clear_ports),
    );
    page(&format!("Monnaie — {label}"), &body).into_response()
}

/// Asks the node (and, where the family has one, the wallet service) of a coin whether
/// an address can receive its fee. Nothing is restarted when it cannot.
async fn fee_address_check(
    view: &View,
    defs: &BTreeMap<String, coins::CoinDef>,
    coin: &str,
    address: &str,
) -> Result<(), String> {
    let node = nodes::read_node(&view.base, &view.model, coin)
        .ok_or("accès au nœud de cette monnaie introuvable")?;
    match coins::family_of(defs, coin) {
        Family::Bitcoin => nodes::address_info(&node, address).await.map(|_| ()),
        Family::Cryptonote => {
            let wallet = node
                .wallet
                .as_ref()
                .ok_or("service de portefeuille non renseigné")?;
            let network = nodes::monero_probe(&node).await?.nettype;
            match nodes::monero_validate(wallet, address).await? {
                Some(info)
                    if !network.is_empty()
                        && !info.nettype.is_empty()
                        && info.nettype != network =>
                {
                    Err(format!(
                        "l'adresse des frais est une adresse du réseau « {} », alors que le nœud est sur « {network} »",
                        info.nettype
                    ))
                }
                _ => Ok(()),
            }
        }
        Family::Kaspa => {
            let (node_service, _) = nodes::kaspa_services(&view.base, &view.model, coin);
            let prefixes = defs
                .get(coin)
                .and_then(|d| d.prefixes.clone())
                .unwrap_or_default();
            let state = kaspa::node_state(&node.host, node.port, &node_service).await?;
            kaspa::check_address(address, &prefixes, &state.network)
        }
        Family::Zecnero => {
            let wallet = node
                .wallet
                .as_ref()
                .ok_or("service de portefeuille non renseigné")?;
            if !zecnero::unified_address(&node, address).await? {
                return Err(
                    "l'adresse des frais n'est pas une adresse unifiée du réseau de ce nœud".into(),
                );
            }
            let check = zecnero::wallet_address(wallet, address).await?;
            if check.payable {
                Ok(())
            } else {
                Err(format!(
                    "le portefeuille ne pourrait pas payer l'adresse des frais ({})",
                    if check.reason.is_empty() {
                        "raison non précisée"
                    } else {
                        &check.reason
                    }
                ))
            }
        }
    }
}

/// Whether the confirmations before credit can be set for `coin`: a Bitcoin-like coin with
/// a pool that holds rewards, on a Miningcore copy that knows the setting.
fn credit_confirmations_offered(
    app: &Shared,
    defs: &BTreeMap<String, coins::CoinDef>,
    added: &coins::Added,
    coin: &str,
) -> Result<(), &'static str> {
    if coins::family_of(defs, coin) != Family::Bitcoin || !coins::has_held_pools(added, coin) {
        return Err("");
    }
    match define::miningcore_version(&app.settings) {
        Some(v) if v >= coins::CREDIT_CONFIRMATIONS_SINCE => Ok(()),
        _ => Err(
            r#"<p class="muted">Confirmations avant de créditer un bloc : ce réglage demande la version xtrapool-3 de Miningcore (mise à jour : <code>sudo installation/install.sh --upgrade-miningcore</code>). En attendant, les blocs sont crédités à la maturité du réseau.</p>"#,
        ),
    }
}

fn credit_confirmations_fieldset(
    app: &Shared,
    defs: &BTreeMap<String, coins::CoinDef>,
    added: &coins::Added,
    coin: &str,
) -> String {
    match credit_confirmations_offered(app, defs, added, coin) {
        Err(note) => note.to_string(),
        Ok(()) => format!(
            r#"<fieldset><legend>Confirmations avant de créditer un bloc</legend>
<p><label>Nombre de confirmations (vide : attendre la maturité du réseau)<br><input type="text" name="{name}" value="{value}" inputmode="numeric" maxlength="5"></label></p>
<p class="muted">Vide, un bloc trouvé est crédité aux mineurs quand sa récompense devient dépensable (100 blocs sur Bitcoin : règle du réseau, que Miningcore suit par défaut).<br>
Avec un nombre, les pools de cette monnaie qui détiennent les récompenses créditent les mineurs dès ce nombre de confirmations. Les paiements partent alors des fonds que le portefeuille de la pool peut déjà dépenser ; s'il n'y en a pas assez, ils attendent. <strong>Si un bloc déjà crédité devient orphelin, la perte est pour la pool.</strong><br>
Repères : 6 pour des blocs de 10 minutes ou plus, 15 entre 5 et 10 minutes, 20 entre 2 et 5 minutes, 30 en dessous de 2 minutes. Le solo direct n'est pas concerné.</p></fieldset>"#,
            name = coins::CREDIT_CONFIRMATIONS_FIELD,
            value = coins::credit_confirmations(added, coin)
                .map(|n| n.to_string())
                .unwrap_or_default(),
        ),
    }
}

async fn coin_difficulty_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let refused =
        |text: &str| message_page(StatusCode::BAD_REQUEST, "Réglages refusés", "bad", text);
    let loaded = load_view(&app).and_then(|view| {
        Ok((
            coins::load_added(&app.settings)?,
            coins::load_coin_defs(&app.settings)?,
            view,
        ))
    });
    let (added, defs, view) = match loaded {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let coin = form.get("coin").cloned().unwrap_or_default();
    if !added_coins(&view.model, &added).contains(&coin) {
        return refused("Cette monnaie n'a pas été ajoutée depuis cette page : ses difficultés ne se modifient pas ici.");
    }
    let mut wanted_added = added.clone();
    let mut changed = match coins::set_difficulties(
        &mut wanted_added,
        &coin,
        coins::family_of(&defs, &coin),
        &form,
    ) {
        Ok(lines) => lines,
        Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
    };
    // Ports moved: after the difficulties, which the form names by the port in place.
    let used = used_ports(&view.model);
    let taken: Vec<u16> = used.iter().map(|(_, port)| *port).collect();
    match coins::set_ports(&mut wanted_added, &coin, &form, &taken) {
        Ok((lines, opened)) => {
            if let Some((port, owner)) = opened
                .iter()
                .find_map(|port| reserved_port(&app.settings, *port).map(|owner| (port, owner)))
            {
                return refused(&format!(
                    "Le port de minage {port} est celui de la pool {owner}, qui tourne à côté de Miningcore. Rien n'a été changé."
                ));
            }
            if let Some(port) = opened.iter().find(|port| !port_is_free("*", **port)) {
                return refused(&format!(
                    "Le port de minage {port} est déjà utilisé sur ce serveur par un autre programme. Rien n'a été changé."
                ));
            }
            changed.extend(lines);
        }
        Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
    }
    match coins::set_min_payments(&mut wanted_added, &coin, &form) {
        Ok(lines) => changed.extend(lines),
        Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
    }
    // The fee, when the form carries it (a page opened before this version does not).
    if form.contains_key("fee_percent") {
        let family = coins::family_of(&defs, &coin);
        let (percent, address) = match coins::fee_from_form(family, &form) {
            Ok(fee) => fee,
            Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
        };
        let lines = match coins::set_fee(&mut wanted_added, &coin, percent, address.as_deref()) {
            Ok(lines) => lines,
            Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
        };
        if !lines.is_empty() {
            let was = coins::fee_of(&added, &coin)
                .map(|(_, a)| a)
                .unwrap_or_default();
            if let Some(address) = address.as_deref().filter(|a| *a != was) {
                if let Err(e) = fee_address_check(&view, &defs, &coin, address).await {
                    return refused(&format!(
                        "Adresse des frais refusée : {e}. Rien n'a été changé et Miningcore n'a pas été redémarré."
                    ));
                }
            }
            changed.extend(lines);
        }
    }
    // Who pays the fees of payout transactions, when the form carries the choice (a page
    // opened before this version does not).
    if form.contains_key(coins::TX_FEES_FORM_FIELD) {
        let choice = coins::tx_fees_choice(
            &defs,
            &added,
            &coin,
            define::miningcore_version(&app.settings),
        );
        if !matches!(
            choice,
            coins::TxFeesChoice::EqualParts | coins::TxFeesChoice::Proportional
        ) {
            return refused("Le choix de qui paie les frais des transactions de paiement ne se règle pas pour cette monnaie. Rien n'a été changé.");
        }
        let wanted = form
            .get(coins::MINERS_PAY_TX_FEES_FIELD)
            .is_some_and(|v| v == "on");
        changed.extend(coins::set_miners_pay_tx_fees(
            &mut wanted_added,
            &coin,
            wanted,
        ));
    }
    if coins::family_of(&defs, &coin) == Family::Zecnero {
        match coins::set_zecnero_confirmations(&mut wanted_added, &coin, &form) {
            Ok(line) => changed.extend(line),
            Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
        }
    } else if credit_confirmations_offered(&app, &defs, &added, &coin).is_ok() {
        // Read only where the page offers the field: elsewhere it is not part of the form.
        match coins::set_credit_confirmations(&mut wanted_added, &coin, &form) {
            Ok(line) => changed.extend(line),
            Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
        }
    } else if form
        .get(coins::CREDIT_CONFIRMATIONS_FIELD)
        .is_some_and(|v| !v.trim().is_empty())
    {
        return refused("Les confirmations avant de créditer un bloc ne se règlent pas pour cette monnaie avec le Miningcore installé. Rien n'a été changé.");
    }
    // Encrypted ports: opened or closed when the form carries the choice (a page opened
    // before this version does not); in every case they follow their clear ports.
    if form.contains_key("tls_form") {
        let wanted = form.get("tls").is_some_and(|v| v == "on");
        if wanted && !tls::available(&app.settings) {
            return refused("Le certificat des ports chiffrés n'est pas en place sur ce serveur : lancer d'abord la mise à jour (sudo installation/install.sh). Rien n'a été changé.");
        }
        let pfx = tls::pfx_path(&app.settings);
        match tls::set(
            &mut wanted_added,
            &coin,
            wanted.then_some(pfx.as_str()),
            &used,
        ) {
            Ok(lines) => changed.extend(lines),
            Err(e) => return refused(&format!("{e} Rien n'a été changé.")),
        }
        let open_now: Vec<u32> = tls::ports(&added, &coin).iter().map(|p| p.2).collect();
        for (pool, _, port) in tls::ports(&wanted_added, &coin) {
            if let Some(owner) = u16::try_from(port)
                .ok()
                .and_then(|p| reserved_port(&app.settings, p))
            {
                return refused(&format!(
                    "Pool {pool} : le port chiffré {port} est celui de la pool {owner}, qui tourne à côté de Miningcore. Rien n'a été changé."
                ));
            }
            let free =
                open_now.contains(&port) || u16::try_from(port).is_ok_and(|p| port_is_free("*", p));
            if !free {
                return refused(&format!(
                    "Pool {pool} : le port chiffré {port} est déjà utilisé sur ce serveur par un autre programme. Rien n'a été changé."
                ));
            }
        }
    } else if let Err(e) = tls::mirror(&mut wanted_added, &coin, &used) {
        return refused(&format!("{e} Rien n'a été changé."));
    }
    if changed.is_empty() {
        return message_page(
            StatusCode::OK,
            "Aucun changement",
            "ok",
            "Les réglages saisis sont ceux en place. Rien n'a été modifié.",
        );
    }
    // Saved first, as for the other changes; put back if Miningcore does not come up.
    if let Err(e) = coins::save_added(&app.settings, &wanted_added) {
        let _ = coins::save_added(&app.settings, &added);
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    let after = load_view(&app);
    let mut outcome = match &after {
        Ok(new_view) => {
            let before = ops::Target {
                base: &view.base,
                model: &view.model,
                state: &view.state,
            };
            let after = ops::Target {
                base: &new_view.base,
                model: &new_view.model,
                state: &new_view.state,
            };
            ops::apply_change(&app.settings, &before, &after).await
        }
        Err(e) => {
            let mut outcome = Outcome::default();
            outcome.steps.push(format!("Refusé : {e}."));
            outcome
        }
    };
    if outcome.ok {
        outcome.steps.extend(changed);
    } else {
        match coins::save_added(&app.settings, &added) {
            Ok(()) => outcome
                .steps
                .push("Réglages précédents rétablis.".to_string()),
            Err(e) => outcome.steps.push(format!(
                "ATTENTION : les nouveaux réglages sont restés enregistrés alors que le changement a échoué ({e})."
            )),
        }
    }
    eprintln!(
        "coin settings: coin={coin} ok={} restarted={} rolled_back={} {:.1}s",
        outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds
    );
    outcome_page(&outcome)
}

// ------------------------------------------------------------------ Miningcore and payments

/// The state of the Miningcore service, the payout switch and the end of the log.
async fn miningcore_page(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    let view = match load_view(&app) {
        Ok(v) => v,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let generated = rules::generate(&view.base, &view.model, &view.state.coins);
    let expected = generated
        .as_ref()
        .map(|(_, expected)| expected.clone())
        .unwrap_or_default();
    let (served, control, service) = tokio::join!(
        ops::api_pools(&app.settings),
        live::payout_control(&app.settings, &view.base),
        live::service_status(&app.settings),
    );
    let mut open = 0;
    for (listen, port) in &expected.stratum_ports {
        if ops::port_open(listen, *port).await {
            open += 1;
        }
    }
    let no_coin = view.model.pools.is_empty();

    // Service.
    let (state_class, state_text) = match &served {
        _ if no_coin => ("muted", "À l'arrêt : aucune monnaie déclarée".to_string()),
        Ok(_) => ("ok-t", "Actif".to_string()),
        Err(e) => ("bad-t", format!("Ne répond pas ({})", esc(e))),
    };
    let mut service_rows = format!(
        r#"<tr><th scope="row" class="muted">Version installée</th><td class="num">{}</td></tr>
<tr><th scope="row" class="muted">Pools servies</th><td class="num">{} sur {}</td></tr>
<tr><th scope="row" class="muted">Ports de minage ouverts</th><td class="num">{open} sur {}</td></tr>"#,
        define::miningcore_version(&app.settings)
            .map(|v| format!("xtrapool-{v}"))
            .unwrap_or_else(|| "inconnue".to_string()),
        served.as_ref().map(|p| p.len()).unwrap_or(0),
        expected.enabled_pools.len(),
        expected.stratum_ports.len(),
    );
    if let Some(status) = &service {
        service_rows.push_str(&format!(
            r#"<tr><th scope="row" class="muted">État selon systemd</th><td class="num">{}</td></tr>
<tr><th scope="row" class="muted">Démarré</th><td class="num">{}</td></tr>"#,
            esc(&status.active),
            esc(&status.since),
        ));
        if let Some(bytes) = status.memory {
            service_rows.push_str(&format!(
                r#"<tr><th scope="row" class="muted">Mémoire</th><td class="num">{}</td></tr>"#,
                live::memory_text(bytes)
            ));
        }
    }
    let restart_form = if no_coin {
        String::new()
    } else {
        format!(
            r#"<form method="post" action="/admin/miningcore/restart"><input type="hidden" name="csrf" value="{csrf}">
<p><label><input type="checkbox" name="confirm" value="on"> Je confirme : tous les mineurs seront déconnectés, de quelques secondes à une minute environ.</label></p>
<p><button type="submit" class="warn">Redémarrer Miningcore</button></p>
<p class="muted">Sa configuration n'est pas modifiée. À utiliser quand Miningcore ne sert plus ce qui est attendu.</p></form>"#,
            csrf = esc(&csrf)
        )
    };

    // Payments.
    let payments = match &control {
        Err(e) => format!(
            r#"<div class="row" style="justify-content:space-between"><h2 style="margin:0">Paiements aux mineurs</h2><span class="muted">État inconnu</span></div>
<p class="muted">{}</p>"#,
            esc(e)
        ),
        Ok(c) => {
            let (class, text, button, action, button_class) = if c.paused {
                (
                    "warn-t",
                    "Suspendus",
                    "Reprendre les paiements",
                    "resume",
                    "",
                )
            } else {
                (
                    "ok-t",
                    "En marche",
                    "Suspendre les paiements",
                    "pause",
                    "warn",
                )
            };
            let form = if app.settings.payout_database.is_none() {
                r#"<p class="muted">Ce service n'a pas encore le compte de base qui permet de suspendre ou de reprendre les paiements. Il est créé par la mise à jour : <code>sudo installation/install.sh</code>.</p>"#.to_string()
            } else {
                format!(
                    r#"<form method="post" action="/admin/payments"><input type="hidden" name="csrf" value="{csrf}">
<input type="hidden" name="revision" value="{revision}"><input type="hidden" name="action" value="{action}">
<p><label>Motif, gardé dans la base (1 à 200 caractères)<br><input type="text" class="wide" name="reason" maxlength="200" required></label></p>
<p><label>Mot de passe administrateur<br><input type="password" name="password" required autocomplete="current-password"></label></p>
<p><button type="submit" class="{button_class}">{button}</button></p></form>"#,
                    csrf = esc(&csrf),
                    revision = c.revision,
                )
            };
            let outstanding = if c.outstanding > 0 {
                format!(
                    r#"<tr><th scope="row" class="muted">Lots de paiements non clos</th><td class="num bad-t">{}</td></tr>"#,
                    c.outstanding
                )
            } else {
                String::new()
            };
            format!(
                r#"<div class="row" style="justify-content:space-between"><h2 style="margin:0">Paiements aux mineurs</h2><span class="{class}">{text}</span></div>
<p class="muted">Réglage commun à toutes les monnaies, gardé dans la base : il reste en place après un redémarrage ou une mise à jour. Suspendus, les blocs sont toujours crédités aux mineurs, mais rien n'est payé.</p>
<table><tbody>
<tr><th scope="row" class="muted">Dernier changement</th><td>{incident}</td></tr>
<tr><th scope="row" class="muted">Le (UTC)</th><td class="num">{changed}</td></tr>
<tr><th scope="row" class="muted">Révision</th><td class="num">{revision}</td></tr>{outstanding}
</tbody></table>{form}"#,
                incident = esc(&c.incident),
                changed = esc(&c.changed),
                revision = c.revision,
            )
        }
    };

    // Log.
    let wanted_coin = query.get("monnaie").cloned().unwrap_or_default();
    let wanted_level = match query.get("niveau").map(String::as_str) {
        Some("W") => Some('W'),
        Some("E") => Some('E'),
        _ => None,
    };
    let pool_filter: Vec<String> = if view.model.coins.contains(&wanted_coin) {
        view.model
            .pools_of(&wanted_coin)
            .map(|p| p.id.clone())
            .collect()
    } else {
        Vec::new()
    };
    let hidden = generated
        .as_ref()
        .map(|(config, _)| live::secrets(config))
        .unwrap_or_default();
    let log = match live::log_path(&app.settings, &view.base) {
        None => r#"<p class="muted">La configuration de Miningcore ne nomme pas de fichier journal.</p>"#.to_string(),
        Some(path) => match live::read_log_tail(&path) {
            Err(e) => format!(
                r#"<div class="note bad">Journal illisible : {}.<br>Ce service doit pouvoir lire ce fichier ; la mise à jour lui en donne le droit : <code>sudo installation/install.sh</code>.</div>"#,
                esc(&e)
            ),
            Ok(text) => {
                let lines =
                    live::filter_log(&text, &pool_filter, wanted_level, &hidden, live::LOG_LINES);
                let shown: String = if lines.is_empty() {
                    r#"<div class="muted">Aucune ligne ne correspond.</div>"#.to_string()
                } else {
                    lines
                        .iter()
                        .map(|l| format!(r#"<div class="{}">{}</div>"#, l.level, esc(&l.text)))
                        .collect()
                };
                format!(
                    r#"<div class="log">{shown}</div>
<p class="muted">Les {} dernières lignes au plus de <code>{}</code>, la plus récente en haut. Les demandes reçues par l'API de Miningcore n'y figurent pas (ce service et le site en font en permanence). Les mots de passe et les jetons de la configuration sont masqués s'ils apparaissent.</p>"#,
                    live::LOG_LINES,
                    esc(&path)
                )
            }
        },
    };
    let coin_options: String = view
        .model
        .coins
        .iter()
        .map(|coin| {
            format!(
                r#"<option value="{}"{}>{}</option>"#,
                esc(coin),
                if *coin == wanted_coin {
                    " selected"
                } else {
                    ""
                },
                esc(&app.settings.label(&view.model, coin))
            )
        })
        .collect();
    let level_option = |value: &str, label: &str, level: Option<char>| {
        format!(
            r#"<option value="{value}"{}>{label}</option>"#,
            if level == wanted_level {
                " selected"
            } else {
                ""
            }
        )
    };

    let body = format!(
        r#"<header><div><p class="muted"><a href="/admin/">Tableau de bord</a> / Miningcore</p><h1>Miningcore et paiements</h1></div></header>
<section class="cols">
<div class="card"><div class="row" style="justify-content:space-between"><h2 style="margin:0">Service Miningcore</h2><span class="{state_class}">{state_text}</span></div>
<table><tbody>{service_rows}</tbody></table>{restart_form}</div>
<div class="card" id="paiements">{payments}</div>
</section>
<section><div class="row" style="justify-content:space-between"><h2 style="margin:0">Journal de Miningcore</h2>
<form method="get" action="/admin/miningcore" class="row">
<label>Monnaie <select name="monnaie"><option value="">Toutes</option>{coin_options}</select></label>
<label>Niveau <select name="niveau">{all}{warnings}{errors}</select></label>
<button type="submit" class="ghost">Afficher</button></form></div>
{log}</section>"#,
        all = level_option("", "Tout", None),
        warnings = level_option("W", "Avertissements et erreurs", Some('W')),
        errors = level_option("E", "Erreurs", Some('E')),
    );
    page("Miningcore et paiements", &body).into_response()
}

/// Restarts Miningcore on the configuration in place, on the administrator's request.
async fn miningcore_restart(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    if form.get("confirm").map(String::as_str) != Some("on") {
        return message_page(
            StatusCode::BAD_REQUEST,
            "Redémarrage non demandé",
            "bad",
            "Cocher la case de confirmation pour redémarrer Miningcore. Rien n'a été fait.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let expected = load_view(&app).and_then(|view| {
        if view.model.pools.is_empty() {
            return Err(
                "aucune monnaie n'est déclarée : Miningcore n'a rien à faire tourner".into(),
            );
        }
        rules::generate(&view.base, &view.model, &view.state.coins).map(|(_, expected)| expected)
    });
    let expected = match expected {
        Ok(e) => e,
        Err(e) => {
            return message_page(
                StatusCode::BAD_REQUEST,
                "Redémarrage refusé",
                "bad",
                &format!("Rien n'a été fait : {e}."),
            )
        }
    };
    let outcome = ops::restart_only(&app.settings, &expected).await;
    eprintln!(
        "restart: ok={} restarted={} {:.1}s",
        outcome.ok, outcome.restarted, outcome.seconds
    );
    outcome_page(&outcome)
}

/// Suspends or resumes the payments of every pool. The administrator's password is asked
/// again: this is the one change of the page that lets money leave the pool wallets.
async fn payments_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let refused =
        |text: &str| message_page(StatusCode::BAD_REQUEST, "Paiements inchangés", "bad", text);
    let stop = match form.get("action").map(String::as_str) {
        Some("pause") => true,
        Some("resume") => false,
        _ => return refused("Demande incomprise. Rien n'a été changé."),
    };
    let Some(revision) = form.get("revision").and_then(|r| r.parse::<i64>().ok()) else {
        return refused("Révision absente. Relire la page. Rien n'a été changé.");
    };
    let reason = form.get("reason").cloned().unwrap_or_default();
    if !live::valid_reason(&reason) {
        return refused("Motif requis : 1 à 200 caractères, sur une ligne. Rien n'a été changé.");
    }
    match password_check(
        &app,
        form.get("password").map(String::as_str).unwrap_or_default(),
    ) {
        PasswordCheck::Blocked => return message_page(
            StatusCode::CONFLICT,
            "Paiements inchangés",
            "bad",
            "Trop d'échecs de mot de passe. Réessayez dans quelques minutes. Rien n'a été changé.",
        ),
        PasswordCheck::Wrong => return refused("Mot de passe incorrect. Rien n'a été changé."),
        PasswordCheck::Right => {}
    }
    let base = match load_view(&app) {
        Ok(view) => view.base,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    match live::set_paused(&app.settings, &base, stop, revision, &reason).await {
        Ok(new_revision) => {
            eprintln!("payments: paused={stop} revision={new_revision}");
            // The website says it at once; on a failure the watch below does it within a minute.
            publish_payouts(&app, stop);
            message_page(
                StatusCode::OK,
                if stop {
                    "Paiements suspendus"
                } else {
                    "Paiements repris"
                },
                "ok",
                &if stop {
                    format!("Les paiements sont suspendus pour toutes les monnaies (révision {new_revision}). Les blocs continuent d'être crédités aux mineurs.")
                } else {
                    format!("Les paiements sont repris pour toutes les monnaies (révision {new_revision}). Ce qui est dû partira au prochain cycle de paiement de Miningcore, sans redémarrage.")
                },
            )
        }
        Err(e) => refused(&format!("Rien n'a été changé : {e}.")),
    }
}

/// Puts in the website's file whether the payments of Miningcore are suspended, when the
/// file says otherwise or nothing. Left for the next round while a change is being applied.
fn publish_payouts(app: &App, paused: bool) {
    ops::set_payouts_flag(paused);
    if ops::site_payouts_flag(&app.settings) == Some(paused) {
        return;
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return;
    };
    let written = load_view(app).and_then(|view| {
        ops::write_atomic(
            &app.settings.site_file,
            &ops::site_json(&app.settings, &view.model, &view.state),
        )
    });
    match written {
        Ok(()) => eprintln!("site: paiements suspendus = {paused}"),
        Err(e) => eprintln!("site: état des paiements non écrit : {e}"),
    }
}

const PAYOUT_WATCH_SECS: u64 = 60;

/// Reads the payout switch of Miningcore once a minute, so that the website also says it
/// when the switch was moved outside this service (Miningcore suspends the payments by
/// itself on an incident). A failed reading changes nothing.
async fn payout_watch(app: Shared) {
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        if let Ok(view) = load_view(&app) {
            if !view.model.pools.is_empty() {
                if let Ok(control) = live::payout_control(&app.settings, &view.base).await {
                    publish_payouts(&app, control.paused);
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(PAYOUT_WATCH_SECS)).await;
    }
}

async fn healthz() -> &'static str {
    "ok\n"
}

// ------------------------------------------------------------------ define a coin

/// What the definition pages work from.
struct Definitions {
    /// Miningcore's own list of coins.
    bundled: serde_json::Map<String, Value>,
    /// What the operator defined so far.
    custom: serde_json::Map<String, Value>,
    algorithms: Vec<define::Algorithm>,
    model: Model,
}

fn load_definitions(app: &App) -> Result<Definitions, String> {
    let bundled = define::load_bundled(&app.settings)?;
    let algorithms = define::algorithms(&bundled, define::miningcore_version(&app.settings));
    let (_, model) = ops::load_base(&app.settings)?;
    Ok(Definitions {
        custom: define::load_custom(&app.settings)?,
        bundled,
        algorithms,
        model,
    })
}

/// The hash a block is identified with: what `blockHasher` reverses.
fn block_hash_label(definition: &Value) -> String {
    let hasher = &definition["blockHasher"];
    let inner = hasher
        .get("args")
        .and_then(Value::as_array)
        .and_then(|args| args.first())
        .filter(|inner| hasher["hash"] == "reverse" && inner.is_object());
    match inner {
        Some(inner) => define::hasher_label(inner),
        None if hasher.is_object() => define::hasher_label(hasher),
        None => "—".to_string(),
    }
}

fn define_form(
    csrf: &str,
    defs: &Definitions,
    values: &HashMap<String, String>,
    error: Option<&str>,
    done: Option<&str>,
) -> Response {
    let value = |name: &str| esc(values.get(name).map(String::as_str).unwrap_or_default());
    let error = error
        .map(|e| format!(r#"<div class="note bad">{}</div>"#, esc(e)))
        .unwrap_or_default();
    let chosen = values
        .get("model")
        .and_then(|id| defs.bundled.get(id).map(|def| (id, def)))
        .filter(|(_, def)| define::is_model(def));
    let label_of = |id: &str, def: &Value| {
        format!(
            "{} ({}) — {}",
            esc(def["name"].as_str().unwrap_or_default()),
            esc(def["symbol"].as_str().unwrap_or_default()),
            esc(id)
        )
    };

    let Some((model_id, model)) = chosen else {
        // First step: what is defined already, and which model for a new definition.
        let done = done
            .and_then(|id| defs.custom.get(id).map(|def| (id, def)))
            .map(|(id, def)| {
                format!(
                    r#"<div class="note ok">Monnaie définie : {}. Elle figure maintenant dans la liste de « Ajouter une monnaie ».<br><a href="/admin/coins/new?coin={}">L'ajouter maintenant</a></div>"#,
                    label_of(id, def),
                    esc(id)
                )
            })
            .unwrap_or_default();
        let mut rows = String::new();
        for (id, def) in &defs.custom {
            let pools: Vec<String> = defs.model.pools_of(id).map(|p| esc(&p.id)).collect();
            let action = if pools.is_empty() {
                format!(
                    r#"<form method="post" action="/admin/coins/define/remove"><input type="hidden" name="csrf" value="{}"><input type="hidden" name="id" value="{}"><button type="submit">Supprimer la définition</button></form>"#,
                    esc(csrf),
                    esc(id)
                )
            } else {
                format!(
                    "Minée par {} : pour supprimer la définition, retirer d'abord la monnaie.",
                    pools.join(", ")
                )
            };
            rows.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                label_of(id, def),
                esc(&define::hasher_label(&def["headerHasher"])),
                esc(&block_hash_label(def)),
                esc(&define::multiplier_label(def)),
                action
            ));
        }
        let defined = if rows.is_empty() {
            r#"<p class="muted">Aucune pour l'instant.</p>"#.to_string()
        } else {
            format!(
                "<table><thead><tr><th>Monnaie</th><th>Algorithme</th><th>Identifiant de bloc</th><th>Multiplicateur de parts</th><th></th></tr></thead><tbody>{rows}</tbody></table>"
            )
        };
        let mut models: Vec<(&String, &Value)> = defs
            .bundled
            .iter()
            .filter(|(_, def)| define::is_model(def))
            .collect();
        models.sort_by_key(|(id, def)| {
            (
                def["name"].as_str().unwrap_or_default().to_lowercase(),
                id.to_string(),
            )
        });
        let options: String = models
            .iter()
            .map(|(id, def)| {
                format!(
                    r#"<option value="{}">{} · {}</option>"#,
                    esc(id),
                    label_of(id, def),
                    esc(&define::hasher_label(&def["headerHasher"]))
                )
            })
            .collect();
        let body = format!(
            r#"<header><h1>Définir une monnaie</h1><p><a href="/admin/">Retour</a></p></header>
{error}{done}
<div class="note">Pour une monnaie qui n'est pas dans la liste de Miningcore mais qui fonctionne comme une monnaie de cette liste (une dérivée). La définition reprend les réglages techniques d'un modèle sous une autre identité ; l'algorithme de preuve de travail peut être remplacé par un autre que Miningcore possède.<br>
Définir une monnaie ne change rien au minage et ne redémarre rien : la monnaie apparaît seulement dans « Ajouter une monnaie ». Seule la famille « bitcoin » est proposée.<br>
Une monnaie dont l'algorithme n'existe pas dans Miningcore ne peut pas être définie ici : l'algorithme doit d'abord être ajouté au programme.</div>
<h2>Monnaies définies ici</h2>
{defined}
<h2>Nouvelle définition</h2>
<form method="get" action="/admin/coins/define">
<p><label>Modèle : la monnaie de la liste de Miningcore qui fonctionne de la même façon<br><select name="model" required><option value="">— choisir —</option>{options}</select></label></p>
<p class="row"><button type="submit">Continuer</button></p>
</form>"#
        );
        return page("Définir une monnaie", &body).into_response();
    };

    let copied: String = define::technical(model)
        .into_iter()
        .map(|(key, value)| {
            format!(
                "<tr><td><code>{}</code></td><td><code>{}</code></td></tr>",
                esc(key),
                esc(&value.to_string())
            )
        })
        .collect();
    let model_algorithm = define::hasher_label(&model["headerHasher"]);
    let selected = |name: &str, option: &str| {
        if values.get(name).map(String::as_str) == Some(option) {
            " selected"
        } else {
            ""
        }
    };
    let algorithm_options: String = defs
        .algorithms
        .iter()
        .map(|a| {
            format!(
                r#"<option value="{label}"{on}>{label}</option>"#,
                label = esc(&a.label),
                on = selected("algorithm", &a.label)
            )
        })
        .collect();
    let algorithm_rows: String = defs
        .algorithms
        .iter()
        .map(|a| {
            let (used, multipliers) = if a.coins.is_empty() {
                (
                    "aucune : algorithme ajouté par la copie de Miningcore de la pool".to_string(),
                    "—".to_string(),
                )
            } else {
                let examples: Vec<String> = a.coins.iter().take(3).map(|c| esc(c)).collect();
                let more = if a.coins.len() > 3 { ", …" } else { "" };
                let multipliers: Vec<String> = a
                    .multipliers
                    .iter()
                    .map(|(m, count)| format!("{} ({count})", esc(m)))
                    .collect();
                (
                    format!("{} : {}{more}", a.coins.len(), examples.join(", ")),
                    multipliers.join(", "),
                )
            };
            format!(
                "<tr><td><code>{}</code></td><td>{used}</td><td>{multipliers}</td></tr>",
                esc(&a.label)
            )
        })
        .collect();
    let multiplier = match values.get("share_multiplier") {
        Some(typed) => esc(typed),
        None => esc(&define::multiplier_label(model)),
    };
    let body = format!(
        r#"<header><h1>Définir une monnaie</h1><p><a href="/admin/">Retour</a></p></header>
{error}
<div class="note">Rien n'est vérifiable ici : la définition n'est mise à l'épreuve qu'au moment d'« Ajouter une monnaie », quand Miningcore démarre la pool sur le nœud de la monnaie. Une définition peut être supprimée tant que la monnaie n'est pas minée.</div>
<form method="post" action="/admin/coins/define">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="model" value="{model_id}">
<h2>Modèle</h2>
<p>{model_label} · <a href="/admin/coins/define">changer de modèle</a></p>
<details open><summary>Réglages techniques repris du modèle</summary>
<table><thead><tr><th>Réglage</th><th>Valeur</th></tr></thead><tbody>{copied}</tbody></table>
<p class="muted">Ils doivent être aussi ceux de la nouvelle monnaie. Le site, les réseaux sociaux et les liens du modèle ne sont pas repris.</p></details>
<h2>Identité</h2>
<p><label>Identifiant<br><input type="text" name="id" value="{id}" required maxlength="40" autocomplete="off"></label><br>
<span class="muted">3 à 40 caractères : lettres minuscules sans accent, chiffres, tirets. Il désigne la monnaie dans la configuration et ne se change plus ensuite.</span></p>
<p><label>Nom<br><input type="text" name="name" value="{name}" required maxlength="40" autocomplete="off"></label></p>
<p><label>Symbole<br><input type="text" name="symbol" value="{symbol}" required maxlength="10" autocomplete="off"></label><br>
<span class="muted">2 à 10 lettres ou chiffres, différent de celui de toute monnaie de la liste de Miningcore. S'il est seul à porter ce symbole, les pools s'appelleront « symbole-solo » et « symbole-pplns ».</span></p>
<p><label>Site de la monnaie (facultatif)<br><input type="text" name="website" value="{website}" maxlength="200" placeholder="https://"></label></p>
<h2>Liens vers un explorateur de blocs (facultatifs)</h2>
<p><label>Lien d'un bloc<br><input type="text" name="explorer_block" value="{explorer_block}" maxlength="200" placeholder="https://…/block/$hash$"></label><br>
<span class="muted"><code>$hash$</code> est remplacé par l'identifiant du bloc, <code>$height$</code> par sa hauteur.</span></p>
<p><label>Lien d'une transaction<br><input type="text" name="explorer_tx" value="{explorer_tx}" maxlength="200" placeholder="https://…/tx/{{0}}"></label></p>
<p><label>Lien d'une adresse<br><input type="text" name="explorer_address" value="{explorer_address}" maxlength="200" placeholder="https://…/address/{{0}}"></label><br>
<span class="muted"><code>{{0}}</code> est remplacé par la transaction ou l'adresse.</span></p>
<h2>Preuve de travail</h2>
<p><label>Algorithme<br><select name="algorithm"><option value="">Comme le modèle : {model_algorithm}</option>{algorithm_options}</select></label></p>
<p><label>Identifiant de bloc<br><select name="block_hash"><option value="">Comme le modèle</option><option value="sha256d"{block_sha}>Changé : SHA-256d de l'en-tête</option><option value="pow"{block_pow}>Changé : le même algorithme que la preuve de travail</option></select></label><br>
<span class="muted">À choisir quand l'algorithme est changé, et seulement dans ce cas. C'est une règle de la monnaie : les deux se rencontrent dans la liste de Miningcore. Après avoir soumis un bloc, Miningcore le recherche auprès du nœud sous cet identifiant : avec le mauvais choix, il compte comme échoués des blocs que le nœud a acceptés.</span></p>
<p><label>Multiplicateur de parts<br><input type="text" name="share_multiplier" value="{multiplier}" required inputmode="decimal" maxlength="20"></label><br>
<span class="muted">Convention entre la pool et les logiciels de minage de cet algorithme (1 quand la définition n'en donne pas). Une valeur fausse fausse la difficulté des parts et la puissance affichée ; elle ne change pas ce qui fait un bloc valide. Les valeurs des monnaies de la liste sont ci-dessous.</span></p>
<details><summary>Algorithmes proposés, et multiplicateurs des monnaies de la liste de Miningcore</summary>
<table><thead><tr><th>Algorithme</th><th>Monnaies de la liste qui l'utilisent</th><th>Multiplicateur (nombre de monnaies)</th></tr></thead><tbody>{algorithm_rows}</tbody></table>
<p class="muted">Un algorithme lié par Miningcore à d'autres réglages (odocrypt) ne se choisit pas ici : prendre pour modèle une monnaie qui l'utilise.</p></details>
<p class="row"><button type="submit">Enregistrer la définition</button></p>
</form>"#,
        csrf = esc(csrf),
        model_id = esc(model_id),
        model_label = label_of(model_id, model),
        model_algorithm = esc(&model_algorithm),
        id = value("id"),
        name = value("name"),
        symbol = value("symbol"),
        website = value("website"),
        explorer_block = value("explorer_block"),
        explorer_tx = value("explorer_tx"),
        explorer_address = value("explorer_address"),
        block_sha = selected("block_hash", "sha256d"),
        block_pow = selected("block_hash", "pow"),
    );
    page("Définir une monnaie", &body).into_response()
}

async fn coin_define_page(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    match load_definitions(&app) {
        Ok(defs) => {
            // Only the choice of the model travels in the address of the page.
            let mut values = HashMap::new();
            let mut error = None;
            if let Some(model) = query.get("model").filter(|m| !m.is_empty()) {
                if defs.bundled.get(model).map(define::is_model) == Some(true) {
                    values.insert("model".to_string(), model.clone());
                } else {
                    error = Some("Modèle inconnu, ou d'une famille non prise en charge ici.");
                }
            }
            let done = query.get("done").map(String::as_str);
            define_form(&csrf, &defs, &values, error, done)
        }
        Err(e) => message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Configuration illisible",
            "bad",
            &e,
        ),
    }
}

async fn coin_define_save(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let defs = match load_definitions(&app) {
        Ok(d) => d,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let mut typed = form.clone();
    typed.remove("csrf");
    let defined = match define::from_form(&form, &defs.bundled, &defs.custom, &defs.algorithms) {
        Ok(d) => d,
        Err(e) => return define_form(&csrf, &defs, &typed, Some(&e), None),
    };
    let mut custom = defs.custom.clone();
    custom.insert(defined.id.clone(), defined.definition.clone());
    if let Err(e) = define::save_custom(&app.settings, &custom) {
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    eprintln!(
        "define coin: id={} model={} algorithm={}",
        defined.id,
        defined.model,
        define::hasher_label(&defined.definition["headerHasher"])
    );
    // The identifier holds only lower-case letters, digits and hyphens.
    Redirect::to(&format!("/admin/coins/define?done={}", defined.id)).into_response()
}

async fn coin_define_remove(
    AxumState(app): AxumState<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(csrf) = session_csrf(&app, &headers) else {
        return Redirect::to("/admin/login").into_response();
    };
    if !csrf_ok(&csrf, &form) {
        return message_page(
            StatusCode::FORBIDDEN,
            "Requête refusée",
            "bad",
            "Jeton de formulaire invalide.",
        );
    }
    let Ok(_guard) = app.apply_lock.try_lock() else {
        return message_page(
            StatusCode::CONFLICT,
            "Changement déjà en cours",
            "bad",
            "Un autre changement est en cours d'application. Réessayez dans une minute.",
        );
    };
    let defs = match load_definitions(&app) {
        Ok(d) => d,
        Err(e) => {
            return message_page(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Configuration illisible",
                "bad",
                &e,
            )
        }
    };
    let id = form.get("id").cloned().unwrap_or_default();
    let refused =
        |text: &str| message_page(StatusCode::BAD_REQUEST, "Suppression refusée", "bad", text);
    if !defs.custom.contains_key(&id) {
        return refused("Cette monnaie n'a pas été définie ici.");
    }
    if defs.model.pools_of(&id).next().is_some() {
        return refused("Cette monnaie est minée : Miningcore a besoin de sa définition. Retirer d'abord la monnaie (« Retirer une monnaie »). Rien n'a été changé.");
    }
    let mut custom = defs.custom.clone();
    custom.shift_remove(&id);
    if let Err(e) = define::save_custom(&app.settings, &custom) {
        return message_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
            "bad",
            &e,
        );
    }
    eprintln!("undefine coin: id={id}");
    Redirect::to("/admin/coins/define").into_response()
}

// ------------------------------------------------------------------ entry

fn hash_password() -> Result<(), String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.chars().count() < 12 {
        return Err("mot de passe trop court : 12 caractères au minimum".into());
    }
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| e.to_string())?;
    println!("{hash}");
    Ok(())
}

async fn serve(path: &str) -> Result<(), String> {
    let settings = Settings::load(path)?;
    // Fail at start-up, not at the first click, when the base configuration is unusable.
    let (_, model) = ops::load_base(&settings)?;
    let state = ops::load_state(&settings, &model)?;
    // A new installation has no website file yet; the public site reads the name of the
    // pool from it.
    if !std::path::Path::new(&settings.site_file).exists() {
        let text = ops::site_json(&settings, &model, &state);
        if let Err(e) = ops::write_atomic(&settings.site_file, &text) {
            eprintln!("xtrapool-admin: fichier du site non créé : {e}");
        }
    }
    let listen = settings.listen.clone();
    let app = Arc::new(App {
        settings,
        sessions: Mutex::new(HashMap::new()),
        login_failures: Mutex::new(Vec::new()),
        apply_lock: tokio::sync::Mutex::new(()),
    });
    tokio::spawn(payout_watch(app.clone()));
    let router = Router::new()
        .route("/admin", get(|| async { Redirect::permanent("/admin/") }))
        .route("/admin/", get(dashboard))
        .route("/admin/login", get(login_form).post(login))
        .route("/admin/logout", post(logout))
        .route("/admin/preview", post(preview))
        .route("/admin/apply", post(apply))
        .route("/admin/nodes", get(nodes_page).post(nodes_save))
        .route("/admin/coins/new", get(coin_new_page).post(coin_new_save))
        .route(
            "/admin/coins/define",
            get(coin_define_page).post(coin_define_save),
        )
        .route("/admin/coins/define/remove", post(coin_define_remove))
        .route(
            "/admin/coins/remove",
            get(coin_remove_page).post(coin_remove_save),
        )
        .route(
            "/admin/coins/difficulty",
            get(|| async { Redirect::to("/admin/coins") }).post(coin_difficulty_save),
        )
        .route("/admin/coins", get(coins_page))
        .route(
            "/admin/coins/edit",
            get(coin_edit_page).post(coin_difficulty_save),
        )
        .route(
            "/admin/external/{id}",
            get(external_page).post(external_save),
        )
        .route("/admin/settings", get(settings_page))
        .route("/admin/miningcore", get(miningcore_page))
        .route("/admin/miningcore/restart", post(miningcore_restart))
        .route("/admin/payments", post(payments_save))
        .route("/admin/healthz", get(healthz))
        .layer(axum::middleware::from_fn(security_headers))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .map_err(|e| format!("écoute sur {listen} : {e}"))?;
    eprintln!(
        "xtrapool-admin: écoute sur http://{listen}/admin/ ({} monnaie(s) gérée(s))",
        model.coins.len()
    );
    axum::serve(listener, router)
        .await
        .map_err(|e| e.to_string())
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let result = match args.get(1).map(String::as_str) {
        Some("serve") if args.len() == 3 => serve(&args[2]).await,
        Some("hash-password") if args.len() == 2 => hash_password(),
        _ => {
            Err("usage : xtrapool-admin serve SETTINGS.json | xtrapool-admin hash-password".into())
        }
    };
    if let Err(e) = result {
        eprintln!("xtrapool-admin: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_names() {
        assert!(valid_pool_name("XtraPool"));
        assert!(valid_pool_name("Xtra Pool 2.0"));
        assert!(valid_pool_name("Pool-Été"));
        assert!(!valid_pool_name(""));
        assert!(!valid_pool_name("<script>"));
        assert!(!valid_pool_name(&"x".repeat(41)));
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(
            esc(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }

    #[test]
    fn cookies_are_parsed() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; xp_admin=abc; b=2"),
        );
        assert_eq!(cookie_value(&headers, "xp_admin").as_deref(), Some("abc"));
        assert_eq!(cookie_value(&headers, "missing"), None);
    }

    #[test]
    fn csrf_must_match() {
        let form = HashMap::from([("csrf".to_string(), "token".to_string())]);
        assert!(csrf_ok("token", &form));
        assert!(!csrf_ok("other", &form));
        assert!(!csrf_ok("token", &HashMap::new()));
    }

    #[test]
    fn the_form_of_a_pool_beside_miningcore_keeps_only_what_differs_from_the_installation() {
        let listed = serde_json::json!({ "pools": [
            { "id": "lataris", "kind": "ltr-pool", "label": "Lataris", "symbol": "LTR",
              "stats": "/lataris/stats", "port": 3341, "payoutEvery": "once a day",
              "minPayout": 10, "maturityBlocks": 1000 },
            { "id": "fizzy", "kind": "fizzy-pool", "label": "FIZZY", "symbol": "FZY",
              "stats": "/fizzy/stats", "port": 3343 }
        ] });
        let pools = external::pools_from(&listed);
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        // The page as it is shown, sent back untouched: nothing to keep.
        let same = form(&[
            ("shown", "on"),
            ("payout_every", "once a day"),
            ("min_payout", "10"),
            ("maturity_blocks", "1000"),
        ]);
        assert_eq!(
            external_choice(&pools[0], &same),
            Ok(ExternalChoice::default())
        );
        // Emptied fields go back to the installer's values.
        assert_eq!(
            external_choice(&pools[0], &form(&[("shown", "on")])),
            Ok(ExternalChoice::default())
        );
        let changed = form(&[
            ("payout_every", " twice a day "),
            ("min_payout", "12,5"),
            ("maturity_blocks", "1 200"),
        ]);
        assert_eq!(
            external_choice(&pools[0], &changed),
            Ok(ExternalChoice {
                shown: false,
                payout_every: Some("twice a day".into()),
                min_payout: Some(12.5),
                maturity_blocks: Some(1200),
            })
        );
        for (field, refused) in [
            ("payout_every", "Once A Day"),
            ("payout_every", "<b>daily</b>"),
            ("min_payout", "0"),
            ("min_payout", "-3"),
            ("min_payout", "dix"),
            ("maturity_blocks", "0"),
            ("maturity_blocks", "12.5"),
            ("maturity_blocks", "1000001"),
        ] {
            assert!(
                external_choice(&pools[0], &form(&[(field, refused)])).is_err(),
                "{field} {refused}"
            );
        }
        // FIZZY publishes those values itself: only the box counts.
        let fizzy = form(&[
            ("shown", "on"),
            ("min_payout", "dix"),
            ("payout_every", "<b>"),
        ]);
        assert_eq!(
            external_choice(&pools[1], &fizzy),
            Ok(ExternalChoice::default())
        );
        assert!(!external_choice(&pools[1], &form(&[])).unwrap().shown);
    }

    #[test]
    fn the_choices_for_pools_beside_miningcore_are_saved_and_given_to_the_site() {
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        // A state without any choice is written as before this version, and one written
        // before this version is read.
        let text = serde_json::to_string(&state).unwrap();
        assert!(!text.contains("external"), "{text}");
        assert_eq!(serde_json::from_str::<State>(&text).unwrap(), state);
        state.external.insert(
            "lataris".into(),
            ExternalChoice {
                shown: false,
                min_payout: Some(12.5),
                ..ExternalChoice::default()
            },
        );
        let text = serde_json::to_string(&state).unwrap();
        assert!(
            text.contains(r#""external":{"lataris":{"shown":false,"minPayout":12.5}}"#),
            "{text}"
        );
        assert_eq!(serde_json::from_str::<State>(&text).unwrap(), state);
    }

    fn example_settings() -> ops::Settings {
        serde_json::from_str(include_str!("../admin.example.json")).unwrap()
    }

    #[test]
    fn stratum_hosts() {
        for ok in [
            "xtrapool.net",
            "xtrapool.ddns.net",
            "pool.lan",
            "192.168.0.37",
            "a-b.example.org",
            "localhost",
        ] {
            assert!(valid_stratum_host(ok), "{ok}");
        }
        for bad in [
            "",
            "http://xtrapool.net",
            "xtrapool.net:3333",
            "xtrapool.net/",
            "xtra pool.net",
            ".xtrapool.net",
            "xtrapool.net.",
            "xtrapool..net",
            "-pool.net",
            "pool-.net",
            "pool_1.net",
            "<script>",
            "pôle.net",
        ] {
            assert!(!valid_stratum_host(bad), "{bad}");
        }
        assert!(valid_stratum_host(&format!("{}.net", "a".repeat(63))));
        assert!(!valid_stratum_host(&format!("{}.net", "a".repeat(64))));
        assert!(!valid_stratum_host(&["abcdefgh"; 32].join(".")));
    }

    #[test]
    fn the_host_shown_to_miners_is_the_one_set_from_the_page_or_the_installed_one() {
        let mut settings = example_settings();
        settings.stratum_host = Some("xtrapool.ddns.net".into());
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        let typed = |v: &str| HashMap::from([("stratum_host".to_string(), v.to_string())]);

        assert_eq!(
            state.shown_stratum_host(&settings).as_deref(),
            Some("xtrapool.ddns.net")
        );
        // a new name is kept
        assert_eq!(
            wanted_stratum_host(&settings, &state, &typed(" xtrapool.net ")),
            Ok(Some("xtrapool.net".to_string()))
        );
        // the installed name, or nothing, goes back to the settings file
        assert_eq!(
            wanted_stratum_host(&settings, &state, &typed("xtrapool.ddns.net")),
            Ok(None)
        );
        assert_eq!(wanted_stratum_host(&settings, &state, &typed("")), Ok(None));
        assert!(wanted_stratum_host(&settings, &state, &typed("https://xtrapool.net")).is_err());
        assert!(wanted_stratum_host(&settings, &state, &typed("xtrapool.net:3339")).is_err());

        state.stratum_host = Some("xtrapool.net".into());
        assert_eq!(
            state.shown_stratum_host(&settings).as_deref(),
            Some("xtrapool.net")
        );
        // a form without the field (a page opened before the update) changes nothing
        assert_eq!(
            wanted_stratum_host(&settings, &state, &HashMap::new()),
            Ok(Some("xtrapool.net".to_string()))
        );
        assert_eq!(wanted_stratum_host(&settings, &state, &typed("")), Ok(None));

        // the public file carries the name set from the page
        let model = rules::Model::from_base(&serde_json::json!({"pools": []})).unwrap();
        let site: serde_json::Value =
            serde_json::from_str(&ops::site_json(&settings, &model, &state)).unwrap();
        assert_eq!(site["stratumHost"], "xtrapool.net");
        state.stratum_host = None;
        let site: serde_json::Value =
            serde_json::from_str(&ops::site_json(&settings, &model, &state)).unwrap();
        assert_eq!(site["stratumHost"], "xtrapool.ddns.net");
        settings.stratum_host = None;
        let site: serde_json::Value =
            serde_json::from_str(&ops::site_json(&settings, &model, &state)).unwrap();
        assert!(site["stratumHost"].is_null());
    }

    #[test]
    fn a_link_of_a_coin_is_an_https_address_and_nothing_else() {
        for good in [
            "https://zecnero.org/",
            "https://www.blockchain.com/btc",
            "https://github.com/monero-project/monero",
            "https://explorer.example.org/block?x=1&y=2#top",
        ] {
            assert!(ops::valid_link(good), "{good}");
        }
        for bad in [
            "",
            "zecnero.org",
            "http://zecnero.org/",
            "https://",
            "https://localhost/",
            "https://zecnero.org/a b",
            "https://zecnero.org/\"x",
            "https://zecnero.org/<b>",
            "javascript:alert(1)",
            "https://user@zecnero.org/",
            "https://zecnero.org:8443/",
            "https://.org/",
            "https://zecnero.org./x",
            "https://zécnero.org/",
        ] {
            assert!(!ops::valid_link(bad), "{bad}");
        }
        assert!(!ops::valid_link(&format!(
            "https://zecnero.org/{}",
            "x".repeat(200)
        )));
    }

    #[test]
    fn the_links_of_the_coins_reach_the_site_file_once_applied_and_only_the_filled_ones() {
        let settings = example_settings();
        let model = rules::Model::from_base(&serde_json::json!({"pools": []})).unwrap();
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        let site = |state: &State| -> serde_json::Value {
            serde_json::from_str(&ops::site_json_at(&settings, &model, state, None, 100)).unwrap()
        };
        assert!(site(&state).get("links").is_none());
        assert!(!serde_json::to_string(&state).unwrap().contains("links"));
        state.links.insert("monero".into(), CoinLinks::default());
        state.links.insert(
            "zecnero".into(),
            CoinLinks {
                website: Some("https://zecnero.org/".into()),
                explorer: None,
                source: Some("https://gitlab.com/zecnero/zecnerod".into()),
            },
        );
        let doc = site(&state);
        assert_eq!(
            doc["links"],
            serde_json::json!({"zecnero": {"website": "https://zecnero.org/", "source": "https://gitlab.com/zecnero/zecnerod"}})
        );
        // the emptied line stays in the state: it is the operator's answer, not a gap to offer again
        let text = serde_json::to_string(&state).unwrap();
        let back: State = serde_json::from_str(&text).unwrap();
        assert_eq!(back, state);
        assert!(back.links["monero"].is_empty());
        assert_eq!(links_text(back.links.get("monero")), "aucun lien");
        assert_eq!(
            links_text(back.links.get("zecnero")),
            "site du projet https://zecnero.org/, code source https://gitlab.com/zecnero/zecnerod"
        );
    }

    #[test]
    fn the_contact_address_is_read_from_its_form_only_checked_and_given_to_the_site() {
        for good in [
            "xtrapool@cmails.eu",
            "a.b+c_d%e-f@sub.example-host.org",
            "A1@b.co",
        ] {
            assert!(ops::valid_email(good), "{good}");
        }
        for bad in [
            "",
            "xtrapool",
            "@cmails.eu",
            "xtrapool@",
            "xtrapool@cmails",
            "x y@cmails.eu",
            "x@cmails..eu",
            "x@-cmails.eu",
            ".x@cmails.eu",
            "x.@cmails.eu",
            "x..y@cmails.eu",
            "x@y@cmails.eu",
            "é@cmails.eu",
            "x@cmails.eu>",
            "<x@cmails.eu",
            "x@cmails.eu?subject=a",
            "mailto:x@cmails.eu",
            "x\"@cmails.eu",
        ] {
            assert!(!ops::valid_email(bad), "{bad}");
        }
        assert!(!ops::valid_email(&format!("{}@cmails.eu", "x".repeat(65))));
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let typed = |v: &str| form(&[("contact_present", "1"), ("contact_email", v)]);
        assert_eq!(wanted_contact(&state, &typed("")), Ok(None));
        assert!(wanted_contact(&state, &typed("not an address")).is_err());
        assert_eq!(
            wanted_contact(&state, &typed("  xtrapool@cmails.eu ")),
            Ok(Some("xtrapool@cmails.eu".into()))
        );
        state.contact_email = Some("xtrapool@cmails.eu".into());
        // a form without the field (the list of coins, a page opened before) keeps it
        assert_eq!(
            wanted_contact(&state, &form(&[])),
            Ok(state.contact_email.clone())
        );
        assert_eq!(
            wanted_contact(&state, &form(&[("contact_email", "")])),
            Ok(state.contact_email.clone())
        );
        let settings = example_settings();
        let model = rules::Model::from_base(&serde_json::json!({"pools": []})).unwrap();
        let site = |state: &State| -> serde_json::Value {
            serde_json::from_str(&ops::site_json_at(&settings, &model, state, None, 100)).unwrap()
        };
        assert_eq!(site(&state)["contactEmail"], "xtrapool@cmails.eu");
        assert!(serde_json::to_string(&state)
            .unwrap()
            .contains("\"contactEmail\":\"xtrapool@cmails.eu\""));
        state.contact_email = wanted_contact(&state, &typed(" ")).unwrap();
        assert!(site(&state).get("contactEmail").is_none());
        assert!(!serde_json::to_string(&state)
            .unwrap()
            .contains("contactEmail"));
    }

    #[test]
    fn the_message_of_the_ticker_is_read_from_its_form_only_and_checked() {
        let now = 1_798_000_000; // 23/12/2026 04:26 UTC
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let typed = |on: bool, text: &str, level: &str, until: &str| {
            let mut pairs = vec![
                ("notice_present", "1"),
                ("notice_text", text),
                ("notice_level", level),
                ("notice_until", until),
            ];
            if on {
                pairs.push(("notice_on", "on"));
            }
            form(&pairs)
        };
        // nothing typed, box unticked: no message
        assert_eq!(
            wanted_notice(&state, &typed(false, "", "info", ""), now),
            Ok(None)
        );
        // ticked without a text, a text on two lines, too long, an unknown level, a bad date
        assert!(wanted_notice(&state, &typed(true, " ", "info", ""), now).is_err());
        assert!(wanted_notice(&state, &typed(true, "a\nb", "info", ""), now).is_err());
        assert!(wanted_notice(&state, &typed(true, &"x".repeat(201), "info", ""), now).is_err());
        assert!(wanted_notice(&state, &typed(true, "Hello", "bad", ""), now).is_err());
        assert!(wanted_notice(&state, &typed(true, "Hello", "info", "tomorrow"), now).is_err());
        assert!(wanted_notice(
            &state,
            &typed(true, "Hello", "info", "31/02/2027 09:00"),
            now
        )
        .is_err());
        // a date already past is refused when the message is being set
        assert!(wanted_notice(
            &state,
            &typed(true, "Hello", "info", "22/12/2026 09:00"),
            now
        )
        .is_err());
        let set = wanted_notice(
            &state,
            &typed(
                true,
                " Maintenance on 24 Dec at 08:00 UTC ",
                "warn",
                "24/12/2026 09:00",
            ),
            now,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            set,
            Notice {
                shown: true,
                text: "Maintenance on 24 Dec at 08:00 UTC".into(),
                level: NoticeLevel::Warn,
                until: Some(1_798_102_800),
            }
        );
        assert!(set.live(now) && set.live(1_798_102_799) && !set.live(1_798_102_800));
        state.notice = Some(set.clone());
        // a form without these fields (the list of coins, a page opened before) keeps it
        assert_eq!(
            wanted_notice(&state, &form(&[]), now),
            Ok(Some(set.clone()))
        );
        assert_eq!(
            wanted_notice(
                &state,
                &form(&[("notice_text", ""), ("notice_on", "on")]),
                now
            ),
            Ok(Some(set.clone()))
        );
        // once its date is past, the same form sent again (another field changed) is accepted
        let same = typed(
            true,
            "Maintenance on 24 Dec at 08:00 UTC",
            "warn",
            "24/12/2026 09:00",
        );
        assert_eq!(
            wanted_notice(&state, &same, 1_798_200_000),
            Ok(Some(set.clone()))
        );
        // unticked: the text is kept, the website no longer gets it
        let kept = wanted_notice(
            &state,
            &typed(
                false,
                "Maintenance on 24 Dec at 08:00 UTC",
                "warn",
                "24/12/2026 09:00",
            ),
            now,
        )
        .unwrap()
        .unwrap();
        assert!(!kept.shown && !kept.live(now));
        // emptied and unticked: removed
        assert_eq!(
            wanted_notice(&state, &typed(false, "", "info", ""), now),
            Ok(None)
        );
    }

    #[test]
    fn the_website_file_carries_the_message_while_it_is_live_and_the_payout_switch_when_known() {
        let settings = example_settings();
        let model = rules::Model::from_base(&serde_json::json!({"pools": []})).unwrap();
        let mut state = State {
            pool_name: "XtraPool".into(),
            stratum_host: None,
            coins: BTreeMap::new(),
            external: BTreeMap::new(),
            notice: None,
            contact_email: None,
            links: BTreeMap::new(),
        };
        let site = |state: &State, paused: Option<bool>, now: u64| -> serde_json::Value {
            serde_json::from_str(&ops::site_json_at(&settings, &model, state, paused, now)).unwrap()
        };
        // nothing known, nothing written: the file of the earlier versions
        let plain = site(&state, None, 100);
        assert!(plain.get("notice").is_none() && plain.get("payoutsPaused").is_none());
        assert_eq!(site(&state, Some(true), 100)["payoutsPaused"], true);
        assert_eq!(site(&state, Some(false), 100)["payoutsPaused"], false);
        state.notice = Some(Notice {
            shown: true,
            text: "<b>Maintenance</b> & more".into(),
            level: NoticeLevel::Warn,
            until: Some(200),
        });
        let live = site(&state, None, 100);
        assert_eq!(live["notice"]["text"], "<b>Maintenance</b> & more");
        assert_eq!(live["notice"]["level"], "warn");
        assert_eq!(live["notice"]["until"], 200);
        assert!(
            site(&state, None, 200).get("notice").is_none(),
            "past its date"
        );
        state.notice.as_mut().unwrap().until = None;
        assert!(site(&state, None, 10_000_000_000)["notice"]["until"].is_null());
        state.notice.as_mut().unwrap().shown = false;
        assert!(site(&state, None, 100).get("notice").is_none(), "unticked");
        // the state file keeps the unticked text, and a file without the field is still read
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<State>(&text).unwrap(), state);
        state.notice = None;
        assert!(!serde_json::to_string(&state).unwrap().contains("notice"));
    }

    #[test]
    fn a_state_file_written_before_the_host_field_is_still_read() {
        let old: State = serde_json::from_str(r#"{"poolName":"XtraPool","coins":{}}"#).unwrap();
        assert_eq!(old.stratum_host, None);
        // and nothing is added to the file while no name is set from the page
        assert_eq!(
            serde_json::to_string(&old).unwrap(),
            r#"{"poolName":"XtraPool","coins":{}}"#
        );
        let set = State {
            stratum_host: Some("xtrapool.net".into()),
            ..old
        };
        let text = serde_json::to_string(&set).unwrap();
        assert!(text.contains(r#""stratumHost":"xtrapool.net""#), "{text}");
        assert_eq!(serde_json::from_str::<State>(&text).unwrap(), set);
    }
}
