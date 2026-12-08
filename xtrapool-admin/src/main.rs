//! xtrapool-admin — administration page for a Miningcore-based pool.
//!
//! `xtrapool-admin serve SETTINGS.json`   run the service
//! `xtrapool-admin hash-password`         read a password on stdin, print its hash
//!
//! The service listens on loopback, behind an HTTPS reverse proxy. It never talks
//! to miners and never touches wallets: it edits the Miningcore configuration,
//! restarts Miningcore, checks the result and rolls back when the check fails.

mod nodes;
mod ops;
mod rules;

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Form, Request, State as AxumState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use ops::{DrainInfo, Outcome, Settings, State};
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

fn page(title: &str, body: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html>
<html lang="fr"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{title}</title>
<style>
:root{{color-scheme:light dark;--line:#8884;--accent:#0a66c2;--bad:#b3261e;--ok:#1a7f37}}
body{{font:16px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem}}
h1{{font-size:1.4rem}} h2{{font-size:1.1rem;margin-top:2rem}}
table{{border-collapse:collapse;width:100%}} th,td{{text-align:left;padding:.5rem .6rem;border-bottom:1px solid var(--line);vertical-align:top}}
th:first-child,td:first-child,th:nth-child(2),td:nth-child(2){{white-space:nowrap}} td .row{{flex-wrap:nowrap}}
input[type=text],input[type=password]{{font:inherit;padding:.4rem .5rem;width:18rem;max-width:100%}}
input[type=checkbox]{{width:1.2rem;height:1.2rem}}
button{{font:inherit;padding:.5rem 1rem;cursor:pointer}}
.note{{border-left:4px solid var(--accent);padding:.5rem .8rem;margin:1rem 0;background:#8881}}
.bad{{border-left-color:var(--bad)}} .ok{{border-left-color:var(--ok)}}
.muted{{opacity:.7;font-size:.9rem}} .row{{display:flex;gap:1rem;align-items:center;flex-wrap:wrap}}
header{{display:flex;justify-content:space-between;align-items:center;gap:1rem;flex-wrap:wrap}}
</style></head><body>{body}</body></html>"#
    ))
}

fn message_page(status: StatusCode, title: &str, class: &str, text: &str) -> Response {
    let body = format!(
        r#"<h1>{}</h1><div class="note {class}">{}</div><p><a href="/admin/">Retour</a></p>"#,
        esc(title),
        esc(text)
    );
    (status, page(title, &body)).into_response()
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
    page(
        "Administration — connexion",
        r#"<h1>Administration de la pool</h1>
<form method="post" action="/admin/login">
<p><label>Mot de passe<br><input type="password" name="password" autofocus required autocomplete="current-password"></label></p>
<p><button type="submit">Se connecter</button></p></form>"#,
    )
}

async fn login(
    AxumState(app): AxumState<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    {
        let mut failures = app.login_failures.lock().unwrap();
        let now = Instant::now();
        failures.retain(|t| now.duration_since(*t) < LOGIN_WINDOW);
        if failures.len() >= LOGIN_MAX_FAILURES {
            return message_page(
                StatusCode::TOO_MANY_REQUESTS,
                "Trop de tentatives",
                "bad",
                "Trop d'échecs de connexion. Réessayez dans quelques minutes.",
            );
        }
    }
    let password = form.get("password").cloned().unwrap_or_default();
    let hash = app.settings.password_hash.clone();
    // Verified on the service's single thread on purpose: a login blocks the service
    // for a few tens of milliseconds, which is acceptable for a single-operator page,
    // and it keeps Argon2's 19 MiB work buffer in the main heap where it can be
    // handed back to the system right after the check (see release_hash_memory).
    let valid = PasswordHash::new(&hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false);
    release_hash_memory();
    if !valid {
        app.login_failures.lock().unwrap().push(Instant::now());
        return message_page(
            StatusCode::UNAUTHORIZED,
            "Connexion refusée",
            "bad",
            "Mot de passe incorrect.",
        );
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

async fn dashboard(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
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
    let served = ops::api_pools(&app.settings).await;

    let mut rows = String::new();
    for coin in &view.model.coins {
        let state = view.state.coins[coin];
        let pools: Vec<String> = view.model.pools_of(coin).map(|p| esc(&p.id)).collect();
        let detail = match state {
            CoinState::On => "Minage ouvert, monnaie affichée sur le site.".to_string(),
            CoinState::Drain => format!(
                "Minage arrêté, monnaie masquée, paiements en cours. {}",
                infos.get(coin).map(drain_text).unwrap_or_default()
            ),
            CoinState::Off => "Minage arrêté, monnaie masquée, aucun paiement.".to_string(),
        };
        rows.push_str(&format!(
            r#"<tr><td><label class="row"><input type="checkbox" name="coin_{coin}" value="on"{checked}> <strong>{label}</strong></label></td>
<td>{state}</td><td>{detail}<div class="muted">Pools : {pools}</div></td></tr>"#,
            coin = esc(coin),
            checked = if state == CoinState::On { " checked" } else { "" },
            label = esc(&app.settings.label(coin)),
            state = state.label_fr(),
            pools = pools.join(", "),
        ));
    }

    let status = match &served {
        Ok(pools) => format!(
            r#"<div class="note ok">Miningcore répond : {} pool(s) servie(s).</div>"#,
            pools.len()
        ),
        Err(e) => format!(
            r#"<div class="note bad">Miningcore ne répond pas : {}</div>"#,
            esc(e)
        ),
    };
    let sync = if in_sync {
        String::new()
    } else {
        r#"<div class="note bad">Le fichier de configuration de Miningcore ne correspond pas à l'état enregistré ici (premier lancement ou modification manuelle). Appliquer un changement le régénérera.</div>"#.to_string()
    };

    let body = format!(
        r#"<header><h1>Administration — {name}</h1>
<form method="post" action="/admin/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit">Se déconnecter</button></form></header>
{status}{sync}
<p><a href="/admin/nodes">Accès aux nœuds des monnaies</a></p>
<form method="post" action="/admin/preview">
<input type="hidden" name="csrf" value="{csrf}">
<h2>Nom de la pool</h2>
<p><input type="text" name="pool_name" value="{name}" maxlength="40" required>
<span class="muted">Affiché sur le site. Le changer ne redémarre rien.</span></p>
<h2>Monnaies</h2>
<table><thead><tr><th>Monnaie active</th><th>État</th><th>Détail</th></tr></thead><tbody>{rows}</tbody></table>
<p class="muted">Décocher une monnaie la retire du site et arrête son minage. Ses récompenses déjà gagnées continuent d'être payées, puis elle s'éteint.</p>
<p><button type="submit">Vérifier les changements</button></p>
</form>"#,
        name = esc(&view.state.pool_name),
        csrf = esc(&csrf),
    );
    page("Administration", &body).into_response()
}

/// Reads the form and computes the state it asks for. Used by both the preview and
/// the apply step, so what is applied is always recomputed on the server.
async fn wanted_state(view: &View, form: &HashMap<String, String>) -> Result<State, String> {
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
    if !coins.values().any(|s| *s == CoinState::On) {
        return Err("Au moins une monnaie doit rester active.".into());
    }
    Ok(State {
        pool_name: name,
        coins,
    })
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
    for coin in &view.model.coins {
        let (before, after) = (view.state.coins[coin], wanted.coins[coin]);
        if before != after {
            list.push(format!(
                "{} : {} → {}",
                esc(&app.settings.label(coin)),
                before.label_fr(),
                after.label_fr()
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
    let wanted = match wanted_state(&view, &form).await {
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
        r#"<input type="hidden" name="csrf" value="{}"><input type="hidden" name="pool_name" value="{}">"#,
        esc(&csrf),
        esc(&wanted.pool_name)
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
    let wanted = match wanted_state(&view, &form).await {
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
    let mut forms = String::new();
    for coin in &view.model.coins {
        let node = nodes::read_node(&view.base, &view.model, coin).unwrap_or_default();
        let pools: Vec<&str> = view.model.pools_of(coin).map(|p| p.id.as_str()).collect();
        forms.push_str(&format!(
            r#"<form method="post" action="/admin/nodes" class="node">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<h2>{label}</h2><p class="muted">Pools concernées : {pools}</p>
<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Identifiant RPC<br><input type="text" name="user" value="{user}" required maxlength="128" autocomplete="off"></label></p>
<p><label>Mot de passe RPC<br><input type="password" name="password" placeholder="inchangé si laissé vide" maxlength="256" autocomplete="new-password"></label></p>
<p><label class="row"><input type="checkbox" name="ssl" value="on"{ssl}> Connexion chiffrée (TLS), certificat vérifié</label></p>
<p><label>Annonce des blocs par ZMQ (facultatif)<br><input type="text" name="zmq" value="{zmq}" placeholder="tcp://adresse:port" maxlength="270"></label></p>
<p class="row"><button type="submit">Vérifier et appliquer</button></p></form>"#,
            coin = esc(coin),
            label = esc(&app.settings.label(coin)),
            pools = esc(&pools.join(", ")),
            host = esc(&node.host),
            port = if node.port == 0 { String::new() } else { node.port.to_string() },
            user = esc(&node.user),
            ssl = if node.ssl { " checked" } else { "" },
            zmq = esc(node.zmq.as_deref().unwrap_or_default()),
        ));
    }
    let body = format!(
        r#"<header><h1>Accès aux nœuds</h1><p><a href="/admin/">Retour</a></p></header>
<div class="note">Pour Bitcoin, Litecoin et Dogecoin, le portefeuille de la pool est celui du nœud : ce réglage vaut pour les deux.
Le mot de passe enregistré n'est jamais affiché.<br>
« Vérifier et appliquer » interroge d'abord le nœud ; s'il ne répond pas, rien n'est changé.
Sinon Miningcore est redémarré, ce qui <strong>déconnecte tous les mineurs environ une minute</strong> (quelques secondes si aucun n'est connecté), puis contrôlé ; en cas d'échec, l'accès précédent est rétabli.
Avec une connexion chiffrée, le nœud ne peut pas être interrogé à l'avance : seul le contrôle après redémarrage s'applique.</div>
<style>form.node{{border-top:1px solid #8885;margin-top:1.5rem;padding-top:.2rem}}</style>
{forms}"#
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
    let node = match nodes::from_form(&form, current.as_ref()) {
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
    let probe_step = if node.ssl {
        "Connexion chiffrée : nœud non interrogé à l'avance.".to_string()
    } else {
        match nodes::probe(&node).await {
            Ok(text) => text,
            Err(e) => {
                return refused(&format!(
                    "Rien n'a été changé et Miningcore n'a pas été redémarré : {e}."
                ))
            }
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

async fn healthz() -> &'static str {
    "ok\n"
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
    ops::load_state(&settings, &model)?;
    let listen = settings.listen.clone();
    let app = Arc::new(App {
        settings,
        sessions: Mutex::new(HashMap::new()),
        login_failures: Mutex::new(Vec::new()),
        apply_lock: tokio::sync::Mutex::new(()),
    });
    let router = Router::new()
        .route("/admin", get(|| async { Redirect::permanent("/admin/") }))
        .route("/admin/", get(dashboard))
        .route("/admin/login", get(login_form).post(login))
        .route("/admin/logout", post(logout))
        .route("/admin/preview", post(preview))
        .route("/admin/apply", post(apply))
        .route("/admin/nodes", get(nodes_page).post(nodes_save))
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
}
