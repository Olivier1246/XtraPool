//! Pure rules: how the state of each coin turns into a Miningcore configuration.
//!
//! Nothing in this module touches the disk, the network or the clock, so every
//! rule can be unit-tested. The rules themselves were established by running
//! Miningcore (NINJAK1DD fork, v0.4.0-rc.3) on regtest chains:
//!
//! * there is no runtime switch: a pool is turned off in the configuration file
//!   and Miningcore is restarted;
//! * `enableInternalStratum: false` closes the mining port while block maturity
//!   tracking and payouts keep running;
//! * `enabled: false` turns the pool off completely;
//! * a direct-coinbase Bitcoin SOLO pool refuses to start without Stratum;
//! * Miningcore refuses to start when no pool is enabled.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// What the operator wants for one coin.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoinState {
    /// Mining open, coin listed publicly.
    On,
    /// Mining stopped and coin hidden, but pending rewards are still paid out.
    Drain,
    /// Coin fully disabled.
    Off,
}

impl CoinState {
    pub fn label_fr(self) -> &'static str {
        match self {
            CoinState::On => "active",
            CoinState::Drain => "en extinction",
            CoinState::Off => "éteinte",
        }
    }
}

/// One pool of the operator-maintained base configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct PoolInfo {
    pub id: String,
    pub coin: String,
    /// `paymentProcessing.payoutScheme`, upper-cased (SOLO, PPLNS, ...).
    pub scheme: String,
    /// Bitcoin SOLO paying the miner inside the block: the pool never owes anything.
    pub direct_solo: bool,
    /// Whether the base configuration gives this pool its own Stratum ports.
    pub has_stratum: bool,
    /// For a merged-mining parent: the auxiliary pool it feeds.
    pub merged_aux: Option<String>,
    /// For a merged-mining parent: the password key miners use to give their
    /// auxiliary-coin address (`doge` gives `doge=ADDRESS`).
    pub merged_param: Option<String>,
    /// (listen address, port) pairs declared for this pool.
    pub ports: Vec<(String, u16)>,
    /// `paymentProcessing.minimumPayment`, kept as written in the file.
    pub min_payment: String,
}

/// The managed pools and the coins they belong to, in file order.
#[derive(Clone, Debug)]
pub struct Model {
    pub pools: Vec<PoolInfo>,
    pub coins: Vec<String>,
    /// Display names of the coins added from the administration page.
    pub labels: BTreeMap<String, String>,
}

/// What Miningcore must expose once a generated configuration is running.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Expected {
    pub enabled_pools: Vec<String>,
    pub stratum_ports: Vec<(String, u16)>,
}

fn str_field<'a>(pool: &'a Value, key: &str) -> Option<&'a str> {
    pool.get(key).and_then(Value::as_str)
}

impl Model {
    /// Reads the pools of the base configuration. Pools the operator disabled in
    /// the base file are left alone: they are not managed and stay disabled.
    pub fn from_base(base: &Value) -> Result<Model, String> {
        let pools = base
            .get("pools")
            .and_then(Value::as_array)
            .ok_or("la configuration de base n'a pas de tableau « pools »")?;
        let mut out = Vec::new();
        let mut coins: Vec<String> = Vec::new();
        for pool in pools {
            if pool.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let id = str_field(pool, "id")
                .ok_or("une pool n'a pas d'« id »")?
                .to_string();
            let coin = str_field(pool, "coin")
                .ok_or_else(|| format!("la pool {id} n'a pas de champ « coin »"))?
                .to_string();
            let payment = pool.get("paymentProcessing");
            let scheme = payment
                .and_then(|p| p.get("payoutScheme"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_uppercase();
            let direct_solo = coin == "bitcoin"
                && scheme == "SOLO"
                && pool.get("soloCoinbasePayout").and_then(Value::as_bool) != Some(false);
            let has_stratum =
                pool.get("enableInternalStratum").and_then(Value::as_bool) != Some(false);
            let merged_aux = pool
                .get("mergedMining")
                .filter(|m| m.get("enabled").and_then(Value::as_bool) == Some(true))
                .and_then(|m| m.get("auxPoolId"))
                .and_then(Value::as_str)
                .map(str::to_string);
            // Miningcore trims this setting and falls back to "doge" when it is blank.
            let merged_param = merged_aux.as_ref().map(|_| {
                pool.get("mergedMining")
                    .and_then(|m| m.get("addressParameter"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("doge")
                    .to_string()
            });
            let mut ports = Vec::new();
            if let Some(map) = pool.get("ports").and_then(Value::as_object) {
                for (key, port) in map {
                    let number: u16 = key
                        .parse()
                        .map_err(|_| format!("port invalide « {key} » pour la pool {id}"))?;
                    let listen = port
                        .get("listenAddress")
                        .and_then(Value::as_str)
                        .unwrap_or("*")
                        .to_string();
                    ports.push((listen, number));
                }
            }
            let min_payment = payment
                .and_then(|p| p.get("minimumPayment"))
                .map(|v| v.to_string())
                .unwrap_or_else(|| "0".to_string());
            if !coins.contains(&coin) {
                coins.push(coin.clone());
            }
            out.push(PoolInfo {
                id,
                coin,
                scheme,
                direct_solo,
                has_stratum,
                merged_aux,
                merged_param,
                ports,
                min_payment,
            });
        }
        for pool in &out {
            if let Some(aux) = &pool.merged_aux {
                if !out.iter().any(|p| &p.id == aux) {
                    return Err(format!(
                        "la pool {} référence la pool auxiliaire {aux}, absente ou désactivée dans la base",
                        pool.id
                    ));
                }
            }
        }
        Ok(Model {
            pools: out,
            coins,
            labels: BTreeMap::new(),
        })
    }

    pub fn pools_of<'a>(&'a self, coin: &'a str) -> impl Iterator<Item = &'a PoolInfo> + 'a {
        self.pools.iter().filter(move |p| p.coin == coin)
    }

    /// True when the pool holds miners' rewards for at least one pool of this coin.
    pub fn has_custodial(&self, coin: &str) -> bool {
        self.pools_of(coin).any(|p| !p.direct_solo)
    }

    fn coin_of(&self, pool_id: &str) -> Option<&str> {
        self.pools
            .iter()
            .find(|p| p.id == pool_id)
            .map(|p| p.coin.as_str())
    }

    /// The merged-mining parent that feeds this pool, if any.
    pub fn parent_of(&self, pool_id: &str) -> Option<&PoolInfo> {
        self.pools
            .iter()
            .find(|p| p.merged_aux.as_deref() == Some(pool_id))
    }

    /// What one pool does under the given coin states.
    pub fn effective(
        &self,
        pool: &PoolInfo,
        states: &BTreeMap<String, CoinState>,
    ) -> Result<Effective, String> {
        let state_of = |coin: &str| {
            states
                .get(coin)
                .copied()
                .ok_or_else(|| format!("état manquant pour la monnaie {coin}"))
        };
        let state = state_of(&pool.coin)?;
        // Direct SOLO owes nothing after the block and cannot run without Stratum:
        // for that pool "drain" is the same as "off".
        let enabled = if pool.direct_solo {
            state == CoinState::On
        } else {
            state != CoinState::Off
        };
        let stratum = enabled && pool.has_stratum && state == CoinState::On;
        // Merged mining only while the parent and the auxiliary coin are both active.
        let merged = match &pool.merged_aux {
            Some(aux) => {
                let aux_coin = self.coin_of(aux).ok_or("pool auxiliaire inconnue")?;
                state == CoinState::On && state_of(aux_coin)? == CoinState::On
            }
            None => false,
        };
        Ok(Effective {
            enabled,
            stratum,
            merged,
        })
    }
}

/// Result of the rules for one pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effective {
    /// Pool present in the running configuration (mining and/or payouts).
    pub enabled: bool,
    /// Pool's own mining ports open.
    pub stratum: bool,
    /// Pool currently feeding its auxiliary pool through merged mining.
    pub merged: bool,
}

/// State of a coin after the operator submitted the form.
///
/// * ticked: the coin is active;
/// * unticked while active: mining stops, payouts go on (or the coin goes straight
///   off when the pool holds nothing for it);
/// * unticked while draining: off once nothing is left to pay, otherwise unchanged;
/// * unticked while off: unchanged.
pub fn next_state(
    prev: CoinState,
    ticked: bool,
    has_custodial: bool,
    drain_complete: bool,
) -> CoinState {
    if ticked {
        return CoinState::On;
    }
    match prev {
        CoinState::On if has_custodial => CoinState::Drain,
        CoinState::On => CoinState::Off,
        CoinState::Drain if drain_complete => CoinState::Off,
        CoinState::Drain => CoinState::Drain,
        CoinState::Off => CoinState::Off,
    }
}

/// Builds the Miningcore configuration for the given coin states.
pub fn generate(
    base: &Value,
    model: &Model,
    states: &BTreeMap<String, CoinState>,
) -> Result<(Value, Expected), String> {
    for coin in &model.coins {
        if !states.contains_key(coin) {
            return Err(format!("état manquant pour la monnaie {coin}"));
        }
    }
    let info: HashMap<&str, &PoolInfo> = model.pools.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut config = base.clone();
    let mut expected = Expected::default();
    let pools = config
        .get_mut("pools")
        .and_then(Value::as_array_mut)
        .ok_or("la configuration de base n'a pas de tableau « pools »")?;

    for pool in pools.iter_mut() {
        let Some(id) = pool.get("id").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        let Some(p) = info.get(id.as_str()) else {
            continue;
        }; // disabled in the base file: untouched
        let Effective {
            enabled,
            stratum,
            merged,
        } = model.effective(p, states)?;
        let object = pool
            .as_object_mut()
            .ok_or("une pool n'est pas un objet JSON")?;
        object.insert("enabled".into(), Value::Bool(enabled));
        object.insert("enableInternalStratum".into(), Value::Bool(stratum));
        if p.merged_aux.is_some() && !merged {
            object.shift_remove("mergedMining");
        }
        if enabled {
            expected.enabled_pools.push(id);
            if stratum {
                expected.stratum_ports.extend(p.ports.iter().cloned());
            }
        }
    }
    if expected.enabled_pools.is_empty() {
        return Err("aucune pool ne resterait activée : Miningcore refuserait de démarrer".into());
    }
    Ok((config, expected))
}

/// Removes `//` and `/* */` comments so a hand-written Miningcore file parses as JSON.
pub fn strip_json_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_string, mut escaped) = (false, false);
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for d in chars.by_ref() {
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Same shape as the six-pool configuration validated on regtest.
    fn base() -> Value {
        let pool = |id: &str, coin: &str, scheme: &str, port: u16, stratum: bool| {
            json!({
                "id": id, "enabled": true, "coin": coin, "enableInternalStratum": stratum,
                "ports": { port.to_string(): { "listenAddress": "127.0.0.1", "difficulty": 1 } },
                "paymentProcessing": { "enabled": true, "minimumPayment": 0.001, "payoutScheme": scheme }
            })
        };
        let mut ltc_solo = pool("ltc-solo", "litecoin", "SOLO", 3052, true);
        ltc_solo["mergedMining"] = json!({ "enabled": true, "auxPoolId": "doge-solo" });
        let mut ltc_pplns = pool("ltc-pplns", "litecoin", "PPLNS", 3062, true);
        ltc_pplns["mergedMining"] = json!({ "enabled": true, "auxPoolId": "doge-pplns" });
        let mut btc_solo = pool("btc-solo", "bitcoin", "SOLO", 3032, true);
        btc_solo["soloCoinbasePayout"] = json!(true);
        json!({
            "clusterName": "test",
            "pools": [
                btc_solo,
                pool("btc-pplns", "bitcoin", "PPLNS", 3042, true),
                ltc_solo,
                ltc_pplns,
                pool("doge-solo", "dogecoin", "SOLO", 3072, false),
                pool("doge-pplns", "dogecoin", "PPLNS", 3082, false),
            ]
        })
    }

    fn states(btc: CoinState, ltc: CoinState, doge: CoinState) -> BTreeMap<String, CoinState> {
        BTreeMap::from([
            ("bitcoin".to_string(), btc),
            ("litecoin".to_string(), ltc),
            ("dogecoin".to_string(), doge),
        ])
    }

    fn pool<'a>(config: &'a Value, id: &str) -> &'a Value {
        config["pools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap()
    }

    fn ports(expected: &Expected) -> Vec<u16> {
        expected.stratum_ports.iter().map(|(_, p)| *p).collect()
    }

    use CoinState::{Drain, Off, On};

    #[test]
    fn model_reads_coins_and_pool_kinds() {
        let model = Model::from_base(&base()).unwrap();
        assert_eq!(model.coins, ["bitcoin", "litecoin", "dogecoin"]);
        let by_id = |id: &str| model.pools.iter().find(|p| p.id == id).unwrap();
        assert!(by_id("btc-solo").direct_solo);
        assert!(!by_id("btc-pplns").direct_solo);
        assert!(
            !by_id("ltc-solo").direct_solo,
            "only Bitcoin SOLO pays in the block"
        );
        assert_eq!(by_id("ltc-pplns").merged_aux.as_deref(), Some("doge-pplns"));
        assert!(!by_id("doge-solo").has_stratum);
        assert_eq!(by_id("btc-pplns").min_payment, "0.001");
        assert_eq!(by_id("btc-pplns").scheme, "PPLNS");
        assert_eq!(
            by_id("ltc-pplns").merged_param.as_deref(),
            Some("doge"),
            "blank falls back to doge"
        );
        assert_eq!(by_id("btc-pplns").merged_param, None);
        assert_eq!(
            model.parent_of("doge-solo").map(|p| p.id.as_str()),
            Some("ltc-solo")
        );
        assert!(model.parent_of("btc-solo").is_none());
        assert!(model.has_custodial("bitcoin"));
    }

    #[test]
    fn all_on_keeps_the_base_layout() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let (config, expected) = generate(&b, &model, &states(On, On, On)).unwrap();
        assert_eq!(expected.enabled_pools.len(), 6);
        assert_eq!(ports(&expected), [3032, 3042, 3052, 3062]);
        assert_eq!(
            pool(&config, "ltc-solo")["mergedMining"]["auxPoolId"],
            "doge-solo"
        );
        assert_eq!(pool(&config, "doge-solo")["enableInternalStratum"], false);
    }

    #[test]
    fn drain_closes_stratum_but_keeps_payouts() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let (config, expected) = generate(&b, &model, &states(Drain, On, Drain)).unwrap();
        // Direct SOLO cannot run without Stratum: it goes off.
        assert_eq!(pool(&config, "btc-solo")["enabled"], false);
        // The custodial Bitcoin pool stays enabled with its port closed.
        assert_eq!(pool(&config, "btc-pplns")["enabled"], true);
        assert_eq!(pool(&config, "btc-pplns")["enableInternalStratum"], false);
        // Litecoin keeps mining, alone.
        assert!(pool(&config, "ltc-solo").get("mergedMining").is_none());
        assert!(pool(&config, "ltc-pplns").get("mergedMining").is_none());
        assert_eq!(pool(&config, "doge-pplns")["enabled"], true);
        assert_eq!(ports(&expected), [3052, 3062]);
        assert_eq!(
            expected.enabled_pools,
            [
                "btc-pplns",
                "ltc-solo",
                "ltc-pplns",
                "doge-solo",
                "doge-pplns"
            ]
        );
    }

    #[test]
    fn off_disables_every_pool_of_the_coin() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let (config, expected) = generate(&b, &model, &states(Off, On, Off)).unwrap();
        for id in ["btc-solo", "btc-pplns", "doge-solo", "doge-pplns"] {
            assert_eq!(pool(&config, id)["enabled"], false, "{id}");
            assert_eq!(pool(&config, id)["enableInternalStratum"], false, "{id}");
        }
        assert_eq!(expected.enabled_pools, ["ltc-solo", "ltc-pplns"]);
        assert_eq!(ports(&expected), [3052, 3062]);
    }

    #[test]
    fn litecoin_stopped_also_stops_dogecoin_mining() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let (config, expected) = generate(&b, &model, &states(Off, Drain, On)).unwrap();
        assert!(
            ports(&expected).is_empty(),
            "Dogecoin has no port of its own"
        );
        assert!(pool(&config, "ltc-pplns").get("mergedMining").is_none());
        assert_eq!(pool(&config, "doge-pplns")["enabled"], true);
        assert_eq!(pool(&config, "ltc-pplns")["enableInternalStratum"], false);
    }

    #[test]
    fn everything_off_is_refused() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        assert!(generate(&b, &model, &states(Off, Off, Off)).is_err());
    }

    #[test]
    fn missing_coin_state_is_refused() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let mut s = states(On, On, On);
        s.remove("dogecoin");
        assert!(generate(&b, &model, &s).is_err());
    }

    #[test]
    fn pools_disabled_in_the_base_file_are_not_managed() {
        let mut b = base();
        b["pools"][1]["enabled"] = json!(false); // btc-pplns
        let model = Model::from_base(&b).unwrap();
        assert!(!model.has_custodial("bitcoin"));
        let (config, expected) = generate(&b, &model, &states(On, On, On)).unwrap();
        assert_eq!(pool(&config, "btc-pplns")["enabled"], false);
        assert!(!expected.enabled_pools.contains(&"btc-pplns".to_string()));
    }

    #[test]
    fn dangling_auxiliary_pool_is_refused() {
        let mut b = base();
        b["pools"][4]["enabled"] = json!(false); // doge-solo, still referenced by ltc-solo
        assert!(Model::from_base(&b).is_err());
    }

    #[test]
    fn regenerating_from_the_base_is_stable() {
        let b = base();
        let model = Model::from_base(&b).unwrap();
        let (off, _) = generate(&b, &model, &states(Off, On, Off)).unwrap();
        let (on, _) = generate(&b, &model, &states(On, On, On)).unwrap();
        let (on_again, _) = generate(&b, &model, &states(On, On, On)).unwrap();
        assert_ne!(off, on);
        assert_eq!(on, on_again);
        assert_eq!(
            pool(&on, "ltc-solo")["mergedMining"]["auxPoolId"],
            "doge-solo"
        );
    }

    #[test]
    fn transitions() {
        assert_eq!(next_state(Off, true, true, false), On);
        assert_eq!(next_state(Drain, true, true, false), On);
        assert_eq!(next_state(On, false, true, false), Drain);
        assert_eq!(
            next_state(On, false, false, false),
            Off,
            "nothing held: straight off"
        );
        assert_eq!(next_state(Drain, false, true, false), Drain);
        assert_eq!(next_state(Drain, false, true, true), Off);
        assert_eq!(next_state(Off, false, true, true), Off);
    }

    #[test]
    fn comments_are_stripped_but_strings_are_kept() {
        let text = "{\n // note\n \"a\": \"http://x/y\", /* b */ \"c\": \"q\\\"//z\"\n}";
        let value: Value = serde_json::from_str(&strip_json_comments(text)).unwrap();
        assert_eq!(value["a"], "http://x/y");
        assert_eq!(value["c"], "q\"//z");
    }
}
