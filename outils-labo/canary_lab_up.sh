#!/usr/bin/env bash
# Lab only: a Canary pool "on another machine", for the pool server's side of Canary
# (xtrapool-relay, the relays of the site, the pages of the site).
#
# The other machine is a network namespace of this one, "xplab", joined by a pair of virtual
# interfaces: 10.99.0.1 here (the pool server), 10.99.0.2 there (the machine of the pool).
# There: two Canary nodes on a private chain (devnet: a block every few seconds, every
# share is a block) and the pool xtrapool-canary on 10.99.0.2, ports 3344, 3345 and 8657.
# Here: nginx with xtrapool.conf as install.sh writes it for --behind-proxy 8080, the site's
# files, and nothing of Canary: canary_install_part.sh then plays that part of install.sh.
#
# Needs /usr/local/bin/canary (installation/canary/install-node.sh builds it) and the pool
# program (POOL_BIN, default /usr/local/bin/xtrapool-canary), nginx, iproute2, root.
#
#   canary_lab_up.sh [--proxy-protocol]   start (the pool then expects the PROXY line)
#   canary_lab_up.sh relay                (re)start xtrapool-relay from /etc/xtrapool/canary.env
#   canary_lab_up.sh miner PORT NAME      one miner of the project through this machine's port
#   canary_lab_up.sh stop                 stop what this script started (nginx included)
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
RUN=/tmp/canary-lab
NS=xplab
CANARY_BIN="${CANARY_BIN:-/usr/local/bin/canary}"
POOL_BIN="${POOL_BIN:-/usr/local/bin/xtrapool-canary}"
there() { ip netns exec "$NS" runuser -u nobody -- "$@"; }

if [ "${1:-}" = stop ]; then
    for name in miner-*.pid relay.pid api.pid pool.pid nodeB.pid nodeA.pid; do
        for file in "$RUN"/$name; do
            [ -s "$file" ] && kill -INT "$(cat "$file")" 2>/dev/null
            rm -f "$file"
        done
    done
    sleep 2
    pgrep -x nginx >/dev/null && nginx -s stop
    ip netns del "$NS" 2>/dev/null
    ip link del vxp0 2>/dev/null
    exit 0
fi
if [ "${1:-}" = relay ]; then
    # What xtrapool-relay-canary.service does, where systemd is absent.
    . /etc/xtrapool/canary.env
    [ -s "$RUN/relay.pid" ] && kill "$(cat "$RUN/relay.pid")" 2>/dev/null && sleep 1
    # shellcheck disable=SC2086
    nohup runuser -u xtrapool-relay -- /usr/local/bin/xtrapool-relay $CANARY_RELAY_OPTIONS > "$RUN/relay.log" 2>&1 < /dev/null &
    sleep 1
    # The program itself, not the "runuser" that started it.
    pgrep -n -x xtrapool-relay -u xtrapool-relay > "$RUN/relay.pid"
    exit 0
fi
if [ "${1:-}" = miner ]; then
    cd "$RUN" || exit 1
    nohup runuser -u nobody -- "$CANARY_BIN" pool-mine --pool "127.0.0.1:$2" --user "$(cat "$RUN/miner.txt").$3" > "$RUN/miner-$3.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -u nobody -f "pool-mine .*[.]$3\$" > "$RUN/miner-$3.pid"
    exit 0
fi
[ -x "$CANARY_BIN" ] && [ -x "$POOL_BIN" ] || { echo "needs $CANARY_BIN and $POOL_BIN" >&2; exit 1; }

# The other machine.
ip netns del "$NS" 2>/dev/null; ip link del vxp0 2>/dev/null
ip netns add "$NS" && ip link add vxp0 type veth peer name vxp1 && ip link set vxp1 netns "$NS" || exit 1
ip addr add 10.99.0.1/24 dev vxp0 && ip link set vxp0 up
ip netns exec "$NS" sh -c 'ip link set lo up && ip addr add 10.99.0.2/24 dev vxp1 && ip link set vxp1 up' || exit 1

rm -rf "$RUN"; install -d -o nobody "$RUN"; cd "$RUN" || exit 1
echo 'labo-pool-0001' > pwA; echo 'labo-mineur-0001' > pwB; chown nobody pwA pwB
there "$CANARY_BIN" wallet create --datadir "$RUN/A" --network devnet --password-file pwA >/dev/null 2>&1
there "$CANARY_BIN" wallet create --datadir "$RUN/B" --network devnet --password-file pwB >/dev/null 2>&1
there sh -c "cd $RUN && nohup $CANARY_BIN node --network devnet --datadir A --listen-public --rpc-port 28421 --rpc-password rpcA > nodeA.log 2>&1 & echo \$! > nodeA.pid"
sleep 3
there sh -c "cd $RUN && nohup $CANARY_BIN node --network devnet --datadir B --seed 127.0.0.1:18420 --rpc-port 28422 --rpc-password rpcB > nodeB.log 2>&1 & echo \$! > nodeB.pid"
sleep 5
there "$CANARY_BIN" rpc getreceivingaddress --network devnet --datadir "$RUN/A" --rpc-port 28421 | tr -d '"\n ' > pool.txt
there "$CANARY_BIN" rpc getreceivingaddress --network devnet --datadir "$RUN/B" --rpc-port 28422 | tr -d '"\n ' > miner.txt
PROXY=""; [ "${1:-}" != --proxy-protocol ] || PROXY="--proxy-protocol"
there sh -c "cd $RUN && printf 'canary:rpcA\nlabo-pool-0001\n' | nohup $POOL_BIN --pool-address $(cat pool.txt) --state $RUN/state.json \
    --rpc 127.0.0.1:28421 --listen-pplns 10.99.0.2:3344 --listen-solo 10.99.0.2:3345 --stats 10.99.0.2:8657 \
    --confirmations 3 --share-time 5 --payout-interval 15 --pplns-window 30000 --fee 1 $PROXY > pool.log 2>&1 &"
sleep 1
# The program itself, not the shell that started it.
pgrep -n -u nobody -x xtrapool-canary > "$RUN/pool.pid"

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
if nginx -t 2>"$RUN/nginx-t.log"; then pgrep -x nginx >/dev/null && nginx -s reload || nginx; echo "nginx: ok"; else cat "$RUN/nginx-t.log"; exit 1; fi
echo "pool: $(curl -s -m 3 http://10.99.0.2:8657/pool/stats | head -c 120)"
echo "started; logs in $RUN. Next: canary_install_part.sh --canary-upstream 10.99.0.2"
