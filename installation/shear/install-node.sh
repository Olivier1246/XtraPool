#!/usr/bin/env bash
# Shear (SHE) node for XtraPool: step 1, on the machine that will hold the node and, later,
# the pool (a container of the local network, not the pool server).
#
# The node is "Shear Sentinel". This script installs the pack the Shear project publishes
# (shear-sentinel-<version>-linux-x64.tar.gz), after checking its SHA-256 against the value
# written below: the pack that was read and tried. The pack carries its own Node.js runtime
# and downloads nothing when it starts. Nothing is compiled.
#
# What it installs:
#   /opt/shear-sentinel             the pack, owned by root (the one before is kept beside
#                                   it as /opt/shear-sentinel.previous)
#   account "shear"                 runs the node; chain in /var/lib/shear (that account only)
#   /etc/shear/sentinel.json        the node's settings (no secret in it)
#   /etc/shear/node.env             what this script was asked, for its next run
#   shear-sentinel.service          the pack's own unit, with a drop-in that names the
#                                   settings file and restarts the node after a failure
#   /usr/local/bin/shearctl         state, journals, and a few helpers
#
# A Shear node holds NO wallet and no key: the wallet is the Continuum application, on a PC
# or a phone. The node has no RPC. Its three ports: other nodes on 30303; wallets on 44044
# and one miner program on 30505, both on 127.0.0.1 only unless opened below.
# The node calls other nodes: nothing has to be opened to the Internet.
#
# It can be run again: what is there is kept, the pack is installed again only when the
# version asked for changes, and the chain folder is never touched.
#
# Usage (as root):   ./install-node.sh
#
# Tried on the lab (Ubuntu 24.04, no systemd) on 2026-12-26, on a private chain. Starting
# the service through systemd, a Proxmox container and the main network itself could not be
# tried there.

set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

# The release that was read and tried: Shear Sentinel 11.3.1 of 2026-12-25 (tag v11.3.1,
# commit df8a3297d2256dd8e2a2a10cdb71b3d115691f94). The SHA-256 is the one of SHA256SUMS.txt
# of that release, read on 2026-12-26; the files of the pack were compared with the source
# at that tag (every text file identical).
PACK_VERSION="11.3.1"
PACK_SHA256="ef80443711d2c481ed889a95a862aeac208f0224633eef1509d317b45ef44b2d"
REVIEWED_VERSION="$PACK_VERSION"
RELEASES="https://github.com/r45ku1/SHEAR/releases/download"
GLIBC_NEEDED="2.39"

PACK_DIR=/opt/shear-sentinel
ETC=/etc/shear
NODE_ENV="$ETC/node.env"
NODE_JSON="$ETC/sentinel.json"
NODE_USER=shear
NODE_HOME=/var/lib/shear
UNIT=/etc/systemd/system/shear-sentinel.service
DROPIN_DIR=/etc/systemd/system/shear-sentinel.service.d
CTL=/usr/local/bin/shearctl
LIBEXEC=/usr/local/lib/shear

PACK_FILE=""
SHA_GIVEN=""
VERSION_GIVEN=""
PEERS=(); PEERS_GIVEN=0
SEEDS=(); SEEDS_GIVEN=0
ANNOUNCE=""
WALLET_LISTEN=""; WALLET_GIVEN=0
MINER_LISTEN=""; MINER_GIVEN=0
ALLOW=(); ALLOW_GIVEN=0
NETWORK=""
REGTEST_GENESIS=""
SKIP_PACKAGES=0

usage() {
    cat <<'EOF'
Usage: install-node.sh [options]          (as root)

  --pack FILE          A pack already on this machine (shear-sentinel-<version>-linux-x64.tar.gz)
                       instead of a download. Its SHA-256 is checked all the same
  --version V --sha256 HEX
                       Another version of the pack, with the SHA-256 of its tar.gz as the
                       project's SHA256SUMS.txt gives it. Both are needed. Such a version
                       has NOT been read or tried
  --peer HOST:PORT     A node always kept dialled (can be repeated). Without this option,
                       the list already in place is kept
  --no-peers           Forget the nodes given with --peer
  --seed HOST:PORT     One more seed, dialled while the node has too few peers (can be
                       repeated). The seed shipped with the pack is always kept
  --no-extra-seeds     Forget the seeds given with --seed
  --announce           Tell the nodes this one dials which port it listens on, so that its
                       address is passed on (the project's own default)
  --no-announce        Do not (default of this script on a first run)
  --wallet-listen ADDRESS[:PORT]
                       Serve wallets (Continuum) on this address of the machine instead
                       of 127.0.0.1 only; port 44044 unless given. Give with --allow
  --no-wallet-listen   Back to 127.0.0.1 only
  --miner-listen ADDRESS[:PORT]
                       Let one miner program (shear-k --node) mine on this node from
                       another machine; port 30505 unless given. Give with --allow
  --no-miner-listen    Back to 127.0.0.1 only
  --allow IP           A machine of the local network allowed to reach the two ports above
                       (can be repeated; firewall rule, where ufw is active)
  --no-allow           Forget the machines given with --allow (rules already in ufw are
                       left to remove by hand)
  --skip-packages      Do not install system packages (they must already be there)
  -h, --help           This help

For the lab only:
  --network NAME       mainnet (default), testnet or regtest
  --regtest-genesis T  with --network regtest: the start of the private chain,
                       YYYY-MM-DDTHH:MM:SSZ
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --pack)             PACK_FILE="${2:-}"; shift 2 ;;
        --version)          VERSION_GIVEN="${2:-}"; shift 2 ;;
        --sha256)           SHA_GIVEN="${2:-}"; shift 2 ;;
        --peer)             PEERS+=("${2:-}"); PEERS_GIVEN=1; shift 2 ;;
        --no-peers)         PEERS=(); PEERS_GIVEN=1; shift ;;
        --seed)             SEEDS+=("${2:-}"); SEEDS_GIVEN=1; shift 2 ;;
        --no-extra-seeds)   SEEDS=(); SEEDS_GIVEN=1; shift ;;
        --announce)         ANNOUNCE=1; shift ;;
        --no-announce)      ANNOUNCE=0; shift ;;
        --wallet-listen)    WALLET_LISTEN="${2:-}"; WALLET_GIVEN=1; shift 2 ;;
        --no-wallet-listen) WALLET_LISTEN=""; WALLET_GIVEN=1; shift ;;
        --miner-listen)     MINER_LISTEN="${2:-}"; MINER_GIVEN=1; shift 2 ;;
        --no-miner-listen)  MINER_LISTEN=""; MINER_GIVEN=1; shift ;;
        --allow)            ALLOW+=("${2:-}"); ALLOW_GIVEN=1; shift 2 ;;
        --no-allow)         ALLOW=(); ALLOW_GIVEN=1; shift ;;
        --network)          NETWORK="${2:-}"; shift 2 ;;
        --regtest-genesis)  REGTEST_GENESIS="${2:-}"; shift 2 ;;
        --skip-packages)    SKIP_PACKAGES=1; shift ;;
        -h|--help)          usage; exit 0 ;;
        *)                  usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."

IPV4='^[0-9]{1,3}(\.[0-9]{1,3}){3}$'
HOSTPORT='^[A-Za-z0-9.-]{1,253}:[0-9]{2,5}$'
if [ -n "$VERSION_GIVEN$SHA_GIVEN" ]; then
    [[ "$VERSION_GIVEN" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "--version : un numéro du type 11.3.1, avec --sha256."
    [[ "$SHA_GIVEN" =~ ^[0-9a-f]{64}$ ]] || die "--sha256 : l'empreinte SHA-256 du fichier tar.gz, 64 caractères hexadécimaux, avec --version."
    PACK_VERSION="$VERSION_GIVEN"; PACK_SHA256="$SHA_GIVEN"
fi
for a in "${PEERS[@]}"; do [[ "$a" =~ $HOSTPORT ]] || die "--peer : une adresse du type HÔTE:PORT ($a)."; done
for a in "${SEEDS[@]}"; do [[ "$a" =~ $HOSTPORT ]] || die "--seed : une adresse du type HÔTE:PORT ($a)."; done
for a in "${ALLOW[@]}"; do [[ "$a" =~ $IPV4 ]] || die "--allow : une adresse IPv4 ($a)."; done
listen_of() {   # $1: what was typed, $2: default port, $3: option name. Prints ADDRESS:PORT
    local text="$1" address port
    address="${text%%:*}"; port="$2"
    case "$text" in *:*) port="${text##*:}" ;; esac
    [[ "$address" =~ $IPV4 ]] || die "$3 : une adresse IPv4 de cette machine, avec ou sans port ($text)."
    [[ "$port" =~ ^[0-9]{2,5}$ ]] && [ "$port" -ge 1024 ] && [ "$port" -le 65535 ] || die "$3 : un port entre 1024 et 65535 ($text)."
    case "$address" in 0.0.0.0) die "$3 : l'adresse de cette machine sur le réseau local, pas 0.0.0.0 (le port serait ouvert sur toutes ses adresses)." ;; esac
    printf '%s:%s' "$address" "$port"
}
[ -z "$WALLET_LISTEN" ] || WALLET_LISTEN="$(listen_of "$WALLET_LISTEN" 44044 --wallet-listen)"
[ -z "$MINER_LISTEN" ]  || MINER_LISTEN="$(listen_of "$MINER_LISTEN" 30505 --miner-listen)"
if [ -n "$NETWORK" ]; then
    case "$NETWORK" in mainnet|testnet|regtest) ;; *) die "--network : mainnet, testnet ou regtest." ;; esac
fi
if [ -n "$REGTEST_GENESIS" ]; then
    [[ "$REGTEST_GENESIS" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$ ]] || die "--regtest-genesis : une heure du type 2026-12-26T05:00:00Z."
fi
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

# What the last run was asked: kept unless an option says otherwise. No secret in that file.
kept() { [ -r "$NODE_ENV" ] && sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$NODE_ENV" | tail -n 1 || true; }
if [ "$PEERS_GIVEN" -eq 0 ]; then read -r -a PEERS <<< "$(kept NODE_PEERS)"; fi
if [ "$SEEDS_GIVEN" -eq 0 ]; then read -r -a SEEDS <<< "$(kept NODE_SEEDS)"; fi
if [ "$ALLOW_GIVEN" -eq 0 ]; then read -r -a ALLOW <<< "$(kept NODE_ALLOW)"; fi
[ -n "$ANNOUNCE" ] || ANNOUNCE="$(kept NODE_ANNOUNCE)"
[ -n "$ANNOUNCE" ] || ANNOUNCE=0
[ "$WALLET_GIVEN" -eq 1 ] || WALLET_LISTEN="$(kept NODE_WALLET_LISTEN)"
[ "$MINER_GIVEN" -eq 1 ]  || MINER_LISTEN="$(kept NODE_MINER_LISTEN)"
[ -n "$NETWORK" ] || NETWORK="$(kept NODE_NETWORK)"
[ -n "$NETWORK" ] || NETWORK=mainnet
[ -n "$REGTEST_GENESIS" ] || REGTEST_GENESIS="$(kept NODE_REGTEST_GENESIS)"
if [ "$NETWORK" = regtest ]; then
    [ -n "$REGTEST_GENESIS" ] || die "--network regtest demande --regtest-genesis."
else
    REGTEST_GENESIS=""
fi
if [ -n "$WALLET_LISTEN$MINER_LISTEN" ] && [ "${#ALLOW[@]}" -eq 0 ]; then
    die "--wallet-listen et --miner-listen ouvrent un port à d'autres machines : dire lesquelles avec --allow IP."
fi

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : ce script installe les paquets sur Debian ou Ubuntu seulement (sinon --skip-packages)."
    PACKAGES=(ca-certificates curl tar gzip coreutils util-linux libstdc++6 libgcc-s1)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi
for tool in curl tar sha256sum runuser install getconf; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done

say "Système"
HAVE_GLIBC="$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc \([0-9]*\.[0-9]*\).*$/\1/p')"
[ -n "$HAVE_GLIBC" ] || die "version de glibc illisible (getconf GNU_LIBC_VERSION)."
if [ "$(printf '%s\n%s\n' "$GLIBC_NEEDED" "$HAVE_GLIBC" | sort -V | head -n 1)" != "$GLIBC_NEEDED" ]; then
    die "glibc $HAVE_GLIBC : le pack de Shear demande glibc $GLIBC_NEEDED au moins (Ubuntu 24.04, Debian 13 ou plus récent)."
fi
[ "$(uname -m)" = x86_64 ] || die "processeur $(uname -m) : le pack publié est pour x86_64 seulement."
info "glibc $HAVE_GLIBC, $(uname -m) : convient"
# Measured on the main network on 2026-12-26 (block 5,900): the node peaked at 5.4 GB while it
# took the chain and ran at 2.2 GB afterwards. With 2 GB the kernel killed it over and over.
MEM_MB="$(awk '/^MemTotal:/ { printf "%d", $2 / 1024 }' /proc/meminfo 2>/dev/null || true)"
if [[ "$MEM_MB" =~ ^[0-9]+$ ]]; then
    if [ "$MEM_MB" -lt 5800 ] && [ "$NETWORK" = mainnet ]; then
        info "ATTENTION : mémoire de cette machine : $MEM_MB Mo. Mesuré le 26/12/2026 sur le réseau principal : le nœud"
        info "            monte à 5,4 Go pendant sa première synchronisation (2,2 Go ensuite). Avec moins, le noyau"
        info "            le tue et il recommence sans avancer. Donner 6 Go au moins, 12 Go avec la pool."
    else
        info "mémoire : $MEM_MB Mo"
    fi
fi
[ "$PACK_VERSION" = "$REVIEWED_VERSION" ] || info "ATTENTION : la version $PACK_VERSION n'est pas celle qui a été lue et essayée ($REVIEWED_VERSION)."

say "Pack Shear Sentinel $PACK_VERSION"
PACK_NAME="shear-sentinel-$PACK_VERSION-linux-x64"
STAMP="$PACK_DIR/.xtrapool-pack"
INSTALLED_SHA=""; [ -r "$STAMP" ] && INSTALLED_SHA="$(sed -n '1p' "$STAMP")"
NEW_PACK=0
if [ "$INSTALLED_SHA" = "$PACK_SHA256" ] && [ -x "$PACK_DIR/shear-sentinel" ] && [ -x "$PACK_DIR/runtime/node" ]; then
    info "déjà en place : $PACK_DIR ($PACK_VERSION)"
else
    WORK="$(mktemp -d /tmp/shear-pack.XXXXXX)"
    chmod 0755 "$WORK"
    trap 'rm -rf "$WORK"' EXIT
    if [ -n "$PACK_FILE" ]; then
        [ -r "$PACK_FILE" ] || die "--pack : fichier illisible : $PACK_FILE"
        cp -- "$PACK_FILE" "$WORK/pack.tar.gz"
        info "pack fourni : $PACK_FILE"
    else
        URL="$RELEASES/v$PACK_VERSION/$PACK_NAME.tar.gz"
        info "téléchargement : $URL"
        curl -fsSL --retry 3 --max-time 900 -o "$WORK/pack.tar.gz" "$URL" \
            || die "téléchargement en échec. Le fichier peut être posé à la main, puis : ./install-node.sh --pack FICHIER"
    fi
    GOT="$(sha256sum "$WORK/pack.tar.gz" | cut -d' ' -f1)"
    [ "$GOT" = "$PACK_SHA256" ] || die "empreinte SHA-256 du pack : $GOT ; attendue : $PACK_SHA256. Rien n'est installé."
    info "empreinte SHA-256 conforme"
    mkdir "$WORK/x"
    tar -xzf "$WORK/pack.tar.gz" -C "$WORK/x" --no-same-owner --no-same-permissions
    [ "$(ls -A "$WORK/x")" = "$PACK_NAME" ] || die "contenu inattendu dans le pack (un seul dossier $PACK_NAME est attendu)."
    NEW="$WORK/x/$PACK_NAME"
    for f in shear-sentinel shear-k runtime/node runtime/PIN runtime/GLIBC sentinel/bin/shear-sentinel.js sentinel/bin/shear-qr-binius-spend \
             crypto/native/shearhash.node crypto/native/qr/hqc/shearhqc.node crypto/qr/claim_tag_text.js config/public_hosts.json shear-sentinel.service; do
        [ -e "$NEW/$f" ] || die "fichier absent du pack : $f"
    done
    [ -z "$(find "$NEW" -type l -print -quit)" ] || die "le pack contient un lien symbolique : refusé."
    chmod -R go-w "$NEW"; chmod -R a+rX "$NEW"
    # The program itself says which version it is, before anything is put in place.
    SAID="$(runuser -u nobody -- "$NEW/shear-sentinel" --version 2>/dev/null | grep -m1 '^shear-sentinel ' || true)"
    [ "$SAID" = "shear-sentinel $PACK_VERSION" ] || die "le pack se dit « ${SAID:-rien} », pas « shear-sentinel $PACK_VERSION ». Rien n'est installé."
    info "le programme répond : $SAID (Node.js $(cat "$NEW/runtime/PIN"))"
    NEW_PACK=1
fi

say "Compte et dossiers"
if id "$NODE_USER" >/dev/null 2>&1; then
    info "compte $NODE_USER : déjà là"
else
    useradd --system --home-dir "$NODE_HOME" --no-create-home --shell /usr/sbin/nologin --comment "Shear Sentinel node" "$NODE_USER"
    info "compte $NODE_USER créé"
fi
install -d -m 0700 -o "$NODE_USER" -g "$NODE_USER" "$NODE_HOME"
install -d -m 0755 -o root -g root "$ETC" "$LIBEXEC"

# Which services are stopped while the pack is replaced, to be started again afterwards.
POOL_WAS_ACTIVE=0
if [ "$NEW_PACK" -eq 1 ]; then
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        if systemctl is-active --quiet shear-pool 2>/dev/null; then POOL_WAS_ACTIVE=1; systemctl stop shear-front shear-pool 2>/dev/null || true; info "pool arrêtée le temps de la mise à jour"; fi
        if systemctl is-active --quiet shear-sentinel 2>/dev/null; then systemctl stop shear-sentinel; info "nœud arrêté le temps de la mise à jour"; fi
    elif pgrep -u "$NODE_USER" -f 'sentinel/bin/shear-sentinel.js' >/dev/null 2>&1; then
        die "un nœud tourne sous le compte $NODE_USER et systemd est inactif : l'arrêter d'abord."
    fi
    if [ -e "$PACK_DIR" ]; then
        rm -rf "$PACK_DIR.previous"
        mv "$PACK_DIR" "$PACK_DIR.previous"
        info "pack précédent gardé : $PACK_DIR.previous"
    fi
    mv "$NEW" "$PACK_DIR"
    chown -R root:root "$PACK_DIR"
    printf '%s\n%s\n' "$PACK_SHA256" "$PACK_VERSION" > "$STAMP"
    chmod 0644 "$STAMP"
    info "installé : $PACK_DIR"
fi
RUNTIME="$PACK_DIR/runtime/node"

say "Réglages du nœud"
# One JSON object, written by the pack's own runtime: the keys are those of the node's
# --config (sentinel/src/config.js). The pool that mines on this node comes from 127.0.0.1:
# the node keeps it a place (ownPeers). Whoever can come from that address is trusted as
# that peer: this machine is meant for the node and its pool, nothing else.
XP_NETWORK="$NETWORK" XP_REGTEST="$REGTEST_GENESIS" XP_ANNOUNCE="$ANNOUNCE" XP_PEERS="${PEERS[*]:-}" XP_SEEDS="${SEEDS[*]:-}" \
XP_WALLET="$WALLET_LISTEN" XP_MINER="$MINER_LISTEN" "$RUNTIME" -e '
const e = process.env;
const list = (t) => t.split(" ").filter((x) => x !== "");
const c = { network: e.XP_NETWORK, ownPeers: ["127.0.0.1"], announce: e.XP_ANNOUNCE === "1" };
if (e.XP_REGTEST) c.regtestGenesis = e.XP_REGTEST;
if (list(e.XP_PEERS).length) c.peers = list(e.XP_PEERS);
if (list(e.XP_SEEDS).length) c.seedNodes = list(e.XP_SEEDS);
if (e.XP_WALLET) c.walletListen = e.XP_WALLET;
if (e.XP_MINER) c.minerListen = e.XP_MINER;
process.stdout.write(JSON.stringify(c, null, 1) + "\n");
' > "$NODE_JSON.new"
chmod 0644 "$NODE_JSON.new"
# The node reads the settings itself and says what it will do; a file it refuses is not kept.
if ! SHOWN="$(runuser -u "$NODE_USER" -- "$PACK_DIR/shear-sentinel" --datadir "$NODE_HOME" --config "$NODE_JSON.new" --print-config 2>&1)"; then
    printf '%s\n' "$SHOWN" | sed 's/^/      /' >&2
    rm -f "$NODE_JSON.new"
    die "le nœud refuse ces réglages. Rien n'est changé."
fi
CHANGED_SETTINGS=1
if [ -e "$NODE_JSON" ] && cmp -s "$NODE_JSON" "$NODE_JSON.new"; then CHANGED_SETTINGS=0; rm -f "$NODE_JSON.new"; else mv -f "$NODE_JSON.new" "$NODE_JSON"; fi
{
    printf '# Written by install-node.sh: what it was asked, for its next run. No secret here.\n'
    printf 'NODE_VERSION="%s"\nNODE_NETWORK="%s"\nNODE_REGTEST_GENESIS="%s"\nNODE_ANNOUNCE="%s"\n' "$PACK_VERSION" "$NETWORK" "$REGTEST_GENESIS" "$ANNOUNCE"
    printf 'NODE_PEERS="%s"\nNODE_SEEDS="%s"\nNODE_WALLET_LISTEN="%s"\nNODE_MINER_LISTEN="%s"\nNODE_ALLOW="%s"\n' \
        "${PEERS[*]:-}" "${SEEDS[*]:-}" "$WALLET_LISTEN" "$MINER_LISTEN" "${ALLOW[*]:-}"
} > "$NODE_ENV.tmp"
chmod 0644 "$NODE_ENV.tmp"; mv -f "$NODE_ENV.tmp" "$NODE_ENV"
case "$NETWORK" in mainnet) PEER_PORT=30303 ;; testnet) PEER_PORT=2690 ;; regtest) PEER_PORT=30603 ;; esac
info "réseau : $NETWORK ; autres nœuds : port $PEER_PORT ; annonce de l'adresse : $([ "$ANNOUNCE" -eq 1 ] && echo oui || echo non)"
info "portefeuilles : ${WALLET_LISTEN:-127.0.0.1 seulement} ; mineur : ${MINER_LISTEN:-127.0.0.1 seulement}"
[ "${#PEERS[@]}" -eq 0 ] || info "nœuds toujours appelés : ${PEERS[*]}"
[ "${#SEEDS[@]}" -eq 0 ] || info "nœuds de départ en plus : ${SEEDS[*]}"
info "fichier : $NODE_JSON"

say "Commande shearctl"
cat > "$CTL.new" <<'CTL_EOF'
#!/usr/bin/env bash
# shearctl: the Shear node of this machine and, where it is installed, its pool.
# Written by install-node.sh. To be run as root.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
PACK=/opt/shear-sentinel
RUNTIME="$PACK/runtime/node"
[ "$(id -u)" -eq 0 ] || { echo "shearctl : à lancer en root." >&2; exit 1; }
kept() { [ -r "$1" ] && sed -n "s/^$2=\"\\{0,1\\}\\([^\"]*\\)\"\\{0,1\\}\$/\\1/p" "$1" | tail -n 1 || true; }
unit_state() { if [ -d /run/systemd/system ]; then systemctl is-active "$1" 2>/dev/null || true; else echo "systemd inactif"; fi; }
tag_hex() {     # shc1... -> 96 hexadecimal characters, by the node's own code
    "$RUNTIME" --input-type=module -e '
import { decodeClaimTag } from "/opt/shear-sentinel/crypto/qr/claim_tag_text.js";
try { process.stdout.write(decodeClaimTag(process.argv[1]).toString("hex") + "\n"); }
catch (e) { process.stderr.write("étiquette refusée : " + e.message + "\n"); process.exit(1); }
' "$1"
}
case "${1:-status}" in
    status)
        echo "Nœud  : shear-sentinel $(kept /etc/shear/node.env NODE_VERSION), réseau $(kept /etc/shear/node.env NODE_NETWORK), service $(unit_state shear-sentinel)"
        if [ -d /run/systemd/system ]; then
            LAST="$(journalctl -u shear-sentinel -n 400 --no-pager -o cat 2>/dev/null | grep -E ' (height [0-9]+, peers|node up:|HALTED)' | tail -n 1 || true)"
            echo "        dernière ligne d'état : ${LAST:-aucune encore}"
        fi
        if [ -r /etc/shear/pool.env ]; then
            echo "Pool  : service $(unit_state shear-pool), relais local $(unit_state shear-front)"
            STATS="$(kept /etc/shear/pool.env SHEAR_STATS)"
            DOC="$(curl -s -m 4 "http://$STATS/api/stats" 2>/dev/null || true)"
            if [ -n "$DOC" ]; then
                printf '%s' "$DOC" | "$RUNTIME" -e '
let t = ""; process.stdin.on("data", (c) => { t += c; }).on("end", () => {
  try {
    const d = JSON.parse(t);
    console.log(`        hauteur ${d.height}, difficulté ${Number(d.bits).toFixed(2)} bits, nœuds au même niveau que la pool : ${d.nodesOnline}`);
    console.log(`        ${d.miners} nom(s) de machine, ${d.connections} connexion(s), ${Math.round(d.hashrate)} H/s ; parts : ${d.accepted} acceptées, ${d.stale} périmées, ${d.refused} refusées ; blocs : ${d.blocks}`);
  } catch { console.log("        réponse illisible de la pool"); }
});'
            elif [ -d /run/systemd/system ] && [ "$(systemctl show shear-pool -p ActiveState --value 2>/dev/null)" != active ] && [ "$(systemctl show shear-pool -p ActiveState --value 2>/dev/null)" != activating ]; then
                echo "        la pool est arrêtée (systemctl start shear-pool ; elle reprendra toute la chaîne, pendant des heures)"
            elif [ "$(systemctl show shear-pool -p ActiveState --value 2>/dev/null)" = activating ]; then
                echo "        la pool attend que le nœud ait rejoint le réseau, puis démarre seule (shearctl log pool 20)"
            else
                echo "        la pool ne répond pas sur $STATS : après chaque démarrage elle reprend toute la chaîne auprès du nœud,"
                echo "        pendant des heures, et répond peu entre-temps (avancement : curl -s http://$(kept /etc/shear/front.env XSF_LISTEN):$(kept /etc/shear/front.env XSF_STATS_PORT)/pool/stats)"
            fi
            FEE="$(kept /etc/shear/pool.env SHEAR_FEE_BPS)"
            if [ -n "$FEE" ] && [ "$FEE" != 0 ]; then
                FILE="$(kept /etc/shear/pool.env SHEAR_FEE_DIR)/pool-fee-shares.ndjson"
                if [ -e "$FILE" ]; then echo "Frais : $FEE points de base ; $(wc -l < "$FILE") part(s) dans $FILE"; else echo "Frais : $FEE points de base ; aucune part encore"; fi
            else
                echo "Frais : aucun"
            fi
        else
            echo "Pool  : non installée (install-pool.sh)"
        fi
        ;;
    log)
        case "${2:-node}" in
            node) UNIT=shear-sentinel ;;
            pool) UNIT=shear-pool ;;
            front) UNIT=shear-front ;;
            *) echo "shearctl log [node|pool|front] [LIGNES]" >&2; exit 1 ;;
        esac
        # With a number: the last lines, and back to the shell (usable in a pipe). Without: followed.
        if [ -n "${3:-}" ]; then
            [[ "$3" =~ ^[0-9]{1,5}$ ]] || { echo "shearctl log [node|pool|front] [LIGNES] : un nombre de lignes." >&2; exit 1; }
            exec journalctl -u "$UNIT" -n "$3" --no-pager
        fi
        if [ ! -t 1 ]; then exec journalctl -u "$UNIT" -n 40 --no-pager; fi
        exec journalctl -u "$UNIT" -f
        ;;
    config)
        exec runuser -u shear -- "$PACK/shear-sentinel" --datadir /var/lib/shear --config /etc/shear/sentinel.json --print-config
        ;;
    tag)
        [ -n "${2:-}" ] || { echo "shearctl tag shc1…" >&2; exit 1; }
        tag_hex "$2"
        ;;
    fees)
        DIR="$(kept /etc/shear/pool.env SHEAR_FEE_DIR)"
        [ -n "$DIR" ] || { echo "cette pool ne prend pas de frais (ou n'est pas installée)." >&2; exit 1; }
        FILE="$DIR/pool-fee-shares.ndjson"
        [ -e "$FILE" ] || { echo "aucune part de frais encore ($FILE)."; exit 0; }
        if [ "${2:-}" = export ]; then
            # A copy root can fetch (scp, WinSCP), for the wallet that holds the fee key.
            install -d -m 0700 -o root -g root /root/shear-fees
            install -m 0600 -o root -g root "$FILE" /root/shear-fees/pool-fee-shares.ndjson
            echo "copie : /root/shear-fees/pool-fee-shares.ndjson ($(wc -l < "$FILE") part(s)). Ce fichier se garde comme un portefeuille."
        else
            echo "$FILE : $(wc -l < "$FILE") part(s), modifié le $(date -r "$FILE" '+%F %T')"
            echo "pour en faire une copie à emporter : shearctl fees export"
        fi
        ;;
    *)
        cat <<'EOF'
shearctl status          état du nœud et de la pool
shearctl log [node|pool|front]   suivre un journal
shearctl config          ce que le nœud fait de ses réglages
shearctl tag shc1…       une étiquette de minage, en hexadécimal
shearctl fees [export]   le fichier des frais de la pool ; export : en faire une copie pour root
EOF
        ;;
esac
CTL_EOF
install -m 0755 -o root -g root "$CTL.new" "$CTL"; rm -f "$CTL.new"
info "installée : $CTL"

say "Service"
install -m 0644 -o root -g root "$PACK_DIR/shear-sentinel.service" "$UNIT"
install -d -m 0755 -o root -g root "$DROPIN_DIR"
cat > "$DROPIN_DIR/xtrapool.conf" <<EOF
# Written by install-node.sh. The pack's own unit is left as the project ships it; this
# names the settings file and brings the node back after a failure (the project's unit
# leaves it stopped).
[Service]
ExecStart=
ExecStart=$PACK_DIR/shear-sentinel --datadir $NODE_HOME --config $NODE_JSON
Restart=on-failure
RestartSec=15
LimitNOFILE=65536
EOF
chmod 0644 "$DROPIN_DIR/xtrapool.conf"
info "unité : $UNIT, complétée par $DROPIN_DIR/xtrapool.conf"

# The firewall of this machine: the two optional ports, to the machines named and no other.
if [ -n "$WALLET_LISTEN$MINER_LISTEN" ]; then
    if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
        for target in "$WALLET_LISTEN" "$MINER_LISTEN"; do
            [ -n "$target" ] || continue
            for from in "${ALLOW[@]}"; do
                ufw allow from "$from" to "${target%%:*}" port "${target##*:}" proto tcp comment 'Shear' >/dev/null \
                    && info "ufw : $from autorisé vers ${target}" || info "ATTENTION : ufw a refusé la règle pour $from vers $target"
            done
        done
    else
        info "ATTENTION : ufw absent ou inactif : ${WALLET_LISTEN:+$WALLET_LISTEN }${MINER_LISTEN:-} sont joignables par tout le réseau local."
        info "            Ces ports ne demandent aucun identifiant."
    fi
fi

say "Horloge"
# The node refuses a header more than 15 seconds ahead of its own clock.
REMOTE=""; REFERENCE=""
for REFERENCE in github.com nodejs.org; do
    REMOTE="$(curl -sI --max-time 8 "https://$REFERENCE/" 2>/dev/null | tr -d '\r' | sed -n 's/^[Dd]ate: \(.*\)$/\1/p' | tail -n 1 || true)"
    [ -z "$REMOTE" ] || break
done
if [ -n "$REMOTE" ] && REMOTE_S="$(date -u -d "$REMOTE" +%s 2>/dev/null)"; then
    DRIFT=$(( $(date -u +%s) - REMOTE_S ))
    if [ "${DRIFT#-}" -gt 10 ]; then
        info "ATTENTION : l'horloge de cette machine s'écarte de ${DRIFT} s de celle de $REFERENCE. Dans un conteneur,"
        info "            l'horloge est celle de l'hôte : y vérifier la synchronisation (timedatectl)."
    else
        info "écart avec $REFERENCE : ${DRIFT} s"
    fi
else
    info "heure de référence non lue ; à contrôler : timedatectl"
fi

say "Démarrage"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet shear-sentinel
    SINCE="$(date '+%Y-%m-%d %H:%M:%S')"
    if [ "$NEW_PACK" -eq 1 ] || [ "$CHANGED_SETTINGS" -eq 1 ] || ! systemctl is-active --quiet shear-sentinel; then
        systemctl restart shear-sentinel
        UP=""
        for _ in $(seq 1 60); do
            UP="$(journalctl -u shear-sentinel --since "$SINCE" --no-pager -o cat 2>/dev/null | grep -m1 'node up:' || true)"
            [ -z "$UP" ] || break
            systemctl is-active --quiet shear-sentinel || break
            sleep 2
        done
        if [ -n "$UP" ]; then
            info "$UP"
        elif systemctl is-active --quiet shear-sentinel; then
            info "le nœud tourne mais n'a pas encore écrit « node up » (il relit sa chaîne) : shearctl log"
        else
            info "ATTENTION : le service ne démarre pas. Dernières lignes de son journal :"
            journalctl -u shear-sentinel -n 15 --no-pager 2>&1 | sed 's/^/      /'
            info "Dans un conteneur Proxmox, une erreur « status=226/NAMESPACE » demande l'option « nesting » du conteneur."
        fi
    else
        info "rien n'a changé : le nœud n'est pas redémarré"
    fi
    if [ "$POOL_WAS_ACTIVE" -eq 1 ]; then
        info "la pool était en marche : relancer ./install-pool.sh, qui la remet au code de cette version"
    fi
else
    info "systemd inactif : service non démarré. À la main :"
    info "  runuser -u $NODE_USER -- $PACK_DIR/shear-sentinel --datadir $NODE_HOME --config $NODE_JSON"
fi

say "Fait"
info "État :            shearctl status"
info "Journal :         shearctl log"
info "Le nœud écrit une ligne par minute : hauteur, pairs, transactions en attente."
info "Suite : le portefeuille Continuum sur le PC, puis ./install-pool.sh (voir Installer_Shear.md)."
