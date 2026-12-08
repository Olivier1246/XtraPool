//! Coins added from the administration page.
//!
//! The reference Miningcore configuration stays read-only. The pools created here are kept
//! in a separate file and appended to the reference configuration each time the Miningcore
//! configuration is generated. Only coins of Miningcore's "bitcoin" family are offered:
//! that is the family whose pool layout was exercised on the lab.

use crate::nodes::{valid_host, AddressKind, NodeAccess};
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
}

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

/// Coins of the bitcoin family found in Miningcore's `coins.json`, by identifier.
pub fn parse_coin_defs(text: &str) -> Result<BTreeMap<String, CoinDef>, String> {
    let all: BTreeMap<String, Value> =
        serde_json::from_str(text).map_err(|e| format!("coins.json invalide : {e}"))?;
    let field = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(all
        .into_iter()
        .filter(|(_, v)| v.get("family").and_then(Value::as_str) == Some("bitcoin"))
        .filter_map(|(id, v)| {
            Some((
                id,
                CoinDef {
                    name: field(&v, "name")?,
                    symbol: field(&v, "symbol")?,
                },
            ))
        })
        .collect())
}

pub fn load_coin_defs(settings: &Settings) -> Result<BTreeMap<String, CoinDef>, String> {
    let text = std::fs::read_to_string(&settings.coins_file)
        .map_err(|e| format!("lecture de {} : {e}", settings.coins_file))?;
    parse_coin_defs(&text)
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
}

fn number(form: &HashMap<String, String>, name: &str, label: &str) -> Result<f64, String> {
    let raw = form.get(name).map(|v| v.trim()).unwrap_or_default();
    raw.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or(format!("{label} : nombre attendu."))
}

fn valid_address(address: &str) -> bool {
    (20..=110).contains(&address.len()) && address.chars().all(|c| c.is_ascii_alphanumeric())
}

fn mode(form: &HashMap<String, String>, prefix: &str, label: &str) -> Result<Option<Mode>, String> {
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
    if difficulty <= 0.0 || min_difficulty <= 0.0 || min_difficulty > difficulty {
        return Err(format!(
            "{label} : les difficultés doivent être positives, la minimale au plus égale à celle de départ."
        ));
    }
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
    defs.get(&coin)
        .ok_or("Monnaie inconnue de Miningcore, ou d'une famille non prise en charge ici.")?;
    if model.coins.contains(&coin) {
        return Err("Cette monnaie est déjà déclarée.".into());
    }
    let address = field("address").to_string();
    if !valid_address(&address) {
        return Err("Adresse de la pool invalide.".into());
    }
    let fee_percent = number(form, "fee_percent", "Frais de la pool")?;
    if !(0.0..100.0).contains(&fee_percent) {
        return Err("Frais de la pool : de 0 à moins de 100 %.".into());
    }
    let fee_address = match field("fee_address") {
        "" if fee_percent > 0.0 => {
            return Err("Adresse des frais requise quand les frais ne sont pas nuls.".into())
        }
        "" => None,
        a if valid_address(a) => Some(a.to_string()),
        _ => return Err("Adresse des frais invalide.".into()),
    };
    let listen = field("listen").to_string();
    if listen != "*" && !valid_host(&listen) {
        return Err("Adresse d'écoute invalide : « * » ou une adresse de ce serveur.".into());
    }
    let solo = mode(form, "solo", "Solo")?;
    let pplns = mode(form, "pplns", "PPLNS")?;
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
    let prefix = pool_prefix(defs, &coin);
    for id in [format!("{prefix}-solo"), format!("{prefix}-pplns")] {
        if model.pools.iter().any(|p| p.id == id) {
            return Err(format!("Une pool « {id} » existe déjà."));
        }
    }
    Ok(NewCoin {
        coin,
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
    })
}

fn pool(new: &NewCoin, id: &str, scheme: &str, mode: &Mode) -> Value {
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
    let recipients = match &new.fee_address {
        Some(address) if new.fee_percent > 0.0 => {
            json!([{"address": address, "percentage": new.fee_percent}])
        }
        _ => json!([]),
    };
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
        pools.push(pool(new, &format!("{prefix}-solo"), "SOLO", mode));
    }
    if let Some(mode) = &new.pplns {
        pools.push(pool(new, &format!("{prefix}-pplns"), "PPLNS", mode));
    }
    pools
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs() -> BTreeMap<String, CoinDef> {
        parse_coin_defs(
            r#"{"bitcoin":{"name":"Bitcoin","symbol":"BTC","family":"bitcoin"},
                "litecoin":{"name":"Litecoin","symbol":"LTC","family":"bitcoin"},
                "monero":{"name":"Monero","symbol":"XMR","family":"cryptonote"}}"#,
        )
        .unwrap()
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
        }
    }

    #[test]
    fn only_the_bitcoin_family_is_offered() {
        let defs = defs();
        assert_eq!(defs.keys().collect::<Vec<_>>(), ["bitcoin", "litecoin"]);
        assert_eq!(defs["litecoin"].symbol, "LTC");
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
    fn a_pool_present_twice_is_refused() {
        let mut base = json!({"pools": [{"id": "ltc-solo", "enabled": false}]});
        assert!(merge_added(&mut base, &[json!({"id": "ltc-solo"})]).is_err());
    }
}
