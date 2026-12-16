//! Encrypted mining ports.
//!
//! Miningcore encrypts a mining port by itself when the port carries `tls` and the path
//! of a PKCS#12 file (certificate and private key). The certificate is a private,
//! long-lived one made by the installation script next to the configuration Miningcore
//! reads. An encrypted port is the twin of a clear one: same settings, port number
//! 20000 higher (3333 -> 23333). The clear ports stay open.

use crate::coins::Added;
use crate::ops::Settings;
use serde_json::{json, Value};
use std::path::Path;

/// Added to the number of a clear port to get its encrypted twin.
pub const PORT_OFFSET: u32 = 20_000;

/// The PKCS#12 file Miningcore reads: next to its configuration unless set otherwise.
pub fn pfx_path(settings: &Settings) -> String {
    match &settings.stratum_tls_pfx {
        Some(path) => path.clone(),
        None => Path::new(&settings.miningcore_config)
            .with_file_name("stratum-tls.pfx")
            .to_string_lossy()
            .into_owned(),
    }
}

/// Whether the certificate is there. Without it Miningcore would refuse to start.
pub fn available(settings: &Settings) -> bool {
    Path::new(&pfx_path(settings)).is_file()
}

/// SHA-256 fingerprint of the certificate, written by the installation script next to
/// it: 64 lowercase hexadecimal characters, what `xmrig --tls-fingerprint` takes.
pub fn fingerprint(settings: &Settings) -> Option<String> {
    let path = Path::new(&pfx_path(settings)).with_extension("fingerprint");
    let text = std::fs::read_to_string(path).ok()?;
    let hex: String = text
        .trim()
        .chars()
        .filter(|c| *c != ':')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

fn is_pool_of(pool: &Value, coin: &str) -> bool {
    pool.get("coin").and_then(Value::as_str) == Some(coin)
}

/// True for a port Miningcore encrypts.
pub fn is_tls(port: &Value) -> bool {
    port.get("tls").and_then(Value::as_bool) == Some(true)
}

/// (pool, clear port, encrypted port) for every encrypted port of `coin`.
pub fn ports(added: &Added, coin: &str) -> Vec<(String, u32, u32)> {
    let mut out = Vec::new();
    for pool in added.pools.iter().filter(|p| is_pool_of(p, coin)) {
        let id = pool.get("id").and_then(Value::as_str).unwrap_or_default();
        let Some(ports) = pool.get("ports").and_then(Value::as_object) else {
            continue;
        };
        for (number, settings) in ports {
            if let (true, Ok(n)) = (is_tls(settings), number.parse::<u32>()) {
                out.push((id.to_string(), n.saturating_sub(PORT_OFFSET), n));
            }
        }
    }
    out
}

pub fn enabled(added: &Added, coin: &str) -> bool {
    !ports(added, coin).is_empty()
}

/// The certificate the encrypted ports of `coin` use now, if it has any.
fn pfx_in_place(added: &Added, coin: &str) -> Option<String> {
    added
        .pools
        .iter()
        .filter(|p| is_pool_of(p, coin))
        .filter_map(|p| p.get("ports").and_then(Value::as_object))
        .flat_map(|ports| ports.values())
        .filter(|port| is_tls(port))
        .find_map(|port| port.get("tlsPfxFile").and_then(Value::as_str))
        .map(str::to_string)
}

/// Opens (`pfx` given) or closes (`None`) the encrypted ports of `coin`. Every encrypted
/// port is rebuilt from its clear twin, so that both always carry the same difficulties.
/// `used` lists the ports of all pools, (pool, port): an encrypted port must not take
/// one of them. Returns one line per port opened or closed.
pub fn set(
    added: &mut Added,
    coin: &str,
    pfx: Option<&str>,
    used: &[(String, u16)],
) -> Result<Vec<String>, String> {
    let before = ports(added, coin);
    let mine: Vec<u32> = before.iter().map(|(_, _, tls)| *tls).collect();
    let mut planned: Vec<u32> = Vec::new();
    for pool in added.pools.iter_mut().filter(|p| is_pool_of(p, coin)) {
        let id = pool
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let Some(ports) = pool.get_mut("ports").and_then(Value::as_object_mut) else {
            continue;
        };
        ports.retain(|_, settings| !is_tls(settings));
        let Some(pfx) = pfx else { continue };
        let clear: Vec<(String, Value)> =
            ports.iter().map(|(n, s)| (n.clone(), s.clone())).collect();
        for (number, settings) in clear {
            let Ok(n) = number.parse::<u32>() else {
                continue;
            };
            let twin = n + PORT_OFFSET;
            if twin > 65_535 {
                return Err(format!(
                    "Pool {id} : le port {n} n'a pas de jumeau chiffré possible ({twin} dépasse 65535)."
                ));
            }
            let taken = used
                .iter()
                .any(|(_, port)| u32::from(*port) == twin && !mine.contains(&twin))
                || ports.contains_key(&twin.to_string())
                || planned.contains(&twin);
            if taken {
                return Err(format!(
                    "Pool {id} : le port chiffré {twin} (jumeau du port {n}) est déjà pris par une pool."
                ));
            }
            planned.push(twin);
            let mut encrypted = settings;
            encrypted["tls"] = json!(true);
            encrypted["tlsPfxFile"] = json!(pfx);
            if let Some(name) = encrypted.get("name").and_then(Value::as_str) {
                encrypted["name"] = json!(format!("{name} TLS"));
            }
            ports.insert(twin.to_string(), encrypted);
        }
    }
    let after = ports(added, coin);
    let mut lines = Vec::new();
    for (pool, clear, tls) in &after {
        if !before.contains(&(pool.clone(), *clear, *tls)) {
            lines.push(format!(
                "Pool {pool} : port chiffré {tls} ouvert (jumeau du port {clear})."
            ));
        }
    }
    for (pool, clear, tls) in &before {
        if !after.contains(&(pool.clone(), *clear, *tls)) {
            lines.push(format!(
                "Pool {pool} : port chiffré {tls} fermé (jumeau du port {clear})."
            ));
        }
    }
    Ok(lines)
}

/// After a change to the clear ports of `coin`: its encrypted ports, if it has any, are
/// rebuilt from them with the certificate already in use.
pub fn mirror(added: &mut Added, coin: &str, used: &[(String, u16)]) -> Result<(), String> {
    match pfx_in_place(added, coin) {
        Some(pfx) => set(added, coin, Some(&pfx), used).map(|_| ()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PFX: &str = "/var/lib/xtrapool-admin/miningcore/stratum-tls.pfx";

    fn added() -> Added {
        Added {
            pools: vec![
                json!({"id": "btc-pplns", "coin": "bitcoin", "ports": {
                    "3333": {"listenAddress": "*", "difficulty": 10000.0, "name": "BTC-PPLNS",
                             "varDiff": {"minDiff": 1000.0, "targetTime": 15}}}}),
                json!({"id": "btc-solo", "coin": "bitcoin", "ports": {
                    "3334": {"listenAddress": "*", "difficulty": 10000.0, "name": "BTC-SOLO"}}}),
                json!({"id": "zmr-pplns", "coin": "zecnero", "ports": {
                    "3339": {"listenAddress": "*", "difficulty": 10000.0, "name": "ZMR-PPLNS"}}}),
            ],
            ..Default::default()
        }
    }

    fn used(added: &Added) -> Vec<(String, u16)> {
        let mut out = Vec::new();
        for pool in &added.pools {
            for port in pool["ports"].as_object().unwrap().keys() {
                out.push((
                    pool["id"].as_str().unwrap().to_string(),
                    port.parse().unwrap(),
                ));
            }
        }
        out
    }

    #[test]
    fn opening_adds_a_twin_twenty_thousand_higher_with_the_same_settings() {
        let mut a = added();
        let u = used(&a);
        let lines = set(&mut a, "bitcoin", Some(PFX), &u).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].contains("23333") && lines[0].contains("3333"),
            "{lines:?}"
        );
        assert_eq!(
            ports(&a, "bitcoin"),
            vec![
                ("btc-pplns".to_string(), 3333, 23333),
                ("btc-solo".to_string(), 3334, 23334)
            ]
        );
        let (clear, twin) = (&a.pools[0]["ports"]["3333"], &a.pools[0]["ports"]["23333"]);
        assert_eq!(twin["tls"], true);
        assert_eq!(twin["tlsPfxFile"], PFX);
        assert_eq!(twin["name"], "BTC-PPLNS TLS");
        assert_eq!(twin["difficulty"], clear["difficulty"]);
        assert_eq!(twin["varDiff"], clear["varDiff"]);
        assert_eq!(twin["listenAddress"], clear["listenAddress"]);
        // the clear port is left as it was, and the other coin is not touched
        assert!(clear.get("tls").is_none() && clear.get("tlsPfxFile").is_none());
        assert_eq!(a.pools[2], added().pools[2]);
        assert!(enabled(&a, "bitcoin") && !enabled(&a, "zecnero"));
    }

    #[test]
    fn opening_twice_changes_nothing_and_closing_removes_only_the_twins() {
        let mut a = added();
        let u = used(&a);
        set(&mut a, "bitcoin", Some(PFX), &u).unwrap();
        let once = a.clone();
        assert_eq!(
            set(&mut a, "bitcoin", Some(PFX), &used(&once)).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(a, once);
        let lines = set(&mut a, "bitcoin", None, &used(&once)).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.contains("fermé")), "{lines:?}");
        assert_eq!(a, added());
        assert_eq!(
            set(&mut a, "bitcoin", None, &u).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_twin_never_takes_a_port_in_use_or_out_of_range() {
        let mut a = added();
        a.pools.push(
            json!({"id": "xmr-solo", "coin": "monero", "ports": {"23339": {"difficulty": 1.0}}}),
        );
        let u = used(&a);
        let before = a.clone();
        let refused = set(&mut a, "zecnero", Some(PFX), &u).unwrap_err();
        assert!(refused.contains("23339"), "{refused}");
        a = before;
        a.pools
            .push(json!({"id": "far", "coin": "farcoin", "ports": {"45536": {"difficulty": 1.0}}}));
        let u = used(&a);
        let refused = set(&mut a, "farcoin", Some(PFX), &u).unwrap_err();
        assert!(refused.contains("65535"), "{refused}");
        a.pools.pop();
        a.pools.push(
            json!({"id": "edge", "coin": "edgecoin", "ports": {"45535": {"difficulty": 1.0}}}),
        );
        let u = used(&a);
        set(&mut a, "edgecoin", Some(PFX), &u).unwrap();
        assert_eq!(
            ports(&a, "edgecoin"),
            vec![("edge".to_string(), 45535, 65535)]
        );
    }

    #[test]
    fn the_twins_follow_a_change_of_their_clear_port() {
        let mut a = added();
        let u = used(&a);
        set(&mut a, "bitcoin", Some(PFX), &u).unwrap();
        a.pools[0]["ports"]["3333"]["difficulty"] = json!(50000.0);
        a.pools[0]["ports"]["3333"]["varDiff"]["minDiff"] = json!(5000.0);
        let u = used(&a);
        mirror(&mut a, "bitcoin", &u).unwrap();
        assert_eq!(a.pools[0]["ports"]["23333"]["difficulty"], 50000.0);
        assert_eq!(a.pools[0]["ports"]["23333"]["varDiff"]["minDiff"], 5000.0);
        assert_eq!(a.pools[0]["ports"]["23333"]["tlsPfxFile"], PFX);
        // a coin without encrypted ports gets none from a mirror
        let before = a.pools[2].clone();
        mirror(&mut a, "zecnero", &u).unwrap();
        assert_eq!(a.pools[2], before);
    }
}
