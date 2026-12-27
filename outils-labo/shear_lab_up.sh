#!/usr/bin/env bash
# Lab only: the pool server's side of Shear (xtrapool-relay, the relays of the site, the
# pages of the site), in front of a Shear pool installed by installation/shear/ "on another
# machine".
#
# The other machine is a network namespace of this one, "xplab", joined by a pair of virtual
# interfaces: 10.99.0.1 here (the pool server), 10.99.0.2 there (the machine of the pool).
# There: the node, the pool and its front, as installation/shear/install-node.sh and
# install-pool.sh install them (on a private chain: install-node.sh --network regtest
# --regtest-genesis TIME; install-pool.sh --listen 10.99.0.2 --gateway 10.99.0.1, run inside
# the namespace), started by hand since the lab has no systemd.
# Here: nginx with xtrapool.conf as install.sh writes it for --behind-proxy 8080, the site's
# files, and nothing of Shear: api_install_part.sh --shear-upstream 10.99.0.2 then plays
# that part of install.sh.
#
#   shear_lab_up.sh netns            create the namespace and its two addresses
#   shear_lab_up.sh there            start node, pool and front in the namespace
#   shear_lab_up.sh here             this machine: site files, site.json, nginx
#   shear_lab_up.sh relay            (re)start xtrapool-relay from /etc/xtrapool/shear.env
#   shear_lab_up.sh miner TAG NAME   one miner of the project through this machine's port
#   shear_lab_up.sh stop             stop what this script started (nginx included)
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
RUN=/tmp/shear-lab
NS=xplab
PACK=/opt/shear-sentinel
mkdir -p "$RUN"; chmod 0777 "$RUN"

case "${1:-}" in
netns)
    ip netns del "$NS" 2>/dev/null; ip link del vxp0 2>/dev/null
    ip netns add "$NS" && ip link add vxp0 type veth peer name vxp1 && ip link set vxp1 netns "$NS" || exit 1
    ip addr add 10.99.0.1/24 dev vxp0 && ip link set vxp0 up
    ip netns exec "$NS" sh -c 'ip link set lo up && ip addr add 10.99.0.2/24 dev vxp1 && ip link set vxp1 up' || exit 1
    echo "namespace $NS: 10.99.0.1 here, 10.99.0.2 there"
    ;;
there)
    # What the three units do, where systemd is absent.
    ip netns exec "$NS" sh -c "nohup runuser -u shear -- $PACK/shear-sentinel --datadir /var/lib/shear --config /etc/shear/sentinel.json > $RUN/node.log 2>&1 &"
    sleep 4
    ip netns exec "$NS" sh -c "cd /opt/shear-pool/src && nohup runuser -u shear-pool -- env \$(grep -v '^#' /etc/shear/pool.env) $PACK/runtime/node pool/src/main.js > $RUN/pool.log 2>&1 &"
    ip netns exec "$NS" sh -c "nohup runuser -u shear-front -- env \$(grep -v '^#' /etc/shear/front.env) $PACK/runtime/node /usr/local/lib/shear/xtrapool-shear-front.mjs > $RUN/front.log 2>&1 &"
    sleep 12
    echo "front: $(curl -s -m 3 http://10.99.0.2:8658/pool/stats | head -c 160)"
    ;;
here)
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
    nohup python3 "$HERE/fzy_api_stub.py" 4000 > "$RUN/api-stub.log" 2>&1 < /dev/null &
    echo $! > "$RUN/api-stub.pid"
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
    sleep 1
    if nginx -t 2>"$RUN/nginx-t.log"; then pgrep -x nginx >/dev/null && nginx -s reload || nginx; echo "nginx: ok"; else cat "$RUN/nginx-t.log"; exit 1; fi
    echo "next: api_install_part.sh --no-lataris --shear-upstream 10.99.0.2, then shear_lab_up.sh relay"
    ;;
relay)
    # What xtrapool-relay-shear.service does, where systemd is absent.
    . /etc/xtrapool/shear.env
    [ -s "$RUN/relay.pid" ] && kill "$(cat "$RUN/relay.pid")" 2>/dev/null && sleep 1
    # shellcheck disable=SC2086
    nohup runuser -u xtrapool-relay -- /usr/local/bin/xtrapool-relay $SHEAR_RELAY_OPTIONS > "$RUN/relay.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -x xtrapool-relay -u xtrapool-relay > "$RUN/relay.pid"
    cat "$RUN/relay.log"
    ;;
miner)
    . /etc/xtrapool/shear.env
    nohup runuser -u nobody -- "$PACK/shear-k" --network regtest --claim-key "$2" --pool "127.0.0.1:$SHEAR_PORT" --worker "$3" \
        --datadir "$RUN/miner-$3" > "$RUN/miner-$3.log" 2>&1 < /dev/null &
    sleep 2
    pgrep -n -u nobody -f "quill/main.js .*--worker $3 " > "$RUN/miner-$3.pid"
    ;;
stop)
    for name in miner-*.pid relay.pid api-stub.pid; do
        for file in "$RUN"/$name; do
            [ -s "$file" ] && kill "$(cat "$file")" 2>/dev/null
            rm -f "$file"
        done
    done
    pkill -x xtrapool-api 2>/dev/null
    pkill -u shear-front -f xtrapool-shear-front 2>/dev/null
    pkill -u shear-pool -f 'pool/src/main.js' 2>/dev/null
    pkill -u shear -f 'shear-sentinel.js' 2>/dev/null
    sleep 2
    pgrep -x nginx >/dev/null && nginx -s stop
    ip netns del "$NS" 2>/dev/null
    ip link del vxp0 2>/dev/null
    ;;
*)
    sed -n '2,22p' "${BASH_SOURCE[0]}"
    ;;
esac
