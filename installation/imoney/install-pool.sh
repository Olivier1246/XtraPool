#!/usr/bin/env bash
# Internet Money (IMN) pool for XtraPool: step 2, on the machine of the node (install-node.sh).
#
# The pool is the Internet Money project's own pool server, "imoney-stratum --pool", built
# by install-node.sh from the same source as the node. Nothing is written for it here.
#
# THIS POOL HOLDS COINS. Every block it finds pays the pool's own address; the pool keeps its
# fee and pays the miners by itself. Its key is one file, /var/lib/imoney-pool/pool-key.hex,
# made at the first start and NOT encrypted: whoever has it can spend the pool's coins.
# It stays on this machine, never on the pool server (the VPS). Keep a copy: imnctl backup.
# What the pool owes is in /var/lib/imoney-pool/pool-state.json.
#
# What it installs:
#   account "imoney-pool"           runs the pool; /var/lib/imoney-pool (that account only)
#   /etc/imoney/pool.env            the pool's settings (no secret in it)
#   /usr/local/lib/imoney/wait-node.sh
#                                   run before each start: waits for the node's API and, on
#                                   a public network, for one peer at least (a pool on a
#                                   node alone mines a chain nobody else has)
#   imoney-pool.service             the pool: miners' port on the address of this machine,
#                                   for the gateway only; its own figures on 127.0.0.1:18558
#   /usr/local/lib/imoney/xtrapool-imoney-front.py, imoney-front.service
#                                   the figures in the shape XtraPool's site reads
#                                   (/pool/stats, /pool/miner/ADDRESS), read-only, on the
#                                   address of this machine, for the gateway only. It reads
#                                   the pool and the node on 127.0.0.1 and holds no key
#   imoney-solo.service             only with --solo-port: the same program without --pool.
#                                   Each miner then mines to its own address; the pool
#                                   holds nothing of it and takes NO fee
#
# The pool server of XtraPool (the VPS) only relays the miners' ports and reads the figures.
#
# It can be run again: an option not given keeps the value in place.
#
# Usage (as root):   ./install-pool.sh
#
# Tried on the lab (Ubuntu 24.04, no systemd) on 2026-12-26, on a private network, with the
# project's miner on a software OpenCL (again with version 1.0.0 on 2027-01-01). systemd, a Proxmox container, the gateway, a real
# graphics card and the main network could not be tried there.

set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

BIN=/opt/imoney/bin
ETC=/etc/imoney
NODE_ENV="$ETC/node.env"
POOL_ENV="$ETC/pool.env"
POOL_USER=imoney-pool
POOL_HOME=/var/lib/imoney-pool
LIBEXEC=/usr/local/lib/imoney
WAIT="$LIBEXEC/wait-node.sh"
FRONT="$LIBEXEC/xtrapool-imoney-front.py"
FRONT_ENV="$ETC/front.env"
FRONT_UNIT=/etc/systemd/system/imoney-front.service
POOL_STATUS=127.0.0.1:18558
UNIT=/etc/systemd/system/imoney-pool.service
SOLO_UNIT=/etc/systemd/system/imoney-solo.service

FEE=""; MIN_PAYOUT=""
PORT=""; STATS_PORT=""; LISTEN=""; GATEWAY=""
SOLO_PORT=""; SOLO_GIVEN=0
PUBLIC=""
ALLOW=(); ALLOW_GIVEN=0
MAX_MINERS=""
NO_RESTART=0

usage() {
    cat <<'EOF'
Usage: install-pool.sh [options]          (as root, after install-node.sh)

  --fee PERCENT        What the pool keeps of each block reward, 0 to 100, two decimals at
                       most (default on a first run: 1)
  --min-payout IMN     Smallest balance the pool pays out (default 1)
  --port PORT          Miners' port offered to the gateway (default 3351)
  --stats-port PORT    Read-only figures port offered to the gateway (default 8662)
  --solo-port PORT     Also run a solo port: each miner mines to its own address, the pool
                       takes no fee on it and pays nothing (suggested: 3352)
  --no-solo            Remove the solo port
  --public-address HOST:PORT
                       What the pool's own page tells miners to connect to
                       (default xtrapool.net:<port>)
  --listen ADDRESS     Address of this machine on the local network (default: found)
  --gateway IP         The gateway of the tunnel, the only machine allowed to reach the
                       ports (default 192.168.0.38)
  --allow IP           One more machine allowed to reach them, for a first try from the
                       local network (can be repeated)
  --no-allow           Forget the machines given with --allow (rules already in ufw are
                       left to remove by hand)
  --max-miners N       Miner connections held at once, per port (default 256, the
                       project's own; one thread each)
  --no-restart         Write everything and leave the running pool alone: what changed
                       applies at its next start (a start drops the shares not yet
                       attached to a block)
  -h, --help           This help
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --fee)            FEE="${2:-}"; shift 2 ;;
        --min-payout)     MIN_PAYOUT="${2:-}"; shift 2 ;;
        --port)           PORT="${2:-}"; shift 2 ;;
        --stats-port)     STATS_PORT="${2:-}"; shift 2 ;;
        --solo-port)      SOLO_PORT="${2:-}"; SOLO_GIVEN=1; shift 2 ;;
        --no-solo)        SOLO_PORT=""; SOLO_GIVEN=1; shift ;;
        --public-address) PUBLIC="${2:-}"; shift 2 ;;
        --listen)         LISTEN="${2:-}"; shift 2 ;;
        --gateway)        GATEWAY="${2:-}"; shift 2 ;;
        --allow)          ALLOW+=("${2:-}"); ALLOW_GIVEN=1; shift 2 ;;
        --no-allow)       ALLOW=(); ALLOW_GIVEN=1; shift ;;
        --max-miners)     MAX_MINERS="${2:-}"; shift 2 ;;
        --no-restart)     NO_RESTART=1; shift ;;
        -h|--help)        usage; exit 0 ;;
        *)                usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
IPV4='^[0-9]{1,3}(\.[0-9]{1,3}){3}$'
kept() { [ -r "$1" ] && sed -n "s/^$2=\"\\{0,1\\}\\([^\"]*\\)\"\\{0,1\\}\$/\\1/p" "$1" | tail -n 1 || true; }

[ -r "$NODE_ENV" ] && [ -x "$BIN/imoney-stratum" ] || die "le nœud n'est pas installé sur cette machine : lancer d'abord ./install-node.sh."
for tool in curl jq runuser install python3; do command -v "$tool" >/dev/null || die "programme absent : $tool"; done
RPC="$(kept "$NODE_ENV" NODE_RPC)"; [ -n "$RPC" ] || RPC=127.0.0.1:18556
NETWORK="$(kept "$NODE_ENV" NODE_NETWORK)"
VERSION="$(kept "$NODE_ENV" NODE_VERSION)"

# An option not given keeps what the last run was asked.
[ -n "$FEE" ]        || FEE="$(kept "$POOL_ENV" POOL_FEE)";               [ -n "$FEE" ] || FEE=1
[ -n "$MIN_PAYOUT" ] || MIN_PAYOUT="$(kept "$POOL_ENV" POOL_MIN_PAYOUT)"; [ -n "$MIN_PAYOUT" ] || MIN_PAYOUT=1
[ -n "$PORT" ]       || PORT="$(kept "$POOL_ENV" POOL_PORT)";             [ -n "$PORT" ] || PORT=3351
[ -n "$STATS_PORT" ] || STATS_PORT="$(kept "$POOL_ENV" POOL_STATS_PORT)"; [ -n "$STATS_PORT" ] || STATS_PORT=8662
[ "$SOLO_GIVEN" -eq 1 ] || SOLO_PORT="$(kept "$POOL_ENV" SOLO_PORT)"
[ -n "$GATEWAY" ]    || GATEWAY="$(kept "$POOL_ENV" POOL_GATEWAY)";       [ -n "$GATEWAY" ] || GATEWAY=192.168.0.38
[ -n "$LISTEN" ]     || LISTEN="$(kept "$POOL_ENV" POOL_LISTEN)"
[ -n "$MAX_MINERS" ] || MAX_MINERS="$(kept "$POOL_ENV" POOL_MAX_MINERS)"; [ -n "$MAX_MINERS" ] || MAX_MINERS=256
[ -n "$PUBLIC" ]     || PUBLIC="$(kept "$POOL_ENV" POOL_PUBLIC)"
if [ "$ALLOW_GIVEN" -eq 0 ]; then read -r -a ALLOW <<< "$(kept "$POOL_ENV" POOL_ALLOW)"; fi

[[ "$FEE" =~ ^[0-9]{1,3}(\.[0-9]{1,2})?$ ]] && awk -v f="$FEE" 'BEGIN { exit !(f <= 100) }' || die "--fee : un pourcentage de 0 à 100, deux décimales au plus ($FEE)."
[[ "$MIN_PAYOUT" =~ ^[0-9]{1,6}(\.[0-9]{1,8})?$ ]] && awk -v m="$MIN_PAYOUT" 'BEGIN { exit !(m > 0) }' || die "--min-payout : un montant en IMN au-dessus de 0 ($MIN_PAYOUT)."
port_ok() { [[ "$1" =~ ^[0-9]{4,5}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ]; }
port_ok "$PORT" || die "--port : un port entre 1024 et 65535."
port_ok "$STATS_PORT" || die "--stats-port : un port entre 1024 et 65535."
[ -z "$SOLO_PORT" ] || port_ok "$SOLO_PORT" || die "--solo-port : un port entre 1024 et 65535."
USED=" $PORT $STATS_PORT ${SOLO_PORT:-} $(kept "$NODE_ENV" NODE_P2P_PORT) ${RPC##*:} ${POOL_STATUS##*:} "
[ "$(printf '%s\n' $USED | sort | uniq -d | wc -l)" -eq 0 ] || die "deux ports identiques parmi :$USED(mineurs, chiffres, solo, nœud, chiffres internes de la pool)."
[[ "$GATEWAY" =~ $IPV4 ]] || die "--gateway : une adresse IPv4."
for a in "${ALLOW[@]}"; do [[ "$a" =~ $IPV4 ]] || die "--allow : une adresse IPv4 ($a)."; done
[[ "$MAX_MINERS" =~ ^[0-9]{1,5}$ ]] && [ "$MAX_MINERS" -ge 1 ] && [ "$MAX_MINERS" -le 4096 ] || die "--max-miners : de 1 à 4096."
if [ -z "$LISTEN" ]; then
    LISTEN="$(ip -4 route get "$GATEWAY" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1 || true)"
    [ -n "$LISTEN" ] || die "adresse de cette machine vers la passerelle $GATEWAY introuvable : la donner avec --listen."
fi
[[ "$LISTEN" =~ $IPV4 ]] || die "--listen : une adresse IPv4 de cette machine."
case "$LISTEN" in 0.0.0.0) die "--listen : l'adresse de cette machine sur le réseau local, pas 0.0.0.0." ;; esac
[ -n "$PUBLIC" ] || PUBLIC="xtrapool.net:$PORT"
[[ "$PUBLIC" =~ ^[A-Za-z0-9.-]{1,253}:[0-9]{2,5}$ ]] || die "--public-address : HÔTE:PORT ($PUBLIC)."

say "Nœud"
INFO="$(curl -s -m 5 "http://$RPC/api/v1/info" 2>/dev/null || true)"
if [ -n "$INFO" ] && printf '%s' "$INFO" | jq -e .network >/dev/null 2>&1; then
    LIVE_NETWORK="$(printf '%s' "$INFO" | jq -r .network)"
    info "le nœud répond : réseau $LIVE_NETWORK, hauteur $(printf '%s' "$INFO" | jq -r .virtual_blue_score)"
else
    LIVE_NETWORK=""
    info "ATTENTION : le nœud ne répond pas sur $RPC. La pool est installée quand même ; elle démarrera quand il répondra."
fi
case "${LIVE_NETWORK:-$NETWORK}" in mainnet) PREFIX="imn:" ;; *) PREFIX="imntest:" ;; esac

say "Compte et dossiers"
if id "$POOL_USER" >/dev/null 2>&1; then
    info "compte $POOL_USER : déjà là"
else
    useradd --system --home-dir "$POOL_HOME" --no-create-home --shell /usr/sbin/nologin --comment "Internet Money pool" "$POOL_USER"
    info "compte $POOL_USER créé"
fi
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$POOL_HOME"
install -d -m 0755 -o root -g root "$LIBEXEC"
if [ -e "$POOL_HOME/pool-key.hex" ]; then
    # A key made on another network would give another address; the program reads the file as it is.
    info "clé de la pool : déjà là ($POOL_HOME/pool-key.hex), gardée"
    [ "$(stat -c '%a %U' "$POOL_HOME/pool-key.hex")" = "600 $POOL_USER" ] || { chown "$POOL_USER:$POOL_USER" "$POOL_HOME/pool-key.hex"; chmod 0600 "$POOL_HOME/pool-key.hex"; info "droits de la clé remis à 600, compte $POOL_USER"; }
else
    info "clé de la pool : sera créée au premier démarrage"
fi

say "Attente du nœud"
cat > "$WAIT.new" <<'WAIT_EOF'
#!/usr/bin/env bash
# Run by systemd before the pool starts (written by install-pool.sh). Succeeds when the
# node's API answers and, on a public network, the node has one peer at least. A pool that
# mines on a node alone builds a chain nobody else has: its blocks and its payments are lost.
set -u
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
RPC="${1:-127.0.0.1:18556}"
for _ in $(seq 1 24); do
    NETWORK="$(curl -s -m 3 "http://$RPC/api/v1/info" 2>/dev/null | jq -r '.network // empty' 2>/dev/null || true)"
    if [ -n "$NETWORK" ]; then
        case "$NETWORK" in devnet) exit 0 ;; esac
        PEERS="$(curl -s -m 3 "http://$RPC/api/v1/peers" 2>/dev/null | jq -r '.total_connected // 0' 2>/dev/null || echo 0)"
        [[ "$PEERS" =~ ^[0-9]+$ ]] && [ "$PEERS" -ge 1 ] && exit 0
        REASON="le nœud n'a aucun pair"
    else
        REASON="le nœud ne répond pas sur $RPC"
    fi
    sleep 5
done
echo "pool non démarrée : $REASON (nouvel essai par systemd)" >&2
exit 1
WAIT_EOF
install -m 0755 -o root -g root "$WAIT.new" "$WAIT"; rm -f "$WAIT.new"
info "installé : $WAIT"

say "Réglages"
{
    printf '# Written by install-pool.sh: what it was asked, for its next run. No secret here.\n'
    printf 'POOL_FEE="%s"\nPOOL_MIN_PAYOUT="%s"\nPOOL_PORT="%s"\nPOOL_STATS_PORT="%s"\nSOLO_PORT="%s"\n' "$FEE" "$MIN_PAYOUT" "$PORT" "$STATS_PORT" "$SOLO_PORT"
    printf 'POOL_LISTEN="%s"\nPOOL_GATEWAY="%s"\nPOOL_ALLOW="%s"\nPOOL_MAX_MINERS="%s"\nPOOL_PUBLIC="%s"\n' "$LISTEN" "$GATEWAY" "${ALLOW[*]:-}" "$MAX_MINERS" "$PUBLIC"
    printf 'POOL_HOME="%s"\nPOOL_BIND="%s"\nPOOL_STATS="%s"\nFRONT_BIND="%s"\nSOLO_BIND="%s"\n' "$POOL_HOME" "$LISTEN:$PORT" "$POOL_STATUS" "$LISTEN:$STATS_PORT" "${SOLO_PORT:+$LISTEN:$SOLO_PORT}"
} > "$POOL_ENV.tmp"
chmod 0644 "$POOL_ENV.tmp"; mv -f "$POOL_ENV.tmp" "$POOL_ENV"
info "frais : $FEE % ; paiement minimum : $MIN_PAYOUT IMN"
info "mineurs : $LISTEN:$PORT ; chiffres pour le site (lecture seule) : $LISTEN:$STATS_PORT ; annoncé aux mineurs : $PUBLIC"
if [ -n "$SOLO_PORT" ]; then info "solo : $LISTEN:$SOLO_PORT, sans frais"; else info "solo : aucun"; fi
info "connexions par port : $MAX_MINERS"
[ "$FEE" != 0 ] && [ "$FEE" != 0.0 ] && [ "$FEE" != 0.00 ] || info "ATTENTION : à 0 % la pool paie de sa poche les frais de transaction de ses paiements : elle ne pourra pas tout payer."

# Every miner reaches this machine through the gateway, so from one address: the program's
# own limit per address is set to the whole. The relay on the pool server counts by miner.
POOL_ARGS=(--node "http://$RPC" --bind "$LISTEN:$PORT" --pool --fee-percent "$FEE" --min-payout "$MIN_PAYOUT"
           --pool-key "$POOL_HOME/pool-key.hex" --pool-state "$POOL_HOME/pool-state.json"
           --status-bind "$POOL_STATUS" --public-address "$PUBLIC"
           --max-miners "$MAX_MINERS" --max-miners-per-ip "$MAX_MINERS")
SOLO_ARGS=(--node "http://$RPC" --bind "$LISTEN:${SOLO_PORT:-0}" --max-miners "$MAX_MINERS" --max-miners-per-ip "$MAX_MINERS")

say "Chiffres pour le site (xtrapool-imoney-front)"
cat > "$FRONT.new" <<'FRONT_EOF'
#!/usr/bin/env python3
"""xtrapool-imoney-front: the figures of an Internet Money (IMN) pool, for XtraPool's site.

The pool itself is the Internet Money project's own program ("imoney-stratum --pool"). It
publishes counters only (/api/stats, /api/miner/ADDRESS), in a shape of its own. This front
runs beside it, on the machine of the node, and publishes ONE document in the shape
XtraPool already reads for its own pools (xtrapool-canary, xtrapool-covenant):

    GET /pool/stats            the pool, its two ports, its latest blocks and payments
    GET /pool/miner/ADDRESS    what the pool owes and has paid to one address

It only reads: the pool's status port, and the node's HTTP API (both on 127.0.0.1). It
holds no key, signs nothing and writes no file. Python 3 standard library only.

What the project's pool does not tell, and this front therefore cannot show:
  - the computers of an address and their shares (only a rate per address);
  - anything about the solo port (that program has no figures without --pool);
  - which miner found a block, and the blocks the network merged as "red" one by one
    (only their count);
  - amounts still maturing.
Blocks and payments are rebuilt from the history of the pool's own address on the node:
a "reward" line is a block the network paid to the pool, a "sent" line is a payment run.
A block's height is worked out from its confirmations, and what is shown as its hash is
the identifier of its reward (the node gives no more for an address).
"""

import json
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

VERSION = "0.1.0"
ATOMS = 100_000_000
# The pool credits a block once its reward is 30 blocks deep (imoney-stratum, REWARD_DEPTH).
CREDIT_DEPTH = 30
ADDRESS = re.compile(r"^imn(test)?:[a-z0-9]{40,90}$")
TXID = re.compile(r"^[0-9a-f]{64}$")


def setting(name, default=""):
    return os.environ.get(name, default).strip()


def port_of(name):
    value = setting(name, "0")
    if not value.isdigit() or not (value == "0" or 1024 <= int(value) <= 65535):
        sys.exit("xtrapool-imoney-front: %s must be a port between 1024 and 65535" % name)
    return int(value)


LISTEN = setting("IMONEY_FRONT_LISTEN", "127.0.0.1:8662")
NODE = setting("IMONEY_NODE", "http://127.0.0.1:18556").rstrip("/")
POOL = setting("IMONEY_POOL_STATUS", "http://127.0.0.1:18558").rstrip("/")
PORT = port_of("IMONEY_PORT")
SOLO_PORT = port_of("IMONEY_SOLO_PORT")
FEE = setting("IMONEY_FEE", "1")
MIN_PAYOUT = setting("IMONEY_MIN_PAYOUT", "1")
for url in (NODE, POOL):
    if not re.match(r"^http://127\.0\.0\.1:[0-9]{2,5}$", url):
        sys.exit("xtrapool-imoney-front: the node and the pool are read on 127.0.0.1 only (%s)" % url)


def amount(atoms):
    """Atoms as decimal text, the way XtraPool's other pools write amounts."""
    atoms = int(atoms) if isinstance(atoms, (int, float)) and not isinstance(atoms, bool) and atoms > 0 else 0
    return "%d.%08d" % (atoms // ATOMS, atoms % ATOMS)


def read(url, timeout=4):
    """A JSON document from the pool or the node; None when it does not answer."""
    try:
        with urllib.request.urlopen(url, timeout=timeout) as answer:
            if answer.status != 200:
                return None
            return json.loads(answer.read(4_000_000).decode("utf-8"))
    except (urllib.error.URLError, OSError, ValueError):
        return None


def whole(value):
    return int(value) if isinstance(value, (int, float)) and not isinstance(value, bool) and value >= 0 else 0


class Figures:
    """Builds the documents, and keeps them a few seconds so that many readers cost one read."""

    def __init__(self):
        self.lock = threading.Lock()
        self.stats_at = 0.0
        self.stats_doc = None
        self.paid_to = {}          # address -> its latest payments, newest first
        self.tx_outputs = {}       # txid -> outputs of a payment run already read (never changes)
        self.miners = {}           # address -> (time, document)

    def payment_outputs(self, txid, pool_address):
        known = self.tx_outputs.get(txid)
        if known is not None:
            return known
        tx = read("%s/api/v1/tx/%s" % (NODE, txid))
        if not isinstance(tx, dict) or tx.get("status") in (None, "not_found"):
            return None
        outputs = []
        for out in tx.get("outputs") if isinstance(tx.get("outputs"), list) else []:
            if not isinstance(out, dict) or out.get("token") is not None:
                continue
            address = out.get("address")
            if isinstance(address, str) and ADDRESS.match(address) and address != pool_address:
                outputs.append((address, whole(out.get("amount_atoms"))))
        if tx.get("status") == "confirmed":
            if len(self.tx_outputs) > 2000:
                self.tx_outputs.clear()
            self.tx_outputs[txid] = outputs
        return outputs

    def build(self):
        info = read(NODE + "/api/v1/info")
        node = read(NODE + "/api/v1/stats") if isinstance(info, dict) else None
        pool = read(POOL + "/api/stats")
        info = info if isinstance(info, dict) else {}
        node = node if isinstance(node, dict) else {}
        pool_up = isinstance(pool, dict)
        pool = pool if pool_up else {}
        network = info.get("network") if isinstance(info.get("network"), str) else ""
        tip = whole(info.get("virtual_blue_score"))
        peers = whole(node.get("peers"))

        paused = None
        if not info:
            paused = "the node does not answer"
        elif not pool_up:
            paused = "the pool does not answer"
        elif network != "devnet" and peers == 0:
            paused = "the node has no peer"

        pool_address = pool.get("pool_address") if isinstance(pool.get("pool_address"), str) else ""
        blocks, payments, paid_to, rewards = [], [], {}, []
        if pool_address and ADDRESS.match(pool_address):
            history = read("%s/api/v1/address/%s/history?limit=300" % (NODE, pool_address), timeout=8)
            items = history.get("items") if isinstance(history, dict) and isinstance(history.get("items"), list) else []
            for item in items:
                if not isinstance(item, dict) or not isinstance(item.get("tx_id"), str) or not TXID.match(item["tx_id"]):
                    continue
                when = whole(item.get("timestamp_ms")) // 1000
                confirmations = whole(item.get("confirmations"))
                height = tip - confirmations + 1 if tip and confirmations else 0
                if item.get("kind") == "reward":
                    received = whole(item.get("received_atoms"))
                    rewards.append(received)
                    if len(blocks) < 50:
                        blocks.append({
                            "height": max(height, 0), "hash": item["tx_id"], "time": when, "finder": "",
                            "reward": amount(received), "mode": "pplns",
                            "status": "confirmed" if confirmations >= CREDIT_DEPTH else "pending", "parts": 0,
                        })
                elif item.get("kind") == "sent" and len(payments) < 50:
                    outputs = self.payment_outputs(item["tx_id"], pool_address)
                    for address, atoms in outputs or []:
                        row = {"time": when, "address": address, "amount": amount(atoms), "fee": "0.00000000",
                               "txid": item["tx_id"], "height": max(height, 0), "settled": confirmations >= 10}
                        if len(payments) < 50:
                            payments.append(row)
                        mine = paid_to.setdefault(address, [])
                        if len(mine) < 20:
                            mine.append(row)

        # What a block pays the pool: what the network really paid for its latest blocks
        # (on the main network the rules keep a part for the project); else the node's figure.
        plain = sorted(rewards[:20])
        reward = plain[len(plain) // 2] if plain else int(round(float(node.get("block_reward_imn") or 0) * ATOMS))

        modes = {"pplns": {"port": PORT, "hashrate": float(pool.get("hashrate_hps") or 0),
                           "miners": whole(pool.get("miners")), "workers": whole(pool.get("miners"))}}
        if SOLO_PORT:
            modes["solo"] = {"port": SOLO_PORT, "hashrate": 0, "miners": 0, "workers": 0}
        fee = pool.get("fee_percent")
        doc = {
            "pool": "xtrapool-imoney-front", "version": VERSION, "coin": "IMN", "network": network,
            "algorithm": "hallmark", "paused": paused, "payouts": pool_up, "proxy_protocol": False,
            "fee_percent": fee if isinstance(fee, (int, float)) and not isinstance(fee, bool) else float(FEE),
            "min_payout": amount(pool.get("min_payout_atoms")) if pool_up else "%.8f" % float(MIN_PAYOUT),
            "confirmations": CREDIT_DEPTH, "block_reward": amount(reward),
            "modes": modes,
            # The solo port is the same program without --pool: it publishes no figure.
            "solo_figures": False,
            "network_height": tip, "network_difficulty": float(node.get("difficulty") or 0),
            "network_hashrate": float(node.get("hashrate_hps") or 0), "node_peers": peers,
            "blocks": blocks,
            "blocks_pending": whole(pool.get("blocks_maturing")), "blocks_confirmed": whole(pool.get("blocks_rewarded")),
            "blocks_orphaned": whole(pool.get("blocks_unpaid")), "blocks_found": whole(pool.get("blocks_found")),
            "owed": amount(pool.get("owed_atoms")), "pending": "0.00000000", "paid": amount(pool.get("paid_atoms")),
            "payment_fee": "0.00000000", "payout_interval": 0, "payments_to_check": 0,
            "payments": payments, "pool_address": pool_address,
            "pool_program": "imoney-stratum", "uptime": whole(pool.get("uptime_seconds")),
        }
        return doc, paid_to

    def stats(self):
        with self.lock:
            if self.stats_doc is None or time.time() - self.stats_at > 8:
                self.stats_doc, self.paid_to = self.build()
                self.stats_at = time.time()
            return self.stats_doc

    def miner(self, address):
        self.stats()
        with self.lock:
            kept = self.miners.get(address)
            if kept and time.time() - kept[0] < 5:
                return kept[1]
            if len(self.miners) > 5000:
                self.miners.clear()
            payments = list(self.paid_to.get(address, []))
        try:
            with urllib.request.urlopen("%s/api/miner/%s" % (POOL, address), timeout=4) as answer:
                said = json.loads(answer.read(100_000).decode("utf-8"))
        except urllib.error.HTTPError as refused:
            # The pool checks the address itself (its checksum): 404 is "not an address".
            return False if refused.code in (400, 404) else None
        except (urllib.error.URLError, OSError, ValueError):
            return None
        if not isinstance(said, dict):
            return None
        doc = {
            "address": address, "hashrate": float(said.get("hashrate_hps") or 0),
            "balance": amount(said.get("balance_atoms")), "pending": amount(said.get("being_paid_atoms")),
            "paid": amount(said.get("paid_atoms")), "fees": "0.00000000",
            # The project's pool keeps no list of computers.
            "workers": [], "workers_known": False,
            "payments": [{k: p[k] for k in ("time", "amount", "fee", "txid", "height")} for p in payments],
            "payment_to_check": False,
        }
        with self.lock:
            self.miners[address] = (time.time(), doc)
        return doc


FIGURES = Figures()


class Handler(BaseHTTPRequestHandler):
    server_version = "xtrapool-imoney-front/" + VERSION
    protocol_version = "HTTP/1.1"
    timeout = 10

    def log_message(self, *_):   # the site reads these every few seconds: no line per request
        pass

    def answer(self, status, doc):
        body = json.dumps(doc, separators=(",", ":")).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if len(self.path) > 300:
            return self.answer(414, {"error": "too long"})
        if path == "/pool/stats":
            return self.answer(200, FIGURES.stats())
        if path.startswith("/pool/miner/"):
            address = path[len("/pool/miner/"):]
            if not ADDRESS.match(address):
                return self.answer(400, {"error": "not an Internet Money address"})
            doc = FIGURES.miner(address)
            if doc is False:
                return self.answer(400, {"error": "not an Internet Money address"})
            return self.answer(200, doc) if doc else self.answer(503, {"error": "the pool does not answer"})
        return self.answer(404, {"error": "not found"})

    def refuse(self):
        self.answer(405, {"error": "read-only"})

    do_POST = do_PUT = do_DELETE = do_PATCH = refuse


def main():
    host, _, port = LISTEN.rpartition(":")
    if not re.match(r"^[0-9]{1,3}(\.[0-9]{1,3}){3}$", host) or not port.isdigit():
        sys.exit("xtrapool-imoney-front: IMONEY_FRONT_LISTEN must be ADDRESS:PORT (%s)" % LISTEN)
    if not PORT:
        sys.exit("xtrapool-imoney-front: IMONEY_PORT (the miners' port) is not set")
    server = ThreadingHTTPServer((host, int(port)), Handler)
    server.daemon_threads = True
    print("xtrapool-imoney-front %s: http://%s/pool/stats (pool %s, node %s)" % (VERSION, LISTEN, POOL, NODE), flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
FRONT_EOF
python3 -m py_compile "$FRONT.new" 2>/dev/null || die "xtrapool-imoney-front.py : fichier abîmé (copie incomplète du script ?)."
rm -rf "$LIBEXEC/__pycache__"
CHANGED_FRONT=0
if [ -e "$FRONT" ] && cmp -s "$FRONT" "$FRONT.new"; then rm -f "$FRONT.new"; else install -m 0644 -o root -g root "$FRONT.new" "$FRONT"; rm -f "$FRONT.new"; CHANGED_FRONT=1; fi
{
    printf '# Written by install-pool.sh for imoney-front.service. No secret here.\n'
    printf 'IMONEY_FRONT_LISTEN=%s\nIMONEY_NODE=http://%s\nIMONEY_POOL_STATUS=http://%s\nIMONEY_PORT=%s\nIMONEY_SOLO_PORT=%s\nIMONEY_FEE=%s\nIMONEY_MIN_PAYOUT=%s\n' \
        "$LISTEN:$STATS_PORT" "$RPC" "$POOL_STATUS" "$PORT" "${SOLO_PORT:-0}" "$FEE" "$MIN_PAYOUT"
} > "$FRONT_ENV.tmp"
chmod 0644 "$FRONT_ENV.tmp"
if [ -e "$FRONT_ENV" ] && cmp -s "$FRONT_ENV" "$FRONT_ENV.tmp"; then rm -f "$FRONT_ENV.tmp"; else mv -f "$FRONT_ENV.tmp" "$FRONT_ENV"; CHANGED_FRONT=1; fi
cat > "$FRONT_UNIT.new" <<UNIT_EOF
# Written by install-pool.sh.
[Unit]
Description=Internet Money pool: figures for XtraPool's site (xtrapool-imoney-front, read-only)
After=network-online.target imoney-pool.service
Wants=network-online.target

[Service]
User=$POOL_USER
EnvironmentFile=$FRONT_ENV
ExecStart=/usr/bin/python3 -B $FRONT
Restart=always
RestartSec=5
MemoryMax=256M
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT_EOF
if [ -e "$FRONT_UNIT" ] && cmp -s "$FRONT_UNIT" "$FRONT_UNIT.new"; then rm -f "$FRONT_UNIT.new"; else install -m 0644 -o root -g root "$FRONT_UNIT.new" "$FRONT_UNIT"; rm -f "$FRONT_UNIT.new"; CHANGED_FRONT=1; fi
info "installé : $FRONT ; unité : $FRONT_UNIT ; écoute : $LISTEN:$STATS_PORT"

say "Services"
write_unit() {   # $1: file, $2: description, $3: account's writable folder or "", rest: arguments
    local file="$1" text="$2" writable="$3"; shift 3
    cat > "$file.new" <<EOF
# Written by install-pool.sh.
[Unit]
Description=$text
After=network-online.target imoney-node.service
Wants=network-online.target imoney-node.service

[Service]
User=$POOL_USER
WorkingDirectory=$POOL_HOME
ExecStartPre=$WAIT $RPC
ExecStart=$BIN/imoney-stratum $*
Restart=always
RestartSec=15
TimeoutStartSec=180
LimitNOFILE=65536
TasksMax=8192
NoNewPrivileges=true
ProtectSystem=strict
${writable:+ReadWritePaths=$writable}
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
    if [ -e "$file" ] && cmp -s "$file" "$file.new"; then rm -f "$file.new"; return 1; fi
    install -m 0644 -o root -g root "$file.new" "$file"; rm -f "$file.new"; return 0
}
CHANGED_POOL=0; CHANGED_SOLO=0
write_unit "$UNIT" "Internet Money pool (imoney-stratum --pool)" "$POOL_HOME" "${POOL_ARGS[@]}" && CHANGED_POOL=1
info "unité : $UNIT"
if [ -n "$SOLO_PORT" ]; then
    write_unit "$SOLO_UNIT" "Internet Money solo port (imoney-stratum without --pool)" "" "${SOLO_ARGS[@]}" && CHANGED_SOLO=1
    info "unité : $SOLO_UNIT"
elif [ -e "$SOLO_UNIT" ]; then
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl disable --now --quiet imoney-solo 2>/dev/null || true
    rm -f "$SOLO_UNIT"
    info "port solo retiré"
fi

say "Pare-feu"
if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
    for from in "$GATEWAY" "${ALLOW[@]}"; do
        for port in "$PORT" "$STATS_PORT" ${SOLO_PORT:+"$SOLO_PORT"}; do
            ufw allow from "$from" to "$LISTEN" port "$port" proto tcp comment 'Internet Money pool' >/dev/null \
                && info "ufw : $from autorisé vers $LISTEN:$port" || info "ATTENTION : ufw a refusé la règle pour $from vers $LISTEN:$port"
        done
    done
else
    info "ATTENTION : ufw absent ou inactif : les ports $PORT, $STATS_PORT${SOLO_PORT:+, $SOLO_PORT} sont joignables par tout le réseau local."
    info "            Les mineurs n'ont ni compte ni mot de passe ; les connexions ne sont pas chiffrées."
fi

say "Démarrage"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet imoney-pool imoney-front
    # The front holds nothing: restarting it loses nothing.
    if [ "$CHANGED_FRONT" -eq 1 ] || ! systemctl is-active --quiet imoney-front; then systemctl restart --no-block imoney-front; info "chiffres pour le site (re)lancés"; fi
    [ -z "$SOLO_PORT" ] || systemctl enable --quiet imoney-solo
    if [ "$NO_RESTART" -eq 1 ]; then
        info "--no-restart : rien n'est redémarré ; ce qui a changé vaudra au prochain démarrage"
    else
        if [ "$CHANGED_POOL" -eq 1 ] || ! systemctl is-active --quiet imoney-pool; then systemctl restart --no-block imoney-pool; info "pool (re)lancée"; else info "pool : rien n'a changé, pas de redémarrage"; fi
        if [ -n "$SOLO_PORT" ]; then
            if [ "$CHANGED_SOLO" -eq 1 ] || ! systemctl is-active --quiet imoney-solo; then systemctl restart --no-block imoney-solo; info "port solo (re)lancé"; fi
        fi
        DOC=""
        for _ in $(seq 1 20); do
            DOC="$(curl -s -m 3 "http://$POOL_STATUS/api/stats" 2>/dev/null || true)"
            [ -z "$DOC" ] || break
            sleep 3
        done
        if [ -n "$DOC" ] && printf '%s' "$DOC" | jq -e .pool_address >/dev/null 2>&1; then
            info "la pool répond. Son adresse : $(printf '%s' "$DOC" | jq -r .pool_address)"
        else
            info "la pool ne répond pas encore (elle attend le nœud et un pair) : imnctl log pool 20"
        fi
        SITE_DOC="$(curl -s -m 10 "http://$LISTEN:$STATS_PORT/pool/stats" 2>/dev/null | jq -r '"réseau \(.network), PPLNS \(.modes.pplns.port), solo \(.modes.solo.port // 0), pause : \(.paused // "non")"' 2>/dev/null || true)"
        if [ -n "$SITE_DOC" ]; then info "chiffres pour le site : $SITE_DOC"; else info "ATTENTION : les chiffres pour le site ne répondent pas sur $LISTEN:$STATS_PORT : journalctl -u imoney-front -n 20"; fi
    fi
else
    info "systemd inactif : services non démarrés. À la main :"
    info "  cd $POOL_HOME && runuser -u $POOL_USER -- $BIN/imoney-stratum ${POOL_ARGS[*]}"
    [ -z "$SOLO_PORT" ] || info "  cd $POOL_HOME && runuser -u $POOL_USER -- $BIN/imoney-stratum ${SOLO_ARGS[*]}"
    info "  runuser -u $POOL_USER -- env \$(grep -v '^#' $FRONT_ENV | xargs) python3 -B $FRONT"
fi

say "Fait (imoney-stratum $VERSION)"
info "État :              imnctl status"
info "Journal :           imnctl log pool"
info "Copie de la clé :   imnctl backup      (à faire dès que la pool a démarré, puis à ranger hors de cette machine)"
info "Un mineur :         imoney-gpu-miner --stratum $PUBLIC --address ${PREFIX}q…[.nom-de-machine]"
info "Essai depuis le réseau local (après --allow IP-DU-PC) : --stratum $LISTEN:$PORT"
