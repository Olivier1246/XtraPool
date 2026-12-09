//! Coins the operator defines himself.
//!
//! Miningcore reads its own list of coins (`coins.json`, next to its program), then every
//! file named by the `coinTemplates` setting of its configuration. A coin that is not in
//! Miningcore's list, but works like one that is, can therefore be declared in a file of
//! ours without touching Miningcore. That file holds exactly what Miningcore reads: one
//! definition per coin identifier.
//!
//! A definition is a copy of the technical settings of a coin of Miningcore's list (the
//! "model") under its own identity. Its proof-of-work algorithm can be replaced by another
//! one Miningcore has. Only the Bitcoin family is offered.

use crate::ops::{write_atomic, Settings};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;

/// What makes a definition this coin and not its model. Everything else is technical and
/// is copied from the model.
const IDENTITY_KEYS: &[&str] = &[
    "name",
    "canonicalName",
    "symbol",
    "family",
    "website",
    "github",
    "market",
    "markets",
    "twitter",
    "telegram",
    "discord",
    "explorer",
    "explorerBlockLink",
    "explorerBlockLinks",
    "explorerTxLink",
    "explorerAccountLink",
];

/// Algorithms Miningcore only accepts together with other settings of the definition
/// (`CoinTemplateLoader.ValidateOdoCryptContract` wants the activation heights of each
/// network). They cannot be given to, or taken away from, a model.
const TIED_ALGORITHMS: &[&str] = &["odocrypt"];

/// Hash algorithms the pool's own copy of Miningcore adds and that no coin of its list
/// uses: first version (`xtrapool-N`) that has them, and their names.
const ADDED_ALGORITHMS: &[(u32, &[&str])] = &[(1, &["quark", "c11", "nist5", "x15"])];

/// Largest share multiplier accepted; the values found in Miningcore's list go up to 65536.
const MAX_SHARE_MULTIPLIER: f64 = 4_294_967_296.0;

fn directory_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| ".".into())
}

/// The file of the operator's definitions: next to the configuration generated for
/// Miningcore, which Miningcore can read.
pub fn custom_path(settings: &Settings) -> String {
    match &settings.custom_coins_file {
        Some(path) => path.clone(),
        None => format!(
            "{}/coins.custom.json",
            directory_of(&settings.miningcore_config)
        ),
    }
}

fn parse_definitions(path: &str, text: &str) -> Result<Map<String, Value>, String> {
    let all: Map<String, Value> =
        serde_json::from_str(text).map_err(|e| format!("{path} invalide : {e}"))?;
    if let Some((id, _)) = all.iter().find(|(_, v)| !v.is_object()) {
        return Err(format!(
            "{path} invalide : la définition « {id} » n'est pas un objet"
        ));
    }
    Ok(all)
}

/// The operator's definitions (none when the file does not exist yet).
pub fn load_custom(settings: &Settings) -> Result<Map<String, Value>, String> {
    let path = custom_path(settings);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_definitions(&path, &text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(format!("lecture de {path} : {e}")),
    }
}

pub fn save_custom(settings: &Settings, definitions: &Map<String, Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(definitions).map_err(|e| e.to_string())?;
    write_atomic(&custom_path(settings), &(text + "\n"))
}

/// Miningcore's own list of coins, as written in its `coins.json`.
pub fn load_bundled(settings: &Settings) -> Result<Map<String, Value>, String> {
    let path = &settings.coins_file;
    let text = std::fs::read_to_string(path).map_err(|e| format!("lecture de {path} : {e}"))?;
    parse_definitions(path, &text)
}

/// Makes Miningcore read the operator's file when a pool of the configuration mines one of
/// its coins. Without such a pool the configuration is left exactly as it was: defining a
/// coin changes nothing for Miningcore until the coin is added.
pub fn attach_templates(base: &mut Value, path: &str, custom: &Map<String, Value>) {
    let used = base
        .get("pools")
        .and_then(Value::as_array)
        .map(|pools| {
            pools.iter().any(|pool| {
                pool.get("coin")
                    .and_then(Value::as_str)
                    .map(|coin| custom.contains_key(coin))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if !used {
        return;
    }
    let Some(object) = base.as_object_mut() else {
        return;
    };
    let files = object.entry("coinTemplates").or_insert_with(|| json!([]));
    if !files.is_array() {
        *files = json!([]);
    }
    if let Some(list) = files.as_array_mut() {
        if !list.iter().any(|file| file.as_str() == Some(path)) {
            list.push(json!(path));
        }
    }
}

/// Same, with the operator's file read from where the settings say.
pub fn attach(base: &mut Value, settings: &Settings) -> Result<(), String> {
    let custom = load_custom(settings)?;
    attach_templates(base, &custom_path(settings), &custom);
    Ok(())
}

/// Version of the pool's own copy of Miningcore (`xtrapool-N`), from the marker the
/// installation script leaves next to the program. `None` for any other Miningcore.
pub fn miningcore_version(settings: &Settings) -> Option<u32> {
    let marker = format!("{}/.xtrapool-source", directory_of(&settings.coins_file));
    let text = std::fs::read_to_string(marker).ok()?;
    parse_version(&text)
}

fn parse_version(marker: &str) -> Option<u32> {
    marker
        .split_whitespace()
        .last()?
        .strip_prefix("xtrapool-")?
        .parse()
        .ok()
}

fn str_of<'a>(definition: &'a Value, key: &str) -> &'a str {
    definition
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn hash_name(hasher: &Value) -> &str {
    str_of(hasher, "hash")
}

/// How an algorithm is shown and named in the form: `scrypt (1024, 1)`.
pub fn hasher_label(hasher: &Value) -> String {
    let name = hash_name(hasher);
    let args: Vec<String> = hasher
        .get("args")
        .and_then(Value::as_array)
        .map(|args| {
            args.iter()
                .map(|arg| match arg {
                    Value::Object(_) => hasher_label(arg),
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    if args.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({})", args.join(", "))
    }
}

/// The share multiplier of a definition, as text ("1" when it has none: Miningcore's default).
pub fn multiplier_label(definition: &Value) -> String {
    match definition.get("shareMultiplier") {
        Some(value) if !value.is_null() => value.to_string(),
        _ => "1".to_string(),
    }
}

/// True for a coin of Miningcore's list that can serve as a model.
pub fn is_model(definition: &Value) -> bool {
    str_of(definition, "family") == "bitcoin" && definition.get("headerHasher").is_some()
}

/// The settings a definition takes from its model, in the order of the model.
pub fn technical(definition: &Value) -> Vec<(&String, &Value)> {
    definition
        .as_object()
        .map(|object| {
            object
                .iter()
                .filter(|(key, _)| !IDENTITY_KEYS.iter().any(|k| k.eq_ignore_ascii_case(key)))
                .collect()
        })
        .unwrap_or_default()
}

/// A proof-of-work algorithm the form offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Algorithm {
    pub label: String,
    /// The `headerHasher` of a definition that uses it.
    pub hasher: Value,
    /// Coins of Miningcore's list that use it; none for an algorithm added by the pool's
    /// own copy of Miningcore.
    pub coins: Vec<String>,
    /// Share multipliers those coins carry, with the number of coins for each.
    pub multipliers: Vec<(String, usize)>,
}

/// Algorithms a definition can take: those the Bitcoin-family coins of Miningcore's list
/// use, written as they are there, and those the installed copy of Miningcore adds.
pub fn algorithms(bundled: &Map<String, Value>, version: Option<u32>) -> Vec<Algorithm> {
    let mut list: Vec<Algorithm> = Vec::new();
    for (id, definition) in bundled.iter().filter(|(_, d)| is_model(d)) {
        let hasher = &definition["headerHasher"];
        if TIED_ALGORITHMS.contains(&hash_name(hasher)) || hash_name(hasher).is_empty() {
            continue;
        }
        let label = hasher_label(hasher);
        let position = match list.iter().position(|a| a.label == label) {
            Some(position) => position,
            None => {
                list.push(Algorithm {
                    label,
                    hasher: hasher.clone(),
                    coins: Vec::new(),
                    multipliers: Vec::new(),
                });
                list.len() - 1
            }
        };
        let algorithm = &mut list[position];
        algorithm.coins.push(id.clone());
        let multiplier = multiplier_label(definition);
        match algorithm
            .multipliers
            .iter_mut()
            .find(|(m, _)| *m == multiplier)
        {
            Some((_, count)) => *count += 1,
            None => algorithm.multipliers.push((multiplier, 1)),
        }
    }
    for (since, names) in ADDED_ALGORITHMS {
        if version.map(|v| v >= *since).unwrap_or(false) {
            for name in names.iter() {
                if !list.iter().any(|a| a.label == *name) {
                    list.push(Algorithm {
                        label: name.to_string(),
                        hasher: json!({ "hash": name }),
                        coins: Vec::new(),
                        multipliers: Vec::new(),
                    });
                }
            }
        }
    }
    for algorithm in &mut list {
        algorithm
            .multipliers
            .sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    }
    list.sort_by(|a, b| a.label.cmp(&b.label));
    list
}

/// A definition ready to be saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Defined {
    pub id: String,
    pub model: String,
    pub definition: Value,
}

fn valid_id(id: &str) -> bool {
    (3..=40).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
}

fn valid_name(name: &str) -> bool {
    (1..=40).contains(&name.chars().count()) && !name.chars().any(char::is_control)
}

fn valid_symbol(symbol: &str) -> bool {
    (2..=10).contains(&symbol.len())
        && symbol
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A plain web address, safe to be written in a link.
fn valid_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= 200
        && url
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`'))
}

fn optional_url(
    form: &HashMap<String, String>,
    name: &str,
    label: &str,
    check: impl Fn(&str) -> Result<(), String>,
) -> Result<Option<String>, String> {
    let url = form.get(name).map(|v| v.trim()).unwrap_or_default();
    if url.is_empty() {
        return Ok(None);
    }
    if !valid_url(url) {
        return Err(format!(
            "{label} : adresse web attendue (http:// ou https://, 200 caractères au plus, sans espace ni guillemet)."
        ));
    }
    check(url).map_err(|e| format!("{label} : {e}"))?;
    Ok(Some(url.to_string()))
}

/// Miningcore fills the transaction and address links with `string.Format`: `{0}` is
/// replaced, and any other brace makes it fail.
fn format_link(url: &str) -> Result<(), String> {
    let braces = url.chars().filter(|c| matches!(c, '{' | '}')).count();
    if url.matches("{0}").count() == 1 && braces == 2 {
        Ok(())
    } else {
        Err("le lien doit contenir {0} une seule fois, et aucune autre accolade.".into())
    }
}

fn block_link(url: &str) -> Result<(), String> {
    if url.contains('{') || url.contains('}') {
        return Err("pas d'accolade dans ce lien.".into());
    }
    if url.contains("$hash$") || url.contains("$height$") {
        Ok(())
    } else {
        Err("le lien doit contenir $hash$ ou $height$.".into())
    }
}

fn plain_link(url: &str) -> Result<(), String> {
    if url.contains('{') || url.contains('}') {
        Err("pas d'accolade dans cette adresse.".into())
    } else {
        Ok(())
    }
}

/// Reads and checks the definition form. `bundled` is Miningcore's list, `custom` what the
/// operator already defined, `algorithms` what `algorithms()` returned for this server.
pub fn from_form(
    form: &HashMap<String, String>,
    bundled: &Map<String, Value>,
    custom: &Map<String, Value>,
    algorithms: &[Algorithm],
) -> Result<Defined, String> {
    let field = |name: &str| form.get(name).map(|v| v.trim()).unwrap_or_default();

    let model_id = field("model");
    let model = bundled
        .get(model_id)
        .filter(|d| is_model(d))
        .ok_or("Modèle inconnu, ou d'une famille non prise en charge ici.")?;

    let id = field("id");
    if !valid_id(id) {
        return Err("Identifiant : 3 à 40 caractères, lettres minuscules sans accent, chiffres et tirets ; pas de tiret au début, à la fin, ni deux à la suite.".into());
    }
    let name = field("name");
    if !valid_name(name) {
        return Err("Nom : 1 à 40 caractères.".into());
    }
    let symbol = field("symbol").to_uppercase();
    if !valid_symbol(&symbol) {
        return Err("Symbole : 2 à 10 lettres sans accent ou chiffres.".into());
    }
    for (origin, list) in [
        ("de la liste de Miningcore", bundled),
        ("déjà définie ici", custom),
    ] {
        for (other_id, other) in list {
            if other_id.eq_ignore_ascii_case(id) {
                return Err(format!(
                    "L'identifiant « {id} » est celui d'une monnaie {origin}."
                ));
            }
            if str_of(other, "name").to_lowercase() == name.to_lowercase() {
                return Err(format!(
                    "Le nom « {name} » est celui d'une monnaie {origin} ({other_id})."
                ));
            }
            // Miningcore changes its behaviour on some symbols (BTC, LTC, DOGE, ...): all
            // of them belong to coins of its list.
            if str_of(other, "symbol").eq_ignore_ascii_case(&symbol) {
                return Err(format!(
                    "Le symbole « {symbol} » est celui d'une monnaie {origin} ({other_id})."
                ));
            }
        }
    }

    let website = optional_url(form, "website", "Site de la monnaie", plain_link)?;
    let explorer_block = optional_url(form, "explorer_block", "Lien d'un bloc", block_link)?;
    let explorer_tx = optional_url(form, "explorer_tx", "Lien d'une transaction", format_link)?;
    let explorer_address =
        optional_url(form, "explorer_address", "Lien d'une adresse", format_link)?;

    let mut settings: Map<String, Value> = technical(model)
        .into_iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    let algorithm = field("algorithm");
    let block_hash = field("block_hash");
    if algorithm.is_empty() {
        if !block_hash.is_empty() {
            return Err("Identifiant de bloc : à laisser sur « comme le modèle » quand l'algorithme du modèle est conservé.".into());
        }
    } else {
        let chosen = algorithms
            .iter()
            .find(|a| a.label == algorithm)
            .ok_or("Algorithme inconnu de cette version de Miningcore.")?;
        if TIED_ALGORITHMS.contains(&hash_name(&model["headerHasher"])) {
            return Err(format!(
                "Le modèle « {model_id} » ne peut pas changer d'algorithme : Miningcore lie le sien à d'autres réglages de la définition."
            ));
        }
        let inner = match block_hash {
            "sha256d" => json!({ "hash": "sha256d" }),
            "pow" => chosen.hasher.clone(),
            _ => {
                return Err("Identifiant de bloc : à choisir quand l'algorithme est changé.".into())
            }
        };
        settings.insert("headerHasher".into(), chosen.hasher.clone());
        settings.insert(
            "blockHasher".into(),
            json!({ "hash": "reverse", "args": [inner] }),
        );
        // Without it Miningcore uses `blockHasher` for a proof-of-stake chain too
        // (BitcoinJobManager: `PoSBlockHasherValue ?? BlockHasherValue`).
        settings.shift_remove("posBlockHasher");
    }

    let multiplier: f64 = field("share_multiplier")
        .replace(',', ".")
        .parse()
        .map_err(|_| "Multiplicateur de parts : nombre attendu.".to_string())?;
    if !multiplier.is_finite() || multiplier <= 0.0 || multiplier > MAX_SHARE_MULTIPLIER {
        return Err(
            "Multiplicateur de parts : nombre supérieur à 0, 4 294 967 296 au plus.".into(),
        );
    }
    if multiplier == 1.0 {
        // Miningcore's default.
        settings.shift_remove("shareMultiplier");
    } else if multiplier.fract() == 0.0 {
        settings.insert("shareMultiplier".into(), json!(multiplier as u64));
    } else {
        settings.insert("shareMultiplier".into(), json!(multiplier));
    }

    let mut definition = Map::new();
    definition.insert("name".into(), json!(name));
    definition.insert("canonicalName".into(), json!(name));
    definition.insert("symbol".into(), json!(symbol));
    definition.insert("family".into(), json!("bitcoin"));
    if let Some(url) = website {
        definition.insert("website".into(), json!(url));
    }
    definition.extend(settings);
    for (key, url) in [
        ("explorerBlockLink", explorer_block),
        ("explorerTxLink", explorer_tx),
        ("explorerAccountLink", explorer_address),
    ] {
        if let Some(url) = url {
            definition.insert(key.into(), json!(url));
        }
    }
    Ok(Defined {
        id: id.to_string(),
        model: model_id.to_string(),
        definition: Value::Object(definition),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> Map<String, Value> {
        serde_json::from_str(
            r#"{
            "bitcoin": {"name":"Bitcoin","canonicalName":"Bitcoin","symbol":"BTC","family":"bitcoin",
                "website":"https://www.bitcoin.org/","twitter":"https://twitter.com/bitcoin",
                "coinbaseHasher":{"hash":"sha256d"},"headerHasher":{"hash":"sha256d"},
                "blockHasher":{"hash":"reverse","args":[{"hash":"sha256d"}]},
                "coinbaseIgnoreAuxFlags":true,
                "explorerBlockLink":"https://example.org/block/$hash$",
                "explorerTxLink":"https://example.org/tx/{0}"},
            "litecoin": {"name":"Litecoin","symbol":"LTC","family":"bitcoin",
                "coinbaseHasher":{"hash":"sha256d"},"headerHasher":{"hash":"scrypt","args":[1024,1]},
                "blockHasher":{"hash":"reverse","args":[{"hash":"sha256d"}]},
                "posBlockHasher":{"hash":"reverse","args":[{"hash":"scrypt","args":[1024,1]}]},
                "hasMWEB":true,"shareMultiplier":65536},
            "dogecoin": {"name":"Dogecoin","symbol":"DOGE","family":"bitcoin",
                "coinbaseHasher":{"hash":"sha256d"},"headerHasher":{"hash":"scrypt","args":[1024,1]},
                "blockHasher":{"hash":"reverse","args":[{"hash":"sha256d"}]},"shareMultiplier":65536},
            "dash": {"name":"Dash","symbol":"DASH","family":"bitcoin",
                "coinbaseHasher":{"hash":"sha256d"},"headerHasher":{"hash":"x11"},
                "blockHasher":{"hash":"reverse","args":[{"hash":"x11"}]},"hasMasterNodes":true},
            "digibyte-odocrypt": {"name":"DigiByte Odocrypt","symbol":"DGB","family":"bitcoin",
                "coinbaseHasher":{"hash":"sha256d"},"headerHasher":{"hash":"odocrypt"},
                "blockHasher":{"hash":"reverse","args":[{"hash":"sha256d"}]},
                "networks":{"main":{"odoCryptActivationHeight":9112320}}},
            "monero": {"name":"Monero","symbol":"XMR","family":"cryptonote","hash":"randomx"}
        }"#,
        )
        .unwrap()
    }

    fn form(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn base_form() -> HashMap<String, String> {
        form(&[
            ("model", "dash"),
            ("id", "labcoin"),
            ("name", "Labcoin"),
            ("symbol", "lab"),
            ("share_multiplier", "1"),
        ])
    }

    #[test]
    fn a_definition_copies_the_technical_settings_of_its_model() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let defined = from_form(&base_form(), &bundled, &Map::new(), &algorithms).unwrap();
        assert_eq!(defined.id, "labcoin");
        assert_eq!(defined.model, "dash");
        assert_eq!(
            defined.definition,
            json!({
                "name": "Labcoin", "canonicalName": "Labcoin", "symbol": "LAB", "family": "bitcoin",
                "coinbaseHasher": {"hash": "sha256d"}, "headerHasher": {"hash": "x11"},
                "blockHasher": {"hash": "reverse", "args": [{"hash": "x11"}]},
                "hasMasterNodes": true
            })
        );
    }

    #[test]
    fn the_identity_of_the_model_is_not_copied() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let mut typed = base_form();
        typed.insert("model".into(), "bitcoin".into());
        typed.insert("website".into(), "https://labcoin.example/".into());
        typed.insert(
            "explorer_block".into(),
            "https://labcoin.example/b/$height$".into(),
        );
        typed.insert(
            "explorer_tx".into(),
            "https://labcoin.example/tx/{0}".into(),
        );
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(definition["website"], "https://labcoin.example/");
        assert_eq!(
            definition["explorerBlockLink"],
            "https://labcoin.example/b/$height$"
        );
        assert_eq!(
            definition["explorerTxLink"],
            "https://labcoin.example/tx/{0}"
        );
        assert!(definition.get("twitter").is_none());
        assert!(definition.get("explorerAccountLink").is_none());
        assert_eq!(definition["coinbaseIgnoreAuxFlags"], true);
    }

    #[test]
    fn the_algorithm_can_be_replaced_and_the_block_hash_is_then_chosen() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, Some(1));
        let mut typed = base_form();
        typed.insert("model".into(), "litecoin".into());
        typed.insert("algorithm".into(), "quark".into());
        typed.insert("share_multiplier".into(), "256".into());

        // No silent default for the block identifier.
        assert!(from_form(&typed, &bundled, &Map::new(), &algorithms).is_err());

        typed.insert("block_hash".into(), "pow".into());
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(definition["headerHasher"], json!({"hash": "quark"}));
        assert_eq!(
            definition["blockHasher"],
            json!({"hash": "reverse", "args": [{"hash": "quark"}]})
        );
        assert!(definition.get("posBlockHasher").is_none());
        assert_eq!(definition["shareMultiplier"], 256);
        assert_eq!(definition["hasMWEB"], true);

        typed.insert("block_hash".into(), "sha256d".into());
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(
            definition["blockHasher"],
            json!({"hash": "reverse", "args": [{"hash": "sha256d"}]})
        );
    }

    #[test]
    fn a_kept_algorithm_keeps_the_block_hashes_of_the_model() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let mut typed = base_form();
        typed.insert("model".into(), "litecoin".into());
        typed.insert("share_multiplier".into(), "65536".into());
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(
            definition["posBlockHasher"],
            bundled["litecoin"]["posBlockHasher"]
        );
        assert_eq!(definition["shareMultiplier"], 65536);

        typed.insert("block_hash".into(), "pow".into());
        assert!(from_form(&typed, &bundled, &Map::new(), &algorithms).is_err());
    }

    #[test]
    fn a_share_multiplier_of_one_is_left_to_the_default_of_miningcore() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let mut typed = base_form();
        typed.insert("model".into(), "litecoin".into());
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert!(definition.get("shareMultiplier").is_none());
        for bad in ["", "0", "-2", "abc", "inf", "NaN", "4294967297"] {
            typed.insert("share_multiplier".into(), bad.into());
            assert!(
                from_form(&typed, &bundled, &Map::new(), &algorithms).is_err(),
                "{bad}"
            );
        }
        typed.insert("share_multiplier".into(), "0,5".into());
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(definition["shareMultiplier"], 0.5);
    }

    #[test]
    fn identifiers_names_and_symbols_already_taken_are_refused() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let mut custom = Map::new();
        custom.insert(
            "othercoin".into(),
            json!({"name": "Othercoin", "symbol": "OTH", "family": "bitcoin"}),
        );
        for (key, value) in [
            ("id", "bitcoin"),
            ("id", "monero"),
            ("id", "othercoin"),
            ("name", "litecoin"),
            ("name", "OTHERCOIN"),
            ("symbol", "btc"),
            ("symbol", "XMR"),
            ("symbol", "oth"),
        ] {
            let mut typed = base_form();
            typed.insert(key.into(), value.into());
            assert!(
                from_form(&typed, &bundled, &custom, &algorithms).is_err(),
                "{key}={value}"
            );
        }
    }

    #[test]
    fn malformed_fields_are_refused() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        for (key, value) in [
            ("model", "monero"),
            ("model", "nope"),
            ("id", "ab"),
            ("id", "Labcoin"),
            ("id", "lab coin"),
            ("id", "-labcoin"),
            ("id", "lab--coin"),
            ("id", "lab_coin"),
            ("id", "../etc"),
            ("name", ""),
            ("name", "a\u{7}b"),
            ("symbol", "L"),
            ("symbol", "LAB-1"),
            ("symbol", "ABCDEFGHIJK"),
            ("website", "ftp://labcoin.example/"),
            ("website", "https://labcoin.example/\"x"),
            ("website", "https://labcoin.example/{0}"),
            ("explorer_block", "https://labcoin.example/block/"),
            ("explorer_block", "https://labcoin.example/block/{0}"),
            ("explorer_tx", "https://labcoin.example/tx/"),
            ("explorer_tx", "https://labcoin.example/tx/{0}/{1}"),
            ("explorer_tx", "https://labcoin.example/tx/{0}{0}"),
            ("explorer_address", "https://labcoin.example/a/{x}"),
            ("algorithm", "quark"),
            ("algorithm", "odocrypt"),
        ] {
            let mut typed = base_form();
            typed.insert(key.into(), value.into());
            typed.insert("block_hash".into(), "".into());
            if key == "algorithm" {
                typed.insert("block_hash".into(), "pow".into());
            }
            assert!(
                from_form(&typed, &bundled, &Map::new(), &algorithms).is_err(),
                "{key}={value}"
            );
        }
    }

    #[test]
    fn a_model_tied_to_its_algorithm_cannot_change_it() {
        let bundled = bundled();
        let algorithms = algorithms(&bundled, None);
        let mut typed = base_form();
        typed.insert("model".into(), "digibyte-odocrypt".into());
        // Copied whole, it keeps what Miningcore wants with the algorithm.
        let definition = from_form(&typed, &bundled, &Map::new(), &algorithms)
            .unwrap()
            .definition;
        assert_eq!(
            definition["networks"],
            bundled["digibyte-odocrypt"]["networks"]
        );
        typed.insert("algorithm".into(), "x11".into());
        typed.insert("block_hash".into(), "pow".into());
        assert!(from_form(&typed, &bundled, &Map::new(), &algorithms).is_err());
    }

    #[test]
    fn algorithms_come_from_the_list_and_from_the_installed_copy() {
        let bundled = bundled();
        let labels = |version| -> Vec<String> {
            algorithms(&bundled, version)
                .into_iter()
                .map(|a| a.label)
                .collect()
        };
        assert_eq!(labels(None), ["scrypt (1024, 1)", "sha256d", "x11"]);
        assert_eq!(labels(Some(0)), labels(None));
        assert_eq!(
            labels(Some(1)),
            [
                "c11",
                "nist5",
                "quark",
                "scrypt (1024, 1)",
                "sha256d",
                "x11",
                "x15"
            ]
        );
        let all = algorithms(&bundled, Some(2));
        let scrypt = all.iter().find(|a| a.label == "scrypt (1024, 1)").unwrap();
        assert_eq!(scrypt.coins, ["litecoin", "dogecoin"]);
        assert_eq!(scrypt.multipliers, [("65536".to_string(), 2)]);
        assert_eq!(scrypt.hasher, json!({"hash": "scrypt", "args": [1024, 1]}));
        let sha = all.iter().find(|a| a.label == "sha256d").unwrap();
        assert_eq!(sha.multipliers, [("1".to_string(), 1)]);
        assert!(all
            .iter()
            .find(|a| a.label == "quark")
            .unwrap()
            .coins
            .is_empty());
    }

    #[test]
    fn the_version_marker_of_the_installation_script_is_understood() {
        assert_eq!(
            parse_version("https://github.com/Olivier1246/miningcore xtrapool-1\n"),
            Some(1)
        );
        assert_eq!(parse_version("https://example.org/x xtrapool-12"), Some(12));
        assert_eq!(parse_version("https://example.org/x v0.4.0-rc.3"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn the_file_is_named_to_miningcore_only_when_a_pool_needs_it() {
        let mut custom = Map::new();
        custom.insert("labcoin".into(), json!({"name": "Labcoin"}));
        let path = "/var/lib/x/coins.custom.json";

        let reference = json!({"logging": {}, "pools": [{"id": "btc-solo", "coin": "bitcoin"}]});
        let mut base = reference.clone();
        attach_templates(&mut base, path, &custom);
        assert_eq!(base, reference);

        let mut base = json!({"pools": [{"id": "btc-solo", "coin": "bitcoin"},
                                        {"id": "lab-solo", "coin": "labcoin", "enabled": false}]});
        attach_templates(&mut base, path, &custom);
        assert_eq!(base["coinTemplates"], json!([path]));
        // Applying it twice changes nothing more.
        attach_templates(&mut base, path, &custom);
        assert_eq!(base["coinTemplates"], json!([path]));

        // Files the reference configuration already names are kept.
        let mut base = json!({"coinTemplates": ["/etc/other.json"],
                              "pools": [{"id": "lab-solo", "coin": "labcoin"}]});
        attach_templates(&mut base, path, &custom);
        assert_eq!(base["coinTemplates"], json!(["/etc/other.json", path]));
    }

    #[test]
    fn labels_show_the_parameters_of_an_algorithm() {
        assert_eq!(hasher_label(&json!({"hash": "x11"})), "x11");
        assert_eq!(
            hasher_label(&json!({"hash": "neoscrypt", "args": [0]})),
            "neoscrypt (0)"
        );
        assert_eq!(
            hasher_label(
                &json!({"hash": "reverse", "args": [{"hash": "scrypt", "args": [1024, 1]}]})
            ),
            "reverse (scrypt (1024, 1))"
        );
    }
}
