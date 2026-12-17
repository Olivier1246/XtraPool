//! Access to the node of each coin, as entered in the administration page.
//!
//! The reference Miningcore configuration stays read-only for this service. What the
//! administrator types here is kept in a separate file and laid over the reference
//! configuration each time the Miningcore configuration is generated.

use crate::ops::{parse_http_response, write_atomic, Settings};
use crate::rules::Model;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

/// How Miningcore reaches the node (and, for the Bitcoin family, the wallet) of one coin.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct NodeAccess {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    #[serde(default)]
    pub ssl: bool,
    #[serde(default)]
    pub zmq: Option<String>,
    /// Separate wallet service (Monero and Kaspa families). Absent for the Bitcoin
    /// family, whose wallet is the node's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet: Option<WalletAccess>,
}

/// Where the wallet service of a Monero-family or Kaspa-family coin listens.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct WalletAccess {
    pub host: String,
    pub port: u16,
    /// Kaspa family: the password of the wallet, which Miningcore sends to the wallet
    /// service each time it signs a payment. Zecnero: the token of the wallet service.
    /// Absent for the Monero family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

/// The families of Miningcore coins this service knows how to declare and to check.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    /// Bitcoin and its derivatives: one node that is also the wallet, HTTP basic login.
    Bitcoin,
    /// Monero and its derivatives: a node and a separate wallet service, no login
    /// (their own login is HTTP digest, which Miningcore does not speak).
    Cryptonote,
    /// Kaspa and its derivatives: a node and a separate wallet service, both reached
    /// through gRPC without login; the wallet has a password.
    Kaspa,
    /// Zecnero: a node without wallet nor login, and a wallet service reached with a
    /// bearer token.
    Zecnero,
}

/// Node access per coin name.
pub type Nodes = BTreeMap<String, NodeAccess>;

pub fn nodes_path(settings: &Settings) -> String {
    if let Some(path) = &settings.nodes_file {
        return path.clone();
    }
    let dir = Path::new(&settings.state_file)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".into());
    format!("{dir}/nodes.json")
}

pub fn load_nodes(settings: &Settings) -> Result<Nodes, String> {
    let path = nodes_path(settings);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{path} invalide : {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Nodes::new()),
        Err(e) => Err(format!("lecture de {path} : {e}")),
    }
}

pub fn save_nodes(settings: &Settings, nodes: &Nodes) -> Result<(), String> {
    let text = serde_json::to_string_pretty(nodes).map_err(|e| e.to_string())?;
    write_atomic(&nodes_path(settings), &(text + "\n"))
}

/// The entry of `daemons` that describes the node itself: the first one without a
/// `category` (entries with a category are separate services such as a wallet daemon).
fn node_index(daemons: &[Value]) -> usize {
    daemons
        .iter()
        .position(|d| {
            d.get("category")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        })
        .unwrap_or(0)
}

fn is_wallet(daemon: &Value) -> bool {
    daemon
        .get("category")
        .and_then(Value::as_str)
        .is_some_and(|c| c.eq_ignore_ascii_case("wallet"))
}

fn coin_of<'a>(model: &'a Model, pool: &Value) -> Option<&'a str> {
    let id = pool.get("id").and_then(Value::as_str)?;
    model
        .pools
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.coin.as_str())
}

/// Node access currently written in `base` for `coin` (taken from its first pool).
pub fn read_node(base: &Value, model: &Model, coin: &str) -> Option<NodeAccess> {
    let pools = base.get("pools")?.as_array()?;
    let pool = pools.iter().find(|p| coin_of(model, p) == Some(coin))?;
    let daemons = pool.get("daemons")?.as_array()?;
    let d = daemons.get(node_index(daemons))?;
    let text = |key: &str| {
        d.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Some(NodeAccess {
        host: text("host"),
        port: d.get("port").and_then(Value::as_u64).unwrap_or(0) as u16,
        user: text("user"),
        password: text("password"),
        ssl: d.get("ssl").and_then(Value::as_bool).unwrap_or(false),
        zmq: d
            .get("zmqBlockNotifySocket")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        wallet: daemons.iter().find(|d| is_wallet(d)).map(|w| WalletAccess {
            host: w
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            port: w.get("port").and_then(Value::as_u64).unwrap_or(0) as u16,
            // Zecnero keeps the token of the wallet service on the wallet entry itself;
            // the Kaspa family keeps the wallet password with the payment settings.
            password: w
                .get("password")
                .or_else(|| {
                    pool.get("paymentProcessing")
                        .and_then(|p| p.get("walletPassword"))
                })
                .and_then(Value::as_str)
                .map(str::to_string),
        }),
    })
}

/// Pool address written in `base` for `coin` (taken from its first pool).
pub fn pool_address(base: &Value, model: &Model, coin: &str) -> Option<String> {
    let pools = base.get("pools")?.as_array()?;
    let pool = pools.iter().find(|p| coin_of(model, p) == Some(coin))?;
    pool.get("address")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Bitcoin-like coins: the addresses where the pools of `coin` keep rewards before paying
/// them (every pool but a direct solo one), then their shielded addresses (`z-address`),
/// each listed once.
pub fn held_addresses(base: &Value, model: &Model, coin: &str) -> (Vec<String>, Vec<String>) {
    let (mut held, mut shielded) = (Vec::new(), Vec::new());
    let pools = base.get("pools").and_then(Value::as_array);
    for pool in pools.into_iter().flatten() {
        if coin_of(model, pool) != Some(coin) {
            continue;
        }
        let note = |list: &mut Vec<String>, key: &str| {
            if let Some(address) = pool.get(key).and_then(Value::as_str) {
                if !address.is_empty() && !list.iter().any(|known| known == address) {
                    list.push(address.to_string());
                }
            }
        };
        if pool.get("soloCoinbasePayout").and_then(Value::as_bool) != Some(true) {
            note(&mut held, "address");
        }
        note(&mut shielded, "z-address");
    }
    (held, shielded)
}

/// Kaspa family: the gRPC service names written in `base` for the node and for the wallet
/// service of `coin` (taken from its first pool), Miningcore's defaults when absent.
pub fn kaspa_services(base: &Value, model: &Model, coin: &str) -> (String, String) {
    let pool = base
        .get("pools")
        .and_then(Value::as_array)
        .and_then(|pools| pools.iter().find(|p| coin_of(model, p) == Some(coin)));
    let name = |key: &str, default: &str| {
        pool.and_then(|p| p.get(key))
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or(default)
            .to_string()
    };
    (
        name("protobufDaemonRpcServiceName", crate::kaspa::NODE_SERVICE),
        name("protobufWalletRpcServiceName", crate::kaspa::WALLET_SERVICE),
    )
}

/// Lays `nodes` over `base`: every pool of a listed coin gets that node access.
pub fn apply_nodes(base: &mut Value, model: &Model, nodes: &Nodes) {
    let Some(pools) = base.get_mut("pools").and_then(Value::as_array_mut) else {
        return;
    };
    for pool in pools {
        let Some(node) = coin_of(model, pool).and_then(|coin| nodes.get(coin)) else {
            continue;
        };
        let Some(daemons) = pool.get_mut("daemons").and_then(Value::as_array_mut) else {
            continue;
        };
        if daemons.is_empty() {
            daemons.push(json!({}));
        }
        let index = node_index(daemons);
        let Some(d) = daemons[index].as_object_mut() else {
            continue;
        };
        d.insert("host".into(), json!(node.host));
        d.insert("port".into(), json!(node.port));
        if node.user.is_empty() {
            d.remove("user");
            d.remove("password");
        } else {
            d.insert("user".into(), json!(node.user));
            d.insert("password".into(), json!(node.password));
        }
        if node.ssl {
            d.insert("ssl".into(), json!(true));
        } else {
            d.remove("ssl");
        }
        match &node.zmq {
            Some(socket) => d.insert("zmqBlockNotifySocket".into(), json!(socket)),
            None => d.remove("zmqBlockNotifySocket"),
        };
        if let Some(wallet) = &node.wallet {
            if !daemons.iter().any(is_wallet) {
                daemons.push(json!({"category": "wallet"}));
            }
            if let Some(w) = daemons
                .iter_mut()
                .find(|d| is_wallet(d))
                .and_then(Value::as_object_mut)
            {
                w.insert("host".into(), json!(wallet.host));
                w.insert("port".into(), json!(wallet.port));
            }
        }
        // The secret of the wallet travels with the access to the wallet service: on the
        // wallet entry when the pool keeps it there (Zecnero: the service's token), with
        // the payment settings otherwise (Kaspa family: the wallet password).
        let on_entry = daemons
            .iter()
            .find(|d| is_wallet(d))
            .is_some_and(|w| w.get("password").is_some());
        if let Some(password) = node.wallet.as_ref().and_then(|w| w.password.as_ref()) {
            if on_entry {
                if let Some(w) = daemons
                    .iter_mut()
                    .find(|d| is_wallet(d))
                    .and_then(Value::as_object_mut)
                {
                    w.insert("password".into(), json!(password));
                }
            } else if let Some(payments) = pool
                .get_mut("paymentProcessing")
                .and_then(Value::as_object_mut)
            {
                payments.insert("walletPassword".into(), json!(password));
            }
        }
    }
}

pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

fn valid_secret(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

fn valid_zmq(socket: &str) -> bool {
    let Some(rest) = socket.strip_prefix("tcp://") else {
        return false;
    };
    let Some((host, port)) = rest.rsplit_once(':') else {
        return false;
    };
    valid_host(host) && port.parse::<u16>().is_ok_and(|p| p > 0)
}

/// Reads and checks the fields of the node form. An empty password keeps `current`'s.
/// A Monero-family or Kaspa-family node has no login and no ZMQ announcement, but a wallet
/// service; the wallet of the Kaspa family has a password.
pub fn from_form(
    form: &HashMap<String, String>,
    current: Option<&NodeAccess>,
    family: Family,
) -> Result<NodeAccess, String> {
    let field = |name: &str| form.get(name).map(|v| v.trim()).unwrap_or_default();
    let host = field("host").to_string();
    if !valid_host(&host) {
        return Err("Adresse du nœud invalide : un nom ou une adresse IP, sans espace.".into());
    }
    let port: u16 = field("port")
        .parse()
        .ok()
        .filter(|p| *p > 0)
        .ok_or("Port invalide : un nombre de 1 à 65535.")?;
    if family != Family::Bitcoin {
        let wallet_host = field("wallet_host").to_string();
        if !valid_host(&wallet_host) {
            return Err(
                "Adresse du service de portefeuille invalide : un nom ou une adresse IP, sans espace."
                    .into(),
            );
        }
        let wallet_port: u16 = field("wallet_port")
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or("Port du service de portefeuille invalide : un nombre de 1 à 65535.")?;
        if wallet_host == host && wallet_port == port {
            return Err(
                "Le nœud et le service de portefeuille sont deux programmes : ils n'ont pas le même port."
                    .into(),
            );
        }
        let password = if family == Family::Kaspa {
            let typed = form
                .get("wallet_password")
                .map(String::as_str)
                .unwrap_or_default();
            Some(if typed.is_empty() {
                current
                    .and_then(|c| c.wallet.as_ref())
                    .and_then(|w| w.password.clone())
                    .filter(|p| !p.is_empty())
                    .ok_or("Mot de passe du portefeuille requis.")?
            } else if valid_secret(typed, 256) {
                typed.to_string()
            } else {
                return Err(
                    "Mot de passe du portefeuille invalide (256 caractères au plus).".into(),
                );
            })
        } else if family == Family::Zecnero {
            let typed = field("wallet_token");
            Some(if typed.is_empty() {
                current
                    .and_then(|c| c.wallet.as_ref())
                    .and_then(|w| w.password.clone())
                    .filter(|p| !p.is_empty())
                    .ok_or("Jeton du service de portefeuille requis.")?
            } else if crate::zecnero::valid_token(typed) {
                typed.to_string()
            } else {
                return Err(
                    "Jeton du service de portefeuille invalide : 16 à 256 lettres ou chiffres, tel qu'il est dans le fichier .rpc-token du portefeuille."
                        .into(),
                );
            })
        } else {
            None
        };
        return Ok(NodeAccess {
            host,
            port,
            // Not offered for the Kaspa family: it was not tried.
            ssl: family == Family::Cryptonote && form.contains_key("ssl"),
            wallet: Some(WalletAccess {
                host: wallet_host,
                port: wallet_port,
                password,
            }),
            ..Default::default()
        });
    }
    let user = field("user").to_string();
    if !valid_secret(&user, 128) || user.contains(':') {
        return Err("Identifiant RPC invalide (1 à 128 caractères, sans « : »).".into());
    }
    let typed = form.get("password").map(String::as_str).unwrap_or_default();
    let password = if typed.is_empty() {
        current
            .map(|c| c.password.clone())
            .filter(|p| !p.is_empty())
            .ok_or("Mot de passe RPC requis.")?
    } else if valid_secret(typed, 256) {
        typed.to_string()
    } else {
        return Err("Mot de passe RPC invalide (256 caractères au plus).".into());
    };
    let zmq = match field("zmq") {
        "" => None,
        socket if valid_zmq(socket) => Some(socket.to_string()),
        _ => return Err("Annonce des blocs invalide : forme attendue tcp://adresse:port.".into()),
    };
    Ok(NodeAccess {
        host,
        port,
        user,
        password,
        ssl: form.contains_key("ssl"),
        zmq,
        wallet: None,
    })
}

fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Client side of TLS for nodes reached through an encrypted connection. The certificate
/// is checked against the certification authorities of this server, as Miningcore does.
fn tls_connector() -> Result<tokio_rustls::TlsConnector, String> {
    use tokio_rustls::rustls;
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for certificate in loaded.certs {
        // A certificate this library cannot read is skipped; the others still count.
        let _ = roots.add(certificate);
    }
    if roots.is_empty() {
        let reason = loaded
            .errors
            .first()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        return Err(format!(
            "aucune autorité de certification lisible sur ce serveur{reason}"
        ));
    }
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("préparation de TLS : {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(tokio_rustls::TlsConnector::from(std::sync::Arc::new(
        config,
    )))
}

/// Sends the request and reads the whole reply (the node closes the connection after it).
async fn exchange<S>(mut stream: S, request: &[u8]) -> Result<Vec<u8>, String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    stream
        .write_all(request)
        .await
        .map_err(|e| format!("envoi au nœud : {e}"))?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    while raw.len() < 256 * 1024 {
        match stream.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            // A TLS peer may hang up without the closing message once it has answered.
            Err(_) if !raw.is_empty() => break,
            Err(e) => return Err(format!("lecture de la réponse du nœud : {e}")),
        }
    }
    Ok(raw)
}

/// One JSON POST to a service. Returns the HTTP status and the JSON reply (null when the
/// body is not JSON). The login is sent only when there is one.
async fn post(
    host: &str,
    port: u16,
    ssl: bool,
    login: Option<(&str, &str)>,
    path: &str,
    body: &str,
) -> Result<(u16, Value), String> {
    let authorization = match login {
        Some((user, password)) => format!(
            "Authorization: Basic {}\r\n",
            base64(format!("{user}:{password}").as_bytes())
        ),
        None => String::new(),
    };
    post_authorized(host, port, ssl, &authorization, path, body).await
}

/// One JSON POST with a bearer token (Zecnero wallet service).
pub async fn post_bearer(
    host: &str,
    port: u16,
    token: &str,
    body: &str,
) -> Result<(u16, Value), String> {
    post_authorized(
        host,
        port,
        false,
        &format!("Authorization: Bearer {token}\r\n"),
        "/",
        body,
    )
    .await
}

/// One JSON POST without login (Zecnero node, cookie authentication off).
pub async fn post_plain(host: &str, port: u16, body: &str) -> Result<(u16, Value), String> {
    post_authorized(host, port, false, "", "/", body).await
}

async fn post_authorized(
    host: &str,
    port: u16,
    ssl: bool,
    authorization: &str,
    path: &str,
    body: &str,
) -> Result<(u16, Value), String> {
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{authorization}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len(),
    );
    let call = async {
        let stream = tokio::net::TcpStream::connect((host, port))
            .await
            .map_err(|e| format!("injoignable à {host}:{port} ({e})"))?;
        if !ssl {
            return exchange(stream, request.as_bytes()).await;
        }
        let name = tokio_rustls::rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|_| format!("« {host} » ne peut pas être vérifié par un certificat"))?;
        let stream = tls_connector()?.connect(name, stream).await.map_err(|e| {
            format!(
                "connexion chiffrée refusée par {host}:{port} ({e}) ; le certificat doit être reconnu par ce serveur et porter ce nom"
            )
        })?;
        exchange(stream, request.as_bytes()).await
    };
    let raw = tokio::time::timeout(Duration::from_secs(8), call)
        .await
        .map_err(|_| format!("pas de réponse de {host}:{port} (8 s)"))??;
    let (status, body) = parse_http_response(&raw)
        .map_err(|e| format!("réponse inattendue de {host}:{port} ({e})"))?;
    Ok((status, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// One JSON-RPC call to a Bitcoin-family node. Returns the HTTP status and the JSON reply.
pub async fn rpc(node: &NodeAccess, method: &str, params: &str) -> Result<(u16, Value), String> {
    let body = format!(
        r#"{{"jsonrpc":"1.0","id":"xtrapool-admin","method":"{method}","params":{params}}}"#
    );
    let (status, reply) = post(
        &node.host,
        node.port,
        node.ssl,
        Some((&node.user, &node.password)),
        "/",
        &body,
    )
    .await
    .map_err(|e| {
        if e.starts_with("réponse inattendue") {
            format!("{e} ; ce port n'est sans doute pas le port RPC du nœud")
        } else {
            format!("nœud : {e}")
        }
    })?;
    match status {
        401 => Err("le nœud refuse l'identifiant ou le mot de passe RPC".into()),
        403 => Err("le nœud refuse l'adresse de ce serveur (réglage rpcallowip du nœud)".into()),
        _ => Ok((status, reply)),
    }
}

/// Asks the node a harmless question before Miningcore is restarted, so that a wrong
/// address or password is refused without disconnecting the miners.
pub async fn probe(node: &NodeAccess) -> Result<String, String> {
    let (status, reply) = rpc(node, "getblockchaininfo", "[]").await?;
    match status {
        200 => {
            let result = reply.get("result");
            let chain = result.and_then(|r| r.get("chain")).and_then(Value::as_str);
            let blocks = result.and_then(|r| r.get("blocks")).and_then(Value::as_u64);
            // The name the node gives itself helps to notice a node of another coin.
            let software = match rpc(node, "getnetworkinfo", "[]").await {
                Ok((_, info)) => info
                    .get("result")
                    .and_then(|r| r.get("subversion"))
                    .and_then(Value::as_str)
                    .map(|name| format!(", logiciel « {} »", name.trim_matches('/')))
                    .unwrap_or_default(),
                Err(_) => String::new(),
            };
            Ok(match (chain, blocks) {
                (Some(chain), Some(blocks)) => {
                    format!("Nœud joint : chaîne « {chain} », hauteur {blocks}{software}.")
                }
                _ => format!("Nœud joint{software}."),
            })
        }
        _ if reply.get("error").is_some_and(|e| !e.is_null()) => Ok(
            "Nœud joint (il ne connaît pas la question de test, ce qui est sans gravité).".into(),
        ),
        other => Err(format!("réponse HTTP {other} du nœud")),
    }
}

/// The two kinds of pool address Miningcore's Bitcoin family decodes correctly.
#[derive(Clone, Debug, PartialEq)]
pub enum AddressKind {
    /// Base58 address of a public key (P2PKH): Miningcore's default.
    Legacy,
    /// Bech32 address of a public key (P2WPKH), with its prefix (`bc`, `ltc`, ...).
    Bech32(String),
}

/// What a node says about an address.
#[derive(Clone, Debug, PartialEq)]
pub struct AddressInfo {
    /// `None` for any other kind of address (script, taproot, ...).
    pub kind: Option<AddressKind>,
    /// Whether the node's wallet holds the address; `None` when the node does not say.
    pub owned: Option<bool>,
}

/// Equihash family: asks the node about a shielded address (`z_validateaddress`).
/// Returns whether the node's wallet holds it; an invalid address is an error.
pub async fn shielded_address_owned(node: &NodeAccess, address: &str) -> Result<bool, String> {
    let params = serde_json::to_string(&[address]).map_err(|e| e.to_string())?;
    let (_, reply) = rpc(node, "z_validateaddress", &params).await?;
    if let Some(error) = reply.get("error").filter(|e| !e.is_null()) {
        let text = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("erreur");
        return Err(format!(
            "le nœud ne sait pas contrôler une adresse protégée ({text})"
        ));
    }
    let result = reply.get("result").cloned().unwrap_or(Value::Null);
    if result.get("isvalid").and_then(Value::as_bool) != Some(true) {
        return Err(format!(
            "l'adresse protégée {address} n'est pas reconnue par le nœud"
        ));
    }
    // The node also answers for a transparent address: only a shielded kind will do.
    let kind = ["address_type", "type"]
        .iter()
        .find_map(|key| result.get(*key).and_then(Value::as_str))
        .unwrap_or_default();
    if !matches!(kind, "sapling" | "sprout") {
        return Err(format!(
            "l'adresse {address} n'est pas une adresse protégée (le nœud la dit « {kind} »)"
        ));
    }
    Ok(result.get("ismine").and_then(Value::as_bool) == Some(true))
}

/// Reads the kind of an address from the output script the node gives for it.
pub fn address_kind(address: &str, script_hex: &str) -> Option<AddressKind> {
    let hex = script_hex.to_ascii_lowercase();
    if hex.len() == 50 && hex.starts_with("76a914") && hex.ends_with("88ac") {
        return Some(AddressKind::Legacy);
    }
    if hex.len() == 44 && hex.starts_with("0014") {
        let lower = address.to_ascii_lowercase();
        let prefix = &lower[..lower.rfind('1')?];
        if !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some(AddressKind::Bech32(prefix.to_string()));
        }
    }
    None
}

pub fn rpc_error(reply: &Value) -> (Option<i64>, String) {
    let error = reply.get("error").cloned().unwrap_or(Value::Null);
    (
        error.get("code").and_then(Value::as_i64),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("réponse inattendue")
            .to_string(),
    )
}

/// Asks the node whether an address is valid, what kind it is and whether its wallet
/// holds it. Miningcore asks the same two questions when it starts a pool.
pub async fn address_info(node: &NodeAccess, address: &str) -> Result<AddressInfo, String> {
    let params = format!(r#"["{address}"]"#);
    let (_, reply) = rpc(node, "validateaddress", &params).await?;
    let Some(valid) = reply.get("result").filter(|r| !r.is_null()) else {
        let (code, message) = rpc_error(&reply);
        return Err(match code {
            Some(-18) | Some(-19) => "le nœud doit avoir un seul portefeuille chargé".to_string(),
            _ => format!("vérification de l'adresse {address} impossible : {message}"),
        });
    };
    if valid.get("isvalid").and_then(Value::as_bool) != Some(true) {
        return Err(format!("le nœud ne reconnaît pas l'adresse {address}"));
    }
    let kind = valid
        .get("scriptPubKey")
        .and_then(Value::as_str)
        .and_then(|script| address_kind(address, script));
    let mut owned = valid.get("ismine").and_then(Value::as_bool);
    if owned != Some(true) {
        // Recent nodes answer the ownership question through another call.
        let (_, reply) = rpc(node, "getaddressinfo", &params).await?;
        match reply.get("result").filter(|r| !r.is_null()) {
            Some(info) => owned = info.get("ismine").and_then(Value::as_bool).or(owned),
            None => match rpc_error(&reply) {
                (Some(-32601), _) => {} // older node: validateaddress said all it knows
                (Some(-18) | Some(-19), _) => {
                    return Err("le nœud doit avoir un seul portefeuille chargé : sans lui, Miningcore ne peut ni recevoir ni payer".into())
                }
                (_, message) => {
                    return Err(format!("vérification de l'adresse {address} impossible : {message}"))
                }
            },
        }
    }
    Ok(AddressInfo { kind, owned })
}

// ------------------------------------------------------------------ Monero family

/// What a Monero-family node says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct MoneroNode {
    /// "mainnet", "stagenet" or "testnet"; empty when the node does not say.
    pub nettype: String,
    pub height: u64,
}

/// One call to the `json_rpc` entry of a Monero-family service, `what` naming it in the
/// messages. Returns the `result` member, or the error code and message.
async fn monero_call(
    host: &str,
    port: u16,
    ssl: bool,
    what: &str,
    method: &str,
    params: &str,
) -> Result<Result<Value, (i64, String)>, String> {
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":"xtrapool-admin","method":"{method}","params":{params}}}"#
    );
    let (status, reply) = post(host, port, ssl, None, "/json_rpc", &body)
        .await
        .map_err(|e| format!("{what} : {e}"))?;
    match status {
        200 => {}
        401 => {
            return Err(format!(
                "{what} : il demande un identifiant (option --rpc-login). Miningcore ne sait pas s'identifier auprès des programmes de cette famille : le lancer sans cette option, sur une adresse que seul ce serveur peut joindre"
            ))
        }
        404 => {
            return Err(format!(
                "{what} : le port {port} de {host} ne répond pas comme un programme de cette famille"
            ))
        }
        other => return Err(format!("{what} : réponse HTTP {other}")),
    }
    if let Some(result) = reply.get("result").filter(|r| !r.is_null()) {
        return Ok(Ok(result.clone()));
    }
    let (code, message) = rpc_error(&reply);
    Ok(Err((code.unwrap_or(0), message)))
}

const METHOD_NOT_FOUND: i64 = -32601;

/// Asks a Monero-family node for its state. Refused when it is still synchronising, has no
/// peer, or is on a network Miningcore does not accept: Miningcore would wait or stop,
/// miners disconnected.
pub async fn monero_probe(node: &NodeAccess) -> Result<MoneroNode, String> {
    let what = "nœud";
    let info = match monero_call(&node.host, node.port, node.ssl, what, "get_info", "{}").await? {
        Ok(info) => info,
        Err((METHOD_NOT_FOUND, _)) => {
            return Err(format!(
                "{what} : le port {} de {} n'est pas celui du nœud (c'est peut-être celui du service de portefeuille)",
                node.port, node.host
            ))
        }
        Err((_, message)) => return Err(format!("{what} : {message}")),
    };
    let nettype = info
        .get("nettype")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    if !matches!(nettype.as_str(), "" | "mainnet" | "stagenet" | "testnet") {
        return Err(format!(
            "{what} : réseau « {nettype} », que Miningcore n'accepte pas (mainnet, stagenet ou testnet)"
        ));
    }
    if info.get("synchronized").and_then(Value::as_bool) == Some(false) {
        return Err(format!(
            "{what} : il n'a pas fini de se synchroniser ; réessayer quand il sera à jour"
        ));
    }
    let count = |key: &str| info.get(key).and_then(Value::as_u64);
    if let (Some(outgoing), Some(incoming)) = (
        count("outgoing_connections_count"),
        count("incoming_connections_count"),
    ) {
        if outgoing + incoming == 0 {
            return Err(format!(
                "{what} : il n'est connecté à aucun autre nœud du réseau ; Miningcore attend qu'il le soit avant d'ouvrir le minage"
            ));
        }
    }
    Ok(MoneroNode {
        nettype,
        height: info.get("height").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// Main address of the wallet opened by the wallet service. Miningcore requires the pool
/// address to be exactly this one.
pub async fn monero_wallet_address(wallet: &WalletAccess) -> Result<String, String> {
    let what = "service de portefeuille";
    match monero_call(&wallet.host, wallet.port, false, what, "get_address", r#"{"account_index":0}"#)
        .await?
    {
        Ok(result) => result
            .get("address")
            .and_then(Value::as_str)
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .ok_or(format!("{what} : il ne donne pas l'adresse de son portefeuille")),
        Err((METHOD_NOT_FOUND, _)) => Err(format!(
            "{what} : le port {} de {} n'est pas celui du service de portefeuille (c'est peut-être celui du nœud)",
            wallet.port, wallet.host
        )),
        Err((_, message)) => Err(format!(
            "{what} : {message} (un portefeuille doit être ouvert par ce service)"
        )),
    }
}

/// What the wallet opened by the wallet service can spend now, in its smallest unit.
/// A read: nothing is signed nor sent.
pub async fn monero_unlocked_balance(wallet: &WalletAccess) -> Result<f64, String> {
    let what = "service de portefeuille";
    match monero_call(
        &wallet.host,
        wallet.port,
        false,
        what,
        "get_balance",
        r#"{"account_index":0}"#,
    )
    .await?
    {
        Ok(result) => result
            .get("unlocked_balance")
            .and_then(Value::as_f64)
            .ok_or(format!(
                "{what} : il ne donne pas le solde de son portefeuille"
            )),
        Err((_, message)) => Err(format!("{what} : {message}")),
    }
}

/// What the wallet service says about an address.
#[derive(Debug, Clone, PartialEq)]
pub struct MoneroAddress {
    pub nettype: String,
    pub integrated: bool,
    pub subaddress: bool,
}

/// Asks the wallet service whether an address is valid. `Ok(None)` when the service does
/// not know the question (Miningcore then checks the address itself when it starts).
pub async fn monero_validate(
    wallet: &WalletAccess,
    address: &str,
) -> Result<Option<MoneroAddress>, String> {
    let what = "service de portefeuille";
    let params = format!(r#"{{"address":"{address}","any_net_type":true}}"#);
    match monero_call(
        &wallet.host,
        wallet.port,
        false,
        what,
        "validate_address",
        &params,
    )
    .await?
    {
        Ok(result) => {
            if result.get("valid").and_then(Value::as_bool) != Some(true) {
                return Err(format!(
                    "l'adresse {address} n'est pas valide pour cette monnaie"
                ));
            }
            let flag = |key: &str| result.get(key).and_then(Value::as_bool).unwrap_or(false);
            Ok(Some(MoneroAddress {
                nettype: result
                    .get("nettype")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_lowercase(),
                integrated: flag("integrated"),
                subaddress: flag("subaddress"),
            }))
        }
        Err((METHOD_NOT_FOUND, _)) => Ok(None),
        Err((_, message)) => Err(format!(
            "vérification de l'adresse {address} impossible : {message}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> (Value, Model) {
        let base = json!({"pools": [
            {"id": "btc-solo", "coin": "bitcoin", "address": "a", "ports": {"3032": {}},
             "paymentProcessing": {"payoutScheme": "SOLO"},
             "daemons": [{"host": "127.0.0.1", "port": 8332, "user": "u", "password": "p", "zmqBlockNotifySocket": "tcp://127.0.0.1:28332"}]},
            {"id": "btc-pplns", "coin": "bitcoin", "address": "a", "ports": {"3042": {}},
             "paymentProcessing": {"payoutScheme": "PPLNS"},
             "daemons": [{"category": "wallet", "host": "w", "port": 1, "user": "wu", "password": "wp"},
                         {"host": "127.0.0.1", "port": 8332, "user": "u", "password": "p"}]},
            {"id": "ltc-solo", "coin": "litecoin", "address": "a", "ports": {"3052": {}},
             "paymentProcessing": {"payoutScheme": "SOLO"},
             "daemons": [{"host": "127.0.0.1", "port": 9332, "user": "lu", "password": "lp"}]}
        ]});
        let model = Model::from_base(&base).unwrap();
        (base, model)
    }

    #[test]
    fn the_addresses_where_rewards_wait_are_listed_once_and_direct_solo_is_left_out() {
        let base = json!({"pools": [
            {"id": "btc-solo", "coin": "bitcoin", "address": "direct", "soloCoinbasePayout": true,
             "ports": {"3032": {}}, "paymentProcessing": {"payoutScheme": "SOLO"}},
            {"id": "btc-pplns", "coin": "bitcoin", "address": "held", "ports": {"3042": {}},
             "paymentProcessing": {"payoutScheme": "PPLNS"}},
            {"id": "zec-solo", "coin": "zcash", "address": "t1", "z-address": "zs1",
             "ports": {"3192": {}}, "paymentProcessing": {"payoutScheme": "SOLO"}},
            {"id": "zec-pplns", "coin": "zcash", "address": "t1", "z-address": "zs1",
             "ports": {"3193": {}}, "paymentProcessing": {"payoutScheme": "PPLNS"}}
        ]});
        let model = Model::from_base(&base).unwrap();
        assert_eq!(
            held_addresses(&base, &model, "bitcoin"),
            (vec!["held".to_string()], vec![])
        );
        assert_eq!(
            held_addresses(&base, &model, "zcash"),
            (vec!["t1".to_string()], vec!["zs1".to_string()])
        );
        assert_eq!(held_addresses(&base, &model, "litecoin"), (vec![], vec![]));
    }

    fn form(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn reads_the_node_of_a_coin() {
        let (base, model) = base();
        let node = read_node(&base, &model, "bitcoin").unwrap();
        assert_eq!(
            (node.host.as_str(), node.port, node.ssl),
            ("127.0.0.1", 8332, false)
        );
        assert_eq!(node.zmq.as_deref(), Some("tcp://127.0.0.1:28332"));
        assert!(read_node(&base, &model, "dogecoin").is_none());
    }

    #[test]
    fn applies_to_every_pool_of_the_coin_and_only_to_the_node_entry() {
        let (mut base, model) = base();
        let mut nodes = Nodes::new();
        nodes.insert(
            "bitcoin".into(),
            NodeAccess {
                host: "192.168.1.50".into(),
                port: 18443,
                user: "x".into(),
                password: "y".into(),
                ssl: true,
                zmq: None,
                wallet: None,
            },
        );
        apply_nodes(&mut base, &model, &nodes);
        let pools = base["pools"].as_array().unwrap();
        assert_eq!(
            pools[0]["daemons"][0],
            json!({"host": "192.168.1.50", "port": 18443, "user": "x", "password": "y", "ssl": true})
        );
        assert_eq!(
            pools[1]["daemons"][0]["host"], "w",
            "wallet daemon entry untouched"
        );
        assert_eq!(pools[1]["daemons"][1]["host"], "192.168.1.50");
        assert_eq!(
            pools[2]["daemons"][0]["host"], "127.0.0.1",
            "other coin untouched"
        );
    }

    #[test]
    fn turning_encryption_off_removes_the_key() {
        let (mut base, model) = base();
        let mut nodes = Nodes::new();
        let mut node = read_node(&base, &model, "bitcoin").unwrap();
        node.ssl = true;
        nodes.insert("bitcoin".into(), node.clone());
        apply_nodes(&mut base, &model, &nodes);
        node.ssl = false;
        nodes.insert("bitcoin".into(), node);
        apply_nodes(&mut base, &model, &nodes);
        assert!(base["pools"][0]["daemons"][0].get("ssl").is_none());
    }

    #[test]
    fn form_keeps_the_password_when_left_empty() {
        let current = NodeAccess {
            password: "secret".into(),
            ..Default::default()
        };
        let node = from_form(
            &form(&[
                ("host", "node.lan"),
                ("port", "8332"),
                ("user", "rpc"),
                ("password", ""),
            ]),
            Some(&current),
            Family::Bitcoin,
        )
        .unwrap();
        assert_eq!(node.password, "secret");
        assert!(!node.ssl);
        let node = from_form(
            &form(&[
                ("host", "10.0.0.5"),
                ("port", "8332"),
                ("user", "rpc"),
                ("password", " p w "),
                ("ssl", "on"),
                ("zmq", "tcp://10.0.0.5:28332"),
            ]),
            Some(&current),
            Family::Bitcoin,
        )
        .unwrap();
        assert_eq!(node.password, " p w ");
        assert!(node.ssl);
        assert_eq!(node.zmq.as_deref(), Some("tcp://10.0.0.5:28332"));
    }

    #[test]
    fn form_rejects_bad_values() {
        let ok = [
            ("host", "node.lan"),
            ("port", "8332"),
            ("user", "rpc"),
            ("password", "pw"),
        ];
        assert!(from_form(&form(&ok), None, Family::Bitcoin).is_ok());
        for (key, bad) in [
            ("host", ""),
            ("host", "a b"),
            ("host", "http://x"),
            ("host", "x/y"),
            ("host", "-x"),
            ("port", "0"),
            ("port", "70000"),
            ("port", "abc"),
            ("user", ""),
            ("user", "a:b"),
            ("user", "a\nb"),
        ] {
            let mut f = form(&ok);
            f.insert(key.into(), bad.into());
            assert!(
                from_form(&f, None, Family::Bitcoin).is_err(),
                "{key}={bad:?} should be refused"
            );
        }
        let mut f = form(&ok);
        f.insert("password".into(), String::new());
        assert!(
            from_form(&f, None, Family::Bitcoin).is_err(),
            "password required when none is known"
        );
        for bad in [
            "127.0.0.1:28332",
            "tcp://",
            "tcp://host",
            "tcp://host:0",
            "tcp://a b:1",
            "ipc:///tmp/x",
        ] {
            let mut f = form(&ok);
            f.insert("zmq".into(), bad.into());
            assert!(
                from_form(&f, None, Family::Bitcoin).is_err(),
                "zmq={bad:?} should be refused"
            );
        }
    }

    fn monero_base() -> (Value, Model) {
        let base = json!({"pools": [
            {"id": "xmr-pplns", "coin": "monero", "address": "4A", "ports": {"3092": {}},
             "paymentProcessing": {"payoutScheme": "PPLNS"},
             "daemons": [{"host": "127.0.0.1", "port": 18081},
                         {"host": "127.0.0.1", "port": 18082, "category": "wallet"}]}
        ]});
        let model = Model::from_base(&base).unwrap();
        (base, model)
    }

    #[test]
    fn a_monero_coin_has_a_node_and_a_wallet_service() {
        let (mut base, model) = monero_base();
        let node = read_node(&base, &model, "monero").unwrap();
        assert_eq!((node.host.as_str(), node.port), ("127.0.0.1", 18081));
        assert_eq!(
            node.wallet,
            Some(WalletAccess {
                host: "127.0.0.1".into(),
                port: 18082,
                password: None
            })
        );
        assert_eq!(pool_address(&base, &model, "monero").as_deref(), Some("4A"));

        let typed = from_form(
            &form(&[
                ("host", "10.0.0.7"),
                ("port", "18081"),
                ("wallet_host", "10.0.0.8"),
                ("wallet_port", "18083"),
                // ignored for this family
                ("user", "someone"),
                ("password", "secret"),
                ("zmq", "tcp://10.0.0.7:18083"),
            ]),
            Some(&node),
            Family::Cryptonote,
        )
        .unwrap();
        assert!(typed.user.is_empty() && typed.password.is_empty() && typed.zmq.is_none());

        let mut nodes = Nodes::new();
        nodes.insert("monero".into(), typed);
        apply_nodes(&mut base, &model, &nodes);
        let daemons = base["pools"][0]["daemons"].as_array().unwrap();
        assert_eq!(daemons[0], json!({"host": "10.0.0.7", "port": 18081}));
        assert_eq!(
            daemons[1],
            json!({"host": "10.0.0.8", "port": 18083, "category": "wallet"})
        );
    }

    #[test]
    fn a_monero_form_needs_two_different_services() {
        let ok = [
            ("host", "10.0.0.7"),
            ("port", "18081"),
            ("wallet_host", "10.0.0.7"),
            ("wallet_port", "18082"),
        ];
        assert!(from_form(&form(&ok), None, Family::Cryptonote).is_ok());
        for (name, bad) in [
            ("wallet_host", ""),
            ("wallet_port", "0"),
            ("wallet_port", "18081"),
            ("host", "not a host"),
        ] {
            let mut f = form(&ok);
            f.insert(name.into(), bad.into());
            assert!(
                from_form(&f, None, Family::Cryptonote).is_err(),
                "{name}={bad:?}"
            );
        }
    }

    #[test]
    fn a_wallet_entry_is_not_serialised_for_the_bitcoin_family() {
        let node = NodeAccess {
            host: "h".into(),
            port: 1,
            ..Default::default()
        };
        assert!(!serde_json::to_string(&node).unwrap().contains("wallet"));
        // a nodes file written before the Monero family existed is still read
        let old: NodeAccess =
            serde_json::from_str(r#"{"host":"h","port":1,"user":"u","password":"p"}"#).unwrap();
        assert_eq!(old.wallet, None);
    }

    #[test]
    fn base64_matches_the_standard_vectors() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }
    #[test]
    fn address_kinds_are_read_from_the_output_script() {
        let key_hash = "00".repeat(20);
        assert_eq!(
            address_kind(
                "1BoatSLRHtKNngkdXEeobR76b53LETtpyT",
                &format!("76a914{key_hash}88ac")
            ),
            Some(AddressKind::Legacy)
        );
        assert_eq!(
            address_kind(
                "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
                &format!("0014{key_hash}")
            ),
            Some(AddressKind::Bech32("bcrt".into()))
        );
        // Script addresses and taproot are not decoded correctly by Miningcore: refused.
        assert_eq!(
            address_kind(
                "3J98t1WpEZ73CNmQviecrnyiWrnqRhWNLy",
                &format!("a914{key_hash}87")
            ),
            None
        );
        assert_eq!(
            address_kind("bc1pxxx", &format!("5120{}", "00".repeat(32))),
            None
        );
        assert_eq!(
            address_kind("bc1qxxx", &format!("0020{}", "00".repeat(32))),
            None
        );
    }

    // ------------------------------------------------------------ Kaspa family

    fn kaspa_base() -> (Value, Model) {
        let base = json!({"pools": [
            {"id": "kas-solo", "coin": "kaspa", "address": "kaspa:q1", "ports": {"3172": {}},
             "protobufWalletRpcServiceName": "kaspawalletd.kaspawalletd",
             "paymentProcessing": {"payoutScheme": "SOLO", "walletPassword": "old"},
             "daemons": [{"host": "127.0.0.1", "port": 16110},
                         {"host": "127.0.0.1", "port": 8082, "category": "wallet"}]},
            {"id": "kas-pplns", "coin": "kaspa", "address": "kaspa:q1", "ports": {"3182": {}},
             "protobufWalletRpcServiceName": "kaspawalletd.kaspawalletd",
             "paymentProcessing": {"payoutScheme": "PPLNS", "walletPassword": "old"},
             "daemons": [{"host": "127.0.0.1", "port": 16110},
                         {"host": "127.0.0.1", "port": 8082, "category": "wallet"}]}
        ]});
        let model = Model::from_base(&base).unwrap();
        (base, model)
    }

    #[test]
    fn a_kaspa_coin_has_a_node_a_wallet_service_and_a_wallet_password() {
        let (mut base, model) = kaspa_base();
        let node = read_node(&base, &model, "kaspa").unwrap();
        assert_eq!((node.host.as_str(), node.port), ("127.0.0.1", 16110));
        assert_eq!(
            node.wallet,
            Some(WalletAccess {
                host: "127.0.0.1".into(),
                port: 8082,
                password: Some("old".into())
            })
        );
        assert_eq!(
            kaspa_services(&base, &model, "kaspa"),
            (
                "protowire.RPC".to_string(),
                "kaspawalletd.kaspawalletd".to_string()
            )
        );

        let ok = [
            ("host", "10.0.0.9"),
            ("port", "16110"),
            ("wallet_host", "10.0.0.10"),
            ("wallet_port", "8082"),
        ];
        // Password left empty: the one in place is kept.
        let kept = from_form(&form(&ok), Some(&node), Family::Kaspa).unwrap();
        assert_eq!(
            kept.wallet.as_ref().unwrap().password.as_deref(),
            Some("old")
        );
        assert!(kept.user.is_empty() && kept.zmq.is_none() && !kept.ssl);
        // No password known and none typed: refused.
        assert!(from_form(&form(&ok), None, Family::Kaspa).is_err());
        let mut typed = form(&ok);
        typed.insert("wallet_password".into(), "new secret".into());
        typed.insert("ssl".into(), "on".into());
        let changed = from_form(&typed, Some(&node), Family::Kaspa).unwrap();
        assert_eq!(
            changed.wallet.as_ref().unwrap().password.as_deref(),
            Some("new secret")
        );
        // An encrypted connection is not offered for this family.
        assert!(!changed.ssl);
        let mut same_port = form(&ok);
        same_port.insert("wallet_host".into(), "10.0.0.9".into());
        same_port.insert("wallet_port".into(), "16110".into());
        assert!(from_form(&same_port, Some(&node), Family::Kaspa).is_err());
        let mut control = form(&ok);
        control.insert("wallet_password".into(), "a\nb".into());
        assert!(from_form(&control, Some(&node), Family::Kaspa).is_err());

        let mut nodes = Nodes::new();
        nodes.insert("kaspa".into(), changed.clone());
        apply_nodes(&mut base, &model, &nodes);
        for pool in base["pools"].as_array().unwrap() {
            assert_eq!(
                pool["daemons"],
                json!([{"host": "10.0.0.9", "port": 16110},
                       {"host": "10.0.0.10", "port": 8082, "category": "wallet"}])
            );
            assert_eq!(pool["paymentProcessing"]["walletPassword"], "new secret");
        }
        assert_eq!(read_node(&base, &model, "kaspa"), Some(changed.clone()));
        // The file keeps the password with the access; a Monero access has none to keep.
        let text = serde_json::to_string(&nodes).unwrap();
        assert!(text.contains(r#""password":"new secret""#), "{text}");
        assert_eq!(serde_json::from_str::<Nodes>(&text).unwrap(), nodes);
    }

    #[test]
    fn a_monero_access_is_written_without_a_wallet_password() {
        let (mut base, model) = monero_base();
        let node = read_node(&base, &model, "monero").unwrap();
        let mut nodes = Nodes::new();
        nodes.insert("monero".into(), node);
        let text = serde_json::to_string(&nodes).unwrap();
        assert_eq!(
            text,
            r#"{"monero":{"host":"127.0.0.1","port":18081,"user":"","password":"","ssl":false,"zmq":null,"wallet":{"host":"127.0.0.1","port":18082}}}"#
        );
        apply_nodes(&mut base, &model, &nodes);
        assert!(base["pools"][0]["paymentProcessing"]
            .get("walletPassword")
            .is_none());
    }

    #[test]
    fn kaspa_service_names_of_a_derived_coin_are_read_from_its_pool() {
        let base = json!({"pools": [
            {"id": "kls-solo", "coin": "karlsencoin", "address": "karlsen:q1", "ports": {"3272": {}},
             "protobufDaemonRpcServiceName": "karlsenwire.RPC",
             "protobufWalletRpcServiceName": "karlsenwalletd.karlsenwalletd",
             "paymentProcessing": {"payoutScheme": "SOLO"}, "daemons": [{}]}
        ]});
        let model = Model::from_base(&base).unwrap();
        assert_eq!(
            kaspa_services(&base, &model, "karlsencoin"),
            (
                "karlsenwire.RPC".to_string(),
                "karlsenwalletd.karlsenwalletd".to_string()
            )
        );
        assert_eq!(
            kaspa_services(&base, &model, "absent"),
            (
                "protowire.RPC".to_string(),
                "kaspawalletd.kaspawalletd".to_string()
            )
        );
    }

    #[test]
    fn a_zecnero_coin_keeps_the_token_of_its_wallet_service_on_the_wallet_entry() {
        let token = "0123456789abcdef0123456789abcdef";
        let mut base = json!({"pools": [{
            "id": "zmr-pplns", "coin": "zecnero", "address": "nu1pool",
            "daemons": [
                {"host": "192.168.0.40", "port": 8732},
                {"host": "192.168.0.40", "port": 8735, "category": "wallet", "password": token}
            ],
            "paymentProcessing": {"enabled": true, "minimumConfirmations": 30}
        }]});
        let model = Model::from_base(&base).unwrap();
        let node = read_node(&base, &model, "zecnero").unwrap();
        assert_eq!(node.user, "");
        let wallet = node.wallet.clone().unwrap();
        assert_eq!((wallet.host.as_str(), wallet.port), ("192.168.0.40", 8735));
        assert_eq!(wallet.password.as_deref(), Some(token));

        // an empty token field keeps the one in place
        let ok = [
            ("host", "192.168.0.41"),
            ("port", "8732"),
            ("wallet_host", "192.168.0.41"),
            ("wallet_port", "8735"),
        ];
        let kept = from_form(&form(&ok), Some(&node), Family::Zecnero).unwrap();
        assert_eq!(
            kept.wallet.as_ref().unwrap().password.as_deref(),
            Some(token)
        );
        // without one in place it is required, and it has a shape
        assert!(from_form(&form(&ok), None, Family::Zecnero).is_err());
        let mut typed = form(&ok);
        typed.insert("wallet_token".into(), "tooshort".into());
        assert!(from_form(&typed, Some(&node), Family::Zecnero).is_err());
        typed.insert(
            "wallet_token".into(),
            "fedcba9876543210fedcba9876543210".into(),
        );
        let changed = from_form(&typed, Some(&node), Family::Zecnero).unwrap();

        // the new access is laid over the pool: token on the wallet entry, nothing with
        // the payment settings, no login on the node
        let mut nodes = Nodes::new();
        nodes.insert("zecnero".into(), changed);
        apply_nodes(&mut base, &model, &nodes);
        let pool = &base["pools"][0];
        assert_eq!(
            pool["daemons"],
            json!([
                {"host": "192.168.0.41", "port": 8732},
                {"host": "192.168.0.41", "port": 8735, "category": "wallet",
                 "password": "fedcba9876543210fedcba9876543210"}
            ])
        );
        assert!(pool["paymentProcessing"].get("walletPassword").is_none());
    }
}
