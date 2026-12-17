//! Zecnero: questions asked to `zecnerod` and to `zecnero-wallet serve` before Miningcore
//! is touched.
//!
//! The node has no wallet and no fixed login: the pool reaches its JSON-RPC with cookie
//! authentication off. The wallet service takes one JSON-RPC request per connection, with
//! named parameters and a bearer token; its errors carry a `data.kind`.

use crate::nodes::{post_bearer, post_plain, NodeAccess, WalletAccess};
use serde_json::{json, Value};

/// Default confirmations before a block is credited: the operator's scale for blocks
/// under two minutes (Zecnero: 75 s).
pub const DEFAULT_CONFIRMATIONS: u32 = 30;

/// The node never disconnects more than 20 blocks; Miningcore holds the setting at 21.
pub const MIN_CONFIRMATIONS: u32 = 21;

/// Genesis block of the public Testnet. The node reports chain "test" on Regtest too.
const TESTNET_GENESIS: &str = "004aa9ae10c69d42dfba2ecd1485aab0881109c73d49796336a5c976461df0a8";

/// The token as `zecnero-wallet serve` writes it (64 hex characters) or as the operator
/// chose it: the service refuses one under 16 characters.
pub fn valid_token(token: &str) -> bool {
    (16..=256).contains(&token.len()) && token.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The shape of a unified address: what the form accepts before the node is asked.
pub fn address_shape(address: &str) -> bool {
    (40..=512).contains(&address.len())
        && address.starts_with("nu")
        && address
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// What the node says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeState {
    /// "main", "test" or "regtest".
    pub network: String,
    pub blocks: u64,
    pub peers: usize,
}

fn error_of(reply: &Value) -> Option<(i64, String)> {
    let error = reply.get("error").filter(|e| !e.is_null())?;
    Some((
        error.get("code").and_then(Value::as_i64).unwrap_or(0),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("erreur sans message")
            .chars()
            .filter(|c| !c.is_control())
            .take(300)
            .collect(),
    ))
}

/// One call to the node. Returns its `result`, or its error code and message.
async fn node_call(
    node: &NodeAccess,
    method: &str,
    params: Value,
) -> Result<Result<Value, (i64, String)>, String> {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let (status, reply) = post_plain(&node.host, node.port, &body)
        .await
        .map_err(|e| format!("nœud : {e}"))?;
    if status == 401 && reply.get("error").is_some_and(Value::is_string) {
        // `zecnero-wallet serve` answers this way; zecnerod answers with an error object.
        return Err("ce port est celui du service de portefeuille, pas le port RPC du nœud".into());
    }
    if status == 401 {
        return Err(
            "le nœud demande son cookie : la pool ne peut le joindre qu'avec enable_cookie_auth = false sous [rpc] dans zecnerod.toml, le port n'étant ouvert qu'à la passerelle"
                .into(),
        );
    }
    if let Some(error) = error_of(&reply) {
        return Ok(Err(error));
    }
    if status != 200 || reply.get("result").is_none() {
        return Err(format!(
            "nœud : réponse HTTP {status} sans résultat ; ce port n'est sans doute pas le port RPC de zecnerod"
        ));
    }
    Ok(Ok(reply["result"].clone()))
}

/// The node's network, height and peers. Refused when it has no peer (except on Regtest).
pub async fn node_state(node: &NodeAccess) -> Result<NodeState, String> {
    let info = node_call(node, "getblockchaininfo", json!([]))
        .await?
        .map_err(|(code, message)| {
            format!("le nœud refuse getblockchaininfo ({code} : {message})")
        })?;
    let chain = info
        .get("chain")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let blocks = info.get("blocks").and_then(Value::as_u64).unwrap_or(0);
    let network =
        match chain {
            "main" => "main",
            "regtest" => "regtest",
            "test" => {
                let genesis = node_call(node, "getblockhash", json!([0])).await?.map_err(
                    |(code, message)| format!("le nœud refuse getblockhash ({code} : {message})"),
                )?;
                if genesis.as_str() == Some(TESTNET_GENESIS) {
                    "test"
                } else {
                    "regtest"
                }
            }
            other => {
                return Err(format!(
                    "le nœud annonce la chaîne « {other} », qui n'est pas une chaîne de Zecnero"
                ))
            }
        };
    let peers = node_call(node, "getpeerinfo", json!([]))
        .await?
        .ok()
        .and_then(|p| p.as_array().map(Vec::len))
        .unwrap_or(0);
    if peers == 0 && network != "regtest" {
        return Err("le nœud n'a aucun pair : il n'est pas relié à son réseau".into());
    }
    Ok(NodeState {
        network: network.to_string(),
        blocks,
        peers,
    })
}

/// The node must give out work: synced, with a mining address, and the algorithm this
/// Miningcore serves.
pub async fn template_ready(node: &NodeAccess) -> Result<(), String> {
    match node_call(node, "getblocktemplate", json!([])).await? {
        Ok(template) => match template.get("algo").and_then(Value::as_str) {
            Some("rx/zecnero2") => Ok(()),
            other => Err(format!(
                "le nœud donne du travail pour l'algorithme « {} » ; la pool ne sert que rx/zecnero2",
                other.unwrap_or("non précisé")
            )),
        },
        Err((_, message))
            if message.contains("miner_address") || message.contains("miner parameters") =>
        {
            Err(
                "le nœud n'a pas d'adresse de minage : mettre miner_address sous [mining] dans zecnerod.toml (l'adresse donnée par « zecnero-wallet receive » du portefeuille de la pool), puis redémarrer zecnerod"
                    .into(),
            )
        }
        Err((code, message)) => Err(format!(
            "le nœud ne donne pas de travail ({code} : {message}) ; il est peut-être encore en synchronisation"
        )),
    }
}

/// Whether the node knows `address` as a unified address of its network.
pub async fn unified_address(node: &NodeAccess, address: &str) -> Result<bool, String> {
    let reply = node_call(node, "z_validateaddress", json!([address]))
        .await?
        .map_err(|(code, message)| {
            format!("le nœud refuse z_validateaddress ({code} : {message})")
        })?;
    Ok(reply.get("isvalid").and_then(Value::as_bool) == Some(true)
        && reply.get("address_type").and_then(Value::as_str) == Some("unified"))
}

/// One call to the wallet service. Returns its `result`, or its error kind and message.
async fn wallet_call(
    wallet: &WalletAccess,
    method: &str,
    params: Value,
) -> Result<Result<Value, (String, String)>, String> {
    let token = wallet.password.as_deref().unwrap_or_default();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let (status, reply) = post_bearer(&wallet.host, wallet.port, token, &body)
        .await
        .map_err(|e| format!("service de portefeuille : {e}"))?;
    if status == 401 {
        return Err(
            "le service de portefeuille refuse le jeton ; le bon est dans le fichier .rpc-token à côté du portefeuille"
                .into(),
        );
    }
    if let Some(error) = reply.get("error").filter(|e| e.is_object()) {
        let kind = error
            .get("data")
            .and_then(|d| d.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("erreur")
            .to_string();
        let message = error_of(&reply).map(|(_, m)| m).unwrap_or_default();
        return Ok(Err((kind, message)));
    }
    if status != 200 || reply.get("result").is_none() {
        return Err(format!(
            "service de portefeuille : réponse HTTP {status} sans résultat ; ce port n'est sans doute pas celui de « zecnero-wallet serve »"
        ));
    }
    Ok(Ok(reply["result"].clone()))
}

/// What the wallet service says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct WalletState {
    /// "main", "test" or "regtest", from the service's "Mainnet", "Testnet", "Regtest".
    pub network: String,
    pub version: String,
    pub caught_up: bool,
    pub watch_only: bool,
}

pub async fn wallet_state(wallet: &WalletAccess) -> Result<WalletState, String> {
    let info = wallet_call(wallet, "getinfo", json!({}))
        .await?
        .map_err(|(kind, message)| {
            format!("le service de portefeuille refuse getinfo ({kind} : {message})")
        })?;
    if info.get("subversion").is_some() {
        return Err("ce port est le port RPC du nœud, pas celui du service de portefeuille".into());
    }
    let network = match info.get("network").and_then(Value::as_str) {
        Some("Mainnet") => "main",
        Some("Testnet") => "test",
        Some("Regtest") => "regtest",
        other => {
            return Err(format!(
                "le service de portefeuille annonce le réseau « {} », inconnu ici",
                other.unwrap_or("non précisé")
            ))
        }
    };
    Ok(WalletState {
        network: network.to_string(),
        version: info
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
            .take(20)
            .collect(),
        caught_up: info.get("caught_up").and_then(Value::as_bool) == Some(true),
        watch_only: info.get("watch_only").and_then(Value::as_bool) == Some(true),
    })
}

/// What the pool wallet can spend now, in zatoshi (`balance`, `spendable_now`). A read.
pub async fn wallet_spendable(wallet: &WalletAccess) -> Result<f64, String> {
    let balance = wallet_call(wallet, "balance", json!({}))
        .await?
        .map_err(|(kind, message)| {
            format!("le service de portefeuille refuse balance ({kind} : {message})")
        })?;
    balance
        .get("spendable_now")
        .and_then(Value::as_f64)
        .ok_or_else(|| "le service de portefeuille ne donne pas de solde dépensable".to_string())
}

/// What the wallet makes of an address.
#[derive(Debug, Clone, PartialEq)]
pub struct WalletAddress {
    /// Whether a payment can go to it now.
    pub payable: bool,
    /// Whether it is one of the wallet's own.
    pub own: bool,
    pub reason: String,
}

pub async fn wallet_address(wallet: &WalletAccess, address: &str) -> Result<WalletAddress, String> {
    let check = wallet_call(wallet, "validate_address", json!({"address": address}))
        .await?
        .map_err(|(kind, message)| {
            format!("le service de portefeuille refuse validate_address ({kind} : {message})")
        })?;
    Ok(WalletAddress {
        payable: check.get("can_withdraw_to").and_then(Value::as_bool) == Some(true),
        own: check.get("own_index").is_some_and(Value::is_u64),
        reason: check
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect(),
    })
}

/// Node and wallet service about to be used by the pools of the coin: both must answer,
/// be on the same network, and the wallet must be a spending wallet that owns the pool
/// address. Returns what was found.
pub async fn access_check(node: &NodeAccess, pool_address: &str) -> Result<Vec<String>, String> {
    let wallet = node
        .wallet
        .as_ref()
        .ok_or("service de portefeuille non renseigné")?;
    let state = node_state(node).await?;
    template_ready(node).await?;
    let mut steps = vec![format!(
        "Nœud joint : réseau « {} », hauteur {}, {} pair(s) ; il donne du travail en rx/zecnero2.",
        state.network, state.blocks, state.peers
    )];
    let held = wallet_state(wallet).await?;
    if held.network != state.network {
        return Err(format!(
            "le service de portefeuille est sur le réseau « {} », le nœud sur « {} »",
            held.network, state.network
        ));
    }
    if held.watch_only {
        return Err(
            "le portefeuille ouvert par le service ne peut que consulter : la pool a besoin du portefeuille qui détient les 24 mots, pour payer"
                .into(),
        );
    }
    let own = wallet_address(wallet, pool_address).await?;
    if !own.own {
        return Err(
            "l'adresse de la pool n'est pas une adresse du portefeuille ouvert par le service de portefeuille (elle se lit avec « zecnero-wallet unified-address »)"
                .into(),
        );
    }
    steps.push(format!(
        "Service de portefeuille joint{} : jeton accepté, l'adresse de la pool est l'une des siennes{}.",
        if held.version.is_empty() {
            String::new()
        } else {
            format!(" (version {})", held.version)
        },
        if held.caught_up {
            ""
        } else {
            " ; il n'a pas fini de lire la chaîne, les paiements attendront"
        }
    ));
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_shape() {
        assert!(valid_token(&"a1".repeat(32)));
        assert!(valid_token("0123456789abcdef"));
        assert!(!valid_token("short"));
        assert!(!valid_token("0123456789abcde\n"));
        assert!(!valid_token("0123456789abcdef 0"));
        assert!(!valid_token(&"a".repeat(257)));
    }

    #[test]
    fn unified_address_shape() {
        let regtest = "nuregtest1p89elwvxq68vxlwhw3qmm8q82f707x9d2un7qgzwgn26yxdng3e7khkrcf9zae69sh8lxkyxqcdqqz6sknjk2rngn0dm0hrd93wgceyxln09drlmzwnghhwlaqenv6clpy5qtgxv5gz70phavmdu6ugs7a8ltqdj8ene535rtsr67y3j";
        assert!(address_shape(regtest));
        assert!(address_shape(&format!("nu1{}", "q".repeat(100))));
        // a transparent mining address is not where the pool can be paid
        assert!(!address_shape("N1HRHZYKYbvooK4d7TkjV3ehuk6naCUu1eu"));
        assert!(!address_shape("nmHRHZYKYbvooK4d7TkjV3ehuk6naCUu1eu"));
        assert!(!address_shape(&format!("nu1{}", "Q".repeat(100))));
        assert!(!address_shape("nu1"));
        assert!(!address_shape(&format!("nu1{}", "q".repeat(600))));
    }

    #[test]
    fn node_error_is_read_without_control_characters() {
        let reply = json!({"error": {"code": -10, "message": "not\nsynced\u{7}"}});
        assert_eq!(error_of(&reply), Some((-10, "notsynced".to_string())));
        assert_eq!(error_of(&json!({"error": null, "result": 1})), None);
    }
}
