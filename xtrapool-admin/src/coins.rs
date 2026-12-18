//! Coins added from the administration page.
//!
//! The reference Miningcore configuration stays read-only. The pools created here are kept
//! in a separate file and appended to the reference configuration each time the Miningcore
//! configuration is generated. Only the families whose pool layout was exercised on the lab
//! are offered: "bitcoin", "progpow" (Ravencoin: declared and checked like the Bitcoin
//! family), "cryptonote" (Monero) and "kaspa".

use crate::nodes::{valid_host, AddressKind, Family, NodeAccess};
use crate::ops::{write_atomic, Settings};
use crate::rules::Model;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// A coin Miningcore knows, as listed in its `coins.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct CoinDef {
    pub name: String,
    pub symbol: String,
    pub family: Family,
    /// The family as Miningcore names it in the definition ("bitcoin", "progpow", ...).
    pub listed_as: String,
    /// Defined from the administration page, not part of Miningcore's own list.
    pub defined_here: bool,
    /// Kaspa family: the prefix of its addresses on each network.
    pub prefixes: Option<crate::kaspa::Prefixes>,
    /// Equihash family, coins with Zcash's address format: Miningcore refuses to start
    /// their pools without a shielded address of the pool (`z-address`).
    pub shielded: bool,
}

/// Family of a declared coin; a coin Miningcore's list does not hold any more is treated
/// as the Bitcoin family, the only one that existed before families were told apart.
pub fn family_of(defs: &BTreeMap<String, CoinDef>, coin: &str) -> Family {
    defs.get(coin).map(|d| d.family).unwrap_or(Family::Bitcoin)
}

/// Largest difficulty a Monero-family port accepts (Miningcore, `CryptonoteDifficulty`).
const CRYPTONOTE_MAX_DIFFICULTY: f64 = 42_524_428.0;

pub fn pools_path(settings: &Settings) -> String {
    if let Some(path) = &settings.pools_file {
        return path.clone();
    }
    let dir = Path::new(&settings.state_file)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".into());
    format!("{dir}/pools.json")
}

/// What the administration page added: the pools, and the display name of their coins.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Added {
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub pools: Vec<Value>,
}

/// Coins added from the page (empty when none was added yet).
pub fn load_added(settings: &Settings) -> Result<Added, String> {
    let path = pools_path(settings);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{path} invalide : {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Added::default()),
        Err(e) => Err(format!("lecture de {path} : {e}")),
    }
}

pub fn save_added(settings: &Settings, added: &Added) -> Result<(), String> {
    let text = serde_json::to_string_pretty(added).map_err(|e| e.to_string())?;
    write_atomic(&pools_path(settings), &(text + "\n"))
}

/// Appends the added pools to the reference configuration.
pub fn merge_added(base: &mut Value, added: &[Value]) -> Result<(), String> {
    let pools = base
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .ok_or("la configuration de base n'a pas de tableau « pools »")?;
    for pool in added {
        let id = pool.get("id").and_then(Value::as_str).unwrap_or_default();
        if pools
            .iter()
            .any(|p| p.get("id").and_then(Value::as_str) == Some(id))
        {
            return Err(format!(
                "la pool « {id} » existe à la fois dans la configuration de référence et dans les monnaies ajoutées"
            ));
        }
        pools.push(pool.clone());
    }
    Ok(())
}

/// Coins of the supported families found in Miningcore's `coins.json`, by identifier.
pub fn parse_coin_defs(text: &str) -> Result<BTreeMap<String, CoinDef>, String> {
    let all: BTreeMap<String, Value> =
        serde_json::from_str(text).map_err(|e| format!("coins.json invalide : {e}"))?;
    Ok(coin_defs(all, false))
}

/// Coins of the supported families among the given definitions.
fn coin_defs(
    all: impl IntoIterator<Item = (String, Value)>,
    defined_here: bool,
) -> BTreeMap<String, CoinDef> {
    let field = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    all.into_iter()
        .filter_map(|(id, v)| {
            let listed_as = v.get("family").and_then(Value::as_str)?;
            let family = match listed_as {
                // A progpow pool talks to its node like a Bitcoin-family pool does
                // (Miningcore: ProgpowJobManager is a BitcoinJobManagerBase).
                // An equihash pool too (EquihashJobManager is a BitcoinJobManagerBase).
                "bitcoin" | "progpow" | "equihash" => Family::Bitcoin,
                "cryptonote" => Family::Cryptonote,
                "kaspa" => Family::Kaspa,
                "zecnero" => Family::Zecnero,
                _ => return None,
            };
            // Without its four address prefixes a Kaspa-family coin cannot be checked.
            let prefixes = match family {
                Family::Kaspa => Some(crate::kaspa::Prefixes {
                    mainnet: field(&v, "addressBech32Prefix")?,
                    devnet: field(&v, "addressBech32PrefixDevnet")?,
                    simnet: field(&v, "addressBech32PrefixSimnet")?,
                    testnet: field(&v, "addressBech32PrefixTestnet")?,
                }),
                _ => None,
            };
            Some((
                id,
                CoinDef {
                    name: field(&v, "name")?,
                    symbol: field(&v, "symbol")?,
                    family,
                    listed_as: listed_as.to_string(),
                    defined_here,
                    prefixes,
                    shielded: listed_as == "equihash"
                        && v.get("usesZCashAddressFormat").and_then(Value::as_bool) == Some(true),
                },
            ))
        })
        .collect()
}

/// Coins that can be added: those of Miningcore's list, then those defined from the
/// administration page. Miningcore reads them in the same order, the later file winning.
pub fn load_coin_defs(settings: &Settings) -> Result<BTreeMap<String, CoinDef>, String> {
    let text = std::fs::read_to_string(&settings.coins_file)
        .map_err(|e| format!("lecture de {} : {e}", settings.coins_file))?;
    let mut defs = parse_coin_defs(&text)?;
    defs.extend(coin_defs(crate::define::load_custom(settings)?, true));
    Ok(defs)
}

/// One mining mode of the new coin.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub port: u16,
    pub difficulty: f64,
    pub min_difficulty: f64,
    pub minimum_payment: f64,
}

/// Everything the form asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct NewCoin {
    pub coin: String,
    pub family: Family,
    pub address: String,
    /// Read from the node before the pools are built; a legacy address until then.
    pub address_kind: AddressKind,
    pub fee_percent: f64,
    pub fee_address: Option<String>,
    pub listen: String,
    pub node: NodeAccess,
    pub solo: Option<Mode>,
    pub direct_solo: bool,
    pub pplns: Option<Mode>,
    pub pplns_factor: f64,
    /// Kaspa family: the gRPC service names of the node and of the wallet service.
    pub services: Option<(String, String)>,
    /// Equihash family, Zcash address format: the shielded address of the pool.
    pub shielded_address: Option<String>,
}

fn number(form: &HashMap<String, String>, name: &str, label: &str) -> Result<f64, String> {
    let raw = form.get(name).map(|v| v.trim()).unwrap_or_default();
    raw.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or(format!("{label} : nombre attendu."))
}

fn valid_address(family: Family, address: &str) -> bool {
    if family == Family::Kaspa {
        // The prefix and the checksum are checked once the node has named its network.
        return crate::kaspa::address_shape(address);
    }
    if family == Family::Zecnero {
        // A unified address; the node and the wallet say whether it is one of this network.
        return crate::zecnero::address_shape(address);
    }
    (20..=110).contains(&address.len()) && address.chars().all(|c| c.is_ascii_alphanumeric())
}

/// What Miningcore requires of a starting difficulty and of the floor of its automatic
/// adjustment (`VarDiffConfigValidator`, and `CryptonoteDifficulty` for the Monero family).
fn check_difficulties(
    label: &str,
    family: Family,
    difficulty: f64,
    min_difficulty: f64,
) -> Result<(), String> {
    if difficulty <= 0.0 || min_difficulty <= 0.0 || min_difficulty > difficulty {
        return Err(format!(
            "{label} : les difficultés doivent être positives, la minimale au plus égale à celle de départ."
        ));
    }
    // Zecnero pools use the Monero family's stratum dialect and its difficulty rules.
    if matches!(family, Family::Cryptonote | Family::Zecnero)
        && [difficulty, min_difficulty]
            .iter()
            .any(|d| d.fract() != 0.0 || *d < 1.0 || *d > CRYPTONOTE_MAX_DIFFICULTY)
    {
        return Err(format!(
            "{label} : pour cette famille, les difficultés sont des nombres entiers de 1 à 42 524 428."
        ));
    }
    Ok(())
}

fn mode(
    form: &HashMap<String, String>,
    prefix: &str,
    label: &str,
    family: Family,
) -> Result<Option<Mode>, String> {
    if !form.contains_key(prefix) {
        return Ok(None);
    }
    let port = form
        .get(&format!("{prefix}_port"))
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|p| *p >= 1024)
        .ok_or(format!("{label} : port de minage invalide (1024 à 65535)."))?;
    let difficulty = number(
        form,
        &format!("{prefix}_diff"),
        &format!("{label}, difficulté de départ"),
    )?;
    let min_difficulty = number(
        form,
        &format!("{prefix}_mindiff"),
        &format!("{label}, difficulté minimale"),
    )?;
    let minimum_payment = number(
        form,
        &format!("{prefix}_minpay"),
        &format!("{label}, paiement minimum"),
    )?;
    check_difficulties(label, family, difficulty, min_difficulty)?;
    if minimum_payment <= 0.0 {
        return Err(format!("{label} : le paiement minimum doit être positif."));
    }
    Ok(Some(Mode {
        port,
        difficulty,
        min_difficulty,
        minimum_payment,
    }))
}

/// Reads and checks the form. `model` is the current configuration: the new coin, its pool
/// identifiers and its ports must not collide with what exists.
pub fn from_form(
    form: &HashMap<String, String>,
    defs: &BTreeMap<String, CoinDef>,
    model: &Model,
    node: NodeAccess,
) -> Result<NewCoin, String> {
    let field = |name: &str| form.get(name).map(|v| v.trim()).unwrap_or_default();
    let coin = field("coin").to_string();
    let family = defs
        .get(&coin)
        .ok_or("Monnaie inconnue de Miningcore, ou d'une famille non prise en charge ici.")?
        .family;
    if (family != Family::Bitcoin) != node.wallet.is_some() {
        return Err("Accès au nœud incomplet pour cette famille de monnaie.".into());
    }
    if model.coins.contains(&coin) {
        return Err("Cette monnaie est déjà déclarée.".into());
    }
    let address = field("address").to_string();
    if !valid_address(family, &address) {
        return Err("Adresse de la pool invalide.".into());
    }
    let shielded_address = if defs.get(&coin).is_some_and(|d| d.shielded) {
        let typed = field("shielded_address");
        if !(20..=110).contains(&typed.len()) || !typed.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Adresse protégée de la pool invalide.".into());
        }
        Some(typed.to_string())
    } else {
        None
    };
    let fee_percent = number(form, "fee_percent", "Frais de la pool")?;
    if !(0.0..100.0).contains(&fee_percent) {
        return Err("Frais de la pool : de 0 à moins de 100 %.".into());
    }
    let fee_address = match field("fee_address") {
        "" if fee_percent > 0.0 => {
            return Err("Adresse des frais requise quand les frais ne sont pas nuls.".into())
        }
        "" => None,
        a if valid_address(family, a) => Some(a.to_string()),
        _ => return Err("Adresse des frais invalide.".into()),
    };
    let listen = field("listen").to_string();
    if listen != "*" && !valid_host(&listen) {
        return Err("Adresse d'écoute invalide : « * » ou une adresse de ce serveur.".into());
    }
    let solo = mode(form, "solo", "Solo", family)?;
    let pplns = mode(form, "pplns", "PPLNS", family)?;
    if solo.is_none() && pplns.is_none() {
        return Err("Cocher au moins un mode de minage.".into());
    }
    let direct_solo = form.contains_key("direct_solo");
    if direct_solo && (coin != "bitcoin" || solo.is_none()) {
        return Err("Le solo direct n'existe que pour Bitcoin, en mode solo.".into());
    }
    let pplns_factor = if pplns.is_some() {
        let factor = number(form, "pplns_factor", "Fenêtre PPLNS")?;
        if factor <= 0.0 {
            return Err("Fenêtre PPLNS : nombre positif attendu.".into());
        }
        factor
    } else {
        0.0
    };
    let ports: Vec<u16> = solo.iter().chain(pplns.iter()).map(|m| m.port).collect();
    if ports.len() == 2 && ports[0] == ports[1] {
        return Err("Les deux modes doivent avoir des ports différents.".into());
    }
    for pool in &model.pools {
        if let Some((_, used)) = pool.ports.iter().find(|(_, p)| ports.contains(p)) {
            return Err(format!(
                "Le port {used} est déjà utilisé par la pool « {} ».",
                pool.id
            ));
        }
    }
    let services = if family == Family::Kaspa {
        let or_default = |name: &str, default: &str| match field(name) {
            "" => default.to_string(),
            typed => typed.to_string(),
        };
        let node_service = or_default("node_service", crate::kaspa::NODE_SERVICE);
        let wallet_service = or_default("wallet_service", crate::kaspa::WALLET_SERVICE);
        if !crate::kaspa::valid_service(&node_service)
            || !crate::kaspa::valid_service(&wallet_service)
        {
            return Err(
                "Nom de service gRPC invalide : la forme attendue est « paquet.Service », en lettres, chiffres, points et tirets bas."
                    .into(),
            );
        }
        Some((node_service, wallet_service))
    } else {
        None
    };
    let prefix = pool_prefix(defs, &coin);
    for id in [format!("{prefix}-solo"), format!("{prefix}-pplns")] {
        if model.pools.iter().any(|p| p.id == id) {
            return Err(format!("Une pool « {id} » existe déjà."));
        }
    }
    Ok(NewCoin {
        coin,
        family,
        address,
        address_kind: AddressKind::Legacy,
        fee_percent,
        fee_address,
        listen,
        node,
        solo,
        direct_solo,
        pplns,
        pplns_factor,
        services,
        shielded_address,
    })
}

fn recipients(new: &NewCoin) -> Value {
    match &new.fee_address {
        Some(address) if new.fee_percent > 0.0 => {
            json!([{"address": address, "percentage": new.fee_percent}])
        }
        _ => json!([]),
    }
}

/// A pool of the Monero family. Timings, banning and variable-difficulty values are those
/// of the fork's `examples/monero_pool.json`; what the administrator chose comes from the form.
fn cryptonote_pool(new: &NewCoin, prefix: &str, id: &str, scheme: &str, mode: &Mode) -> Value {
    let mut node = json!({"host": new.node.host, "port": new.node.port});
    if new.node.ssl {
        node["ssl"] = json!(true);
    }
    let mut daemons = vec![node];
    if let Some(wallet) = &new.node.wallet {
        daemons.push(json!({"host": wallet.host, "port": wallet.port, "category": "wallet"}));
    }
    let mut pool = json!({
        "id": id,
        "enabled": true,
        "coin": new.coin,
        // Same value for the pools of one coin, so that they share their RandomX machines.
        "randomXRealm": prefix,
        "address": new.address,
        "rewardRecipients": recipients(new),
        "enableInternalStratum": true,
        "blockRefreshInterval": 500,
        "jobRebroadcastTimeout": 0,
        "clientConnectionTimeout": 600,
        "vardiffIdleSweepInterval": 30,
        "banning": {"enabled": true, "time": 600, "invalidPercent": 50, "checkThreshold": 50},
        "ports": {
            mode.port.to_string(): {
                "listenAddress": new.listen,
                "difficulty": mode.difficulty,
                "name": id.to_uppercase(),
                "varDiff": {
                    "minDiff": mode.min_difficulty, "maxDiff": null,
                    "targetTime": 15, "retargetTime": 90, "variancePercent": 30
                }
            }
        },
        "daemons": daemons,
        "paymentProcessing": {
            "enabled": true,
            "minimumPayment": mode.minimum_payment,
            // Without it Miningcore pays any amount, however small, to an address that
            // carries a payment identifier.
            "minimumPaymentToPaymentId": mode.minimum_payment,
            "payoutScheme": scheme
        }
    });
    if scheme == "PPLNS" {
        pool["paymentProcessing"]["payoutSchemeConfig"] = json!({"factor": new.pplns_factor});
    }
    pool
}

/// A pool of the Kaspa family. Timings, banning and variable-difficulty values are those
/// of the fork's `examples/kaspa_pool.json`; what the administrator chose comes from the form.
fn kaspa_pool(new: &NewCoin, id: &str, scheme: &str, mode: &Mode) -> Value {
    let mut daemons = vec![json!({"host": new.node.host, "port": new.node.port})];
    let wallet = new.node.wallet.as_ref();
    if let Some(wallet) = wallet {
        daemons.push(json!({"host": wallet.host, "port": wallet.port, "category": "wallet"}));
    }
    let mut pool = json!({
        "id": id,
        "enabled": true,
        "coin": new.coin,
        "address": new.address,
        "rewardRecipients": recipients(new),
        "enableAsicBoost": true,
        "enableInternalStratum": true,
        "blockRefreshInterval": 0,
        "jobRebroadcastTimeout": 0,
        "clientConnectionTimeout": 600,
        "vardiffIdleSweepInterval": 30,
        "banning": {"enabled": true, "time": 600, "invalidPercent": 50, "checkThreshold": 50},
        "ports": {
            mode.port.to_string(): {
                "name": id.to_uppercase(),
                "listenAddress": new.listen,
                "difficulty": mode.difficulty,
                "varDiff": {
                    "minDiff": mode.min_difficulty, "maxDiff": null, "maxDelta": null,
                    "targetTime": 15, "retargetTime": 90, "variancePercent": 30
                }
            }
        },
        "daemons": daemons,
        "paymentProcessing": {
            "enabled": true,
            "walletPassword": wallet.and_then(|w| w.password.clone()).unwrap_or_default(),
            "minimumPayment": mode.minimum_payment,
            "payoutScheme": scheme
        }
    });
    if let Some((node_service, wallet_service)) = &new.services {
        // Always written for the wallet service, as the fork's example does; for the node
        // only when it differs from Miningcore's default.
        pool["protobufWalletRpcServiceName"] = json!(wallet_service);
        if node_service != crate::kaspa::NODE_SERVICE {
            pool["protobufDaemonRpcServiceName"] = json!(node_service);
        }
    }
    if new.coin == "kaspa" {
        // Values of the fork's example, which is Kaspa's: from that version on, the wallet
        // service of Kaspa accepts a ceiling on the fee of a payment (in sompi).
        pool["paymentProcessing"]["versionEnablingMaxFee"] = json!("v0.12.18-rc5");
        pool["paymentProcessing"]["maxFee"] = json!(200000);
    }
    if scheme == "PPLNS" {
        pool["paymentProcessing"]["payoutSchemeConfig"] = json!({"factor": new.pplns_factor});
    }
    pool
}

/// A Zecnero pool (Miningcore `docs/zecnero.md`): the node without login, the wallet service
/// with its token on its own entry. Timings, banning and variable-difficulty values are
/// those of the Monero family, whose stratum dialect these pools speak.
fn zecnero_pool(new: &NewCoin, prefix: &str, id: &str, scheme: &str, mode: &Mode) -> Value {
    let mut daemons = vec![json!({"host": new.node.host, "port": new.node.port})];
    if let Some(wallet) = &new.node.wallet {
        daemons.push(json!({
            "host": wallet.host, "port": wallet.port, "category": "wallet",
            "password": wallet.password.clone().unwrap_or_default(),
        }));
    }
    let mut pool = json!({
        "id": id,
        "enabled": true,
        "coin": new.coin,
        // Same value for the pools of one coin, so that they share their RandomX machines
        // (256 MiB per key).
        "randomXRealm": prefix,
        "address": new.address,
        "rewardRecipients": recipients(new),
        "enableInternalStratum": true,
        "blockRefreshInterval": 1000,
        "jobRebroadcastTimeout": 0,
        "clientConnectionTimeout": 600,
        "vardiffIdleSweepInterval": 30,
        "banning": {"enabled": true, "time": 600, "invalidPercent": 50, "checkThreshold": 50},
        "ports": {
            mode.port.to_string(): {
                "listenAddress": new.listen,
                "difficulty": mode.difficulty,
                "name": id.to_uppercase(),
                "varDiff": {
                    "minDiff": mode.min_difficulty, "maxDiff": null,
                    "targetTime": 15, "retargetTime": 90, "variancePercent": 30
                }
            }
        },
        "daemons": daemons,
        "paymentProcessing": {
            "enabled": true,
            "minimumPayment": mode.minimum_payment,
            "minimumConfirmations": crate::zecnero::DEFAULT_CONFIRMATIONS,
            "payoutScheme": scheme
        }
    });
    if scheme == "PPLNS" {
        pool["paymentProcessing"]["payoutSchemeConfig"] = json!({"factor": new.pplns_factor});
    }
    pool
}

fn pool(new: &NewCoin, prefix: &str, id: &str, scheme: &str, mode: &Mode) -> Value {
    match new.family {
        Family::Cryptonote => return cryptonote_pool(new, prefix, id, scheme, mode),
        Family::Kaspa => return kaspa_pool(new, id, scheme, mode),
        Family::Zecnero => return zecnero_pool(new, prefix, id, scheme, mode),
        Family::Bitcoin => {}
    }
    let mut daemon = json!({
        "host": new.node.host, "port": new.node.port,
        "user": new.node.user, "password": new.node.password,
    });
    if new.node.ssl {
        daemon["ssl"] = json!(true);
    }
    if let Some(socket) = &new.node.zmq {
        daemon["zmqBlockNotifySocket"] = json!(socket);
    }
    let recipients = recipients(new);
    // Timings, banning and variable-difficulty values are those of the fork's own
    // config.example.json; what the administrator chose comes from the form.
    let mut pool = json!({
        "id": id,
        "enabled": true,
        "coin": new.coin,
        "address": new.address,
        "rewardRecipients": recipients,
        "enableInternalStratum": true,
        "blockRefreshInterval": 1000,
        "jobRebroadcastTimeout": 10,
        "clientConnectionTimeout": 600,
        "banning": {"enabled": true, "checkThreshold": 50, "invalidPercent": 50, "time": 600},
        "ports": {
            mode.port.to_string(): {
                "name": id.to_uppercase(),
                "listenAddress": new.listen,
                "difficulty": mode.difficulty,
                "varDiff": {
                    "minDiff": mode.min_difficulty, "maxDiff": null, "maxDelta": null,
                    "targetTime": 15, "retargetTime": 90, "variancePercent": 30
                }
            }
        },
        "daemons": [daemon],
        "paymentProcessing": {
            "enabled": true,
            "minimumPayment": mode.minimum_payment,
            "payoutScheme": scheme
        }
    });
    if scheme == "PPLNS" {
        pool["paymentProcessing"]["payoutSchemeConfig"] = json!({"factor": new.pplns_factor});
    }
    if scheme == "SOLO" && new.coin == "bitcoin" {
        // Written in both cases: without it, Miningcore pays a Bitcoin solo block
        // directly to the miner.
        pool["soloCoinbasePayout"] = json!(new.direct_solo);
    }
    if let AddressKind::Bech32(prefix) = &new.address_kind {
        pool["addressType"] = json!("BechSegwit");
        pool["bechPrefix"] = json!(prefix);
    }
    if let Some(shielded) = &new.shielded_address {
        // Layout of the fork's examples/zcash_pool.json.
        pool["z-address"] = json!(shielded);
        pool["blockRefreshInterval"] = json!(500);
    }
    pool
}

/// Start of the pool identifiers of a coin: its symbol in lower case (`btc`), or its
/// identifier when several coins share the symbol (the variants of a multi-algorithm coin).
pub fn pool_prefix(defs: &BTreeMap<String, CoinDef>, coin: &str) -> String {
    let Some(def) = defs.get(coin) else {
        return coin.to_string();
    };
    let shared = defs
        .values()
        .filter(|d| d.symbol.eq_ignore_ascii_case(&def.symbol))
        .count()
        > 1;
    if shared || def.symbol.is_empty() || !def.symbol.chars().all(|c| c.is_ascii_alphanumeric()) {
        coin.to_string()
    } else {
        def.symbol.to_lowercase()
    }
}

/// The Miningcore pool entries of the new coin.
pub fn build_pools(new: &NewCoin, prefix: &str) -> Vec<Value> {
    let mut pools = Vec::new();
    if let Some(mode) = &new.solo {
        pools.push(pool(new, prefix, &format!("{prefix}-solo"), "SOLO", mode));
    }
    if let Some(mode) = &new.pplns {
        pools.push(pool(new, prefix, &format!("{prefix}-pplns"), "PPLNS", mode));
    }
    pools
}

// ------------------------------------------------------------ difficulties of a port

/// Difficulties of one mining port of a pool added from the page.
#[derive(Clone, Debug, PartialEq)]
pub struct PortDifficulty {
    pub pool: String,
    pub port: String,
    pub difficulty: f64,
    /// Floor of the automatic adjustment; `None` when the port has no automatic adjustment.
    pub min_difficulty: Option<f64>,
}

/// Name of the form field that carries a difficulty (`kind`: `diff` or `mindiff`).
pub fn difficulty_field(kind: &str, pool: &str, port: &str) -> String {
    format!("{kind}_{pool}_{port}")
}

fn is_pool_of(pool: &Value, coin: &str) -> bool {
    pool.get("coin").and_then(Value::as_str) == Some(coin)
}

/// The mining ports of `coin` among the pools added from the page, in file order.
pub fn port_difficulties(added: &Added, coin: &str) -> Vec<PortDifficulty> {
    let mut out = Vec::new();
    for pool in added.pools.iter().filter(|p| is_pool_of(p, coin)) {
        let id = pool.get("id").and_then(Value::as_str).unwrap_or_default();
        let Some(ports) = pool.get("ports").and_then(Value::as_object) else {
            continue;
        };
        for (port, settings) in ports {
            // An encrypted port follows its clear twin: it has no settings of its own.
            if crate::tls::is_tls(settings) {
                continue;
            }
            let Some(difficulty) = settings.get("difficulty").and_then(Value::as_f64) else {
                continue;
            };
            out.push(PortDifficulty {
                pool: id.to_string(),
                port: port.clone(),
                difficulty,
                min_difficulty: settings
                    .get("varDiff")
                    .and_then(|v| v.get("minDiff"))
                    .and_then(Value::as_f64),
            });
        }
    }
    out
}

/// Replaces the difficulties of the mining ports of `coin` by those of the form, after the
/// checks made when a coin is added. Nothing else of the pools is touched. Returns one line
/// per port that changed: none when the form holds the values already in place.
pub fn set_difficulties(
    added: &mut Added,
    coin: &str,
    family: Family,
    form: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let current = port_difficulties(added, coin);
    if current.is_empty() {
        return Err("Cette monnaie n'a pas de port de minage ajouté depuis cette page.".into());
    }
    let mut changed = Vec::new();
    for was in &current {
        let label = format!("Pool {}, port {}", was.pool, was.port);
        let difficulty = number(
            form,
            &difficulty_field("diff", &was.pool, &was.port),
            &format!("{label}, difficulté de départ"),
        )?;
        let min_difficulty = match was.min_difficulty {
            Some(_) => number(
                form,
                &difficulty_field("mindiff", &was.pool, &was.port),
                &format!("{label}, difficulté minimale"),
            )?,
            None => difficulty,
        };
        check_difficulties(&label, family, difficulty, min_difficulty)?;
        let settings = added
            .pools
            .iter_mut()
            .filter(|p| is_pool_of(p, coin))
            .find(|p| p.get("id").and_then(Value::as_str) == Some(was.pool.as_str()))
            .and_then(|p| p.get_mut("ports"))
            .and_then(|ports| ports.get_mut(&was.port))
            .ok_or(format!("{label} : port introuvable."))?;
        // Miningcore refuses a starting difficulty above the ceiling of the adjustment.
        let ceiling = settings
            .get("varDiff")
            .and_then(|v| v.get("maxDiff"))
            .and_then(Value::as_f64);
        if let Some(ceiling) = ceiling.filter(|c| difficulty > *c) {
            return Err(format!(
                "{label} : la difficulté de départ dépasse la difficulté maximale de ce port ({ceiling})."
            ));
        }
        if difficulty == was.difficulty && was.min_difficulty.is_none_or(|m| m == min_difficulty) {
            continue;
        }
        settings["difficulty"] = json!(difficulty);
        let mut line = format!("{label} : départ {} → {difficulty}", was.difficulty);
        if let Some(min_was) = was.min_difficulty {
            settings["varDiff"]["minDiff"] = json!(min_difficulty);
            line.push_str(&format!(", minimale {min_was} → {min_difficulty}"));
        }
        changed.push(line + ".");
    }
    Ok(changed)
}

// ------------------------------------------------------------ fee, minimum payment, ports

/// The fee of the pools of `coin`: its percentage and the address that receives it, as
/// written on its first pool. An error when a pool carries several recipients, or when the
/// pools of the coin disagree: that was written by hand and is not edited from the page.
pub fn fee_of(added: &Added, coin: &str) -> Result<(f64, String), String> {
    let mut found: Option<(f64, String)> = None;
    for pool in added.pools.iter().filter(|p| is_pool_of(p, coin)) {
        let recipients = pool
            .get("rewardRecipients")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let here = match recipients.as_slice() {
            [] => (0.0, String::new()),
            [one] => (
                one.get("percentage").and_then(Value::as_f64).unwrap_or(0.0),
                one.get("address")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            ),
            _ => return Err(
                "Cette monnaie a plusieurs destinataires de frais : ils ne se modifient pas ici."
                    .into(),
            ),
        };
        match &found {
            Some(first) if *first != here => {
                return Err(
                    "Les pools de cette monnaie n'ont pas les mêmes frais : ils ne se modifient pas ici."
                        .into(),
                )
            }
            _ => found = Some(here),
        }
    }
    found.ok_or("Cette monnaie n'a pas de pool ajoutée depuis cette page.".into())
}

/// The fee the form asks for, after the checks made when a coin is added: its percentage
/// and, unless it is zero, a well-formed address. Whether the address is one of the coin's
/// network is asked to the node by the caller.
pub fn fee_from_form(
    family: Family,
    form: &HashMap<String, String>,
) -> Result<(f64, Option<String>), String> {
    let percent = number(form, "fee_percent", "Frais de la pool")?;
    if !(0.0..100.0).contains(&percent) {
        return Err("Frais de la pool : de 0 à moins de 100 %.".into());
    }
    let address = match form
        .get("fee_address")
        .map(|a| a.trim())
        .unwrap_or_default()
    {
        "" if percent > 0.0 => {
            return Err("Adresse des frais requise quand les frais ne sont pas nuls.".into())
        }
        _ if percent == 0.0 => None,
        a if valid_address(family, a) => Some(a.to_string()),
        _ => return Err("Adresse des frais invalide.".into()),
    };
    Ok((percent, address))
}

/// Writes the fee on every pool of `coin`. Returns one line when it changed.
pub fn set_fee(
    added: &mut Added,
    coin: &str,
    percent: f64,
    address: Option<&str>,
) -> Result<Vec<String>, String> {
    let (was_percent, was_address) = fee_of(added, coin)?;
    let wanted_address = address.unwrap_or_default();
    if was_percent == percent && (percent == 0.0 || was_address == wanted_address) {
        return Ok(Vec::new());
    }
    let recipients = match address {
        Some(address) if percent > 0.0 => json!([{"address": address, "percentage": percent}]),
        _ => json!([]),
    };
    for pool in added.pools.iter_mut().filter(|p| is_pool_of(p, coin)) {
        pool["rewardRecipients"] = recipients.clone();
    }
    let mut line = format!("Frais de la pool : {was_percent} % → {percent} %");
    if percent > 0.0 && was_address != wanted_address {
        line.push_str(", nouvelle adresse des frais");
    }
    Ok(vec![line + "."])
}

/// Name of the form field that carries the minimum payment of a pool.
pub fn min_payment_field(pool: &str) -> String {
    format!("minpay_{pool}")
}

/// The minimum payment of each pool of `coin` that pays its miners itself (every pool but
/// a direct solo one), in file order.
pub fn min_payments(added: &Added, coin: &str) -> Vec<(String, f64)> {
    added
        .pools
        .iter()
        .filter(|p| is_pool_of(p, coin) && holds_rewards(p))
        .filter_map(|pool| {
            Some((
                pool.get("id")?.as_str()?.to_string(),
                pool.get("paymentProcessing")?
                    .get("minimumPayment")?
                    .as_f64()?,
            ))
        })
        .collect()
}

/// Replaces the minimum payments by those of the form. A form without the field of a pool
/// (a page opened before this version) leaves that pool as it is.
pub fn set_min_payments(
    added: &mut Added,
    coin: &str,
    form: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let mut changed = Vec::new();
    for (id, was) in min_payments(added, coin) {
        let field = min_payment_field(&id);
        if !form.contains_key(&field) {
            continue;
        }
        let wanted = number(form, &field, &format!("Pool {id}, paiement minimum"))?;
        if wanted <= 0.0 {
            return Err(format!(
                "Pool {id} : le paiement minimum doit être positif."
            ));
        }
        if wanted == was {
            continue;
        }
        let payment = added
            .pools
            .iter_mut()
            .find(|p| p.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .and_then(|p| p.get_mut("paymentProcessing"))
            .ok_or(format!("Pool {id} : réglages de paiement introuvables."))?;
        payment["minimumPayment"] = json!(wanted);
        // Monero family: the same floor for an address that carries a payment identifier.
        if payment.get("minimumPaymentToPaymentId").is_some() {
            payment["minimumPaymentToPaymentId"] = json!(wanted);
        }
        changed.push(format!("Pool {id} : paiement minimum {was} → {wanted}."));
    }
    Ok(changed)
}

/// Name of the form field that carries the new number of a mining port.
pub fn port_field(pool: &str, port: &str) -> String {
    format!("port_{pool}_{port}")
}

/// Moves the mining ports of `coin` to the numbers of the form. `taken` lists the ports of
/// the pools of the other coins. A form without the field of a port leaves it where it is.
/// Encrypted ports are not moved here: the caller rebuilds them from the clear ports.
/// Returns the lines to show and the ports that were not open before.
pub fn set_ports(
    added: &mut Added,
    coin: &str,
    form: &HashMap<String, String>,
    taken: &[u16],
) -> Result<(Vec<String>, Vec<u16>), String> {
    let current = port_difficulties(added, coin);
    let mut moves: Vec<(String, String, u16)> = Vec::new();
    let mut numbers: Vec<u16> = Vec::new();
    for was in &current {
        let label = format!("Pool {}, port {}", was.pool, was.port);
        let wanted = match form.get(&port_field(&was.pool, &was.port)) {
            None => was.port.parse::<u16>().ok(),
            Some(typed) => typed.trim().parse::<u16>().ok().filter(|p| *p >= 1024),
        }
        .ok_or(format!("{label} : port de minage invalide (1024 à 65535)."))?;
        if numbers.contains(&wanted) {
            return Err(format!(
                "{label} : le port {wanted} est demandé pour deux pools."
            ));
        }
        numbers.push(wanted);
        if wanted.to_string() != was.port {
            if taken.contains(&wanted) {
                return Err(format!(
                    "{label} : le port {wanted} est déjà pris par une autre pool."
                ));
            }
            moves.push((was.pool.clone(), was.port.clone(), wanted));
        }
    }
    let before: Vec<String> = current.iter().map(|p| p.port.clone()).collect();
    let mut lines = Vec::new();
    let mut opened = Vec::new();
    for (id, old, new) in moves {
        let ports = added
            .pools
            .iter_mut()
            .find(|p| p.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .and_then(|p| p.get_mut("ports"))
            .and_then(Value::as_object_mut)
            .ok_or(format!("Pool {id} : ports introuvables."))?;
        // Rebuilt in the same order, so that the file changes on this one key only.
        let entries: Vec<(String, Value)> = std::mem::take(ports).into_iter().collect();
        for (number, settings) in entries {
            let key = if number == old {
                new.to_string()
            } else {
                number
            };
            ports.insert(key, settings);
        }
        if !before.contains(&new.to_string()) {
            opened.push(new);
        }
        lines.push(format!("Pool {id} : port de minage {old} → {new}."));
    }
    Ok((lines, opened))
}

// ------------------------------------------------------------ confirmations before credit

/// First version of the pool's Miningcore copy that knows `creditImmatureRewards`.
pub const CREDIT_CONFIRMATIONS_SINCE: u32 = 3;
pub const MAX_CREDIT_CONFIRMATIONS: u64 = 10_000;
pub const CREDIT_CONFIRMATIONS_FIELD: &str = "credit_confirmations";

/// Marks a form that carries the choice of who pays the fees of payout transactions.
pub const TX_FEES_FORM_FIELD: &str = "tx_fees_form";
/// The checkbox of that choice.
pub const MINERS_PAY_TX_FEES_FIELD: &str = "miners_pay_tx_fees";

/// First version of the pool's own Miningcore whose Zecnero family can make the miners pay
/// the transaction fees.
pub const ZECNERO_TX_FEES_SINCE: u32 = 6;

/// Who can be made to pay the fees of payout transactions for `coin`, and how they are split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxFeesChoice {
    /// A coin Miningcore lists in its "bitcoin" family: its payouts go through `sendmany`,
    /// which takes the fee out of the amounts sent, in equal parts.
    EqualParts,
    /// Zecnero: the fees of the payment and of the shielding before it, in proportion to
    /// what each miner is paid.
    Proportional,
    /// Zecnero on a Miningcore copy that does not know the setting yet.
    NeedsUpgrade,
    /// Not a choice for this coin.
    No,
}

/// The choice offered for `coin`: only with a pool that holds rewards (direct solo pays in
/// the block itself: there is no payout transaction).
pub fn tx_fees_choice(
    defs: &BTreeMap<String, CoinDef>,
    added: &Added,
    coin: &str,
    miningcore_version: Option<u32>,
) -> TxFeesChoice {
    if !has_held_pools(added, coin) {
        return TxFeesChoice::No;
    }
    match defs.get(coin).map(|d| d.listed_as.as_str()) {
        Some("bitcoin") => TxFeesChoice::EqualParts,
        Some("zecnero") => match miningcore_version {
            Some(v) if v >= ZECNERO_TX_FEES_SINCE => TxFeesChoice::Proportional,
            _ => TxFeesChoice::NeedsUpgrade,
        },
        _ => TxFeesChoice::No,
    }
}

fn pool_makes_miners_pay(pool: &Value) -> bool {
    pool.get("paymentProcessing")
        .and_then(|p| p.get("minersPayTxFees"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// Whether every pool of `coin` that holds rewards makes the miners pay the fees of payout
/// transactions.
pub fn miners_pay_tx_fees(added: &Added, coin: &str) -> bool {
    let mut held = added
        .pools
        .iter()
        .filter(|p| is_pool_of(p, coin) && holds_rewards(p))
        .peekable();
    held.peek().is_some() && held.all(pool_makes_miners_pay)
}

/// Writes who pays the fees of payout transactions in every pool of `coin` that holds
/// rewards: `minersPayTxFees` set when the miners pay, removed when the pool pays
/// (Miningcore's default). Returns the line to report, none when nothing changed.
pub fn set_miners_pay_tx_fees(added: &mut Added, coin: &str, wanted: bool) -> Option<String> {
    let mut changed = false;
    for pool in added
        .pools
        .iter_mut()
        .filter(|p| is_pool_of(p, coin) && holds_rewards(p))
    {
        if pool_makes_miners_pay(pool) == wanted {
            continue;
        }
        let Some(payments) = pool
            .get_mut("paymentProcessing")
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        if wanted {
            payments.insert("minersPayTxFees".into(), json!(true));
        } else {
            payments.remove("minersPayTxFees");
        }
        changed = true;
    }
    changed.then(|| {
        format!(
            "Frais des transactions de paiement : payés par {}.",
            if wanted { "les mineurs" } else { "la pool" }
        )
    })
}

/// A pool that receives the block rewards and pays the miners afterwards (every pool but a
/// direct solo one).
fn holds_rewards(pool: &Value) -> bool {
    pool.get("soloCoinbasePayout").and_then(Value::as_bool) != Some(true)
}

/// Whether `coin` has, among the pools added from the page, one that holds rewards.
pub fn has_held_pools(added: &Added, coin: &str) -> bool {
    added
        .pools
        .iter()
        .any(|p| is_pool_of(p, coin) && holds_rewards(p))
}

/// Confirmations after which the pools of `coin` credit a block before its reward can be
/// spent; `None` when they wait for the maturity of the network.
pub fn credit_confirmations(added: &Added, coin: &str) -> Option<u64> {
    added
        .pools
        .iter()
        .filter(|p| is_pool_of(p, coin) && holds_rewards(p))
        .filter(|p| p.get("creditImmatureRewards").and_then(Value::as_bool) == Some(true))
        .find_map(|p| p.get("minimumConfirmations").and_then(Value::as_u64))
}

/// Writes the confirmations before credit of the form in every pool of `coin` that holds
/// rewards: `minimumConfirmations` and `creditImmatureRewards`, both removed when the field
/// is empty. Returns the line to report, none when nothing changed.
/// Zecnero: confirmations before a block is credited, as written in the pools of the coin.
pub fn zecnero_confirmations(added: &Added, coin: &str) -> u64 {
    added
        .pools
        .iter()
        .filter(|p| is_pool_of(p, coin))
        .find_map(|p| {
            p.get("paymentProcessing")
                .and_then(|pp| pp.get("minimumConfirmations"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(u64::from(crate::zecnero::DEFAULT_CONFIRMATIONS))
}

/// Zecnero: writes the confirmations before a block is credited in every pool of the coin.
/// An empty field changes nothing; under 21 is refused, as Miningcore would hold it at 21.
pub fn set_zecnero_confirmations(
    added: &mut Added,
    coin: &str,
    form: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    let raw = form
        .get(CREDIT_CONFIRMATIONS_FIELD)
        .map(|v| v.trim())
        .unwrap_or_default();
    if raw.is_empty() {
        return Ok(None);
    }
    let floor = u64::from(crate::zecnero::MIN_CONFIRMATIONS);
    let wanted = raw
        .parse::<u64>()
        .ok()
        .filter(|n| (floor..=MAX_CREDIT_CONFIRMATIONS).contains(n))
        .ok_or(format!(
            "Confirmations avant de créditer un bloc : nombre entier de {floor} à {MAX_CREDIT_CONFIRMATIONS}."
        ))?;
    let was = zecnero_confirmations(added, coin);
    if was == wanted {
        return Ok(None);
    }
    for pool in added.pools.iter_mut().filter(|p| is_pool_of(p, coin)) {
        if let Some(payments) = pool
            .get_mut("paymentProcessing")
            .and_then(Value::as_object_mut)
        {
            payments.insert("minimumConfirmations".into(), json!(wanted));
        }
    }
    Ok(Some(format!(
        "Confirmations avant de créditer un bloc : {was} → {wanted}."
    )))
}

pub fn set_credit_confirmations(
    added: &mut Added,
    coin: &str,
    form: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    let raw = form
        .get(CREDIT_CONFIRMATIONS_FIELD)
        .map(|v| v.trim())
        .unwrap_or_default();
    let wanted = if raw.is_empty() {
        None
    } else {
        Some(
            raw.parse::<u64>()
                .ok()
                .filter(|n| (1..=MAX_CREDIT_CONFIRMATIONS).contains(n))
                .ok_or(format!(
                    "Confirmations avant de créditer un bloc : nombre entier de 1 à {MAX_CREDIT_CONFIRMATIONS}, ou champ vide."
                ))?,
        )
    };
    if !has_held_pools(added, coin) {
        return match wanted {
            None => Ok(None),
            Some(_) => Err("Cette monnaie n'a pas de pool qui détient les récompenses : il n'y a pas de bloc à créditer.".into()),
        };
    }
    let was = credit_confirmations(added, coin);
    if was == wanted {
        return Ok(None);
    }
    for pool in added
        .pools
        .iter_mut()
        .filter(|p| is_pool_of(p, coin) && holds_rewards(p))
    {
        let Some(map) = pool.as_object_mut() else {
            continue;
        };
        match wanted {
            Some(n) => {
                map.insert("minimumConfirmations".into(), json!(n));
                map.insert("creditImmatureRewards".into(), json!(true));
            }
            None => {
                map.remove("minimumConfirmations");
                map.remove("creditImmatureRewards");
            }
        }
    }
    let text = |v: Option<u64>| match v {
        Some(n) => n.to_string(),
        None => "maturité du réseau".to_string(),
    };
    Ok(Some(format!(
        "Confirmations avant de créditer un bloc : {} → {}.",
        text(was),
        text(wanted)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmations_before_credit_are_written_only_in_pools_that_hold_rewards() {
        let mut added = Added {
            pools: vec![
                json!({"id": "btc-solo", "coin": "bitcoin", "soloCoinbasePayout": true}),
                json!({"id": "btc-pplns", "coin": "bitcoin"}),
                json!({"id": "ltc-solo", "coin": "litecoin", "soloCoinbasePayout": false}),
                json!({"id": "ltc-pplns", "coin": "litecoin"}),
            ],
            ..Added::default()
        };
        let form =
            |v: &str| HashMap::from([(CREDIT_CONFIRMATIONS_FIELD.to_string(), v.to_string())]);
        assert_eq!(credit_confirmations(&added, "bitcoin"), None);
        assert_eq!(
            set_credit_confirmations(&mut added, "bitcoin", &form("")).unwrap(),
            None
        );

        let line = set_credit_confirmations(&mut added, "bitcoin", &form(" 6 ")).unwrap();
        assert_eq!(
            line.as_deref(),
            Some("Confirmations avant de créditer un bloc : maturité du réseau → 6.")
        );
        assert!(added.pools[0].get("minimumConfirmations").is_none());
        assert!(added.pools[0].get("creditImmatureRewards").is_none());
        assert_eq!(added.pools[1]["minimumConfirmations"], 6);
        assert_eq!(added.pools[1]["creditImmatureRewards"], true);
        assert!(added.pools[3].get("minimumConfirmations").is_none());
        assert_eq!(credit_confirmations(&added, "bitcoin"), Some(6));
        assert_eq!(
            set_credit_confirmations(&mut added, "bitcoin", &form("6")).unwrap(),
            None
        );

        set_credit_confirmations(&mut added, "litecoin", &form("15")).unwrap();
        assert_eq!(added.pools[2]["minimumConfirmations"], 15);
        assert_eq!(added.pools[3]["creditImmatureRewards"], true);

        let line = set_credit_confirmations(&mut added, "bitcoin", &form("")).unwrap();
        assert_eq!(
            line.as_deref(),
            Some("Confirmations avant de créditer un bloc : 6 → maturité du réseau.")
        );
        assert!(added.pools[1].get("minimumConfirmations").is_none());
        assert!(added.pools[1].get("creditImmatureRewards").is_none());

        for bad in ["0", "-1", "6.5", "six", "10001"] {
            assert!(
                set_credit_confirmations(&mut added, "bitcoin", &form(bad)).is_err(),
                "{bad}"
            );
        }
        assert_eq!(added.pools[1].get("minimumConfirmations"), None);
    }

    #[test]
    fn a_coin_mined_only_in_direct_solo_has_no_block_to_credit() {
        let mut added = Added {
            pools: vec![json!({"id": "btc-solo", "coin": "bitcoin", "soloCoinbasePayout": true})],
            ..Added::default()
        };
        let form =
            |v: &str| HashMap::from([(CREDIT_CONFIRMATIONS_FIELD.to_string(), v.to_string())]);
        assert!(!has_held_pools(&added, "bitcoin"));
        assert_eq!(
            set_credit_confirmations(&mut added, "bitcoin", &form("")).unwrap(),
            None
        );
        assert!(set_credit_confirmations(&mut added, "bitcoin", &form("6")).is_err());
        assert!(added.pools[0].get("minimumConfirmations").is_none());
    }

    fn defs() -> BTreeMap<String, CoinDef> {
        parse_coin_defs(
            r#"{"bitcoin":{"name":"Bitcoin","symbol":"BTC","family":"bitcoin"},
                "litecoin":{"name":"Litecoin","symbol":"LTC","family":"bitcoin"},
                "monero":{"name":"Monero","symbol":"XMR","family":"cryptonote"}}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_progpow_coin_is_declared_like_a_bitcoin_family_coin_but_listed_apart() {
        let all = parse_coin_defs(
            r#"{"ravencoin":{"name":"Ravencoin","symbol":"RVN","family":"progpow","progpower":"kawpow"},
                "bitcoin":{"name":"Bitcoin","symbol":"BTC","family":"bitcoin"},
                "ethereum":{"name":"Ethereum","symbol":"ETH","family":"ethereum"}}"#,
        )
        .unwrap();
        assert_eq!(all["ravencoin"].family, Family::Bitcoin);
        assert_eq!(all["ravencoin"].listed_as, "progpow");
        assert_eq!(all["bitcoin"].listed_as, "bitcoin");
        assert!(!all.contains_key("ethereum"));
        assert_eq!(pool_prefix(&all, "ravencoin"), "rvn");
    }

    #[test]
    fn coins_defined_here_are_told_apart_and_follow_the_same_family_rule() {
        let custom: serde_json::Map<String, Value> = serde_json::from_str(
            r#"{"labcoin":{"name":"Labcoin","symbol":"LAB","family":"bitcoin"},
                "other":{"name":"Other","symbol":"OTH","family":"ethereum"}}"#,
        )
        .unwrap();
        let mut all = defs();
        all.extend(coin_defs(custom, true));
        assert!(all["labcoin"].defined_here);
        assert_eq!(all["labcoin"].family, Family::Bitcoin);
        assert!(!all["bitcoin"].defined_here);
        assert!(!all.contains_key("other"));
        // Alone with its symbol, the coin gives its pools that symbol.
        assert_eq!(pool_prefix(&all, "labcoin"), "lab");
    }

    fn model_with_bitcoin() -> Model {
        Model::from_base(&json!({"pools": [
            {"id": "btc-solo", "coin": "bitcoin", "address": "a", "ports": {"3032": {}},
             "paymentProcessing": {"payoutScheme": "SOLO"}, "daemons": [{}]}
        ]}))
        .unwrap()
    }

    fn form(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    const OK: [(&str, &str); 14] = [
        ("coin", "litecoin"),
        ("address", "LcHK4xKb9TUxzQ1m2A3b4C5d6E7f8G9hJk"),
        ("fee_percent", "1,5"),
        ("fee_address", "LfeeK4xKb9TUxzQ1m2A3b4C5d6E7f8G9h"),
        ("listen", "*"),
        ("solo", "on"),
        ("solo_port", "3052"),
        ("solo_diff", "1024"),
        ("solo_mindiff", "512"),
        ("solo_minpay", "0.01"),
        ("pplns", "on"),
        ("pplns_port", "3062"),
        ("pplns_diff", "1024"),
        ("pplns_mindiff", "512"),
    ];

    fn ok_form() -> HashMap<String, String> {
        let mut f = form(&OK);
        f.insert("pplns_minpay".into(), "0.01".into());
        f.insert("pplns_factor".into(), "2".into());
        f
    }

    fn node() -> NodeAccess {
        NodeAccess {
            host: "10.0.0.5".into(),
            port: 9332,
            user: "u".into(),
            password: "p".into(),
            ssl: false,
            zmq: None,
            wallet: None,
        }
    }

    #[test]
    fn only_the_supported_families_are_offered() {
        let defs = parse_coin_defs(
            r#"{"bitcoin":{"name":"Bitcoin","symbol":"BTC","family":"bitcoin"},
                "monero":{"name":"Monero","symbol":"XMR","family":"cryptonote"},
                "ethereum":{"name":"Ethereum","symbol":"ETH","family":"ethereum"}}"#,
        )
        .unwrap();
        assert_eq!(defs.keys().collect::<Vec<_>>(), ["bitcoin", "monero"]);
        assert_eq!(defs["monero"].family, Family::Cryptonote);
        assert_eq!(family_of(&defs, "monero"), Family::Cryptonote);
        assert_eq!(family_of(&defs, "no-longer-listed"), Family::Bitcoin);
    }

    fn monero_node() -> NodeAccess {
        NodeAccess {
            host: "10.0.0.7".into(),
            port: 18081,
            wallet: Some(crate::nodes::WalletAccess {
                host: "10.0.0.7".into(),
                port: 18082,
                password: None,
            }),
            ..Default::default()
        }
    }

    fn monero_form() -> HashMap<String, String> {
        form(&[
            ("coin", "monero"),
            ("address", "4AdUndXHHZ6cfufTMvppY6JwXNouMBzSkbLYfpAV5Usx3skxNgYeYTRj5UzqtReoS44qo9mtmXCqY45DJ852K5Jv2684Rge"),
            ("fee_percent", "1"),
            ("fee_address", "44AFFq5kSiGBoZ4NMDwYtN18obc8AemS33DBLWs3H7otXft3XjrpDtQGv7SqSsaBYBb98uNbr2VBBEt7f2wfn3RVGQBEP3A"),
            ("listen", "*"),
            ("solo", "on"),
            ("solo_port", "3082"),
            ("solo_diff", "25000"),
            ("solo_mindiff", "10000"),
            ("solo_minpay", "0.25"),
            ("pplns", "on"),
            ("pplns_port", "3092"),
            ("pplns_diff", "7500"),
            ("pplns_mindiff", "1000"),
            ("pplns_minpay", "0.25"),
            ("pplns_factor", "2"),
        ])
    }

    #[test]
    fn a_monero_form_gives_the_layout_of_the_forks_example() {
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&monero_form(), &defs(), &empty, monero_node()).unwrap();
        assert_eq!(new.family, Family::Cryptonote);
        let pools = build_pools(&new, &pool_prefix(&defs(), "monero"));
        assert_eq!(pools.len(), 2);
        let pplns = &pools[1];
        assert_eq!(pplns["id"], "xmr-pplns");
        // both pools of the coin share their RandomX machines
        assert_eq!(pools[0]["randomXRealm"], "xmr");
        assert_eq!(pplns["randomXRealm"], "xmr");
        assert_eq!(pplns["blockRefreshInterval"], 500);
        assert_eq!(pplns["ports"]["3092"]["difficulty"], 7500.0);
        // the node first, without login; then the wallet service
        let daemons = pplns["daemons"].as_array().unwrap();
        assert_eq!(daemons.len(), 2);
        assert_eq!(daemons[0], json!({"host": "10.0.0.7", "port": 18081}));
        assert_eq!(
            daemons[1],
            json!({"host": "10.0.0.7", "port": 18082, "category": "wallet"})
        );
        let payments = &pplns["paymentProcessing"];
        assert_eq!(payments["minimumPayment"], 0.25);
        assert_eq!(payments["minimumPaymentToPaymentId"], 0.25);
        assert_eq!(payments["payoutSchemeConfig"]["factor"], 2.0);
        // nothing of the Bitcoin family leaks into it
        for key in ["soloCoinbasePayout", "addressType", "bechPrefix"] {
            assert!(pools[0].get(key).is_none(), "{key}");
        }
        let mut base = json!({"pools": []});
        merge_added(&mut base, &pools).unwrap();
        let model = Model::from_base(&base).unwrap();
        assert_eq!(model.coins, ["monero"]);
    }

    #[test]
    fn a_monero_form_is_checked_for_its_family() {
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        // a node access of the other family
        assert!(from_form(&monero_form(), &defs(), &empty, node()).is_err());
        let mut bitcoin_with_wallet = ok_form();
        bitcoin_with_wallet.insert("coin".into(), "litecoin".into());
        assert!(from_form(&bitcoin_with_wallet, &defs(), &empty, monero_node()).is_err());
        // difficulties: whole numbers within the bounds of Miningcore
        for (name, bad) in [
            ("pplns_diff", "7500.5"),
            ("pplns_mindiff", "0.5"),
            ("solo_diff", "50000000"),
        ] {
            let mut f = monero_form();
            f.insert(name.into(), bad.into());
            assert!(
                from_form(&f, &defs(), &empty, monero_node()).is_err(),
                "{name}={bad}"
            );
        }
        // no direct solo outside Bitcoin
        let mut f = monero_form();
        f.insert("direct_solo".into(), "on".into());
        assert!(from_form(&f, &defs(), &empty, monero_node()).is_err());
    }

    #[test]
    fn a_complete_form_gives_two_pools() {
        let new = from_form(&ok_form(), &defs(), &model_with_bitcoin(), node()).unwrap();
        assert_eq!(new.fee_percent, 1.5, "comma accepted as decimal separator");
        let pools = build_pools(&new, &pool_prefix(&defs(), "litecoin"));
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[0]["id"], "ltc-solo");
        assert_eq!(pools[0]["paymentProcessing"]["payoutScheme"], "SOLO");
        assert!(pools[0].get("soloCoinbasePayout").is_none());
        assert_eq!(pools[1]["id"], "ltc-pplns");
        assert_eq!(
            pools[1]["paymentProcessing"]["payoutSchemeConfig"]["factor"],
            2.0
        );
        assert_eq!(pools[1]["ports"]["3062"]["varDiff"]["minDiff"], 512.0);
        assert_eq!(pools[1]["rewardRecipients"][0]["percentage"], 1.5);
        assert_eq!(pools[1]["daemons"][0]["host"], "10.0.0.5");
        // The generated pools must be readable by the rules that drive the checkboxes.
        let mut base = json!({"pools": []});
        merge_added(&mut base, &pools).unwrap();
        let model = Model::from_base(&base).unwrap();
        assert_eq!(model.coins, ["litecoin"]);
        assert_eq!(model.pools.len(), 2);
    }

    #[test]
    fn zero_fee_needs_no_fee_address() {
        let mut f = ok_form();
        f.insert("fee_percent".into(), "0".into());
        f.insert("fee_address".into(), String::new());
        let new = from_form(&f, &defs(), &model_with_bitcoin(), node()).unwrap();
        assert_eq!(build_pools(&new, "ltc")[0]["rewardRecipients"], json!([]));
    }

    #[test]
    fn collisions_and_bad_values_are_refused() {
        let model = model_with_bitcoin();
        for (key, bad) in [
            ("coin", "bitcoin"),
            ("coin", "monero"),
            ("coin", "nope"),
            ("address", "short"),
            ("address", "has space in the middle of it!!"),
            ("fee_percent", "100"),
            ("fee_percent", "-1"),
            ("fee_percent", "abc"),
            ("fee_address", ""),
            ("listen", "a b"),
            ("solo_port", "3032"),
            ("solo_port", "80"),
            ("solo_port", "3062"),
            ("solo_diff", "0"),
            ("solo_mindiff", "2048"),
            ("solo_minpay", "0"),
            ("pplns_factor", "0"),
        ] {
            let mut f = ok_form();
            f.insert(key.into(), bad.into());
            assert!(
                from_form(&f, &defs(), &model, node()).is_err(),
                "{key}={bad:?} should be refused"
            );
        }
        let mut f = ok_form();
        f.remove("solo");
        f.remove("pplns");
        assert!(
            from_form(&f, &defs(), &model, node()).is_err(),
            "no mining mode"
        );
        let mut f = ok_form();
        f.insert("direct_solo".into(), "on".into());
        assert!(
            from_form(&f, &defs(), &model, node()).is_err(),
            "direct solo is Bitcoin only"
        );
    }

    #[test]
    fn direct_solo_is_marked_on_the_solo_pool_only() {
        let mut f = ok_form();
        f.insert("coin".into(), "bitcoin".into());
        f.insert("direct_solo".into(), "on".into());
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&f, &defs(), &empty, node()).unwrap();
        let pools = build_pools(&new, "btc");
        assert_eq!(pools[0]["soloCoinbasePayout"], true);
        assert!(pools[1].get("soloCoinbasePayout").is_none());
        // Unticked, it must be written too: Miningcore's default for Bitcoin solo is direct.
        f.remove("direct_solo");
        let new = from_form(&f, &defs(), &empty, node()).unwrap();
        assert_eq!(build_pools(&new, "btc")[0]["soloCoinbasePayout"], false);
    }

    #[test]
    fn a_bech32_pool_address_sets_its_type_and_prefix() {
        let mut new = from_form(&ok_form(), &defs(), &model_with_bitcoin(), node()).unwrap();
        assert!(build_pools(&new, "ltc")[0].get("addressType").is_none());
        new.address_kind = AddressKind::Bech32("ltc".into());
        let pools = build_pools(&new, "ltc");
        assert_eq!(pools[1]["addressType"], "BechSegwit");
        assert_eq!(pools[1]["bechPrefix"], "ltc");
    }

    #[test]
    fn coins_sharing_a_symbol_get_their_identifier_as_prefix() {
        let defs = parse_coin_defs(
            r#"{"digibyte-sha256":{"name":"Digibyte","symbol":"DGB","family":"bitcoin"},
                "digibyte-scrypt":{"name":"Digibyte","symbol":"DGB","family":"bitcoin"},
                "bitcoin":{"name":"Bitcoin","symbol":"BTC","family":"bitcoin"}}"#,
        )
        .unwrap();
        assert_eq!(pool_prefix(&defs, "bitcoin"), "btc");
        assert_eq!(pool_prefix(&defs, "digibyte-scrypt"), "digibyte-scrypt");
    }

    #[test]
    fn miners_pay_the_fees_of_payout_transactions_only_where_a_pool_holds_rewards() {
        let mut added = Added {
            pools: vec![
                json!({"id": "btc-solo", "coin": "bitcoin", "soloCoinbasePayout": true,
                       "paymentProcessing": {"payoutScheme": "SOLO"}}),
                json!({"id": "btc-pplns", "coin": "bitcoin",
                       "paymentProcessing": {"payoutScheme": "PPLNS", "minimumPayment": 0.01}}),
                json!({"id": "bch-pplns", "coin": "bitcoin-cash",
                       "paymentProcessing": {"payoutScheme": "PPLNS"}}),
            ],
            ..Added::default()
        };
        assert!(!miners_pay_tx_fees(&added, "bitcoin"));
        assert_eq!(
            set_miners_pay_tx_fees(&mut added, "bitcoin", true).as_deref(),
            Some("Frais des transactions de paiement : payés par les mineurs.")
        );
        assert!(miners_pay_tx_fees(&added, "bitcoin"));
        // The direct solo pool and the other coin are left as they were.
        assert!(added.pools[0]["paymentProcessing"]
            .get("minersPayTxFees")
            .is_none());
        assert_eq!(added.pools[1]["paymentProcessing"]["minersPayTxFees"], true);
        assert_eq!(added.pools[1]["paymentProcessing"]["minimumPayment"], 0.01);
        assert!(added.pools[2]["paymentProcessing"]
            .get("minersPayTxFees")
            .is_none());
        assert!(!miners_pay_tx_fees(&added, "bitcoin-cash"));
        // Asked again: nothing to report.
        assert_eq!(set_miners_pay_tx_fees(&mut added, "bitcoin", true), None);
        // Back to the pool paying: the setting is removed, not written false.
        assert_eq!(
            set_miners_pay_tx_fees(&mut added, "bitcoin", false).as_deref(),
            Some("Frais des transactions de paiement : payés par la pool.")
        );
        assert!(added.pools[1]["paymentProcessing"]
            .get("minersPayTxFees")
            .is_none());
        assert_eq!(set_miners_pay_tx_fees(&mut added, "bitcoin", false), None);
    }

    #[test]
    fn the_choice_of_who_pays_transaction_fees_depends_on_the_family_and_the_version() {
        let defs = parse_coin_defs(
            r#"{"bitcoin": {"name": "Bitcoin", "symbol": "BTC", "family": "bitcoin"},
                "zcash": {"name": "ZCash", "symbol": "ZEC", "family": "equihash"},
                "zecnero": {"name": "Zecnero", "symbol": "ZMR", "family": "zecnero"},
                "monero": {"name": "Monero", "symbol": "XMR", "family": "cryptonote"}}"#,
        )
        .unwrap();
        let pool = |id: &str, coin: &str, direct: bool| {
            let mut p = json!({"id": id, "coin": coin, "paymentProcessing": {}});
            if direct {
                p["soloCoinbasePayout"] = json!(true);
            }
            p
        };
        let added = Added {
            pools: vec![
                pool("btc-pplns", "bitcoin", false),
                pool("zec-pplns", "zcash", false),
                pool("zmr-pplns", "zecnero", false),
                pool("xmr-pplns", "monero", false),
            ],
            ..Added::default()
        };
        let choice =
            |coin: &str, version: Option<u32>| tx_fees_choice(&defs, &added, coin, version);
        assert_eq!(choice("bitcoin", None), TxFeesChoice::EqualParts);
        assert_eq!(choice("bitcoin", Some(5)), TxFeesChoice::EqualParts);
        assert_eq!(choice("zcash", Some(6)), TxFeesChoice::No);
        assert_eq!(choice("monero", Some(6)), TxFeesChoice::No);
        assert_eq!(choice("zecnero", None), TxFeesChoice::NeedsUpgrade);
        assert_eq!(choice("zecnero", Some(5)), TxFeesChoice::NeedsUpgrade);
        assert_eq!(choice("zecnero", Some(6)), TxFeesChoice::Proportional);
        assert_eq!(choice("zecnero", Some(7)), TxFeesChoice::Proportional);
        let direct_only = Added {
            pools: vec![pool("btc-solo", "bitcoin", true)],
            ..Added::default()
        };
        assert_eq!(
            tx_fees_choice(&defs, &direct_only, "bitcoin", Some(6)),
            TxFeesChoice::No
        );
    }

    #[test]
    fn the_fee_of_a_coin_is_read_and_replaced_on_all_its_pools() {
        let mut added = added_with_monero();
        let (percent, address) = fee_of(&added, "monero").unwrap();
        assert_eq!(percent, 1.0);
        assert!(address.starts_with("44AFF"));
        let before = added.clone();

        // Same fee: nothing changes.
        assert!(set_fee(&mut added, "monero", 1.0, Some(&address))
            .unwrap()
            .is_empty());
        assert_eq!(added, before);

        let lines = set_fee(&mut added, "monero", 0.5, Some(&address)).unwrap();
        assert_eq!(lines, vec!["Frais de la pool : 1 % → 0.5 %.".to_string()]);
        for pool in added.pools.iter().filter(|p| p["coin"] == "monero") {
            assert_eq!(pool["rewardRecipients"][0]["percentage"], 0.5);
            assert_eq!(pool["rewardRecipients"][0]["address"], address.as_str());
        }
        // The Litecoin pools next to it are untouched.
        let litecoin = |a: &Added| -> Vec<Value> {
            a.pools
                .iter()
                .filter(|p| p["coin"] == "litecoin")
                .cloned()
                .collect()
        };
        assert_eq!(litecoin(&added), litecoin(&before));

        // No fee: no recipient at all.
        set_fee(&mut added, "monero", 0.0, None).unwrap();
        assert_eq!(fee_of(&added, "monero").unwrap(), (0.0, String::new()));
        for pool in added.pools.iter().filter(|p| p["coin"] == "monero") {
            assert_eq!(pool["rewardRecipients"], json!([]));
        }
    }

    #[test]
    fn a_fee_written_by_hand_is_not_edited() {
        let mut added = added_with_monero();
        added.pools[0]["rewardRecipients"] = json!([
            {"address": "a", "percentage": 1.0}, {"address": "b", "percentage": 0.5}
        ]);
        assert!(fee_of(&added, "monero").is_err());
        let mut added = added_with_monero();
        added.pools[0]["rewardRecipients"][0]["percentage"] = json!(2.0);
        assert!(fee_of(&added, "monero").is_err(), "the pools disagree");
        assert!(fee_of(&added, "absent").is_err());
    }

    #[test]
    fn the_fee_of_a_form_passes_the_checks_of_an_added_coin() {
        let fee = |percent: &str, address: &str| {
            fee_from_form(
                Family::Bitcoin,
                &form(&[("fee_percent", percent), ("fee_address", address)]),
            )
        };
        let address = "LfeeK4xKb9TUxzQ1m2A3b4C5d6E7f8G9h";
        assert_eq!(
            fee("1,5", address).unwrap(),
            (1.5, Some(address.to_string()))
        );
        assert_eq!(fee("0", "").unwrap(), (0.0, None));
        assert_eq!(
            fee("0", address).unwrap(),
            (0.0, None),
            "no fee: the address is dropped"
        );
        assert!(fee("1", "").is_err());
        assert!(fee("100", address).is_err());
        assert!(fee("-1", address).is_err());
        assert!(fee("abc", address).is_err());
        assert!(fee("1", "<script>").is_err());
        assert!(fee_from_form(Family::Bitcoin, &form(&[("fee_address", address)])).is_err());
    }

    #[test]
    fn minimum_payments_are_replaced_pool_by_pool() {
        let mut added = added_with_monero();
        let before = min_payments(&added, "monero");
        assert_eq!(before.len(), 2);
        let (solo, pplns) = (before[0].clone(), before[1].clone());

        // A form without the fields changes nothing.
        assert!(set_min_payments(&mut added, "monero", &form(&[]))
            .unwrap()
            .is_empty());

        let wanted = form(&[
            (&min_payment_field(&solo.0), "2,5"),
            (&min_payment_field(&pplns.0), &pplns.1.to_string()),
        ]);
        let lines = set_min_payments(&mut added, "monero", &wanted).unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains(&solo.0) && lines[0].contains("2.5"));
        let pool = added
            .pools
            .iter()
            .find(|p| p["id"] == solo.0.as_str())
            .unwrap();
        assert_eq!(pool["paymentProcessing"]["minimumPayment"], 2.5);
        // Monero family: the floor for addresses with a payment identifier follows.
        assert_eq!(pool["paymentProcessing"]["minimumPaymentToPaymentId"], 2.5);
        assert_eq!(min_payments(&added, "monero")[1], pplns);

        for bad in ["0", "-1", "abc", ""] {
            let mut again = added_with_monero();
            assert!(
                set_min_payments(
                    &mut again,
                    "monero",
                    &form(&[(&min_payment_field(&solo.0), bad)])
                )
                .is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_direct_solo_pool_has_no_minimum_payment_to_set() {
        let mut added = added_with_monero();
        added.pools[0]["soloCoinbasePayout"] = json!(true);
        assert_eq!(min_payments(&added, "monero").len(), 1);
    }

    #[test]
    fn a_mining_port_moves_and_keeps_its_settings_and_its_place() {
        let mut added = added_with_monero();
        let before = added.clone();
        // Nothing asked, or the numbers in place: nothing moves.
        assert_eq!(
            set_ports(&mut added, "monero", &form(&[]), &[]).unwrap(),
            (Vec::new(), Vec::new())
        );
        let same = form(&[
            (&port_field("xmr-solo", "3082"), "3082"),
            (&port_field("xmr-pplns", "3092"), "3092"),
        ]);
        assert!(set_ports(&mut added, "monero", &same, &[3082, 3092])
            .unwrap()
            .0
            .is_empty());
        assert_eq!(added, before);

        let moved = form(&[
            (&port_field("xmr-solo", "3082"), "3100"),
            (&port_field("xmr-pplns", "3092"), "3092"),
        ]);
        let (lines, opened) = set_ports(&mut added, "monero", &moved, &[3082, 3092, 3333]).unwrap();
        assert_eq!(
            lines,
            vec!["Pool xmr-solo : port de minage 3082 → 3100.".to_string()]
        );
        assert_eq!(opened, vec![3100]);
        let solo = |a: &Added| {
            a.pools
                .iter()
                .find(|p| p["id"] == "xmr-solo")
                .cloned()
                .unwrap()
        };
        assert_eq!(
            solo(&added)["ports"]["3100"],
            solo(&before)["ports"]["3082"]
        );
        assert!(solo(&added)["ports"].get("3082").is_none());
        let ports: Vec<String> = port_difficulties(&added, "monero")
            .into_iter()
            .map(|p| p.port)
            .collect();
        assert_eq!(ports, vec!["3100", "3092"]);
    }

    #[test]
    fn a_port_that_is_taken_or_out_of_range_is_refused() {
        let ask = |solo: &str, pplns: &str, taken: &[u16]| {
            let mut added = added_with_monero();
            let wanted = form(&[
                (&port_field("xmr-solo", "3082"), solo),
                (&port_field("xmr-pplns", "3092"), pplns),
            ]);
            let result = set_ports(&mut added, "monero", &wanted, taken);
            if result.is_err() {
                assert_eq!(added, added_with_monero(), "a refused form changes nothing");
            }
            result
        };
        assert!(ask("3333", "3092", &[3333])
            .unwrap_err()
            .contains("déjà pris"));
        assert!(ask("3100", "3100", &[]).unwrap_err().contains("deux pools"));
        assert!(ask("3092", "3092", &[]).unwrap_err().contains("deux pools"));
        for bad in ["80", "1023", "65536", "abc", ""] {
            assert!(
                ask(bad, "3092", &[]).unwrap_err().contains("invalide"),
                "{bad}"
            );
        }
        assert!(ask("1024", "65535", &[]).is_ok());
    }

    /// Monero added from the page, next to a Litecoin pool that must never be touched.
    fn added_with_monero() -> Added {
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let monero = from_form(&monero_form(), &defs(), &empty, monero_node()).unwrap();
        let litecoin = from_form(&ok_form(), &defs(), &empty, node()).unwrap();
        let mut pools = build_pools(&monero, "xmr");
        pools.extend(build_pools(&litecoin, "ltc"));
        Added {
            labels: BTreeMap::new(),
            pools,
        }
    }

    fn difficulty_form(solo: (&str, &str), pplns: (&str, &str)) -> HashMap<String, String> {
        form(&[
            ("diff_xmr-solo_3082", solo.0),
            ("mindiff_xmr-solo_3082", solo.1),
            ("diff_xmr-pplns_3092", pplns.0),
            ("mindiff_xmr-pplns_3092", pplns.1),
        ])
    }

    #[test]
    fn the_ports_of_a_coin_are_listed_with_their_difficulties() {
        let added = added_with_monero();
        let ports = port_difficulties(&added, "monero");
        assert_eq!(
            ports,
            [
                PortDifficulty {
                    pool: "xmr-solo".into(),
                    port: "3082".into(),
                    difficulty: 25000.0,
                    min_difficulty: Some(10000.0),
                },
                PortDifficulty {
                    pool: "xmr-pplns".into(),
                    port: "3092".into(),
                    difficulty: 7500.0,
                    min_difficulty: Some(1000.0),
                },
            ]
        );
        assert_eq!(port_difficulties(&added, "litecoin").len(), 2);
        assert!(port_difficulties(&added, "bitcoin").is_empty());
        assert_eq!(
            difficulty_field("mindiff", "xmr-pplns", "3092"),
            "mindiff_xmr-pplns_3092"
        );
    }

    #[test]
    fn new_difficulties_replace_the_old_ones_and_nothing_else() {
        let before = added_with_monero();
        let mut added = before.clone();
        let changed = set_difficulties(
            &mut added,
            "monero",
            Family::Cryptonote,
            &difficulty_form(("25000", "10000"), ("200000", "100000")),
        )
        .unwrap();
        // The solo port holds its values already: one line, for the PPLNS port.
        assert_eq!(
            changed,
            ["Pool xmr-pplns, port 3092 : départ 7500 → 200000, minimale 1000 → 100000."]
        );
        let pplns = &added.pools[1];
        assert_eq!(pplns["ports"]["3092"]["difficulty"], json!(200000.0));
        assert_eq!(
            pplns["ports"]["3092"]["varDiff"]["minDiff"],
            json!(100000.0)
        );
        // Every other setting of the pool, and every other pool, is as it was.
        let mut expected = before.clone();
        expected.pools[1]["ports"]["3092"]["difficulty"] = json!(200000.0);
        expected.pools[1]["ports"]["3092"]["varDiff"]["minDiff"] = json!(100000.0);
        assert_eq!(added, expected);

        // The same form again changes nothing.
        let again = set_difficulties(
            &mut added,
            "monero",
            Family::Cryptonote,
            &difficulty_form(("25000", "10000"), ("200000", "100000")),
        )
        .unwrap();
        assert!(again.is_empty());
        assert_eq!(added, expected);
    }

    #[test]
    fn difficulties_miningcore_would_refuse_are_refused() {
        let before = added_with_monero();
        for (solo, pplns) in [
            // Monero family: whole numbers from 1 to 42 524 428.
            (("25000.5", "10000"), ("7500", "1000")),
            (("25000", "0.5"), ("7500", "1000")),
            (("25000", "10000"), ("50000000", "1000")),
            (("0", "0"), ("7500", "1000")),
            (("-5", "-5"), ("7500", "1000")),
            // Floor above the starting difficulty.
            (("25000", "10000"), ("1000", "7500")),
            // Not numbers.
            (("abc", "10000"), ("7500", "1000")),
            (("25000", ""), ("7500", "1000")),
            (("inf", "10000"), ("7500", "1000")),
            (("NaN", "10000"), ("7500", "1000")),
        ] {
            let mut added = before.clone();
            let result = set_difficulties(
                &mut added,
                "monero",
                Family::Cryptonote,
                &difficulty_form(solo, pplns),
            );
            assert!(result.is_err(), "{solo:?} {pplns:?} should be refused");
        }
        // A field left out of the form is refused as well.
        let mut added = before.clone();
        let mut partial = difficulty_form(("25000", "10000"), ("7500", "1000"));
        partial.remove("diff_xmr-pplns_3092");
        assert!(set_difficulties(&mut added, "monero", Family::Cryptonote, &partial).is_err());
        // A coin without a pool added from the page.
        assert!(set_difficulties(
            &mut added,
            "bitcoin",
            Family::Bitcoin,
            &difficulty_form(("1", "1"), ("1", "1"))
        )
        .is_err());
    }

    #[test]
    fn the_bitcoin_family_keeps_fractional_difficulties_and_its_ceiling() {
        let mut added = added_with_monero();
        let ltc = form(&[
            ("diff_ltc-solo_3052", "0,5"),
            ("mindiff_ltc-solo_3052", "0.25"),
            ("diff_ltc-pplns_3062", "1024"),
            ("mindiff_ltc-pplns_3062", "512"),
        ]);
        let changed = set_difficulties(&mut added, "litecoin", Family::Bitcoin, &ltc).unwrap();
        assert_eq!(
            changed,
            ["Pool ltc-solo, port 3052 : départ 1024 → 0.5, minimale 512 → 0.25."]
        );
        assert_eq!(added.pools[2]["ports"]["3052"]["difficulty"], json!(0.5));

        // A ceiling written in the file bounds the starting difficulty.
        added.pools[3]["ports"]["3062"]["varDiff"]["maxDiff"] = json!(4096);
        let mut above = ltc.clone();
        above.insert("diff_ltc-pplns_3062".into(), "8192".into());
        assert!(set_difficulties(&mut added, "litecoin", Family::Bitcoin, &above).is_err());
        above.insert("diff_ltc-pplns_3062".into(), "4096".into());
        assert_eq!(
            set_difficulties(&mut added, "litecoin", Family::Bitcoin, &above).unwrap(),
            ["Pool ltc-pplns, port 3062 : départ 1024 → 4096, minimale 512 → 512."]
        );
    }

    #[test]
    fn a_port_without_automatic_adjustment_only_has_a_starting_difficulty() {
        let mut added = added_with_monero();
        added.pools[0]["ports"]["3082"]
            .as_object_mut()
            .unwrap()
            .remove("varDiff");
        assert_eq!(port_difficulties(&added, "monero")[0].min_difficulty, None);
        let mut form = difficulty_form(("60000", "10000"), ("7500", "1000"));
        form.remove("mindiff_xmr-solo_3082");
        assert_eq!(
            set_difficulties(&mut added, "monero", Family::Cryptonote, &form).unwrap(),
            ["Pool xmr-solo, port 3082 : départ 25000 → 60000."]
        );
        assert!(added.pools[0]["ports"]["3082"].get("varDiff").is_none());
    }

    #[test]
    fn a_pool_present_twice_is_refused() {
        let mut base = json!({"pools": [{"id": "ltc-solo", "enabled": false}]});
        assert!(merge_added(&mut base, &[json!({"id": "ltc-solo"})]).is_err());
    }

    // ------------------------------------------------------------ Kaspa family

    const KASPA_COINS: &str = r#"{
        "kaspa":{"name":"Kaspa","symbol":"KAS","family":"kaspa","addressBech32Prefix":"kaspa",
                 "addressBech32PrefixDevnet":"kaspadev","addressBech32PrefixSimnet":"kaspasim",
                 "addressBech32PrefixTestnet":"kaspatest"},
        "karlsencoin":{"name":"Karlsencoin","symbol":"KLS","family":"kaspa","addressBech32Prefix":"karlsen",
                 "addressBech32PrefixDevnet":"karlsendev","addressBech32PrefixSimnet":"karlsensim",
                 "addressBech32PrefixTestnet":"karlsentest"},
        "halfdefined":{"name":"Half","symbol":"HLF","family":"kaspa","addressBech32Prefix":"half"}}"#;

    const KASPA_POOL: &str =
        "kaspasim:qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9weva";
    const KASPA_FEE: &str =
        "kaspasim:qrsunuxfup0mvj2wfmqjarleucdjvyn4q3553zgv6q7tcjyjemtnslcq8qy75";

    fn kaspa_node() -> NodeAccess {
        NodeAccess {
            host: "10.0.0.9".into(),
            port: 16110,
            wallet: Some(crate::nodes::WalletAccess {
                host: "10.0.0.9".into(),
                port: 8082,
                password: Some("wallet secret".into()),
            }),
            ..Default::default()
        }
    }

    fn kaspa_form(coin: &str) -> HashMap<String, String> {
        form(&[
            ("coin", coin),
            ("address", KASPA_POOL),
            ("fee_percent", "1"),
            ("fee_address", KASPA_FEE),
            ("listen", "*"),
            ("solo", "on"),
            ("solo_port", "3172"),
            ("solo_diff", "256"),
            ("solo_mindiff", "128"),
            ("solo_minpay", "1"),
            ("pplns", "on"),
            ("pplns_port", "3182"),
            ("pplns_diff", "4"),
            ("pplns_mindiff", "2"),
            ("pplns_minpay", "1"),
            ("pplns_factor", "0,5"),
        ])
    }

    #[test]
    fn kaspa_family_coins_carry_their_address_prefixes() {
        let defs = parse_coin_defs(KASPA_COINS).unwrap();
        assert_eq!(defs.keys().collect::<Vec<_>>(), ["karlsencoin", "kaspa"]);
        assert_eq!(defs["kaspa"].family, Family::Kaspa);
        assert_eq!(defs["kaspa"].listed_as, "kaspa");
        let prefixes = defs["karlsencoin"].prefixes.as_ref().unwrap();
        assert_eq!(prefixes.of_network("mainnet"), "karlsen");
        assert_eq!(prefixes.of_network("testnet"), "karlsentest");
        assert_eq!(super::tests::defs()["bitcoin"].prefixes, None);
        assert_eq!(pool_prefix(&defs, "kaspa"), "kas");
    }

    #[test]
    fn a_kaspa_form_gives_the_layout_of_the_forks_example() {
        let defs = parse_coin_defs(KASPA_COINS).unwrap();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&kaspa_form("kaspa"), &defs, &empty, kaspa_node()).unwrap();
        assert_eq!(new.family, Family::Kaspa);
        assert_eq!(
            new.services,
            Some(("protowire.RPC".into(), "kaspawalletd.kaspawalletd".into()))
        );
        let pools = build_pools(&new, &pool_prefix(&defs, "kaspa"));
        assert_eq!(pools.len(), 2);
        let (solo, pplns) = (&pools[0], &pools[1]);
        assert_eq!(solo["id"], "kas-solo");
        assert_eq!(pplns["id"], "kas-pplns");
        assert_eq!(pplns["coin"], "kaspa");
        assert_eq!(pplns["address"], KASPA_POOL);
        assert_eq!(
            pplns["rewardRecipients"],
            json!([{"address": KASPA_FEE, "percentage": 1.0}])
        );
        assert_eq!(
            pplns["protobufWalletRpcServiceName"],
            "kaspawalletd.kaspawalletd"
        );
        // Miningcore's own default is not written again.
        assert!(pplns.get("protobufDaemonRpcServiceName").is_none());
        assert_eq!(pplns["enableAsicBoost"], true);
        assert_eq!(pplns["blockRefreshInterval"], 0);
        assert_eq!(pplns["jobRebroadcastTimeout"], 0);
        assert_eq!(pplns["ports"]["3182"]["difficulty"], 4.0);
        assert_eq!(pplns["ports"]["3182"]["varDiff"]["minDiff"], 2.0);
        assert_eq!(solo["ports"]["3172"]["difficulty"], 256.0);
        // the node first, without login; then the wallet service
        assert_eq!(
            pplns["daemons"],
            json!([{"host": "10.0.0.9", "port": 16110},
                   {"host": "10.0.0.9", "port": 8082, "category": "wallet"}])
        );
        let payments = &pplns["paymentProcessing"];
        assert_eq!(payments["walletPassword"], "wallet secret");
        assert_eq!(payments["minimumPayment"], 1.0);
        assert_eq!(payments["versionEnablingMaxFee"], "v0.12.18-rc5");
        assert_eq!(payments["maxFee"], 200000);
        assert_eq!(payments["payoutScheme"], "PPLNS");
        assert_eq!(payments["payoutSchemeConfig"], json!({"factor": 0.5}));
        assert_eq!(solo["paymentProcessing"]["payoutScheme"], "SOLO");
        assert!(solo["paymentProcessing"]
            .get("payoutSchemeConfig")
            .is_none());
        assert!(solo.get("soloCoinbasePayout").is_none());
    }

    #[test]
    fn a_derived_kaspa_coin_keeps_its_own_service_names_and_no_kaspa_fee_setting() {
        let defs = parse_coin_defs(KASPA_COINS).unwrap();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let mut form = kaspa_form("karlsencoin");
        form.insert("node_service".into(), "karlsenwire.RPC".into());
        form.insert(
            "wallet_service".into(),
            "karlsenwalletd.karlsenwalletd".into(),
        );
        let new = from_form(&form, &defs, &empty, kaspa_node()).unwrap();
        let pools = build_pools(&new, &pool_prefix(&defs, "karlsencoin"));
        assert_eq!(pools[0]["id"], "kls-solo");
        assert_eq!(pools[0]["protobufDaemonRpcServiceName"], "karlsenwire.RPC");
        assert_eq!(
            pools[0]["protobufWalletRpcServiceName"],
            "karlsenwalletd.karlsenwalletd"
        );
        // The ceiling on the fee is tied to a version of Kaspa's own wallet service.
        assert!(pools[0]["paymentProcessing"]
            .get("versionEnablingMaxFee")
            .is_none());
        assert!(pools[0]["paymentProcessing"].get("maxFee").is_none());
    }

    #[test]
    fn a_kaspa_form_is_checked() {
        let defs = parse_coin_defs(KASPA_COINS).unwrap();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let refused = |key: &str, value: &str| {
            let mut form = kaspa_form("kaspa");
            form.insert(key.into(), value.into());
            from_form(&form, &defs, &empty, kaspa_node()).is_err()
        };
        assert!(refused(
            "address",
            "qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9weva"
        ));
        assert!(refused(
            "address",
            "kaspasim:qrd9 shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nq"
        ));
        assert!(refused("fee_address", "kaspasim:abc"));
        assert!(refused("node_service", "proto wire"));
        assert!(refused("wallet_service", "a/b"));
        assert!(refused("direct_solo", "on"));
        // An address of the Bitcoin family has no prefix: refused here, accepted there.
        assert!(refused("address", "LcHK4xKb9TUxzQ1m2A3b4C5d6E7f8G9hJk"));
        // A node access without wallet service is not a Kaspa access.
        assert!(from_form(&kaspa_form("kaspa"), &defs, &empty, node()).is_err());
        // And an address with a prefix is not a Bitcoin-family address.
        let mut bitcoin = ok_form();
        bitcoin.insert("address".into(), KASPA_POOL.into());
        assert!(from_form(&bitcoin, &super::tests::defs(), &empty, node()).is_err());
    }

    fn equihash_defs() -> BTreeMap<String, CoinDef> {
        parse_coin_defs(
            r#"{"zcash":{"name":"ZCash","symbol":"ZEC","family":"equihash","usesZCashAddressFormat":true},
                "bitcoin-gold":{"name":"Bitcoin Gold","symbol":"BTG","family":"equihash","useBitcoinPayoutHandler":true},
                "veruscoin":{"name":"Verus","symbol":"VRSC","family":"equihash"}}"#,
        )
        .unwrap()
    }

    fn zcash_form() -> HashMap<String, String> {
        let mut f = ok_form();
        f.insert("coin".into(), "zcash".into());
        f.insert(
            "address".into(),
            "t1Kv8Y1QxwRkZLSq8Df6aTqPBhqLmSBe7Lp".into(),
        );
        f.insert(
            "fee_address".into(),
            "t1XVXWCvpMgBvUaed4XDqWtgQgJSu1Ghz7F".into(),
        );
        f.insert(
            "shielded_address".into(),
            "zs1z7rejlpsa98s2rrrfkwmaxu53e4ue0ulcrw0h4x5g8jl04tak0d3mm47vdtahatqrlkngh9sly".into(),
        );
        f
    }

    #[test]
    fn equihash_coins_are_reached_like_bitcoin_and_only_some_need_a_shielded_address() {
        let all = equihash_defs();
        for coin in ["zcash", "bitcoin-gold", "veruscoin"] {
            assert_eq!(all[coin].family, Family::Bitcoin, "{coin}");
            assert_eq!(all[coin].listed_as, "equihash", "{coin}");
        }
        assert!(all["zcash"].shielded);
        assert!(!all["bitcoin-gold"].shielded);
        assert!(!all["veruscoin"].shielded);
        assert!(!defs()["bitcoin"].shielded);
    }

    #[test]
    fn a_zcash_form_gives_the_layout_of_the_forks_example() {
        let all = equihash_defs();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&zcash_form(), &all, &empty, node()).unwrap();
        let pools = build_pools(&new, &pool_prefix(&all, "zcash"));
        assert_eq!(pools.len(), 2);
        for pool in &pools {
            assert_eq!(pool["coin"], "zcash");
            assert_eq!(pool["z-address"], zcash_form()["shielded_address"].as_str());
            assert_eq!(pool["blockRefreshInterval"], 500);
            assert_eq!(pool["daemons"][0]["user"], "u");
        }
        assert_eq!(pools[0]["id"], "zec-solo");
        assert_eq!(pools[1]["id"], "zec-pplns");
    }

    #[test]
    fn the_shielded_address_is_required_where_miningcore_requires_it_and_ignored_elsewhere() {
        let all = equihash_defs();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let mut missing = zcash_form();
        missing.remove("shielded_address");
        assert!(from_form(&missing, &all, &empty, node()).is_err());
        for bad in [
            "",
            "zs1short",
            "zs1 with spaces aaaaaaaaaaaaaaaaaaaaaaa",
            "zs1\"aaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            let mut f = zcash_form();
            f.insert("shielded_address".into(), bad.into());
            assert!(from_form(&f, &all, &empty, node()).is_err(), "{bad}");
        }
        // Bitcoin Gold: no shielded address in its pools, even if one is typed.
        let mut gold = zcash_form();
        gold.insert("coin".into(), "bitcoin-gold".into());
        gold.insert(
            "address".into(),
            "GJjz2Du9BoJQ3CPcoyVTHUJZSj62i1693U".into(),
        );
        gold.insert(
            "fee_address".into(),
            "GK18bp4UzC6wqYKKNLkaJ3hzQazTc3TWBw".into(),
        );
        let new = from_form(&gold, &all, &empty, node()).unwrap();
        assert!(new.shielded_address.is_none());
        for pool in build_pools(&new, &pool_prefix(&all, "bitcoin-gold")) {
            assert!(pool.get("z-address").is_none());
            assert!(pool["blockRefreshInterval"] != 500);
        }
    }

    const ZMR_COINS: &str = r#"{"zecnero":{"name":"Zecnero","symbol":"ZMR","family":"zecnero"},
            "monero":{"name":"Monero","symbol":"XMR","family":"cryptonote"}}"#;
    const ZMR_POOL: &str =
        "nu1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqpool";
    const ZMR_FEE: &str =
        "nu1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqfee";
    const ZMR_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn zecnero_node() -> NodeAccess {
        NodeAccess {
            host: "192.168.0.40".into(),
            port: 8732,
            wallet: Some(crate::nodes::WalletAccess {
                host: "192.168.0.40".into(),
                port: 8735,
                password: Some(ZMR_TOKEN.into()),
            }),
            ..Default::default()
        }
    }

    fn zecnero_form() -> HashMap<String, String> {
        form(&[
            ("coin", "zecnero"),
            ("address", ZMR_POOL),
            ("fee_percent", "1"),
            ("fee_address", ZMR_FEE),
            ("listen", "*"),
            ("solo", "on"),
            ("solo_port", "3352"),
            ("solo_diff", "25000"),
            ("solo_mindiff", "10000"),
            ("solo_minpay", "0,5"),
            ("pplns", "on"),
            ("pplns_port", "3351"),
            ("pplns_diff", "7500"),
            ("pplns_mindiff", "1000"),
            ("pplns_minpay", "0,1"),
            ("pplns_factor", "2"),
        ])
    }

    #[test]
    fn a_zecnero_form_gives_the_layout_miningcore_documents() {
        let defs = parse_coin_defs(ZMR_COINS).unwrap();
        assert_eq!(defs["zecnero"].family, Family::Zecnero);
        assert_eq!(pool_prefix(&defs, "zecnero"), "zmr");
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&zecnero_form(), &defs, &empty, zecnero_node()).unwrap();
        let pools = build_pools(&new, "zmr");
        assert_eq!(pools.len(), 2);
        let (solo, pplns) = (&pools[0], &pools[1]);
        assert_eq!(solo["id"], "zmr-solo");
        assert_eq!(pplns["id"], "zmr-pplns");
        assert_eq!(pplns["coin"], "zecnero");
        assert_eq!(pplns["address"], ZMR_POOL);
        assert_eq!(pplns["randomXRealm"], "zmr");
        assert_eq!(solo["randomXRealm"], "zmr");
        assert_eq!(
            pplns["rewardRecipients"],
            json!([{"address": ZMR_FEE, "percentage": 1.0}])
        );
        // the node without login, then the wallet service with its token on its own entry
        assert_eq!(
            pplns["daemons"],
            json!([{"host": "192.168.0.40", "port": 8732},
                   {"host": "192.168.0.40", "port": 8735, "category": "wallet", "password": ZMR_TOKEN}])
        );
        let payments = &pplns["paymentProcessing"];
        assert_eq!(payments["minimumConfirmations"], 30);
        assert_eq!(payments["minimumPayment"], 0.1);
        assert_eq!(payments["payoutScheme"], "PPLNS");
        assert_eq!(payments["payoutSchemeConfig"], json!({"factor": 2.0}));
        assert!(payments.get("walletPassword").is_none());
        assert_eq!(solo["paymentProcessing"]["payoutScheme"], "SOLO");
        // solo keeps rewards in the pool wallet like PPLNS: no direct coinbase payout
        assert!(solo.get("soloCoinbasePayout").is_none());
        assert_eq!(pplns["ports"]["3351"]["difficulty"], 7500.0);
        assert_eq!(pplns["ports"]["3351"]["varDiff"]["minDiff"], 1000.0);
        assert_eq!(solo["ports"]["3352"]["difficulty"], 25000.0);
    }

    #[test]
    fn a_zecnero_form_is_checked() {
        let defs = parse_coin_defs(ZMR_COINS).unwrap();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let with = |name: &str, value: &str| {
            let mut f = zecnero_form();
            f.insert(name.to_string(), value.to_string());
            from_form(&f, &defs, &empty, zecnero_node())
        };
        assert!(with("address", ZMR_POOL).is_ok());
        // the mining address is transparent: it is not where the pool is paid
        assert!(with("address", "N1HRHZYKYbvooK4d7TkjV3ehuk6naCUu1eu").is_err());
        assert!(with("fee_address", "N1HRHZYKYbvooK4d7TkjV3ehuk6naCUu1eu").is_err());
        assert!(with("address", &ZMR_POOL.to_uppercase()).is_err());
        // the Monero family's difficulty rules: whole numbers from 1
        assert!(with("pplns_diff", "7500,5").is_err());
        assert!(with("pplns_mindiff", "0,5").is_err());
        assert!(with("direct_solo", "on").is_err());
        // a wallet service is required
        let mut node = zecnero_node();
        node.wallet = None;
        assert!(from_form(&zecnero_form(), &defs, &empty, node).is_err());
    }

    #[test]
    fn zecnero_confirmations_are_read_and_set_never_under_twenty_one() {
        let defs = parse_coin_defs(ZMR_COINS).unwrap();
        let empty = Model::from_base(&json!({"pools": []})).unwrap();
        let new = from_form(&zecnero_form(), &defs, &empty, zecnero_node()).unwrap();
        let mut added = Added {
            pools: build_pools(&new, "zmr"),
            ..Default::default()
        };
        let typed =
            |v: &str| HashMap::from([(CREDIT_CONFIRMATIONS_FIELD.to_string(), v.to_string())]);
        assert_eq!(zecnero_confirmations(&added, "zecnero"), 30);
        // empty or unchanged: nothing to do
        assert_eq!(
            set_zecnero_confirmations(&mut added, "zecnero", &typed("")),
            Ok(None)
        );
        assert_eq!(
            set_zecnero_confirmations(&mut added, "zecnero", &typed("30")),
            Ok(None)
        );
        for refused in ["20", "6", "0", "abc", "21,5", "10001"] {
            assert!(
                set_zecnero_confirmations(&mut added, "zecnero", &typed(refused)).is_err(),
                "{refused}"
            );
        }
        assert_eq!(zecnero_confirmations(&added, "zecnero"), 30);
        let line = set_zecnero_confirmations(&mut added, "zecnero", &typed(" 21 "))
            .unwrap()
            .unwrap();
        assert!(line.contains("30 → 21"), "{line}");
        for pool in &added.pools {
            assert_eq!(pool["paymentProcessing"]["minimumConfirmations"], 21);
            // not the Bitcoin-family setting
            assert!(pool.get("minimumConfirmations").is_none());
            assert!(pool.get("creditImmatureRewards").is_none());
        }
    }
}
