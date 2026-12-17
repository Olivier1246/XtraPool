//! Kaspa family: questions asked to a node and to its wallet service before Miningcore is
//! touched, and the check of an address.
//!
//! Miningcore reaches both programs through gRPC without any login (`KaspaClientFactory`).
//! The node is asked what Miningcore asks when it starts a pool: its state (`GetInfo`), its
//! network (`GetCurrentNetwork`) and its peers (`GetConnectedPeerInfo`). The wallet service
//! is asked for its addresses (`ShowAddresses`), for its version (`GetVersion`) and whether
//! the wallet password is the right one: a `Sign` request that carries no transaction, which
//! makes the service open its keys with the password and sign nothing.
//!
//! Only the few messages needed are written and read here, by hand, from the protocol files
//! of the node (`rpc/grpc/core/proto`) and of the wallet (`kaspawalletd.proto`).

use bytes::Bytes;
use std::time::Duration;

/// Service names of Kaspa itself (Miningcore: `KaspaConstants`). A derived coin whose
/// programs were renamed has other names, read in its protocol files.
pub const NODE_SERVICE: &str = "protowire.RPC";
pub const WALLET_SERVICE: &str = "kaspawalletd.kaspawalletd";

/// Field numbers of the node's message envelope (`messages.proto`).
const GET_CURRENT_NETWORK: (u32, u32) = (1001, 1002);
const GET_CONNECTED_PEER_INFO: (u32, u32) = (1016, 1017);
const GET_INFO: (u32, u32) = (1063, 1064);
/// Field of the error every node reply may carry (`RPCError error = 1000`).
const REPLY_ERROR: u32 = 1000;

/// A name of gRPC service as written in a protocol file: `package.Service`.
pub fn valid_service(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
}

// ------------------------------------------------------------------ protocol buffers

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Appends a length-delimited field (a string, bytes or a nested message).
fn put_bytes(out: &mut Vec<u8>, field: u32, content: &[u8]) {
    put_varint(out, (u64::from(field) << 3) | 2);
    put_varint(out, content.len() as u64);
    out.extend_from_slice(content);
}

/// One field of a message, as far as this module needs to tell them apart.
#[derive(Debug, PartialEq)]
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// Fixed-width numbers, which none of the messages read here use for what we look at.
    Other,
}

fn read_varint(data: &[u8], at: &mut usize) -> Result<u64, String> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*at).ok_or("message tronqué")?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("nombre mal formé".into())
}

/// The fields of a message, in order, with their numbers.
fn fields(data: &[u8]) -> Result<Vec<(u32, Field<'_>)>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let key = read_varint(data, &mut at)?;
        let number = u32::try_from(key >> 3).map_err(|_| "numéro de champ invalide")?;
        let field = match key & 7 {
            0 => Field::Varint(read_varint(data, &mut at)?),
            1 => {
                at += 8;
                Field::Other
            }
            2 => {
                let length = read_varint(data, &mut at)? as usize;
                let end = at.checked_add(length).filter(|end| *end <= data.len());
                let end = end.ok_or("message tronqué")?;
                let content = &data[at..end];
                at = end;
                Field::Bytes(content)
            }
            5 => {
                at += 4;
                Field::Other
            }
            other => return Err(format!("type de champ {other} inattendu")),
        };
        if at > data.len() {
            return Err("message tronqué".into());
        }
        out.push((number, field));
    }
    Ok(out)
}

fn text_field(message: &[(u32, Field<'_>)], number: u32) -> String {
    message
        .iter()
        .find_map(|(n, f)| match f {
            Field::Bytes(b) if *n == number => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        })
        .unwrap_or_default()
}

fn flag_field(message: &[(u32, Field<'_>)], number: u32) -> bool {
    message
        .iter()
        .any(|(n, f)| *n == number && matches!(f, Field::Varint(v) if *v != 0))
}

// ------------------------------------------------------------------ gRPC

/// Why a call did not give a reply.
#[derive(Debug, PartialEq)]
enum CallError {
    /// Nothing answers at this address, or not in time.
    Unreachable(String),
    /// Something answers, but it is not a gRPC service.
    NotGrpc(String),
    /// The gRPC service answered with an error: its status code and message.
    Status(u32, String),
}

/// `grpc-message` is percent-encoded (gRPC over HTTP/2 specification).
fn percent_decode(text: &str) -> String {
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let hex = |i: usize| raw.get(i).and_then(|c| (*c as char).to_digit(16));
        match (raw[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn grpc_status(headers: &http::HeaderMap) -> Option<(u32, String)> {
    let code = headers.get("grpc-status")?.to_str().ok()?.parse().ok()?;
    let message = headers
        .get("grpc-message")
        .and_then(|m| m.to_str().ok())
        .map(percent_decode)
        .unwrap_or_default();
    Some((code, message))
}

/// The first complete message held in `buffer`, without its five-byte prefix.
fn first_message(buffer: &[u8]) -> Option<Result<Vec<u8>, CallError>> {
    if buffer.len() < 5 {
        return None;
    }
    if buffer[0] != 0 {
        return Some(Err(CallError::NotGrpc("réponse compressée".into())));
    }
    let length = u32::from_be_bytes([buffer[1], buffer[2], buffer[3], buffer[4]]) as usize;
    if length > 4 * 1024 * 1024 {
        return Some(Err(CallError::NotGrpc("réponse démesurée".into())));
    }
    buffer.get(5..5 + length).map(|m| Ok(m.to_vec()))
}

/// One request, one reply. `streaming`: the method is a two-way stream (the node's only
/// method); the request side is then left open and the first reply is taken.
async fn call_once(
    host: &str,
    port: u16,
    path: &str,
    message: &[u8],
    streaming: bool,
) -> Result<Vec<u8>, CallError> {
    let stream = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(|e| CallError::Unreachable(format!("injoignable à {host}:{port} ({e})")))?;
    let not_grpc = |e: h2::Error| CallError::NotGrpc(e.to_string());
    let (client, connection) = h2::client::handshake(stream).await.map_err(not_grpc)?;
    let driver = tokio::spawn(async move {
        let _ = connection.await;
    });
    let result = async {
        let mut client = client.ready().await.map_err(not_grpc)?;
        let authority = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("http://{authority}{path}"))
            .header("content-type", "application/grpc")
            .header("te", "trailers")
            .body(())
            .map_err(|e| CallError::NotGrpc(e.to_string()))?;
        let (response, mut send) = client.send_request(request, false).map_err(not_grpc)?;
        let mut frame = Vec::with_capacity(message.len() + 5);
        frame.push(0);
        frame.extend_from_slice(&(message.len() as u32).to_be_bytes());
        frame.extend_from_slice(message);
        send.send_data(Bytes::from(frame), !streaming)
            .map_err(not_grpc)?;
        let response = response.await.map_err(not_grpc)?;
        if response.status() != http::StatusCode::OK {
            return Err(CallError::NotGrpc(format!(
                "réponse HTTP {}",
                response.status().as_u16()
            )));
        }
        // A service that refuses at once puts its status in the headers.
        if let Some((code, text)) = grpc_status(response.headers()).filter(|(code, _)| *code != 0) {
            return Err(CallError::Status(code, text));
        }
        let mut body = response.into_body();
        let mut buffer = Vec::new();
        while let Some(chunk) = body.data().await {
            let chunk = chunk.map_err(not_grpc)?;
            let _ = body.flow_control().release_capacity(chunk.len());
            buffer.extend_from_slice(&chunk);
            if streaming {
                if let Some(found) = first_message(&buffer) {
                    return found;
                }
            }
        }
        let trailers = body.trailers().await.map_err(not_grpc)?;
        match trailers.as_ref().and_then(grpc_status) {
            Some((0, _)) | None => {}
            Some((code, text)) => return Err(CallError::Status(code, text)),
        }
        first_message(&buffer).unwrap_or_else(|| Err(CallError::NotGrpc("réponse vide".into())))
    }
    .await;
    driver.abort();
    result
}

async fn call(
    host: &str,
    port: u16,
    path: &str,
    message: &[u8],
    streaming: bool,
) -> Result<Vec<u8>, CallError> {
    tokio::time::timeout(
        Duration::from_secs(8),
        call_once(host, port, path, message, streaming),
    )
    .await
    .unwrap_or_else(|_| {
        Err(CallError::Unreachable(format!(
            "pas de réponse de {host}:{port} (8 s)"
        )))
    })
}

/// gRPC status "this service or method does not exist here".
const UNIMPLEMENTED: u32 = 12;

fn explain(what: &str, host: &str, port: u16, service: &str, error: CallError) -> String {
    match error {
        CallError::Unreachable(text) => format!("{what} : {text}"),
        CallError::NotGrpc(text) => format!(
            "{what} : le port {port} de {host} ne répond pas comme un service gRPC ({text})"
        ),
        CallError::Status(UNIMPLEMENTED, _) => format!(
            "{what} : le port {port} de {host} ne connaît pas le service « {service} ». Ce n'est pas le bon programme, ou la monnaie donne un autre nom à ce service"
        ),
        CallError::Status(code, text) => format!("{what} : refus (code {code}) {text}"),
    }
}

// ------------------------------------------------------------------ node

/// What a node says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeState {
    pub version: String,
    pub network: String,
    pub utxo_indexed: bool,
    pub synced: bool,
    pub peers: usize,
}

/// One question to the node: the envelope with an empty request in field `ask`, and the
/// reply found in field `reply` of the envelope that comes back.
async fn ask_node(
    host: &str,
    port: u16,
    service: &str,
    (ask, reply): (u32, u32),
) -> Result<Vec<u8>, String> {
    let what = "nœud";
    let mut request = Vec::new();
    put_bytes(&mut request, ask, &[]);
    let path = format!("/{service}/MessageStream");
    let raw = call(host, port, &path, &request, true)
        .await
        .map_err(|e| explain(what, host, port, service, e))?;
    let envelope = fields(&raw).map_err(|e| format!("{what} : réponse illisible ({e})"))?;
    let inner = envelope.iter().find_map(|(n, f)| match f {
        Field::Bytes(b) if *n == reply => Some(*b),
        _ => None,
    });
    let inner = inner.ok_or(format!(
        "{what} : il n'a pas répondu à la question posée ; ce n'est sans doute pas un nœud de cette famille"
    ))?;
    let message = fields(inner).map_err(|e| format!("{what} : réponse illisible ({e})"))?;
    if let Some((_, Field::Bytes(error))) = message.iter().find(|(n, _)| *n == REPLY_ERROR) {
        let text = fields(error).map(|e| text_field(&e, 1)).unwrap_or_default();
        if !text.is_empty() {
            return Err(format!("{what} : {text}"));
        }
    }
    Ok(inner.to_vec())
}

/// State, network and number of peers of the node.
pub async fn node_state(host: &str, port: u16, service: &str) -> Result<NodeState, String> {
    let unreadable = |e: String| format!("nœud : réponse illisible ({e})");
    let info = ask_node(host, port, service, GET_INFO).await?;
    let info = fields(&info).map_err(unreadable)?;
    let network = ask_node(host, port, service, GET_CURRENT_NETWORK).await?;
    let network = fields(&network).map_err(unreadable)?;
    let peers = ask_node(host, port, service, GET_CONNECTED_PEER_INFO).await?;
    let peers = fields(&peers).map_err(unreadable)?;
    Ok(NodeState {
        version: text_field(&info, 3),
        utxo_indexed: flag_field(&info, 4),
        synced: flag_field(&info, 5),
        network: text_field(&network, 1),
        peers: peers.iter().filter(|(n, _)| *n == 1).count(),
    })
}

/// What Miningcore requires of the node before it opens the mining ports
/// (`KaspaJobManager`): the UTXO index, a finished synchronisation, at least one peer.
pub fn node_ready(state: &NodeState) -> Result<(), String> {
    if !state.utxo_indexed {
        return Err("nœud : son index UTXO est désactivé, Miningcore refuse de démarrer la pool ; le lancer avec l'option --utxoindex".into());
    }
    if !state.synced {
        return Err(
            "nœud : il n'a pas fini de se synchroniser ; réessayer quand il sera à jour".into(),
        );
    }
    if state.peers == 0 {
        return Err("nœud : il n'est connecté à aucun autre nœud du réseau ; Miningcore attend qu'il le soit avant d'ouvrir le minage".into());
    }
    Ok(())
}

// ------------------------------------------------------------------ wallet service

async fn ask_wallet(
    host: &str,
    port: u16,
    service: &str,
    method: &str,
    request: &[u8],
) -> Result<Vec<u8>, CallError> {
    call(host, port, &format!("/{service}/{method}"), request, false).await
}

const WALLET: &str = "service de portefeuille";

/// The addresses of the wallet held by the wallet service.
pub async fn wallet_addresses(host: &str, port: u16, service: &str) -> Result<Vec<String>, String> {
    let raw = ask_wallet(host, port, service, "ShowAddresses", &[])
        .await
        .map_err(|e| explain(WALLET, host, port, service, e))?;
    let reply = fields(&raw).map_err(|e| format!("{WALLET} : réponse illisible ({e})"))?;
    Ok(reply
        .iter()
        .filter_map(|(n, f)| match f {
            Field::Bytes(b) if *n == 1 => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        })
        .collect())
}

/// What the wallet held by the wallet service can spend now, in sompi (`GetBalance`,
/// field 1 of its answer; field 2 is what still waits for confirmations). A read.
pub async fn wallet_available(host: &str, port: u16, service: &str) -> Result<u64, String> {
    let raw = ask_wallet(host, port, service, "GetBalance", &[])
        .await
        .map_err(|e| explain(WALLET, host, port, service, e))?;
    let reply = fields(&raw).map_err(|e| format!("{WALLET} : réponse illisible ({e})"))?;
    Ok(reply
        .iter()
        .find_map(|(n, f)| match f {
            Field::Varint(v) if *n == 1 => Some(*v),
            _ => None,
        })
        .unwrap_or(0))
}

/// Version of the wallet service; empty when it does not know the question.
pub async fn wallet_version(host: &str, port: u16, service: &str) -> String {
    match ask_wallet(host, port, service, "GetVersion", &[]).await {
        Ok(raw) => fields(&raw).map(|f| text_field(&f, 1)).unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// Asks the wallet service to sign nothing with this password: it opens its keys with it
/// and refuses when the password is wrong. No transaction is created, signed or sent.
pub async fn wallet_password_check(
    host: &str,
    port: u16,
    service: &str,
    password: &str,
) -> Result<(), String> {
    let mut request = Vec::new();
    put_bytes(&mut request, 2, password.as_bytes());
    match ask_wallet(host, port, service, "Sign", &request).await {
        Ok(_) => Ok(()),
        Err(CallError::Status(code, text)) if code != UNIMPLEMENTED => Err(format!(
            "{WALLET} : il refuse le mot de passe du portefeuille ({text})"
        )),
        Err(e) => Err(explain(WALLET, host, port, service, e)),
    }
}

// ------------------------------------------------------------------ addresses

/// Address prefixes of a Kaspa-family coin, per network (Miningcore: `KaspaCoinTemplate`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Prefixes {
    pub mainnet: String,
    pub devnet: String,
    pub simnet: String,
    pub testnet: String,
}

impl Prefixes {
    /// The prefix Miningcore expects on the network the node names (`KaspaUtils`).
    pub fn of_network(&self, network: &str) -> &str {
        match network.to_lowercase().as_str() {
            "devnet" => &self.devnet,
            "simnet" => &self.simnet,
            "testnet" => &self.testnet,
            _ => &self.mainnet,
        }
    }
}

const CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const CHECKSUM_LENGTH: usize = 8;

fn polymod(values: impl Iterator<Item = u8>) -> u64 {
    const GENERATOR: [u64; 5] = [
        0x98_f2bc_8e61,
        0x79_b76d_99e2,
        0xf3_3e5f_b3c4,
        0xae_2eab_e2a8,
        0x1e_4f43_e470,
    ];
    let mut checksum = 1u64;
    for value in values {
        let top = checksum >> 35;
        checksum = ((checksum & 0x07_ffff_ffff) << 5) ^ u64::from(value);
        for (i, generator) in GENERATOR.iter().enumerate() {
            if (top >> i) & 1 == 1 {
                checksum ^= generator;
            }
        }
    }
    checksum ^ 1
}

/// Splits an address into its prefix and its version byte, after the check of its
/// checksum. Same reading as Miningcore's (`KaspaBech32.Decode`).
fn decode_address(address: &str) -> Result<(String, u8), String> {
    if address.bytes().any(|c| !(33..=126).contains(&c)) {
        return Err("caractère invalide".into());
    }
    let lower = address.to_ascii_lowercase();
    if address != lower && address != address.to_ascii_uppercase() {
        return Err("majuscules et minuscules mélangées".into());
    }
    let (prefix, data) = lower.rsplit_once(':').ok_or("préfixe absent")?;
    if prefix.is_empty() || data.len() < CHECKSUM_LENGTH + 2 {
        return Err("adresse trop courte".into());
    }
    let mut values = Vec::with_capacity(data.len());
    for c in data.bytes() {
        let index = CHARSET.iter().position(|x| *x == c);
        values.push(index.ok_or("caractère hors de l'alphabet des adresses")? as u8);
    }
    let checked = prefix
        .bytes()
        .map(|c| c & 31)
        .chain(std::iter::once(0))
        .chain(values.iter().copied());
    if polymod(checked) != 0 {
        return Err("somme de contrôle fausse (faute de frappe ?)".into());
    }
    // The first eight bits of the payload are the version of the address.
    let version = (values[0] << 3) | (values[1] >> 2);
    Ok((prefix.to_string(), version))
}

/// True when the text has the general shape of an address of this family.
pub fn address_shape(address: &str) -> bool {
    (20..=110).contains(&address.len())
        && address.matches(':').count() == 1
        && address
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ':')
}

/// Checks an address the way Miningcore does when it starts a pool: checksum, prefix of
/// the node's network, and one of the three kinds of address it knows.
pub fn check_address(address: &str, prefixes: &Prefixes, network: &str) -> Result<(), String> {
    let (prefix, version) =
        decode_address(address).map_err(|e| format!("l'adresse {address} est invalide : {e}"))?;
    let expected = prefixes.of_network(network);
    if prefix != expected {
        return Err(format!(
            "l'adresse {address} porte le préfixe « {prefix} », alors que le nœud est sur le réseau « {network} », dont les adresses commencent par « {expected}: »"
        ));
    }
    // Public key, ECDSA public key, script hash (Miningcore: `KaspaConstants`).
    if !matches!(version, 0 | 1 | 8) {
        return Err(format!(
            "l'adresse {address} est d'un type que Miningcore ne connaît pas"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kaspa() -> Prefixes {
        Prefixes {
            mainnet: "kaspa".into(),
            devnet: "kaspadev".into(),
            simnet: "kaspasim".into(),
            testnet: "kaspatest".into(),
        }
    }

    // The donation address printed by Miningcore itself, and two addresses given by the
    // wallet service of the lab (Go kaspawallet v0.12.23, simnet).
    const MAINNET: &str = "kaspa:qzdtdjatlzecrt9u4v22p5vgud6w6ylvemly9df6zpu0gp0yks9xxp24q79pu";
    const SIMNET: &str = "kaspasim:qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9weva";
    const SIMNET_2: &str = "kaspasim:qrsunuxfup0mvj2wfmqjarleucdjvyn4q3553zgv6q7tcjyjemtnslcq8qy75";

    #[test]
    fn real_addresses_are_accepted_on_their_network() {
        assert_eq!(check_address(MAINNET, &kaspa(), "mainnet"), Ok(()));
        assert_eq!(check_address(SIMNET, &kaspa(), "simnet"), Ok(()));
        assert_eq!(check_address(SIMNET_2, &kaspa(), "Simnet"), Ok(()));
        assert_eq!(
            check_address(&MAINNET.to_uppercase(), &kaspa(), "mainnet"),
            Ok(())
        );
    }

    #[test]
    fn an_address_of_another_network_is_refused() {
        let error = check_address(SIMNET, &kaspa(), "mainnet").unwrap_err();
        assert!(
            error.contains("kaspasim") && error.contains("« kaspa: »"),
            "{error}"
        );
        assert!(check_address(MAINNET, &kaspa(), "testnet").is_err());
        // A network name Miningcore does not know is treated as the main network.
        assert_eq!(check_address(MAINNET, &kaspa(), "testnet-10"), Ok(()));
    }

    #[test]
    fn a_typing_mistake_is_refused() {
        let mistyped = SIMNET.replace("wfzcx", "wfzcy");
        let error = check_address(&mistyped, &kaspa(), "simnet").unwrap_err();
        assert!(error.contains("somme de contrôle"), "{error}");
        for bad in [
            "kaspasim:",
            "qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9weva",
            "kaspasim:qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9wevb",
            "Kaspasim:qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9weva",
            "kaspasim:qrd9shp7a9wfzcxkf0cc3fgg3nwu7p4k9j79u8yp055x9nqrsm0ej35t9wev1",
        ] {
            assert!(check_address(bad, &kaspa(), "simnet").is_err(), "{bad}");
        }
    }

    #[test]
    fn address_shapes() {
        assert!(address_shape(SIMNET));
        assert!(!address_shape("kaspasim:abc"));
        assert!(!address_shape(&SIMNET.replace(':', "")));
        assert!(!address_shape(&format!("{SIMNET}:x")));
        assert!(!address_shape(&SIMNET.replace("qrd9", "qr 9")));
    }

    #[test]
    fn service_names() {
        assert!(valid_service(NODE_SERVICE));
        assert!(valid_service(WALLET_SERVICE));
        assert!(valid_service("karlsenwalletd.karlsenwalletd"));
        for bad in ["", ".RPC", "RPC.", "a/b", "a b", "é"] {
            assert!(!valid_service(bad), "{bad}");
        }
    }

    #[test]
    fn messages_are_written_and_read_back() {
        // GetInfoResponse: version "2.1.0", UTXO index on, synchronised.
        let mut info = Vec::new();
        put_bytes(&mut info, 1, b"p2p-id");
        put_varint(&mut info, 2 << 3); // mempoolSize, a number
        put_varint(&mut info, 300);
        put_bytes(&mut info, 3, b"2.1.0");
        put_varint(&mut info, 4 << 3);
        put_varint(&mut info, 1);
        put_varint(&mut info, 5 << 3);
        put_varint(&mut info, 1);
        let mut envelope = Vec::new();
        put_bytes(&mut envelope, GET_INFO.1, &info);
        let read = fields(&envelope).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].0, 1064);
        let Field::Bytes(inner) = read[0].1 else {
            panic!("nested message expected")
        };
        let inner = fields(inner).unwrap();
        assert_eq!(text_field(&inner, 3), "2.1.0");
        assert!(flag_field(&inner, 4) && flag_field(&inner, 5));
        assert!(!flag_field(&inner, 11));
        assert_eq!(inner[1], (2, Field::Varint(300)));
        // An empty request in the envelope: the field key on two bytes, then length zero.
        let mut request = Vec::new();
        put_bytes(&mut request, GET_INFO.0, &[]);
        assert_eq!(request, [0xba, 0x42, 0x00]);
    }

    #[test]
    fn truncated_messages_are_refused() {
        let mut message = Vec::new();
        put_bytes(&mut message, 1, b"abcdef");
        assert!(fields(&message[..4]).is_err());
        assert!(fields(&[0x08]).is_err());
        assert!(fields(&[0x0b]).is_err()); // a field type that is not used any more
        assert_eq!(fields(&[]).unwrap(), vec![]);
    }

    #[test]
    fn framed_replies() {
        assert_eq!(first_message(&[0, 0, 0]), None);
        assert_eq!(first_message(&[0, 0, 0, 0, 2, 7]), None);
        assert_eq!(
            first_message(&[0, 0, 0, 0, 2, 7, 8, 9]),
            Some(Ok(vec![7, 8]))
        );
        assert_eq!(first_message(&[0, 0, 0, 0, 0]), Some(Ok(vec![])));
        assert!(matches!(first_message(&[1, 0, 0, 0, 0]), Some(Err(_))));
    }

    #[test]
    fn grpc_messages_are_decoded() {
        assert_eq!(
            percent_decode("mot%20de%20passe%3A faux"),
            "mot de passe: faux"
        );
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn a_node_must_be_ready() {
        let ready = NodeState {
            version: "2.1.0".into(),
            network: "mainnet".into(),
            utxo_indexed: true,
            synced: true,
            peers: 3,
        };
        assert_eq!(node_ready(&ready), Ok(()));
        let mut state = ready.clone();
        state.utxo_indexed = false;
        assert!(node_ready(&state).unwrap_err().contains("--utxoindex"));
        let mut state = ready.clone();
        state.synced = false;
        assert!(node_ready(&state).unwrap_err().contains("synchroniser"));
        let mut state = ready;
        state.peers = 0;
        assert!(node_ready(&state).unwrap_err().contains("aucun autre nœud"));
    }

    /// Lab only (`cargo test -- --ignored live`): the real node and wallet service.
    #[tokio::test]
    #[ignore]
    async fn live() {
        let state = node_state("127.0.0.1", 16510, NODE_SERVICE).await;
        println!("node: {state:?}");
        let addresses = wallet_addresses("127.0.0.1", 8082, WALLET_SERVICE).await;
        println!("wallet: {addresses:?}");
        println!(
            "version: {:?}",
            wallet_version("127.0.0.1", 8082, WALLET_SERVICE).await
        );
        let password = std::env::var("KAS_PW").unwrap_or_default();
        println!(
            "good password: {:?}",
            wallet_password_check("127.0.0.1", 8082, WALLET_SERVICE, &password).await
        );
        println!(
            "bad password: {:?}",
            wallet_password_check("127.0.0.1", 8082, WALLET_SERVICE, "wrong").await
        );
        println!(
            "wrong service: {:?}",
            node_state("127.0.0.1", 16510, "other.RPC").await
        );
        println!(
            "wallet as node: {:?}",
            node_state("127.0.0.1", 8082, NODE_SERVICE).await
        );
        println!(
            "node as wallet: {:?}",
            wallet_addresses("127.0.0.1", 16510, WALLET_SERVICE).await
        );
        println!(
            "closed port: {:?}",
            node_state("127.0.0.1", 16599, NODE_SERVICE).await
        );
        println!(
            "http port: {:?}",
            node_state("127.0.0.1", 4000, NODE_SERVICE).await
        );
        println!(
            "bitcoin rpc port: {:?}",
            wallet_addresses("127.0.0.1", 18443, WALLET_SERVICE).await
        );
    }
}
