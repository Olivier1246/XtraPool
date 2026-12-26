#!/usr/bin/env bash
# Shear (SHE) pool for XtraPool: step 2, on the machine of the node (install-node.sh).
#
# The pool is the Shear project's own pool server (pool/ of its repository), taken at the
# tag of the node's version and run on the Node.js runtime and the native modules of the
# node's pack: the pool's code is the node's code, and nothing is compiled.
#
# This pool holds NO coins and pays nobody: what miners earn is claimed by their own
# wallets from the chain. Its only income is a fee the miner's share itself commits to
# (0.5 % unless asked otherwise), claimed by the owner's wallet (Continuum) with the file
# the pool writes: /var/lib/shear-pool/fees/pool-fee-shares.ndjson. That file is kept as a
# wallet is kept: without a line, that share's fee is nobody's.
#
# What it installs:
#   /opt/shear-pool/src             the Shear source at the tag, owned by root
#   account "shear-pool"            runs the pool; /var/lib/shear-pool (that account only)
#   /etc/shear/pool.env             the pool's settings (the fee tag is public: no secret)
#   shear-pool.service              the pool: miners on 127.0.0.1:3333, figures on
#                                   127.0.0.1:8088 (the program allows nothing else)
#   account "shear-front", /usr/local/lib/shear/xtrapool-shear-front.mjs,
#   /etc/shear/front.env, shear-front.service
#                                   the front: gives the miners' port and the read-only
#                                   figures an address the gateway can reach. This script
#                                   carries its code at its end, with its SHA-256
#
# The pool server of XtraPool (the VPS) only relays the miners' port and reads the
# figures: installation/install.sh --shear-upstream <address of this machine>.
#
# It can be run again: an option not given keeps the value in place.
#
# Usage (as root):   ./install-pool.sh --fee-tag shc1...
#
# Tried on the lab (Ubuntu 24.04, no systemd) on 2026-12-26, on a private chain, with the
# project's miner. systemd, a Proxmox container and the main network could not be tried there.

set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

# The source that was read and tried: tag v11.3.1, the tag of Shear Sentinel 11.3.1.
SRC_REPO="https://github.com/r45ku1/SHEAR"
SRC_TAG="v11.3.1"
SRC_COMMIT="df8a3297d2256dd8e2a2a10cdb71b3d115691f94"
SRC_VERSION="11.3.1"

PACK_DIR=/opt/shear-sentinel
RUNTIME="$PACK_DIR/runtime/node"
ETC=/etc/shear
NODE_ENV="$ETC/node.env"
POOL_ENV="$ETC/pool.env"
FRONT_ENV="$ETC/front.env"
STATE="$ETC/pool-install.env"
BASE=/opt/shear-pool
SRC="$BASE/src"
POOL_USER=shear-pool
POOL_HOME=/var/lib/shear-pool
FRONT_USER=shear-front
LIBEXEC=/usr/local/lib/shear
FRONT_BIN="$LIBEXEC/xtrapool-shear-front.mjs"
POOL_MINERS=127.0.0.1:3333
POOL_STATS=127.0.0.1:8088

FEE=""; FEE_TAG=""
PORT=""; STATS_PORT=""; LISTEN=""; GATEWAY=""
ALLOW=(); ALLOW_GIVEN=0
MAX_CONNECTIONS=""; MEMORY_MAX=""
TAG_GIVEN=""; COMMIT_GIVEN=""
SKIP_PACKAGES=0

usage() {
    cat <<'EOF'
Usage: install-pool.sh [options]          (as root, after install-node.sh)

  --fee PERCENT        What the pool takes of each share: 0, 0.5, 1, 1.5 or 2 (the only
                       rates the chain has). Default on a first run: 0.5
  --fee-tag TAG        The mining tag of the wallet that will claim the fees: the shc1...
                       text of Continuum's Flux tab (87 characters). Needed for any fee
                       above 0. It is public: it spends nothing
  --port PORT          Miners' port offered to the gateway (default 3346)
  --stats-port PORT    Read-only figures port offered to the gateway (default 8658)
  --listen ADDRESS     Address of this machine on the local network (default: found)
  --gateway IP         The gateway of the tunnel, the only machine allowed to reach the
                       two ports (default 192.168.0.38)
  --allow IP           One more machine allowed to reach them, for a first try from the
                       local network (can be repeated)
  --no-allow           Forget the machines given with --allow (rules already in ufw are
                       left to remove by hand)
  --max-connections N  Miner connections held at once by the front (default 2000)
  --memory-max MB      Memory the pool may use before systemd stops it (default 1536,
                       the figure of the project's own unit)
  --tag TAG --commit HEX
                       Another tag of the Shear source, with its full commit. Both are
                       needed. It must be the tag of the node's version. NOT read or tried
  --skip-packages      Do not install system packages (they must already be there)
  -h, --help           This help
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --fee)             FEE="${2:-}"; shift 2 ;;
        --fee-tag)         FEE_TAG="${2:-}"; shift 2 ;;
        --port)            PORT="${2:-}"; shift 2 ;;
        --stats-port)      STATS_PORT="${2:-}"; shift 2 ;;
        --listen)          LISTEN="${2:-}"; shift 2 ;;
        --gateway)         GATEWAY="${2:-}"; shift 2 ;;
        --allow)           ALLOW+=("${2:-}"); ALLOW_GIVEN=1; shift 2 ;;
        --no-allow)        ALLOW=(); ALLOW_GIVEN=1; shift ;;
        --max-connections) MAX_CONNECTIONS="${2:-}"; shift 2 ;;
        --memory-max)      MEMORY_MAX="${2:-}"; shift 2 ;;
        --tag)             TAG_GIVEN="${2:-}"; shift 2 ;;
        --commit)          COMMIT_GIVEN="${2:-}"; shift 2 ;;
        --skip-packages)   SKIP_PACKAGES=1; shift ;;
        -h|--help)         usage; exit 0 ;;
        *)                 usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
IPV4='^[0-9]{1,3}(\.[0-9]{1,3}){3}$'

# The front's code travels at the end of this very file. It is checked before anything is
# changed on the machine: a script cut or damaged on its way stops here.
SELF="${BASH_SOURCE[0]}"
MARK_LINE="$(grep -n -m1 '^#__XTRAPOOL_SHEAR_FRONT__ sha256=[0-9a-f]\{64\}$' "$SELF" | cut -d: -f1 || true)"
[ -n "$MARK_LINE" ] || die "ce script est incomplet (la partie « front » manque à sa fin) : le copier de nouveau."
FRONT_SHA="$(sed -n "${MARK_LINE}s/^.*sha256=//p" "$SELF")"
FRONT_GOT="$(tail -n +"$((MARK_LINE + 1))" "$SELF" | sha256sum | cut -d' ' -f1)"
[ "$FRONT_GOT" = "$FRONT_SHA" ] || die "ce script est abîmé (empreinte de sa partie « front » : $FRONT_GOT, attendue : $FRONT_SHA) : le copier de nouveau."

kept() { [ -r "$1" ] && sed -n "s/^$2=\"\\{0,1\\}\\([^\"]*\\)\"\\{0,1\\}\$/\\1/p" "$1" | tail -n 1 || true; }

[ -x "$RUNTIME" ] && [ -r "$NODE_ENV" ] || die "le nœud n'est pas installé sur cette machine : lancer d'abord ./install-node.sh"
NODE_VERSION="$(kept "$NODE_ENV" NODE_VERSION)"
NETWORK="$(kept "$NODE_ENV" NODE_NETWORK)"
REGTEST_GENESIS="$(kept "$NODE_ENV" NODE_REGTEST_GENESIS)"
grep -q '"ownPeers"' "$ETC/sentinel.json" 2>/dev/null && grep -q '"127.0.0.1"' "$ETC/sentinel.json" \
    || die "les réglages du nœud ne gardent pas de place à la pool (ownPeers) : relancer ./install-node.sh"
case "$NETWORK" in
    mainnet) BOOK=shear-mainnet-q1; PEER_PORT=30303 ;;
    regtest) BOOK=shear-regtest-q1; PEER_PORT=30603
             [ -n "$REGTEST_GENESIS" ] || die "réseau regtest sans heure de départ dans $NODE_ENV." ;;
    *)       die "réseau « $NETWORK » : ce script sert le réseau principal (et regtest pour le laboratoire)." ;;
esac

if [ -n "$TAG_GIVEN$COMMIT_GIVEN" ]; then
    [[ "$TAG_GIVEN" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "--tag : une étiquette du type v11.3.1, avec --commit."
    [[ "$COMMIT_GIVEN" =~ ^[0-9a-f]{40}$ ]] || die "--commit : le commit complet de cette étiquette, 40 caractères hexadécimaux, avec --tag."
    SRC_TAG="$TAG_GIVEN"; SRC_COMMIT="$COMMIT_GIVEN"; SRC_VERSION="${TAG_GIVEN#v}"
fi
[ "$NODE_VERSION" = "$SRC_VERSION" ] || die "le nœud installé est en $NODE_VERSION et ce script installe la pool de la version $SRC_VERSION : les deux doivent être de la même version (voir --tag et --commit, ou mettre le nœud à jour)."

# Options: what is given now, else what the last run kept, else the default.
[ -n "$FEE" ] || FEE="$(kept "$STATE" POOL_FEE)"; [ -n "$FEE" ] || FEE=0.5
[ -n "$FEE_TAG" ] || FEE_TAG="$(kept "$STATE" POOL_FEE_TAG)"
[ -n "$PORT" ] || PORT="$(kept "$STATE" POOL_PORT)"; [ -n "$PORT" ] || PORT=3346
[ -n "$STATS_PORT" ] || STATS_PORT="$(kept "$STATE" POOL_STATS_PORT)"; [ -n "$STATS_PORT" ] || STATS_PORT=8658
[ -n "$LISTEN" ] || LISTEN="$(kept "$STATE" POOL_LISTEN)"
[ -n "$GATEWAY" ] || GATEWAY="$(kept "$STATE" POOL_GATEWAY)"; [ -n "$GATEWAY" ] || GATEWAY=192.168.0.38
[ -n "$MAX_CONNECTIONS" ] || MAX_CONNECTIONS="$(kept "$STATE" POOL_MAX_CONNECTIONS)"; [ -n "$MAX_CONNECTIONS" ] || MAX_CONNECTIONS=2000
[ -n "$MEMORY_MAX" ] || MEMORY_MAX="$(kept "$STATE" POOL_MEMORY_MAX)"; [ -n "$MEMORY_MAX" ] || MEMORY_MAX=1536
if [ "$ALLOW_GIVEN" -eq 0 ]; then read -r -a ALLOW <<< "$(kept "$STATE" POOL_ALLOW)"; fi

case "$FEE" in 0) FEE_BPS=0 ;; 0.5) FEE_BPS=50 ;; 1) FEE_BPS=100 ;; 1.5) FEE_BPS=150 ;; 2) FEE_BPS=200 ;;
    *) die "--fee : 0, 0.5, 1, 1.5 ou 2 (les seuls taux que la chaîne accepte)." ;; esac
port_ok() { [[ "$1" =~ ^[0-9]{4,5}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ]; }
port_ok "$PORT" || die "--port : un numéro de port entre 1024 et 65535."
port_ok "$STATS_PORT" || die "--stats-port : un numéro de port entre 1024 et 65535."
[ "$PORT" != "$STATS_PORT" ] || die "--port et --stats-port : deux ports différents."
for p in "$PORT" "$STATS_PORT"; do
    case "$p" in 3333|8088|30303|30505|44044) die "le port $p est celui d'un service du nœud ou de la pool sur cette machine : en choisir un autre." ;; esac
done
[[ "$GATEWAY" =~ $IPV4 ]] || die "--gateway : une adresse IPv4."
for a in "${ALLOW[@]}"; do [[ "$a" =~ $IPV4 ]] || die "--allow : une adresse IPv4 ($a)."; done
[[ "$MAX_CONNECTIONS" =~ ^[0-9]{1,6}$ ]] && [ "$MAX_CONNECTIONS" -ge 1 ] || die "--max-connections : un nombre de 1 à 999999."
[[ "$MEMORY_MAX" =~ ^[0-9]{3,6}$ ]] && [ "$MEMORY_MAX" -ge 512 ] || die "--memory-max : des mégaoctets, 512 au moins."
# The addresses of this machine, one a line (ip where it is there, else hostname).
own_addresses() {
    if command -v ip >/dev/null; then ip -4 -o addr show 2>/dev/null | sed -n 's/.* inet \([0-9.]*\)\/.*/\1/p'
    else hostname -I 2>/dev/null | tr ' ' '\n'; fi | grep -E "$IPV4" || true
}
if [ -z "$LISTEN" ]; then
    LISTEN="$(ip -4 -o route get 192.0.2.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1 || true)"
    [ -n "$LISTEN" ] || LISTEN="$(own_addresses | grep -v '^127\.' | head -n 1 || true)"
fi
[[ "$LISTEN" =~ $IPV4 ]] || die "adresse de cette machine introuvable : la donner avec --listen."
case "$LISTEN" in 127.*|0.*) die "--listen : l'adresse de cette machine sur le réseau local, pas $LISTEN." ;; esac
own_addresses | grep -qxF "$LISTEN" || die "--listen : $LISTEN n'est pas une adresse de cette machine."

# The fee tag, as the pool wants it: 96 hexadecimal characters. The node's own code reads
# the shc1 text (its checksum refuses a mistyped tag).
FEE_TAG_HEX=""
if [ -n "$FEE_TAG" ]; then
    if [[ "$FEE_TAG" =~ ^(shc1[0-9a-z]+|SHC1[0-9A-Z]+)$ ]]; then
        FEE_TAG_HEX="$("$RUNTIME" --input-type=module -e '
import { decodeClaimTag } from "/opt/shear-sentinel/crypto/qr/claim_tag_text.js";
try { process.stdout.write(decodeClaimTag(process.argv[1]).toString("hex")); } catch (e) { process.stderr.write(e.message); process.exit(1); }
' "$FEE_TAG" 2>/dev/null)" || die "--fee-tag : étiquette refusée par le code du nœud (une faute de frappe ?). La copier depuis l'onglet Flux de Continuum, en entier."
    else
        die "--fee-tag : le texte shc1… de l'onglet Flux de Continuum (87 caractères)."
    fi
    [[ "$FEE_TAG_HEX" =~ ^[0-9a-f]{96}$ ]] || die "--fee-tag : étiquette illisible."
fi
if [ "$FEE_BPS" -ne 0 ] && [ -z "$FEE_TAG_HEX" ]; then
    die "des frais de $FEE % demandent l'étiquette de minage du portefeuille qui les réclamera : --fee-tag shc1…
         (Continuum, onglet Flux). Pour un premier essai sans portefeuille : --fee 0."
fi

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable (sinon --skip-packages)."
    PACKAGES=(git ca-certificates curl coreutils util-linux hostname)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi
for tool in git curl sha256sum runuser install cmp; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done

say "Code de la pool ($SRC_TAG)"
[ "$SRC_TAG" = "v11.3.1" ] && [ "$SRC_COMMIT" = "df8a3297d2256dd8e2a2a10cdb71b3d115691f94" ] \
    || info "ATTENTION : $SRC_TAG ($SRC_COMMIT) n'est pas le code qui a été lu et essayé."
SRC_STAMP="$BASE/.xtrapool-src"
NEW_SRC=0
if [ "$(sed -n '1p' "$SRC_STAMP" 2>/dev/null)" = "$SRC_COMMIT" ] && [ -r "$SRC/pool/src/main.js" ]; then
    info "déjà en place : $SRC (commit $SRC_COMMIT)"
else
    WORK="$(mktemp -d /tmp/shear-pool.XXXXXX)"
    trap 'rm -rf "$WORK"' EXIT
    info "copie de $SRC_REPO à l'étiquette $SRC_TAG"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$SRC_TAG" "$SRC_REPO" "$WORK/src" \
        || die "copie du dépôt en échec (réseau, ou étiquette $SRC_TAG absente)."
    GOT="$(git -C "$WORK/src" rev-parse HEAD)"
    [ "$GOT" = "$SRC_COMMIT" ] || die "l'étiquette $SRC_TAG désigne le commit $GOT ; attendu : $SRC_COMMIT. Rien n'est installé."
    rm -rf "$WORK/src/.git"
    [ -r "$WORK/src/pool/src/main.js" ] || die "pool/src/main.js absent du dépôt à cette étiquette."
    NEW_SRC=1
fi
CHECK_SRC="$SRC"; [ "$NEW_SRC" -eq 0 ] || CHECK_SRC="$WORK/src"
# The pool runs the node's code: every file of the installed pack must be the same file in
# this source (the native modules and the proof verifier are compiled: they come from the pack).
DIFFER=0; COUNT=0
while IFS= read -r -d '' f; do
    rel="${f#"$PACK_DIR"/}"
    case "$rel" in *.node|sentinel/bin/shear-qr-binius-spend) continue ;; esac
    COUNT=$((COUNT + 1))
    if ! cmp -s "$f" "$CHECK_SRC/$rel"; then DIFFER=$((DIFFER + 1)); info "différent du pack du nœud : $rel"; fi
done < <(find "$PACK_DIR/crypto" "$PACK_DIR/sentinel" "$PACK_DIR/sheark-miner" "$PACK_DIR/config" -type f -print0)
[ "$COUNT" -ge 40 ] || die "le pack du nœud ne contient que $COUNT fichiers à comparer : installation du nœud incomplète."
[ "$DIFFER" -eq 0 ] || die "$DIFFER fichier(s) de ce code diffèrent de ceux du nœud installé : la pool et le nœud ne seraient pas le même programme. Rien n'est installé."
info "les $COUNT fichiers du pack du nœud sont identiques dans ce code"

say "Comptes et dossiers"
for account in "$POOL_USER" "$FRONT_USER"; do
    if id "$account" >/dev/null 2>&1; then
        info "compte $account : déjà là"
    else
        useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$account"
        info "compte $account créé"
    fi
done
install -d -m 0755 -o root -g root "$BASE" "$LIBEXEC" "$ETC"
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$POOL_HOME" "$POOL_HOME/verify" "$POOL_HOME/fees"

stop_services() {
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl stop shear-front shear-pool 2>/dev/null || true
    fi
}
if [ "$NEW_SRC" -eq 1 ]; then
    stop_services
    rm -rf "$SRC.previous"
    [ ! -e "$SRC" ] || mv "$SRC" "$SRC.previous"
    mv "$WORK/src" "$SRC"
    install -m 0755 "$PACK_DIR/crypto/native/shearhash.node" "$SRC/crypto/native/shearhash.node"
    install -m 0755 "$PACK_DIR/crypto/native/qr/hqc/shearhqc.node" "$SRC/crypto/native/qr/hqc/shearhqc.node"
    chown -R root:root "$SRC"; chmod -R go-w "$SRC"; chmod -R a+rX "$SRC"
    printf '%s\n%s\n' "$SRC_COMMIT" "$SRC_TAG" > "$SRC_STAMP"; chmod 0644 "$SRC_STAMP"
    rm -rf "$SRC.previous"
    info "installé : $SRC (modules compilés repris du pack du nœud)"
else
    # The node's pack may have been installed again since: its modules are the ones to run.
    for m in crypto/native/shearhash.node crypto/native/qr/hqc/shearhqc.node; do
        cmp -s "$PACK_DIR/$m" "$SRC/$m" || { stop_services; install -m 0755 "$PACK_DIR/$m" "$SRC/$m"; info "module repris du pack du nœud : $m"; }
    done
fi

say "Réglages de la pool"
{
    printf '# Written by install-pool.sh; read by shear-pool.service. No secret here: the fee tag is public.\n'
    printf 'SHEAR_NETWORK=%s\nSHEAR_SENTINEL=127.0.0.1:%s\n' "$BOOK" "$PEER_PORT"
    [ -z "$REGTEST_GENESIS" ] || printf 'SHEAR_REGTEST_GENESIS=%s\n' "$REGTEST_GENESIS"
    printf 'SHEAR_VERIFY_DIR=%s/verify\nSHEAR_QR_VERIFIER=%s/sentinel/bin/shear-qr-binius-spend\n' "$POOL_HOME" "$PACK_DIR"
    printf 'SHEAR_STRATUM=%s\nSHEAR_STATS=%s\n' "${POOL_MINERS##*:}" "$POOL_STATS"
    if [ "$FEE_BPS" -ne 0 ]; then
        printf 'SHEAR_FEE_BPS=%s\nSHEAR_FEE_TAG=%s\nSHEAR_FEE_DIR=%s/fees\n' "$FEE_BPS" "$FEE_TAG_HEX" "$POOL_HOME"
    fi
} > "$POOL_ENV.tmp"
chmod 0644 "$POOL_ENV.tmp"; mv -f "$POOL_ENV.tmp" "$POOL_ENV"
{
    printf '# Written by install-pool.sh; read by shear-front.service. No secret here.\n'
    printf 'XSF_LISTEN=%s\nXSF_MINERS_PORT=%s\nXSF_STATS_PORT=%s\nXSF_POOL_MINERS=%s\nXSF_POOL_STATS=%s\n' "$LISTEN" "$PORT" "$STATS_PORT" "$POOL_MINERS" "$POOL_STATS"
    printf 'XSF_FEE_BPS=%s\nXSF_MAX_CONNECTIONS=%s\nXSF_SENTINEL_VERSION=%s\n' "$FEE_BPS" "$MAX_CONNECTIONS" "$NODE_VERSION"
} > "$FRONT_ENV.tmp"
chmod 0644 "$FRONT_ENV.tmp"; mv -f "$FRONT_ENV.tmp" "$FRONT_ENV"
{
    printf '# Written by install-pool.sh: what it was asked, for its next run. No secret here.\n'
    printf 'POOL_FEE="%s"\nPOOL_FEE_TAG="%s"\nPOOL_PORT="%s"\nPOOL_STATS_PORT="%s"\nPOOL_LISTEN="%s"\nPOOL_GATEWAY="%s"\n' "$FEE" "$FEE_TAG" "$PORT" "$STATS_PORT" "$LISTEN" "$GATEWAY"
    printf 'POOL_ALLOW="%s"\nPOOL_MAX_CONNECTIONS="%s"\nPOOL_MEMORY_MAX="%s"\n' "${ALLOW[*]:-}" "$MAX_CONNECTIONS" "$MEMORY_MAX"
} > "$STATE.tmp"
chmod 0644 "$STATE.tmp"; mv -f "$STATE.tmp" "$STATE"
if [ "$FEE_BPS" -ne 0 ]; then
    info "frais : $FEE % de chaque part, pour l'étiquette $FEE_TAG"
    info "secrets des frais : $POOL_HOME/fees/pool-fee-shares.ndjson (à garder comme un portefeuille)"
else
    info "frais : aucun"
fi
info "réseau : $NETWORK ; nœud : 127.0.0.1:$PEER_PORT"

say "Relais local (front)"
tail -n +"$((MARK_LINE + 1))" "$SELF" > "$FRONT_BIN.new"
[ "$(sha256sum "$FRONT_BIN.new" | cut -d' ' -f1)" = "$FRONT_SHA" ] || { rm -f "$FRONT_BIN.new"; die "écriture du front en échec."; }
install -m 0644 -o root -g root "$FRONT_BIN.new" "$FRONT_BIN"; rm -f "$FRONT_BIN.new"
CHECKED="$(runuser -u "$FRONT_USER" -- env XSF_CHECK=1 $(grep -v '^#' "$FRONT_ENV" | tr '\n' ' ') "$RUNTIME" "$FRONT_BIN" 2>&1)" \
    || die "le front refuse ses réglages : $CHECKED"
info "installé : $FRONT_BIN ; mineurs $LISTEN:$PORT, chiffres $LISTEN:$STATS_PORT (lecture seule)"

say "Services"
cat > /etc/systemd/system/shear-pool.service <<EOF
# Written by install-pool.sh. The Shear project's pool server, in front of the Shear
# Sentinel node of this machine. It listens on 127.0.0.1 only (miners 3333, figures 8088).
[Unit]
Description=Shear pool (XtraPool): the project's pool server, on this machine's node
After=network-online.target shear-sentinel.service
Wants=network-online.target shear-sentinel.service

[Service]
Type=simple
User=$POOL_USER
Group=$POOL_USER
WorkingDirectory=$SRC
EnvironmentFile=$POOL_ENV
ExecStart=$RUNTIME pool/src/main.js
Restart=always
RestartSec=5
# Exit 2: the settings were refused. Starting again would change nothing.
RestartPreventExitStatus=2
# The pool holds its own copy of the chain in memory.
MemoryAccounting=yes
MemoryHigh=$((MEMORY_MAX * 2 / 3))M
MemoryMax=${MEMORY_MAX}M
LimitNOFILE=16384
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths=$POOL_HOME
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
LockPersonality=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
CapabilityBoundingSet=
# MemoryDenyWriteExecute stays off: RandomX writes code, then runs it (as for the node).

[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/shear-front.service <<EOF
# Written by install-pool.sh. Gives the pool's miners' port and its read-only figures an
# address the gateway can reach. Holds no key, reads nothing of what miners say.
[Unit]
Description=Shear pool (XtraPool): miners' port and read-only figures for the gateway
After=network-online.target shear-pool.service
Wants=network-online.target

[Service]
Type=simple
User=$FRONT_USER
Group=$FRONT_USER
EnvironmentFile=$FRONT_ENV
ExecStart=$RUNTIME $FRONT_BIN
Restart=always
RestartSec=2
LimitNOFILE=16384
MemoryMax=256M
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
LockPersonality=yes
RestrictAddressFamilies=AF_INET AF_INET6
CapabilityBoundingSet=

[Install]
WantedBy=multi-user.target
EOF
chmod 0644 /etc/systemd/system/shear-pool.service /etc/systemd/system/shear-front.service
info "unités : shear-pool.service, shear-front.service"

say "Pare-feu de cette machine"
if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
    for from in "$GATEWAY" "${ALLOW[@]}"; do
        for p in "$PORT" "$STATS_PORT"; do
            ufw allow from "$from" to "$LISTEN" port "$p" proto tcp comment 'XtraPool Shear' >/dev/null \
                && info "ufw : $from autorisé vers $LISTEN:$p" || info "ATTENTION : ufw a refusé la règle pour $from vers $LISTEN:$p"
        done
    done
else
    info "ufw absent ou inactif : les ports $PORT et $STATS_PORT sont joignables par tout le réseau local."
    info "Pour les réserver à la passerelle : ufw allow from $GATEWAY to $LISTEN port $PORT proto tcp ; de même pour $STATS_PORT ; puis ufw enable"
    info "(avant ufw enable, autoriser aussi votre accès SSH)."
fi

say "Démarrage"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl is-active --quiet shear-sentinel || die "le nœud ne tourne pas (systemctl status shear-sentinel) : la pool n'est pas démarrée."
    systemctl enable --quiet shear-pool shear-front
    systemctl restart shear-pool
    systemctl restart shear-front
else
    info "systemd inactif : services non démarrés. À la main, dans deux terminaux :"
    info "  cd $SRC && runuser -u $POOL_USER -- env \$(grep -v '^#' $POOL_ENV) $RUNTIME pool/src/main.js"
    info "  runuser -u $FRONT_USER -- env \$(grep -v '^#' $FRONT_ENV) $RUNTIME $FRONT_BIN"
fi

# The pool takes the chain from its node again at every start, then opens its two ports.
READY=0
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    info "la pool reprend la chaîne auprès du nœud ; attente de sa réponse (trois minutes au plus)…"
    for _ in $(seq 1 90); do
        if curl -s -o /dev/null --max-time 2 "http://$POOL_STATS/api/stats"; then READY=1; break; fi
        systemctl is-active --quiet shear-pool || { sleep 6; systemctl is-active --quiet shear-pool || break; }
        sleep 2
    done
    if [ "$READY" -eq 0 ]; then
        if systemctl is-active --quiet shear-pool; then
            info "la pool tourne mais ne répond pas encore : elle n'a pas fini de reprendre la chaîne. Suivre : shearctl log pool ; puis shearctl status"
        else
            info "ATTENTION : le service shear-pool ne tient pas. Dernières lignes de son journal :"
            journalctl -u shear-pool -n 15 --no-pager 2>&1 | sed 's/^/      /'
            info "(« book_unready » : le nœud n'est pas joint ; « fee_unopened » : frais ou étiquette refusés ;"
            info " « verifier_missing » : pack du nœud incomplet.)"
        fi
    fi
elif curl -s -o /dev/null --max-time 2 "http://$POOL_STATS/api/stats"; then
    READY=1
fi

if [ "$READY" -eq 1 ]; then
    say "Contrôle"
    DOC="$(curl -s --max-time 5 "http://$LISTEN:$STATS_PORT/pool/stats" 2>/dev/null || true)"
    if [ -n "$DOC" ]; then
        printf '%s' "$DOC" | "$RUNTIME" -e '
let t = ""; process.stdin.on("data", (c) => { t += c; }).on("end", () => {
  try {
    const d = JSON.parse(t);
    if (!d.up) { console.log("   ATTENTION : le front répond, mais la pool ne lui répond pas."); return; }
    console.log(`   le front répond : xtrapool-shear ${d.version}, réseau ${d.network}, port des mineurs ${d.port}, frais ${d.fee_percent} %`);
    console.log(`   pool : hauteur ${d.shear.height}, ${Number(d.shear.bits).toFixed(2)} bits, ${d.shear.miners} machine(s)`);
  } catch { console.log("   ATTENTION : réponse illisible du front."); }
});'
    else
        info "ATTENTION : le front ne répond pas sur $LISTEN:$STATS_PORT (shearctl log front)."
    fi
    # One miner's first line, through the front: the pool answers with a job, or says it is
    # still syncing. The name is counted by the pool as a machine seen once.
    ANSWER="$("$RUNTIME" -e '
const net = require("node:net");
const [host, port] = [process.argv[1], Number(process.argv[2])];
const s = net.connect({ host, port });
let t = "";
const end = (code) => { s.destroy(); process.stdout.write(t.split("\n")[0].slice(0, 200)); process.exit(code); };
s.setTimeout(8000, () => end(1));
s.on("error", () => end(1));
s.on("connect", () => s.write("{\"worker\":\"xtrapool-check\"}\n"));
s.on("data", (c) => { t += c; if (t.includes("\n")) end(0); });
s.on("close", () => end(t.includes("\n") ? 0 : 1));
' "$LISTEN" "$PORT" 2>/dev/null || true)"
    case "$ANSWER" in
        '{"ok":true'*)                info "port des mineurs : la pool donne du travail par le front" ;;
        *pool_syncing*)               info "port des mineurs : la pool répond « pool_syncing » (elle rattrape son nœud) ; réessayer dans un moment : shearctl status" ;;
        '')                           info "ATTENTION : port des mineurs : pas de réponse par le front ($LISTEN:$PORT)." ;;
        *)                            info "port des mineurs : réponse de la pool : $ANSWER" ;;
    esac
fi

say "Fait"
info "État :   shearctl status          Journaux : shearctl log pool | front"
info ""
info "Passerelle ($GATEWAY), deux lignes dans la liste « noeuds » de /etc/nftables.conf :"
info "    $LISTEN . $PORT,      # Shear : mineurs"
info "    $LISTEN . $STATS_PORT,      # Shear : chiffres"
info "puis : nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf"
info ""
info "Serveur de la pool (VPS), une fois le dépôt à jour :"
info "    sudo installation/install.sh --shear-upstream $LISTEN"
info ""
info "Un mineur, depuis le réseau local (après --allow SON_ADRESSE) :"
info "    shear-k --claim-key shc1… --pool $LISTEN:$PORT --worker NOM --max-fee $FEE"
exit 0
#__XTRAPOOL_SHEAR_FRONT__ sha256=766a36b3889a944ddbe6deaccf8e9689986cf95b4e6202654d21ee916f69a2f2
#!/usr/bin/env node
// xtrapool-shear-front: what stands between the Shear pool and the rest of XtraPool.
//
// The Shear pool (pool/src/main.js of the Shear project) listens on 127.0.0.1 only: its
// miners' port and its read-only stats service. This program, on the same machine, gives
// both an address the gateway of the local network can reach:
//
//   miners   LISTEN:MINERS_PORT  ->  127.0.0.1:<pool's miners' port>   plain TCP, byte for
//            byte, nothing read, nothing added (the pool reads no PROXY line)
//   figures  LISTEN:STATS_PORT       GET /pool/stats          one document: what this
//                                                             front is, and the pool's own
//                                                             /api/stats inside it
//                                    GET /pool/miner/<name>   the pool's /api/miner/<name>
//            Everything else: 404; any method but GET: 405.
//
// It holds no key and no secret, writes no file, and reads nothing of what miners and the
// pool say to each other. It runs on the Node.js runtime the Shear Sentinel pack carries:
// no module of its own.
//
// Settings (environment; install-pool.sh writes them in /etc/shear/front.env):
//   XSF_LISTEN            address to listen on (the machine's own address on the local network)
//   XSF_MINERS_PORT       miners' port offered (default 3346)
//   XSF_STATS_PORT        figures port offered (default 8658)
//   XSF_POOL_MINERS       the pool's miners' port (default 127.0.0.1:3333)
//   XSF_POOL_STATS        the pool's stats service (default 127.0.0.1:8088)
//   XSF_FEE_BPS           the fee the pool was started with, in basis points (0, 50, 100, 150, 200)
//   XSF_MAX_CONNECTIONS   miner connections held at once (default 2000)
//   XSF_IDLE_SECONDS      a miner connection silent both ways this long is closed (default 1800)
//   XSF_SENTINEL_VERSION  the version of the node pack, for the document (optional)
import net from 'node:net';
import http from 'node:http';

export const VERSION = '0.1.0';
const WORKER_NAME = /^[A-Za-z0-9_-]{1,32}$/;
const FEES_BPS = new Set([0, 50, 100, 150, 200]);

class SettingsError extends Error {}
const bad = (text) => { throw new SettingsError(text); };

function port(text, what) {
  if (!/^[0-9]{1,5}$/.test(text)) bad(`${what}: "${text}" is not a port`);
  const n = Number(text);
  if (n < 1 || n > 65535) bad(`${what}: port ${text} is out of range`);
  return n;
}
function hostPort(text, what) {
  const m = /^([0-9]{1,3}(?:\.[0-9]{1,3}){3}):([0-9]{1,5})$/.exec(text);
  if (!m) bad(`${what}: "${text}" is not ADDRESS:PORT`);
  return { host: m[1], port: port(m[2], what) };
}
function whole(text, what, min, max) {
  if (!/^[0-9]{1,9}$/.test(text)) bad(`${what}: "${text}" is not a whole number`);
  const n = Number(text);
  if (n < min || n > max) bad(`${what}: ${text} is not between ${min} and ${max}`);
  return n;
}

export function settings(env = process.env) {
  const listen = env.XSF_LISTEN || '';
  if (net.isIPv4(listen) === false) bad('XSF_LISTEN: an IPv4 address is needed');
  const s = {
    listen,
    minersPort: port(env.XSF_MINERS_PORT || '3346', 'XSF_MINERS_PORT'),
    statsPort: port(env.XSF_STATS_PORT || '8658', 'XSF_STATS_PORT'),
    poolMiners: hostPort(env.XSF_POOL_MINERS || '127.0.0.1:3333', 'XSF_POOL_MINERS'),
    poolStats: hostPort(env.XSF_POOL_STATS || '127.0.0.1:8088', 'XSF_POOL_STATS'),
    feeBps: whole(env.XSF_FEE_BPS || '0', 'XSF_FEE_BPS', 0, 200),
    maxConnections: whole(env.XSF_MAX_CONNECTIONS || '2000', 'XSF_MAX_CONNECTIONS', 1, 100000),
    idleMs: whole(env.XSF_IDLE_SECONDS || '1800', 'XSF_IDLE_SECONDS', 30, 86400) * 1000,
    sentinelVersion: /^[0-9A-Za-z.+-]{1,32}$/.test(env.XSF_SENTINEL_VERSION || '') ? env.XSF_SENTINEL_VERSION : null,
  };
  if (!FEES_BPS.has(s.feeBps)) bad('XSF_FEE_BPS: one of 0, 50, 100, 150, 200');
  if (s.minersPort === s.statsPort) bad('XSF_MINERS_PORT and XSF_STATS_PORT are the same port');
  return s;
}

const stamp = (line) => process.stdout.write(`${new Date().toISOString()} ${line}\n`);
// One line a subject a minute at most: a pool that is away would otherwise fill the journal.
const lastSaid = new Map();
function sayOnce(subject, line, now = Date.now()) {
  if (now - (lastSaid.get(subject) ?? 0) < 60_000) return;
  lastSaid.set(subject, now);
  stamp(line);
}

// --- miners: a plain relay -------------------------------------------------------------
export function startMiners(s, { log = sayOnce } = {}) {
  const live = new Set();
  const counts = { opened: 0, refused: 0, poolAway: 0 };
  const server = net.createServer({ allowHalfOpen: false, noDelay: true }, (miner) => {
    if (live.size >= s.maxConnections) {
      counts.refused += 1;
      log('full', `miners: ${s.maxConnections} connections held, a new one is refused`);
      miner.destroy();
      return;
    }
    counts.opened += 1;
    live.add(miner);
    const pool = net.connect({ host: s.poolMiners.host, port: s.poolMiners.port, noDelay: true });
    let ended = false;
    const end = () => {
      if (ended) return;
      ended = true;
      live.delete(miner);
      miner.destroy();
      pool.destroy();
    };
    // The pool must answer the dial within five seconds, or the miner is let go: it dials again.
    const dial = setTimeout(() => { counts.poolAway += 1; log('away', 'miners: the pool does not answer on its miners\' port'); end(); }, 5_000);
    let reached = false;
    pool.once('connect', () => { reached = true; clearTimeout(dial); });
    pool.on('error', () => {
      if (!ended && !reached) { counts.poolAway += 1; log('away', 'miners: the pool refuses the connection on its miners\' port'); }
      clearTimeout(dial);
      end();
    });
    miner.on('error', end);
    miner.on('close', () => { clearTimeout(dial); end(); });
    pool.on('close', () => { clearTimeout(dial); end(); });
    // A byte either way is read on one socket and written on the other, so it keeps both
    // awake: a socket's timeout means silence both ways.
    for (const side of [miner, pool]) {
      side.setTimeout(s.idleMs);
      side.on('timeout', end);
    }
    miner.pipe(pool);
    pool.pipe(miner);
  });
  server.maxConnections = s.maxConnections + 64;
  return { server, live, counts };
}

// --- figures: read-only ----------------------------------------------------------------
function poolGet(s, path, { timeoutMs = 3_000, maxBytes = 2 * 1024 * 1024 } = {}) {
  return new Promise((resolve) => {
    const req = http.get({ host: s.poolStats.host, port: s.poolStats.port, path, timeout: timeoutMs, headers: { connection: 'close' } }, (res) => {
      const parts = [];
      let size = 0;
      res.on('data', (c) => {
        size += c.length;
        if (size > maxBytes) { req.destroy(); resolve(null); return; }
        parts.push(c);
      });
      res.on('end', () => resolve({ status: res.statusCode, body: Buffer.concat(parts) }));
      res.on('error', () => resolve(null));
    });
    req.on('timeout', () => { req.destroy(); resolve(null); });
    req.on('error', () => resolve(null));
  });
}

// The network a book names: 'shear-mainnet-q1' is mainnet. Any other text is given as it is.
export function networkOf(book) {
  const m = typeof book === 'string' ? /^shear-(mainnet|testnet|regtest)-/.exec(book) : null;
  return m ? m[1] : null;
}

export function statsDocument(s, shear, minerConnections) {
  const up = shear !== null && typeof shear === 'object' && shear.ok === true;
  return {
    pool: 'xtrapool-shear',
    version: VERSION,
    sentinel: s.sentinelVersion,
    network: up ? networkOf(shear.book) : null,
    port: s.minersPort,
    fee_percent: s.feeBps / 100,
    proxy_protocol: false,
    front_connections: minerConnections,
    up,
    shear: up ? shear : null,
  };
}

export function startFigures(s, miners) {
  let kept = null;      // { at, text }: the pool is asked once every two seconds at most
  let asking = null;
  async function stats() {
    const now = Date.now();
    if (kept !== null && now - kept.at < 2_000) return kept.text;
    if (asking === null) {
      asking = (async () => {
        const got = await poolGet(s, '/api/stats');
        let shear = null;
        if (got !== null && got.status === 200) {
          try { shear = JSON.parse(got.body.toString('utf8')); } catch { shear = null; }
        }
        kept = { at: Date.now(), text: `${JSON.stringify(statsDocument(s, shear, miners.live.size))}\n` };
        asking = null;
        return kept.text;
      })();
    }
    return asking;
  }
  const send = (res, status, text) => {
    res.writeHead(status, {
      'content-type': 'application/json; charset=utf-8',
      'content-length': Buffer.byteLength(text),
      'cache-control': 'no-store',
      'x-content-type-options': 'nosniff',
      connection: 'close',
    });
    res.end(text);
  };
  const server = http.createServer(async (req, res) => {
    try {
      if (req.method !== 'GET') { send(res, 405, '{"ok":false,"reason":"method"}\n'); return; }
      const path = (req.url || '').split('?', 1)[0];
      if (path === '/pool/stats') { send(res, 200, await stats()); return; }
      const m = /^\/pool\/miner\/([^/]+)$/.exec(path);
      if (m && WORKER_NAME.test(m[1])) {
        const got = await poolGet(s, `/api/miner/${m[1]}`, { maxBytes: 64 * 1024 });
        if (got === null) { send(res, 502, '{"ok":false,"reason":"pool_away"}\n'); return; }
        if (got.status === 200 || got.status === 404) { send(res, got.status, `${got.body.toString('utf8').trimEnd()}\n`); return; }
        send(res, 502, '{"ok":false,"reason":"pool_answer"}\n');
        return;
      }
      send(res, 404, '{"ok":false,"reason":"not_found"}\n');
    } catch {
      try { send(res, 500, '{"ok":false,"reason":"front"}\n'); } catch { /* the client has gone */ }
    }
  });
  server.requestTimeout = 10_000;
  server.headersTimeout = 5_000;
  server.keepAliveTimeout = 1;
  server.maxConnections = 256;
  return { server };
}

function listen(server, host, port) {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => { server.off('error', reject); resolve(); });
  });
}

export async function main(env = process.env) {
  let s;
  try {
    s = settings(env);
  } catch (e) {
    if (!(e instanceof SettingsError)) throw e;
    process.stderr.write(`xtrapool-shear-front: ${e.message}\n`);
    return 2;
  }
  if (env.XSF_CHECK === '1') {
    process.stdout.write(`${JSON.stringify({ ok: true, version: VERSION, ...s })}\n`);
    return 0;
  }
  const miners = startMiners(s);
  const figures = startFigures(s, miners);
  try {
    await listen(miners.server, s.listen, s.minersPort);
    await listen(figures.server, s.listen, s.statsPort);
  } catch (e) {
    process.stderr.write(`xtrapool-shear-front: cannot listen on ${s.listen}: ${e.code || e.message}\n`);
    return 1;
  }
  stamp(`xtrapool-shear-front ${VERSION}: miners ${s.listen}:${s.minersPort} -> ${s.poolMiners.host}:${s.poolMiners.port}, figures ${s.listen}:${s.statsPort} (read-only), fee ${s.feeBps / 100}%, ${s.maxConnections} connections at most`);
  let last = '';
  setInterval(() => {
    const line = `miners: ${miners.live.size} connections held, ${miners.counts.opened} opened, ${miners.counts.refused} refused, ${miners.counts.poolAway} with the pool away`;
    if (line !== last) { last = line; stamp(line); }
  }, 600_000).unref();
  const stop = () => {
    stamp('stopping');
    miners.server.close();
    figures.server.close();
    for (const c of miners.live) c.destroy();
    setTimeout(() => process.exit(0), 200);
  };
  process.on('SIGTERM', stop);
  process.on('SIGINT', stop);
  return null;
}

import { fileURLToPath } from 'node:url';
import path from 'node:path';
if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  main().then((code) => { if (code !== null) process.exit(code); });
}
