#!/usr/bin/env bash
# Lab only: a Nostra pool "on another machine", for the pool server's side of Nostra
# (xtrapool-relay, the relays of the site, the miner to download, the pages of the site).
#
# The other machine is a network namespace of this one, "xplab", joined by a pair of virtual
# interfaces: 10.99.0.1 here (the pool server), 10.99.0.2 there (the machine of the pool).
# There: one Nostra node on a private chain (--network local, no way out of the namespace)
# and the pool xtrapool-nostra of installation/nostra/pool/ on 10.99.0.2, ports 3349, 3350
# and 8660. Here: nginx with xtrapool.conf as install.sh writes it for --behind-proxy 8080,
# the site's files, and nothing of Nostra: fzy_install_part.sh --nostra-upstream 10.99.0.2
# then plays that part of install.sh.
#
# Nostra's own program is not in this repository. The lab needs, already made:
#   NOSTRA_APP     the "chain" folder of a copy of Nostra (its ../vendor beside it); on the
#                  lab, a copy whose local network starts with little work, so that a
#                  processor finds blocks in seconds
#   NOSTRA_CHAIN   a data folder of that local chain (blocks.dat), copied, never changed
#   POOL_HOME      a folder with the pool's wallet.json (and its sent journal), copied
#   POOL_ADDRESS   the address of that wallet; POOL_PASSWORD: its password (a lab one)
#   POOL_STATE     a register of the pool on that chain, copied (optional)
# Also: Node.js 22 (NODE_BIN), nginx, iproute2, root.
#
#   nostra_lab_up.sh [--proxy-protocol]    start (the pool then expects the PROXY line)
#   nostra_lab_up.sh relay                 (re)start xtrapool-relay from /etc/xtrapool/nostra.env
#   nostra_lab_up.sh miner PORT NAME [0x…] XtraPool's miner through this machine's port
#   nostra_lab_up.sh pool-stop | pool-start [--proxy-protocol]   the pool alone
#   nostra_lab_up.sh stop                  stop what this script started (nginx included)
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
RUN=/tmp/nostra-lab
NS=xplab
NODE_BIN="${NODE_BIN:-/opt/node22/bin/node}"
NOSTRA_APP="${NOSTRA_APP:-/home/claude/lab/rx/chain}"
NOSTRA_CHAIN="${NOSTRA_CHAIN:-/home/claude/lab/n3}"
POOL_HOME="${POOL_HOME:-/home/claude/lab/poolhome}"
POOL_ADDRESS="${POOL_ADDRESS:-0x07ae37ee2563d78acd1e61be4e50d722091a2504a93ccfac7138fc14d950bd51}"
POOL_PASSWORD="${POOL_PASSWORD:-mot-de-passe-labo-pool-0003}"
POOL_STATE="${POOL_STATE:-/home/claude/lab/state3.json}"
there() { ip netns exec "$NS" runuser -u nobody -- "$@"; }

pool_start() {      # $1: --proxy-protocol or nothing
    there env HOME="$RUN/poolhome" sh -c "cd $RUN && printf '%s\n' '$POOL_PASSWORD' | nohup $NODE_BIN $REPO/installation/nostra/pool/pool.mjs \
        --nostra-app $NOSTRA_APP --network local --api 4312 --pool-address $POOL_ADDRESS --state $RUN/state.json \
        --listen-pplns 10.99.0.2:3349 --listen-solo 10.99.0.2:3350 --stats 10.99.0.2:8660 \
        --confirmations 21 --payout-interval 15 --start-diff 50 --min-diff 1 --share-seconds 2 --status-ms 300 \
        --wallet-file $RUN/poolhome/wallet.json --wallet-home $RUN/poolhome --password-stdin ${1:-} >> pool.log 2>&1 &"
    sleep 2
    # The program itself, not the shell that started it.
    pgrep -n -u nobody -f "pool[.]mjs .*--state $RUN/state[.]json" > "$RUN/pool.pid"
}
stop_one() {        # $1: a pid file of $RUN. Node and pool save and leave on INT; the others take TERM.
    [ -s "$RUN/$1" ] && { kill -INT "$(cat "$RUN/$1")" 2>/dev/null; case "$1" in relay.pid|api.pid) kill "$(cat "$RUN/$1")" 2>/dev/null ;; esac; }
    rm -f "$RUN/$1"
}

case "${1:-}" in
stop)
    for file in "$RUN"/miner-*.pid; do [ -e "$file" ] && stop_one "$(basename "$file")"; done
    for name in relay.pid api.pid pool.pid node.pid; do stop_one "$name"; done
    sleep 2
    pgrep -x nginx >/dev/null && nginx -s stop
    ip netns del "$NS" 2>/dev/null
    ip link del vxp0 2>/dev/null
    exit 0 ;;
relay)
    # What xtrapool-relay-nostra.service does, where systemd is absent.
    . /etc/xtrapool/nostra.env
    [ -s "$RUN/relay.pid" ] && kill "$(cat "$RUN/relay.pid")" 2>/dev/null && sleep 1
    # shellcheck disable=SC2086
    nohup runuser -u xtrapool-relay -- /usr/local/bin/xtrapool-relay $NOSTRA_RELAY_OPTIONS > "$RUN/relay.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -x xtrapool-relay -u xtrapool-relay > "$RUN/relay.pid"
    exit 0 ;;
miner)
    # A mining computer: XtraPool's miner as the site gives it, with the lab's copy of Nostra.
    ADDRESS="${4:-$POOL_ADDRESS}"
    cd "$RUN" || exit 1
    nohup runuser -u nobody -- env HOME="$RUN/minerhome" "$NODE_BIN" "$REPO/installation/nostra/miner/xtrapool-nostra-miner.mjs" \
        --pool "127.0.0.1:$2" --address "$ADDRESS" --worker "$3" --threads 1 --light --nostra-app "$NOSTRA_APP" > "$RUN/miner-$3.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -u nobody -f "xtrapool-nostra-miner[.]mjs .*--worker $3 " > "$RUN/miner-$3.pid"
    exit 0 ;;
pool-stop)  stop_one pool.pid; exit 0 ;;
pool-start) pool_start "${2:-}"; exit 0 ;;
esac
[ -x "$NODE_BIN" ] && [ -e "$NOSTRA_APP/start.js" ] && [ -e "$NOSTRA_CHAIN/blocks.dat" ] && [ -e "$POOL_HOME/wallet.json" ] \
    || { echo "needs $NODE_BIN, $NOSTRA_APP/start.js, $NOSTRA_CHAIN/blocks.dat and $POOL_HOME/wallet.json" >&2; exit 1; }

# The other machine.
ip netns del "$NS" 2>/dev/null; ip link del vxp0 2>/dev/null
ip netns add "$NS" && ip link add vxp0 type veth peer name vxp1 && ip link set vxp1 netns "$NS" || exit 1
ip addr add 10.99.0.1/24 dev vxp0 && ip link set vxp0 up
ip netns exec "$NS" sh -c 'ip link set lo up && ip addr add 10.99.0.2/24 dev vxp1 && ip link set vxp1 up' || exit 1

rm -rf "$RUN"; install -d "$RUN" "$RUN/minerhome"; cd "$RUN" || exit 1
cp -R "$NOSTRA_CHAIN" "$RUN/chain"; cp -R "$POOL_HOME" "$RUN/poolhome"
[ ! -e "$POOL_STATE" ] || cp "$POOL_STATE" "$RUN/state.json"
chown -R nobody "$RUN"
there env HOME="$RUN/poolhome" NOSTRA_COMMAND=node NOSTRA_NO_OFFER=1 sh -c "cd $RUN && nohup $NODE_BIN $NOSTRA_APP/start.js --network local --port 4302 --api 4312 --folder $RUN/chain --plain > node.log 2>&1 & echo \$! > node.pid"
sleep 4
PROXY=""; [ "${1:-}" != --proxy-protocol ] || PROXY="--proxy-protocol"
pool_start "$PROXY"

# This machine: the site's files, site.json and nginx's cache directory, as install.sh puts them.
install -d /var/www/xtrapool /var/lib/xtrapool-admin/public /var/lib/nginx/xtrapool_api
chown www-data /var/lib/nginx/xtrapool_api
install -m 0644 "$REPO/site-public/index.html" "$REPO/site-public/style.css" "$REPO/site-public/app.js" "$REPO/site-public/masthead.svg" /var/www/xtrapool/
[ -e /var/www/xtrapool/external.json ] || install -m 0644 "$REPO/site-public/external.json" /var/www/xtrapool/
cat > /var/lib/xtrapool-admin/public/site.json <<'JSON'
{"poolName": "XtraPool", "stratumHost": "pool.lan", "tlsFingerprint": null, "updated": 0,
 "coins": [{"coin": "monero", "label": "Monero", "state": "on",
            "pools": [{"id": "xmr1", "scheme": "PPLNS", "stratum": true, "minedVia": null, "directSolo": false}]}]}
JSON
# A stand-in for Miningcore's API (one Monero pool), so that the site has its usual rows.
nohup python3 "$HERE/fzy_api_stub.py" 4000 > "$RUN/api.log" 2>&1 < /dev/null &
echo $! > "$RUN/api.pid"
rm -f /etc/nginx/sites-enabled/default     # the package's own site wants IPv6, which the lab lacks
# xtrapool.conf: the very code of install.sh, for --host pool.lan --behind-proxy 8080.
if [ ! -e /etc/nginx/conf.d/xtrapool.conf ]; then
    sed -n "/^    python3 - \"\$HERE\/nginx\/xtrapool.conf\" \"\$SITE\" <<'PY'\$/,/^PY\$/p" "$REPO/installation/install.sh" | sed '1d;$d' > "$RUN/site_conf.py"
    XP_ALLOW="" XP_HOST=pool.lan XP_CERT=unused XP_KEY=unused XP_IPV6=0 XP_BEHIND_PROXY=8080 \
        python3 "$RUN/site_conf.py" "$REPO/installation/nginx/xtrapool.conf" /etc/nginx/conf.d/xtrapool.conf || exit 1
fi
# The headers file the relays of the site include: install.sh's own function writes it.
sed -n '/^PUBLIC_HEADERS=\/etc\/nginx\/xtrapool-public-headers\.inc$/,/^}$/p' "$REPO/installation/install.sh" > "$RUN/headers.sh"
( SITE=/etc/nginx/conf.d/xtrapool.conf; NO_PUBLIC_API=1; info() { :; }; . "$RUN/headers.sh"; write_public_headers ) || { echo "write_public_headers failed" >&2; exit 1; }
sleep 2
if nginx -t 2>"$RUN/nginx-t.log"; then pgrep -x nginx >/dev/null && nginx -s reload || nginx > /dev/null 2>&1; echo "nginx: ok"; else cat "$RUN/nginx-t.log"; exit 1; fi
echo "pool: $(curl -s -m 3 --noproxy 10.99.0.2 http://10.99.0.2:8660/pool/stats | head -c 160)"
echo "started; logs in $RUN. Next: fzy_install_part.sh --nostra-upstream 10.99.0.2"
