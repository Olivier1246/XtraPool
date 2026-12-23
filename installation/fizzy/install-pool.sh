#!/usr/bin/env bash
# FIZZY (FZY) pool for XtraPool: step 3 of 3, on the machine of the node and of the wallet
# (install-node.sh, then install-wallet.sh, must have been run there first).
#
# The pool is the program the FIZZY project ships, fizzy_pool.py, unchanged. Miners do not
# speak Stratum to it but HTTP, with the project's own miner. PPLNS only. Blocks pay the
# pool wallet; the pool pays the miners from it by itself, the network's 2% transaction fee
# being taken out of each payout.
#
# Layout chosen for XtraPool: node, wallet and pool stay on this machine of the local
# network, so the wallet key never sits on the public server. The public server only relays
# the miners' port to this machine, through the WireGuard tunnel and the gateway.
#
#   miners -> public server :3343 (nginx, per-address limits) -> tunnel -> gateway
#          -> this machine :8656 (nginx, the relay written here) -> 127.0.0.1:8655 (pool)
#
# What it installs:
#   /etc/fizzy/pool.env            the settings of the pool (fee, minimum payout, ports)
#   /usr/local/lib/fizzy/run-pool  started as root by systemd: it opens the password file,
#                                  then gives up root for the account "fizzy-pool"
#   fizzy-pool.service             the pool, listening on 127.0.0.1 only
#   /etc/nginx/conf.d/fizzy-relay.conf   the relay: the only door from outside
#   /usr/local/lib/fizzy/fizzy-guard, fizzy-guard.service   the guard: it stops the pool
#                                  when the node has had no peer for a few minutes, and
#                                  starts it again when the node follows the network again
#
# Why a guard: a FIZZY node that loses its peers keeps accepting its own blocks. The pool
# would go on mining, crediting and paying on a chain the rest of the network never sees,
# and those blocks are dropped when the node meets the network again (seen on 22/12/2026
# and 23/12/2026, each time the project's seed node was out of reach).
#
# Why a relay on this machine: the gateway replaces the address of every miner by its own.
# Reached directly, the pool would count all miners as one address and apply its limit of
# 40 requests per second to all of them together. Behind the relay it sees local requests,
# which it does not limit; the limit per miner is applied on the public server, which sees
# the real addresses. The relay passes only the addresses miners and the website need:
# /pool/unlock (the wallet password) and everything else answer 404.
#
# Usage (as root):   ./install-pool.sh [--fee 1] [--payout 1]
# Run again without option, it keeps the settings in place and restarts the pool.

set -euo pipefail
# The system's own programs only: the Python that runs the checks below is then the very
# one the services will run (/usr/bin/python3).
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

APP=/opt/fizzy/app
POOL_USER=fizzy-pool
POOL_HOME=/var/lib/fizzy-pool
WALLET="$POOL_HOME/wallet.json"
STATE="$POOL_HOME/state"
PASS_FILE=/etc/fizzy/pool.pass
ENV_FILE=/etc/fizzy/pool.env
RUNNER=/usr/local/lib/fizzy/run-pool
RELAY_CONF=/etc/nginx/conf.d/fizzy-relay.conf

GUARD=/usr/local/lib/fizzy/fizzy-guard
GUARD_STATE=/var/lib/fizzy-guard

FEE=""; PAYOUT=""; POOL_PORT=""; RELAY_LISTEN=""; RELAY_PORT=""; GATEWAY=""; NODE_URL=""; GUARD_MINUTES=""
SKIP_PACKAGES=0

usage() {
    cat <<'EOF'
Usage: install-pool.sh [options]          (as root)

  --fee PERCENT        Pool fee, 0 to 20 (default 1). What is not shared stays in the
                       pool wallet
  --payout AMOUNT      Smallest balance paid, in FZY (default 1)
  --relay-listen IP    Address of this machine the relay listens on (default: the address
                       this machine uses to reach the local network)
  --relay-port PORT    Port of the relay (default 8656): the one the gateway and the
                       public server are given
  --gateway IP         The only address allowed to reach the relay when the firewall
                       (ufw) is active (default 192.168.0.38, XtraPool's gateway)
  --pool-port PORT     Local port of the pool program (default 8655)
  --node URL           The pool's node (default http://127.0.0.1:8645)
  --guard-minutes N    Stop the pool when the node has had no peer for N minutes, start it
                       again when the node follows the network again (default 5; 0: no guard)
  --skip-packages      Do not install system packages (they must already be there)
  -h, --help           This help

An option left out keeps the value already in /etc/fizzy/pool.env, if there is one.
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --fee)           FEE="${2:-}"; shift 2 ;;
        --payout)        PAYOUT="${2:-}"; shift 2 ;;
        --relay-listen)  RELAY_LISTEN="${2:-}"; shift 2 ;;
        --relay-port)    RELAY_PORT="${2:-}"; shift 2 ;;
        --gateway)       GATEWAY="${2:-}"; shift 2 ;;
        --pool-port)     POOL_PORT="${2:-}"; shift 2 ;;
        --node)          NODE_URL="${2:-}"; shift 2 ;;
        --guard-minutes) GUARD_MINUTES="${2:-}"; shift 2 ;;
        --skip-packages) SKIP_PACKAGES=1; shift ;;
        -h|--help)       usage; exit 0 ;;
        *)               usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
for needed in fizzy_pool.py fizzy_node.py libfizzyhash.so libfizzyrx.so; do
    [ -f "$APP/$needed" ] || die "$APP/$needed absent : lancer d'abord install-node.sh."
done
id "$POOL_USER" >/dev/null 2>&1 && [ -f "$WALLET" ] || die "portefeuille de la pool absent : lancer d'abord install-wallet.sh."
[ -s "$PASS_FILE" ] || die "$PASS_FILE absent : lancer d'abord install-wallet.sh."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

# Settings: the option given, else the value in place, else the default.
kept() { [ -f "$ENV_FILE" ] && sed -n "s/^$1=\(.*\)$/\1/p" "$ENV_FILE" | tail -n 1 || true; }
[ -n "$FEE" ]          || FEE="$(kept FIZZY_POOL_FEE)";            [ -n "$FEE" ]          || FEE=1
[ -n "$PAYOUT" ]       || PAYOUT="$(kept FIZZY_POOL_PAYOUT)";      [ -n "$PAYOUT" ]       || PAYOUT=1
[ -n "$POOL_PORT" ]    || POOL_PORT="$(kept FIZZY_POOL_PORT)";     [ -n "$POOL_PORT" ]    || POOL_PORT=8655
[ -n "$NODE_URL" ]     || NODE_URL="$(kept FIZZY_NODE_URL)";       [ -n "$NODE_URL" ]     || NODE_URL=http://127.0.0.1:8645
[ -n "$RELAY_LISTEN" ] || RELAY_LISTEN="$(kept FIZZY_RELAY_LISTEN)"
[ -n "$RELAY_PORT" ]   || RELAY_PORT="$(kept FIZZY_RELAY_PORT)";   [ -n "$RELAY_PORT" ]   || RELAY_PORT=8656
[ -n "$GATEWAY" ]      || GATEWAY="$(kept FIZZY_GATEWAY)";         [ -n "$GATEWAY" ]      || GATEWAY=192.168.0.38
[ -n "$GUARD_MINUTES" ] || GUARD_MINUTES="$(kept FIZZY_GUARD_MINUTES)"; [ -n "$GUARD_MINUTES" ] || GUARD_MINUTES=5
if [ -z "$RELAY_LISTEN" ]; then
    # The address this machine would use to talk to the gateway: no packet is sent.
    RELAY_LISTEN="$(ip -4 route get "$GATEWAY" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1)"
    [ -n "$RELAY_LISTEN" ] || die "adresse locale de cette machine introuvable : la donner avec --relay-listen."
fi

IPV4='^[0-9]{1,3}(\.[0-9]{1,3}){3}$'
PORT_OK() { [[ "$1" =~ ^[0-9]{2,5}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ]; }
[[ "$FEE" =~ ^[0-9]{1,2}(\.[0-9]{1,2})?$ ]] && python3 -c "import sys; sys.exit(0 if 0 <= float('$FEE') <= 20 else 1)" || die "--fee : un pourcentage de 0 à 20, deux décimales au plus."
[[ "$PAYOUT" =~ ^[0-9]{1,6}(\.[0-9]{1,8})?$ ]] && python3 -c "import sys; sys.exit(0 if float('$PAYOUT') >= 0.01 else 1)" || die "--payout : un montant en FZY, 0.01 au moins."
PORT_OK "$POOL_PORT" || die "--pool-port : entre 1024 et 65535."
PORT_OK "$RELAY_PORT" || die "--relay-port : entre 1024 et 65535."
[ "$POOL_PORT" != "$RELAY_PORT" ] || die "--pool-port et --relay-port doivent différer."
[[ "$RELAY_LISTEN" =~ $IPV4 ]] || die "--relay-listen : une adresse IPv4."
[[ "$GATEWAY" =~ $IPV4 ]] || die "--gateway : une adresse IPv4."
[[ "$NODE_URL" =~ ^http://[A-Za-z0-9.-]+:[0-9]{2,5}$ ]] || die "--node : une adresse du type http://HÔTE:PORT."
case "$RELAY_LISTEN" in 127.*) die "--relay-listen : l'adresse de cette machine sur le réseau local, pas 127.0.0.1 (le relais doit être joint par la passerelle)." ;; esac
[[ "$GUARD_MINUTES" =~ ^[0-9]{1,3}$ ]] || die "--guard-minutes : un nombre de minutes, de 0 (pas de garde-fou) à 999."
NODE_HOSTPORT="${NODE_URL#http://}"

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : Debian ou Ubuntu seulement (sinon --skip-packages)."
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq nginx curl util-linux iproute2 >/dev/null
    info "installés ou déjà présents : nginx curl util-linux iproute2"
fi
for tool in nginx curl setpriv python3; do command -v "$tool" >/dev/null || die "programme absent : $tool"; done
[ -d /etc/nginx/conf.d ] || die "/etc/nginx/conf.d absent."

say "Réglages de la pool"
install -d -m 0700 -o root -g root /etc/fizzy
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$STATE"
cat > "$ENV_FILE" <<EOF
# Written by install-pool.sh. Read by $RUNNER at each start of the pool.
# To change a value: run install-pool.sh again with the option, it restarts the pool.
FIZZY_POOL_FEE=$FEE
FIZZY_POOL_PAYOUT=$PAYOUT
FIZZY_POOL_PORT=$POOL_PORT
FIZZY_NODE_URL=$NODE_URL
FIZZY_RELAY_LISTEN=$RELAY_LISTEN
FIZZY_RELAY_PORT=$RELAY_PORT
FIZZY_GATEWAY=$GATEWAY
FIZZY_GUARD_MINUTES=$GUARD_MINUTES
EOF
chmod 0644 "$ENV_FILE"
info "frais $FEE %, paiement à partir de $PAYOUT FZY, nœud $NODE_URL"

install -d -m 0755 "$(dirname "$RUNNER")"
cat > "$RUNNER" <<EOF
#!/bin/sh
# Written by install-pool.sh. Started as root by fizzy-pool.service.
# The shell opens the password file while it is still root; the pool program then runs
# under the account "$POOL_USER", which can never open that file by itself. The program
# reads one line from it (--password-stdin) and keeps the password in memory only.
set -eu
. $ENV_FILE
cd $POOL_HOME
exec setpriv --reuid=$POOL_USER --regid=$POOL_USER --init-groups --no-new-privs \\
    env HOME=$POOL_HOME PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1 \\
    /usr/bin/python3 $APP/fizzy_pool.py \\
        --node "\$FIZZY_NODE_URL" --host 127.0.0.1 --port "\$FIZZY_POOL_PORT" \\
        --wallet $WALLET --datadir $STATE \\
        --fee "\$FIZZY_POOL_FEE" --payout "\$FIZZY_POOL_PAYOUT" --password-stdin < $PASS_FILE
EOF
chmod 0755 "$RUNNER"
info "lanceur écrit : $RUNNER"

install -d -m 0755 /etc/systemd/system
cat > /etc/systemd/system/fizzy-pool.service <<EOF
[Unit]
Description=FIZZY mining pool (fizzy_pool.py) for XtraPool
After=network-online.target fizzy-node.service
Wants=network-online.target fizzy-node.service

[Service]
Type=exec
# Starts as root only to open $PASS_FILE: see $RUNNER.
ExecStart=$RUNNER
# The pool writes its register every few seconds, and once more when it is interrupted
# the way Ctrl+C does. A plain stop signal would end it without that last write.
KillSignal=SIGINT
TimeoutStopSec=30
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF
chmod 0644 /etc/systemd/system/fizzy-pool.service
info "unité écrite : /etc/systemd/system/fizzy-pool.service"

say "Garde-fou"
install -d -m 0700 -o root -g root "$GUARD_STATE"
cat > "$GUARD" <<'GUARD_EOF'
#!/usr/bin/python3
"""Guard of the FIZZY pool (XtraPool). Written by install-pool.sh.

Stops fizzy-pool.service when the node has had no peer for FIZZY_GUARD_MINUTES, and starts
it again once the node has peers again and has caught up with them. It only starts a pool
that it stopped itself: a pool stopped by hand stays stopped.

A FIZZY node without peers keeps accepting its own blocks: the pool would mine, credit and
pay on a chain the network never sees. Reads the node on 127.0.0.1; changes nothing but the
state of fizzy-pool.service and its own marker file.
"""
import json, os, subprocess, sys, time, urllib.request

NODE = os.environ.get("FIZZY_NODE_URL", "http://127.0.0.1:8645").rstrip("/")
LIMIT = int(os.environ.get("FIZZY_GUARD_MINUTES", "5")) * 60
BACK = int(os.environ.get("FIZZY_GUARD_BACK_SECONDS", "60"))     # peers seen this long before a restart
EVERY = int(os.environ.get("FIZZY_GUARD_EVERY_SECONDS", "15"))
UNIT = os.environ.get("FIZZY_GUARD_UNIT", "fizzy-pool.service")
MARK = os.environ.get("FIZZY_GUARD_MARK", "/var/lib/fizzy-guard/stopped-by-guard")


def say(text):
    print(text, flush=True)


def ask(path):
    try:
        with urllib.request.urlopen(NODE + path, timeout=5) as r:
            return json.loads(r.read(1 << 20))
    except Exception:
        return None


def systemctl(*args):
    return subprocess.run(("systemctl",) + args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode


def caught_up():
    """True when the node is not fetching blocks and no peer is ahead of it."""
    st = ask("/syncstatus")
    return bool(st) and not st.get("active") and int(st.get("behind", 1)) == 0


def main():
    if LIMIT <= 0:
        say("garde-fou désactivé (FIZZY_GUARD_MINUTES=0)")
        return
    say("garde-fou : %s arrêtée après %d min sans pair sur %s, relancée quand le nœud suit de nouveau le réseau"
        % (UNIT, LIMIT // 60, NODE))
    last_peer = time.monotonic()        # a start counts as "a peer was just seen": no stop before LIMIT
    peers_since = None
    told = None
    while True:
        now = time.monotonic()
        info = ask("/info")
        peers = info.get("peers") if isinstance(info, dict) else None
        ok = bool(peers)
        if ok:
            last_peer = now
            peers_since = peers_since if peers_since is not None else now
        else:
            peers_since = None
        state = "node-silent" if info is None else ("peers" if ok else "alone")
        if state != told:
            say({"node-silent": "le nœud ne répond pas", "alone": "le nœud n'a plus aucun pair",
                 "peers": "le nœud a %d pair(s), hauteur %s" % (len(peers or []), (info or {}).get("height"))}[state])
            told = state
        active = systemctl("is-active", "--quiet", UNIT) == 0
        marked = os.path.exists(MARK)
        if active and marked:
            os.remove(MARK)             # someone started the pool by hand: it is theirs again
            marked = False
        if active and not ok and now - last_peer >= LIMIT:
            say("ARRÊT de %s : aucun pair depuis %d min (hauteur du nœud : %s)"
                % (UNIT, int(now - last_peer) // 60, (info or {}).get("height")))
            open(MARK, "w").write("stopped %s\n" % time.strftime("%Y-%m-%d %H:%M:%S %Z"))
            if systemctl("stop", UNIT) != 0:
                say("ATTENTION : « systemctl stop %s » a échoué" % UNIT)
        elif marked and not active and ok and now - peers_since >= BACK and caught_up():
            say("REPRISE de %s : le nœud a des pairs depuis %d s et il est à jour (hauteur %s)"
                % (UNIT, int(now - peers_since), info.get("height")))
            if systemctl("start", UNIT) == 0:
                os.remove(MARK)
            else:
                say("ATTENTION : « systemctl start %s » a échoué" % UNIT)
        time.sleep(EVERY)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(0)
GUARD_EOF
chmod 0755 "$GUARD"
cat > /etc/systemd/system/fizzy-guard.service <<EOF
[Unit]
Description=Guard of the FIZZY pool: stops it while the node has no peer (XtraPool)
After=fizzy-node.service

[Service]
Type=exec
EnvironmentFile=$ENV_FILE
Environment=PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1
ExecStart=/usr/bin/python3 $GUARD
Restart=always
RestartSec=10

[Install]
WantedBy=multi-user.target
EOF
chmod 0644 /etc/systemd/system/fizzy-guard.service
if [ "$GUARD_MINUTES" -gt 0 ]; then
    info "garde-fou écrit : $GUARD (arrêt de la pool après $GUARD_MINUTES min sans pair)"
else
    info "garde-fou écrit mais non activé (--guard-minutes 0)"
fi

say "Relais (nginx)"
# The site the nginx package enables listens on port 80: nothing here needs it.
DEFAULT_SITE=/etc/nginx/sites-enabled/default
if [ -L "$DEFAULT_SITE" ] && [ "$(readlink -f "$DEFAULT_SITE")" = /etc/nginx/sites-available/default ]; then
    rm "$DEFAULT_SITE"
    info "site par défaut de nginx désactivé (son fichier reste dans /etc/nginx/sites-available)"
fi
[ ! -e "$RELAY_CONF" ] || cp -p "$RELAY_CONF" "$RELAY_CONF.previous~"
cat > "$RELAY_CONF" <<EOF
# FIZZY pool relay, written by install-pool.sh (XtraPool). Read inside the "http" block.
#
# The only door to the pool and to the node from outside this machine. It is meant to be
# reached by XtraPool's gateway alone (firewall), on behalf of the public server.
# The pool and the node listen on 127.0.0.1 and trust local requests: anything that is not
# listed below must keep answering 404 here, /pool/unlock (the wallet password) above all.
server {
    listen $RELAY_LISTEN:$RELAY_PORT;
    server_name _;
    server_tokens off;
    access_log off;                 # each miner asks for the chain tip once per second
    client_max_body_size 4k;        # a share is a few dozen bytes
    proxy_connect_timeout 3s;
    proxy_read_timeout    20s;

    # Miners: the chain tip, a job, a share.
    location = /pool/tip {
        limit_except GET { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }
    location = /pool/work {
        limit_except GET { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }
    location = /pool/submit {
        limit_except POST { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }

    # Figures: the pool, one miner address (the pool itself refuses what is not an address).
    location = /pool/stats {
        limit_except GET { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }
    location ^~ /pool/miner/ {
        limit_except GET { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }

    # The pool's own page, which reads the two addresses above.
    location = / {
        limit_except GET { deny all; }
        proxy_pass http://127.0.0.1:$POOL_PORT;
    }

    # The node's public figures (height, difficulty of both algorithms), for the website.
    location = /node/info {
        limit_except GET { deny all; }
        proxy_pass http://$NODE_HOSTPORT/info;
    }

    # What another FIZZY node asks a node, and nothing else: the public server can offer
    # these under a port of its own, so that the network can fetch this node's blocks
    # (install.sh --fizzy-node-port). The node trusts local requests and the relay reaches
    # it locally: /addpeer, /netpeers, /syncstatus, /work and /hello are not listed and
    # must keep answering 404.
    location = /peer/info {
        limit_except GET { deny all; }
        proxy_pass http://$NODE_HOSTPORT/info;
    }
    location = /peer/peers {
        limit_except GET { deny all; }
        proxy_pass http://$NODE_HOSTPORT/peers;
    }
    location = /peer/hashes {
        limit_except GET { deny all; }
        proxy_pass http://$NODE_HOSTPORT/hashes;
    }
    location = /peer/blocks {
        limit_except GET { deny all; }
        proxy_read_timeout 40s;
        proxy_pass http://$NODE_HOSTPORT/blocks;
    }
    location ^~ /peer/block/ {
        limit_except GET { deny all; }
        proxy_pass http://$NODE_HOSTPORT/block/;
    }
    # A new block, a new transfer: the node checks them entirely before keeping them.
    location = /peer/submit {
        limit_except POST { deny all; }
        client_max_body_size 4m;    # the largest request a FIZZY node accepts
        proxy_pass http://$NODE_HOSTPORT/submit;
    }
    location = /peer/tx {
        limit_except POST { deny all; }
        client_max_body_size 16k;
        proxy_pass http://$NODE_HOSTPORT/tx;
    }

    location / {
        return 404;
    }
}
EOF
chmod 0644 "$RELAY_CONF"
if nginx -t 2>/tmp/fizzy-nginx-test.log; then
    rm -f "$RELAY_CONF.previous~"
    info "relais écrit : $RELAY_CONF (écoute $RELAY_LISTEN:$RELAY_PORT)"
else
    cat /tmp/fizzy-nginx-test.log >&2
    if [ -e "$RELAY_CONF.previous~" ]; then mv "$RELAY_CONF.previous~" "$RELAY_CONF"; else rm -f "$RELAY_CONF"; fi
    die "nginx refuse le relais ; le fichier précédent est remis. Rien n'a été démarré."
fi

say "Pare-feu de cette machine"
if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
    ufw allow from "$GATEWAY" to any port "$RELAY_PORT" proto tcp comment 'XtraPool - passerelle (FIZZY)' >/dev/null
    info "ufw actif : port $RELAY_PORT ouvert à la passerelle $GATEWAY seulement"
else
    info "ufw absent ou inactif : le relais est joignable par tout le réseau local."
    info "Pour le limiter à la passerelle (autoriser d'abord votre poste pour SSH, s'il y a lieu) :"
    info "    ufw allow from $GATEWAY to any port $RELAY_PORT proto tcp comment 'XtraPool - passerelle (FIZZY)'"
    info "    ufw enable"
fi

say "Démarrage"
ADDRESS="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["address"])' "$WALLET")"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet fizzy-pool nginx
    # A pool the guard stopped stays stopped: the node is alone, and the guard starts the
    # pool again by itself once the node follows the network.
    PEERS_NOW="$(curl -s -m 5 "$NODE_URL/info" | python3 -c 'import json,sys; print(len(json.load(sys.stdin).get("peers", [])))' 2>/dev/null || echo "?")"
    if [ "$GUARD_MINUTES" -gt 0 ] && [ "$PEERS_NOW" = 0 ]; then
        # The node is alone right now: starting the pool would make it mine on a chain of
        # its own. The marker hands the restart over to the guard.
        systemctl stop fizzy-pool 2>/dev/null || true
        printf 'stopped %s (install-pool.sh: node without peer)\n' "$(date '+%Y-%m-%d %H:%M:%S %Z')" > "$GUARD_STATE/stopped-by-guard"
        info "ATTENTION : le nœud n'a aucun pair en ce moment : la pool n'est PAS démarrée."
        info "            Le garde-fou la démarrera de lui-même quand le nœud suivra de nouveau le réseau."
    elif [ -e "$GUARD_STATE/stopped-by-guard" ]; then
        info "pool laissée arrêtée : le garde-fou l'a arrêtée (nœud sans pair) et la relancera lui-même"
    else
        systemctl restart fizzy-pool
        info "pool redémarrée"
    fi
    if [ "$GUARD_MINUTES" -gt 0 ]; then
        systemctl enable --quiet fizzy-guard
        systemctl restart fizzy-guard
        info "garde-fou démarré (journalctl -u fizzy-guard)"
    else
        systemctl disable --quiet --now fizzy-guard 2>/dev/null || true
        rm -f "$GUARD_STATE/stopped-by-guard"
        info "garde-fou arrêté et désactivé"
    fi
    systemctl reload nginx 2>/dev/null || systemctl restart nginx
    info "nginx rechargé"
else
    info "systemd inactif sur cette machine : services non démarrés"
fi

# Controls. They only read; the last ones go through the relay, as the gateway will.
check_pool() {
    local stats
    stats="$(curl -s -m 5 "http://127.0.0.1:$POOL_PORT/pool/stats" || true)"
    [ -n "$stats" ] || return 1
    XP_ADDRESS="$ADDRESS" XP_FEE="$FEE" XP_PAYOUT="$PAYOUT" python3 - "$stats" <<'PY'
import json, os, sys
s = json.loads(sys.argv[1])
out = lambda text: print("   " + text)
out("la pool répond : réseau %s, hauteur %s, version %s" % (s.get("network"), s.get("height"), s.get("version")))
bad = 0
if s.get("address") != os.environ["XP_ADDRESS"]:
    out("ATTENTION : la pool utilise l'adresse %s, pas celle du portefeuille installé" % s.get("address")); bad = 1
if abs(float(s.get("fee", -1)) - float(os.environ["XP_FEE"])) > 1e-9 or abs(float(s.get("payout_min", -1)) - float(os.environ["XP_PAYOUT"])) > 1e-9:
    out("ATTENTION : frais %s %%, paiement minimum %s FZY : ce ne sont pas les réglages demandés" % (s.get("fee"), s.get("payout_min"))); bad = 1
else:
    out("frais %s %%, paiement à partir de %s FZY, %s confirmations" % (s.get("fee"), s.get("payout_min"), s.get("confirmations")))
if s.get("payouts") is True:
    out("paiements : actifs (le mot de passe du fichier a ouvert le portefeuille)")
else:
    out("ATTENTION : paiements ARRÊTÉS : %s" % (s.get("payout_note") or "portefeuille non ouvert"))
    out("            Le fichier du mot de passe n'ouvre pas le portefeuille : relancer install-wallet.sh, puis install-pool.sh.")
    bad = 1
sys.exit(bad)
PY
}
code() { curl -s -m 5 -o /dev/null -w '%{http_code}' "$@" 2>/dev/null || true; }
POOL_OK=0
POOL_HELD=0; [ -e "$GUARD_STATE/stopped-by-guard" ] && POOL_HELD=1
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    if [ "$POOL_HELD" -eq 1 ]; then
        POOL_OK=1
        info "pool non contrôlée : elle est arrêtée en attendant que le nœud retrouve un pair"
    else
        for _ in $(seq 1 30); do
            [ "$(code "http://127.0.0.1:$POOL_PORT/pool/tip")" = 200 ] && break
            sleep 1
        done
        if check_pool; then POOL_OK=1; else
            info "ATTENTION : la pool ne répond pas comme attendu. Dernières lignes de son journal :"
            journalctl -u fizzy-pool -n 15 --no-pager 2>&1 | sed 's/^/      /'
        fi
    fi
    RELAY="http://$RELAY_LISTEN:$RELAY_PORT"
    T="$(code "$RELAY/pool/tip")"; S="$(code "$RELAY/pool/stats")"; N="$(code "$RELAY/node/info")"
    [ "$POOL_HELD" -eq 0 ] || { [ "$T" = 502 ] && T=200; [ "$S" = 502 ] && S=200; }      # pool held: its two addresses answer 502
    U="$(code -X POST -H 'Content-Type: application/json' --data '{"password":"x"}' "$RELAY/pool/unlock")"
    A="$(code "$RELAY/addpeer")"
    PI="$(code "$RELAY/peer/info")"; PA="$(code "$RELAY/peer/addpeer")"; PS="$(code "$RELAY/peer/syncstatus")"
    info "relais : /pool/tip $T, /pool/stats $S, /node/info $N, /peer/info $PI (attendu : 200 partout)"
    info "relais : /pool/unlock $U, /addpeer $A, /peer/addpeer $PA, /peer/syncstatus $PS (attendu : 404 partout)"
    [ "$T" = 200 ] && [ "$S" = 200 ] && [ "$N" = 200 ] && [ "$PI" = 200 ] && [ "$U" = 404 ] && [ "$A" = 404 ] && [ "$PA" = 404 ] && [ "$PS" = 404 ] \
        || { POOL_OK=0; info "ATTENTION : le relais ne répond pas comme attendu."; }
    if [ "$PEERS_NOW" = 0 ]; then
        [ "$GUARD_MINUTES" -gt 0 ] || info "ATTENTION : le nœud n'a aucun pair en ce moment et le garde-fou est désactivé : la pool mine seule."
    else
        info "pairs du nœud : $PEERS_NOW"
    fi
fi

say "Terminé"
info "Adresse de la pool : $ADDRESS"
info "Suivre la pool     : journalctl -u fizzy-pool -f"
info "Suivre le garde-fou : journalctl -u fizzy-guard -f"
[ "$HAVE_SYSTEMD" -eq 0 ] || { [ "$POOL_OK" -eq 1 ] && info "Contrôles          : tous réussis" || info "Contrôles          : À REPRENDRE (lignes ATTENTION ci-dessus)"; }
info ""
info "Reste à faire, dans cet ordre :"
info " 1. Passerelle ($GATEWAY) : ajouter le couple à la liste « noeuds » de /etc/nftables.conf"
info "        $RELAY_LISTEN . $RELAY_PORT       # FIZZY : relais de la pool"
info "    (virgule sur l'ancienne dernière ligne), puis :"
info "        nft -c -f /etc/nftables.conf && nft -f /etc/nftables.conf"
info " 2. Serveur de la pool : après « git pull » dans la copie du dépôt XtraPool,"
info "        sudo installation/install.sh --fizzy-upstream $RELAY_LISTEN:$RELAY_PORT"
info "    (ouvre le port des mineurs, 3343 par défaut, et affiche FIZZY sur le site)"
info "    Pour que le réseau puisse reprendre les blocs de ce nœud après une panne du nœud officiel :"
info "        sudo installation/install.sh --fizzy-node-port 8645"
