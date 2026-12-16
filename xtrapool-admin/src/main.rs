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
mod kaspa;
mod nodes;
mod ops;
mod rules;
mod tls;
mod zecnero;

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Form, Query, Request, State as AxumState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use nodes::Family;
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
select{{font:inherit;padding:.4rem .5rem;max-width:100%}}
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
            label = esc(&app.settings.label(&view.model, coin)),
            state = state.label_fr(),
            pools = pools.join(", "),
        ));
    }

    let no_coin = view.model.pools.is_empty();
    let status = match &served {
        _ if no_coin => r#"<div class="note">Aucune monnaie n'est encore déclarée : Miningcore n'a rien à faire tourner. Commencez par « Ajouter une monnaie ».</div>"#.to_string(),
        Ok(pools) => format!(
            r#"<div class="note ok">Miningcore répond : {} pool(s) servie(s).</div>"#,
            pools.len()
        ),
        Err(e) => format!(
            r#"<div class="note bad">Miningcore ne répond pas : {}</div>"#,
            esc(e)
        ),
    };
    let sync = if in_sync || no_coin {
        String::new()
    } else {
        r#"<div class="note bad">Le fichier de configuration de Miningcore ne correspond pas à l'état enregistré ici (premier lancement ou modification manuelle). Appliquer un changement le régénérera.</div>"#.to_string()
    };

    let body = format!(
        r#"<header><h1>Administration — {name}</h1>
<form method="post" action="/admin/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit">Se déconnecter</button></form></header>
{status}{sync}
<p><a href="/admin/coins/new">Ajouter une monnaie</a> · <a href="/admin/coins/remove">Retirer une monnaie</a> · <a href="/admin/coins/define">Définir une monnaie</a> · <a href="/admin/nodes">Accès aux nœuds des monnaies</a> · <a href="/admin/coins/difficulty">Difficultés et ports chiffrés</a></p>
<form method="post" action="/admin/preview">
<input type="hidden" name="csrf" value="{csrf}">
<h2>Nom de la pool</h2>
<p><input type="text" name="pool_name" value="{name}" maxlength="40" required>
<span class="muted">Affiché sur le site. Le changer ne redémarre rien.</span></p>
<h2>Adresse de connexion des mineurs</h2>
<p><input type="text" name="stratum_host" value="{stratum_host}" maxlength="253">
<span class="muted">Nom ou adresse IP que le site donne aux mineurs, devant le port de minage. Le changer ne redémarre rien et ne coupe aucun mineur : c'est un affichage. Ce nom doit pointer vers ce serveur (DNS) ; ce service ne le vérifie pas. Champ vidé : retour au nom donné à l'installation{installed}.</span></p>
<h2>Monnaies</h2>
<table><thead><tr><th>Monnaie active</th><th>État</th><th>Détail</th></tr></thead><tbody>{rows}</tbody></table>
<p class="muted">Décocher une monnaie la retire du site et arrête son minage. Ses récompenses déjà gagnées continuent d'être payées, puis elle s'éteint.</p>
<p><button type="submit">Vérifier les changements</button></p>
</form>"#,
        name = esc(&view.state.pool_name),
        stratum_host = esc(&view
            .state
            .shown_stratum_host(&app.settings)
            .unwrap_or_default()),
        installed = match &app.settings.stratum_host {
            Some(host) => format!(" (<code>{}</code>)", esc(host)),
            None => String::new(),
        },
        csrf = esc(&csrf),
    );
    page("Administration", &body).into_response()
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
    Ok(State {
        pool_name: name,
        stratum_host,
        coins,
    })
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
    let mut forms = String::new();
    for coin in &view.model.coins {
        let node = nodes::read_node(&view.base, &view.model, coin).unwrap_or_default();
        let family = family_for(&defs, coin, &node);
        let pools: Vec<&str> = view.model.pools_of(coin).map(|p| p.id.as_str()).collect();
        let port = |port: u16| {
            if port == 0 {
                String::new()
            } else {
                port.to_string()
            }
        };
        let fields = match &node.wallet {
            Some(wallet) if family == Family::Zecnero => format!(
                r#"<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Jeton du service de portefeuille<br><input type="password" name="wallet_token" placeholder="inchangé si laissé vide" maxlength="256" autocomplete="new-password"></label></p>
<p class="muted">Zecnero : le nœud est joint sans identifiant (<code>enable_cookie_auth = false</code>), le service de portefeuille avec son jeton. Les deux ports ne doivent être joignables que par ce serveur.</p>"#,
                host = esc(&node.host),
                port = port(node.port),
                wallet_host = esc(&wallet.host),
                wallet_port = port(wallet.port),
            ),
            Some(wallet) if family == Family::Kaspa => format!(
                r#"<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port gRPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Mot de passe du portefeuille<br><input type="password" name="wallet_password" placeholder="inchangé si laissé vide" maxlength="256" autocomplete="new-password"></label></p>
<p class="muted">Famille Kaspa : ni identifiant ni mot de passe pour joindre les deux programmes (voir la note en haut de page).</p>"#,
                host = esc(&node.host),
                port = port(node.port),
                wallet_host = esc(&wallet.host),
                wallet_port = port(wallet.port),
            ),
            Some(wallet) => format!(
                r#"<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC du nœud<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label class="row"><input type="checkbox" name="ssl" value="on"{ssl}> Connexion chiffrée (TLS) vers le nœud, certificat vérifié</label></p>
<p><label>Adresse du service de portefeuille<br><input type="text" name="wallet_host" value="{wallet_host}" required maxlength="253"></label></p>
<p><label>Port du service de portefeuille<br><input type="text" name="wallet_port" value="{wallet_port}" required inputmode="numeric" maxlength="5"></label></p>
<p class="muted">Famille Monero : ni identifiant ni mot de passe (voir la note en haut de page).</p>"#,
                host = esc(&node.host),
                port = port(node.port),
                ssl = if node.ssl { " checked" } else { "" },
                wallet_host = esc(&wallet.host),
                wallet_port = port(wallet.port),
            ),
            None => format!(
                r#"<p><label>Adresse du nœud (nom ou adresse IP)<br><input type="text" name="host" value="{host}" required maxlength="253"></label></p>
<p><label>Port RPC<br><input type="text" name="port" value="{port}" required inputmode="numeric" maxlength="5"></label></p>
<p><label>Identifiant RPC<br><input type="text" name="user" value="{user}" required maxlength="128" autocomplete="off"></label></p>
<p><label>Mot de passe RPC<br><input type="password" name="password" placeholder="inchangé si laissé vide" maxlength="256" autocomplete="new-password"></label></p>
<p><label class="row"><input type="checkbox" name="ssl" value="on"{ssl}> Connexion chiffrée (TLS), certificat vérifié</label></p>
<p><label>Annonce des blocs par ZMQ (facultatif)<br><input type="text" name="zmq" value="{zmq}" placeholder="tcp://adresse:port" maxlength="270"></label></p>"#,
                host = esc(&node.host),
                port = port(node.port),
                user = esc(&node.user),
                ssl = if node.ssl { " checked" } else { "" },
                zmq = esc(node.zmq.as_deref().unwrap_or_default()),
            ),
        };
        forms.push_str(&format!(
            r#"<form method="post" action="/admin/nodes" class="node">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<h2>{label}</h2><p class="muted">Pools concernées : {pools}</p>
{fields}
<p class="row"><button type="submit">Vérifier et appliquer</button></p></form>"#,
            coin = esc(coin),
            label = esc(&app.settings.label(&view.model, coin)),
            pools = esc(&pools.join(", ")),
        ));
    }
    let body = format!(
        r#"<header><h1>Accès aux nœuds</h1><p><a href="/admin/">Retour</a></p></header>
<div class="note">Pour Bitcoin, Litecoin et Dogecoin, le portefeuille de la pool est celui du nœud : ce réglage vaut pour les deux.
Le mot de passe enregistré n'est jamais affiché.<br>
Pour Monero et sa famille, le portefeuille est un service à part, et ni lui ni le nœud ne peuvent être protégés par leur option <code>--rpc-login</code> : Miningcore ne sait pas s'y identifier. Ils ne doivent être joignables que par ce serveur.<br>
Pour Kaspa et sa famille, le portefeuille est aussi un service à part ; Miningcore joint les deux programmes sans identifiant, et envoie le mot de passe du portefeuille au service de portefeuille à chaque paiement. Ils ne doivent être joignables que par ce serveur.<br>
Pour Zecnero, le portefeuille est aussi un service à part (<code>zecnero-wallet serve</code>) ; Miningcore joint le nœud sans identifiant et le service de portefeuille avec son jeton, qui n'est jamais affiché. Le port du nœud permet de l'arrêter, le service de portefeuille peut dépenser les fonds de la pool : ils ne doivent être joignables que par ce serveur.<br>
« Vérifier et appliquer » interroge d'abord le nœud ; s'il ne répond pas, rien n'est changé.
Sinon Miningcore est redémarré, ce qui <strong>déconnecte tous les mineurs, de quelques secondes à une minute environ</strong>, puis contrôlé ; en cas d'échec, l'accès précédent est rétabli.
Avec une connexion chiffrée, le certificat du nœud doit être reconnu par ce serveur.</div>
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

async fn coin_difficulty_page(AxumState(app): AxumState<Shared>, headers: HeaderMap) -> Response {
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
    let mut forms = String::new();
    for coin in added_coins(&view.model, &added) {
        let mut fields = String::new();
        let clear_ports: Vec<u32> = coins::port_difficulties(&added, &coin)
            .iter()
            .filter_map(|p| p.port.parse().ok())
            .collect();
        for port in coins::port_difficulties(&added, &coin) {
            let floor = match port.min_difficulty {
                Some(min) => format!(
                    r#"<p><label>Difficulté minimale (ajustement automatique)<br><input type="text" name="{name}" value="{value}" required inputmode="decimal" maxlength="20"></label></p>"#,
                    name = esc(&coins::difficulty_field("mindiff", &port.pool, &port.port)),
                    value = esc(&difficulty_text(min)),
                ),
                None => {
                    r#"<p class="muted">Ce port n'a pas d'ajustement automatique.</p>"#.to_string()
                }
            };
            fields.push_str(&format!(
                r#"<fieldset><legend>Pool {pool} — port {number}</legend>
<p><label>Difficulté de départ<br><input type="text" name="{name}" value="{value}" required inputmode="decimal" maxlength="20"></label></p>
{floor}</fieldset>"#,
                pool = esc(&port.pool),
                number = esc(&port.port),
                name = esc(&coins::difficulty_field("diff", &port.pool, &port.port)),
                value = esc(&difficulty_text(port.difficulty)),
            ));
        }
        if fields.is_empty() {
            continue;
        }
        if coins::family_of(&defs, &coin) == Family::Zecnero {
            fields.push_str(&format!(
                r#"<fieldset><legend>Confirmations avant de créditer un bloc</legend>
<p><label>Nombre de confirmations (de {min} à {max})<br><input type="text" name="{name}" value="{value}" inputmode="numeric" maxlength="5"></label></p>
<p class="muted">Un bloc trouvé est crédité aux mineurs à ce nombre de confirmations. Jamais moins de {min} : le réseau peut encore défaire un bloc qui en a 20. Repère pour des blocs de moins de 2 minutes : 30.<br>
Les pièces d'un bloc ne peuvent être protégées, donc dépensées, que 100 blocs après lui : d'ici là les paiements partent de ce que le portefeuille de la pool peut déjà dépenser, et attendent s'il n'y en a pas assez. <strong>Si un bloc déjà crédité devenait orphelin, la perte serait pour la pool.</strong></p></fieldset>"#,
                min = zecnero::MIN_CONFIRMATIONS,
                max = coins::MAX_CREDIT_CONFIRMATIONS,
                name = coins::CREDIT_CONFIRMATIONS_FIELD,
                value = coins::zecnero_confirmations(&added, &coin),
            ));
        } else {
            fields.push_str(&credit_confirmations_fieldset(&app, &defs, &added, &coin));
        }
        fields.push_str(&tls_fieldset(&app, &added, &coin, &clear_ports));
        let hint = match coins::family_of(&defs, &coin) {
            Family::Zecnero => "Nombres entiers, de 1 à 42 524 428, comme pour la famille Monero. Une difficulté de 1 vaut un seul hachage : à sa connexion, un mineur envoie autant de parts par seconde que son nombre de hachages par seconde divisé par la difficulté de départ. Trop basse, il en envoie plus que Miningcore n'en traite et sa connexion est coupée.",
            Family::Cryptonote => "Famille Monero : nombres entiers, de 1 à 42 524 428. Une difficulté de 1 vaut un seul hachage : à sa connexion, un mineur envoie autant de parts par seconde que son nombre de hachages par seconde divisé par la difficulté de départ. Trop basse, il en envoie plus que Miningcore n'en traite et sa connexion est coupée. Valeurs de l'exemple Monero de Miningcore : 7 500 (minimale 1 000) pour de petites machines, 25 000 (10 000) pour des machines moyennes, 200 000 (100 000) pour de grosses machines.",
            Family::Bitcoin => "À sa connexion, un mineur envoie d'autant plus de parts par seconde que la difficulté de départ est basse : la choisir d'après les machines attendues.",
            Family::Kaspa => "À sa connexion, un mineur envoie d'autant plus de parts par seconde que la difficulté de départ est basse : la choisir d'après les machines attendues. Valeurs de l'exemple Kaspa de Miningcore : 4 (minimale 2) sur un port, 256 (minimale 128) sur un port à haute difficulté.",
        };
        forms.push_str(&format!(
            r#"<form method="post" action="/admin/coins/difficulty" class="node">
<input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="coin" value="{coin}">
<h2>{label}</h2><p class="muted">{hint}</p>
{fields}
<p class="row"><button type="submit">Vérifier et appliquer</button></p></form>"#,
            csrf = esc(&csrf),
            coin = esc(&coin),
            label = esc(&app.settings.label(&view.model, &coin)),
        ));
    }
    if forms.is_empty() {
        forms = "<p>Aucune monnaie n'a été ajoutée depuis cette page.</p>".to_string();
    }
    let body = format!(
        r#"<header><h1>Difficultés et ports chiffrés</h1><p><a href="/admin/">Retour</a></p></header>
<div class="note">Seules les monnaies ajoutées depuis cette page figurent ici.<br>
La difficulté de départ est celle qu'un mineur reçoit à sa connexion. L'ajustement automatique la fait ensuite varier pour chaque mineur, sans descendre sous la difficulté minimale : avec les réglages écrits à l'ajout, il vise une part toutes les 15 secondes et n'agit pas avant 90 secondes.<br>
« Vérifier et appliquer » redémarre Miningcore, ce qui <strong>déconnecte tous les mineurs, de quelques secondes à une minute environ</strong>, puis le contrôle ; en cas d'échec, les difficultés précédentes sont rétablies. Si rien n'a changé, rien n'est redémarré.</div>
<style>form.node{{border-top:1px solid #8885;margin-top:1.5rem;padding-top:.2rem}}fieldset{{border:1px solid #8885;margin:1rem 0;padding:.2rem 1rem}}</style>
{forms}"#
    );
    page("Difficultés", &body).into_response()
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
    let used = used_ports(&view.model);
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
        "difficulty: coin={coin} ok={} restarted={} rolled_back={} {:.1}s",
        outcome.ok, outcome.restarted, outcome.rolled_back, outcome.seconds
    );
    outcome_page(&outcome)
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
            get(coin_difficulty_page).post(coin_difficulty_save),
        )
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
