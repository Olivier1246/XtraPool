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
    })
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
        d.insert("user".into(), json!(node.user));
        d.insert("password".into(), json!(node.password));
        if node.ssl {
            d.insert("ssl".into(), json!(true));
        } else {
            d.remove("ssl");
        }
        match &node.zmq {
            Some(socket) => d.insert("zmqBlockNotifySocket".into(), json!(socket)),
            None => d.remove("zmqBlockNotifySocket"),
        };
    }
}

fn valid_host(host: &str) -> bool {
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
pub fn from_form(
    form: &HashMap<String, String>,
    current: Option<&NodeAccess>,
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

/// Asks the node a harmless question before Miningcore is restarted, so that a wrong
/// address or password is refused without disconnecting the miners. Unencrypted
/// connections only: this service has no TLS client.
pub async fn probe(node: &NodeAccess) -> Result<String, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let body =
        r#"{"jsonrpc":"1.0","id":"xtrapool-admin","method":"getblockchaininfo","params":[]}"#;
    let request = format!(
        "POST / HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Basic {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        node.host,
        node.port,
        base64(format!("{}:{}", node.user, node.password).as_bytes()),
        body.len(),
        body
    );
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect((node.host.as_str(), node.port))
            .await
            .map_err(|e| format!("nœud injoignable à {}:{} ({e})", node.host, node.port))?;
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("envoi au nœud : {e}"))?;
        let mut raw = Vec::new();
        stream
            .take(256 * 1024)
            .read_to_end(&mut raw)
            .await
            .map_err(|e| format!("lecture de la réponse du nœud : {e}"))?;
        Ok::<_, String>(raw)
    };
    let raw = tokio::time::timeout(Duration::from_secs(8), exchange)
        .await
        .map_err(|_| format!("le nœud à {}:{} ne répond pas (8 s)", node.host, node.port))??;
    let (status, body) = parse_http_response(&raw).map_err(|e| {
        format!("réponse inattendue ({e}) ; ce port n'est sans doute pas le port RPC du nœud")
    })?;
    let reply: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    match status {
        200 => {
            let result = reply.get("result");
            let chain = result.and_then(|r| r.get("chain")).and_then(Value::as_str);
            let blocks = result.and_then(|r| r.get("blocks")).and_then(Value::as_u64);
            Ok(match (chain, blocks) {
                (Some(chain), Some(blocks)) => {
                    format!("Nœud joint : chaîne « {chain} », hauteur {blocks}.")
                }
                _ => "Nœud joint.".to_string(),
            })
        }
        401 => Err("le nœud refuse l'identifiant ou le mot de passe RPC".into()),
        403 => Err("le nœud refuse l'adresse de ce serveur (réglage rpcallowip du nœud)".into()),
        _ if reply.get("error").is_some_and(|e| !e.is_null()) => Ok(
            "Nœud joint (il ne connaît pas la question de test, ce qui est sans gravité).".into(),
        ),
        other => Err(format!("réponse HTTP {other} du nœud")),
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
        assert!(from_form(&form(&ok), None).is_ok());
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
                from_form(&f, None).is_err(),
                "{key}={bad:?} should be refused"
            );
        }
        let mut f = form(&ok);
        f.insert("password".into(), String::new());
        assert!(
            from_form(&f, None).is_err(),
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
                from_form(&f, None).is_err(),
                "zmq={bad:?} should be refused"
            );
        }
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
}
