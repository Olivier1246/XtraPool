#!/bin/bash
# Lab only: a Covenant Standard pool "on another machine" (a network namespace, 10.99.0.2),
# and what this machine does for it: nginx, the relay of the miners' port, one miner.
#
# The pool is the one installation/covenant/linux/install-pool.sh installs (xtrapool-covenant
# beside the node), on a private chain (network "devnet", started alone):
# CVN_LAB_NETWORK=devnet CVN_LAB_ARGS=--start-alone for install-node.sh and install-pool.sh,
# where systemd is a stand-in (CVN_LAB_POOL_ARGS="--start-diff 100 --min-diff 10
# --share-time 5" suits slow lab miners). This script then starts the same two commands
# inside the namespace, where the real units would run.
#
#   covenant_lab_up.sh netns            the namespace and its link (10.99.0.1 here, 10.99.0.2 there)
#   covenant_lab_up.sh there            the node and the pool, in the namespace
#   covenant_lab_up.sh here             this machine: site files, site.json, nginx (as shear_lab_up.sh here)
#   then: api_install_part.sh --no-lataris --covenant-upstream 10.99.0.2
#   covenant_lab_up.sh relay            what xtrapool-relay-covenant.service does
#   covenant_lab_up.sh miner ADDRESS NAME [SECONDS] [solo]   XMRig "CVN edition" through this machine's port
#   covenant_lab_up.sh stop             stop what this script started (nginx included)
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN=/tmp/covenant-lab
NS=xplab
XMRIG="${CVN_LAB_XMRIG:-/opt/cvn/current/xmrig-cvn/xmrig}"
mkdir -p "$RUN"; chmod 0777 "$RUN"
unit_command() { sed -n 's/^ExecStart=//p' "/etc/systemd/system/$1.service"; }

case "${1:-}" in
netns)
    ip netns del "$NS" 2>/dev/null; ip link del vxp0 2>/dev/null
    ip netns add "$NS" && ip link add vxp0 type veth peer name vxp1 && ip link set vxp1 netns "$NS" || exit 1
    ip addr add 10.99.0.1/24 dev vxp0 && ip link set vxp0 up
    ip netns exec "$NS" sh -c 'ip link set lo up && ip addr add 10.99.0.2/24 dev vxp1 && ip link set vxp1 up' || exit 1
    echo "namespace $NS: 10.99.0.1 here, 10.99.0.2 there"
    ;;
there)
    # What the two units do, where systemd is absent.
    ip netns exec "$NS" sh -c "cd /var/lib/cvn && CVN_DISABLE_UPNP=1 CVN_NO_RELEASE_CHECK=1 nohup runuser -u cvn -- $(unit_command cvn-node) > $RUN/node.log 2>&1 < /dev/null &"
    sleep 6
    ip netns exec "$NS" sh -c "cd /var/lib/cvn-pool && nohup runuser -u cvn-pool -- $(unit_command cvn-pool) > $RUN/pool.log 2>&1 < /dev/null &"
    sleep 4
    echo "pool: $(curl -s -m 3 http://10.99.0.2:8661/pool/stats | head -c 160)"
    ;;
here)
    "$HERE/shear_lab_up.sh" here | sed 's/--shear-upstream 10.99.0.2, then shear_lab_up.sh relay/--covenant-upstream 10.99.0.2, then covenant_lab_up.sh relay/'
    ;;
relay)
    # What xtrapool-relay-covenant.service does, where systemd is absent.
    . /etc/xtrapool/covenant.env
    [ -s "$RUN/relay.pid" ] && kill "$(cat "$RUN/relay.pid")" 2>/dev/null && sleep 1
    # shellcheck disable=SC2086
    nohup runuser -u xtrapool-relay -- /usr/local/bin/xtrapool-relay $COVENANT_RELAY_OPTIONS > "$RUN/relay.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -x xtrapool-relay -u xtrapool-relay > "$RUN/relay.pid"
    cat "$RUN/relay.log"
    ;;
miner)
    . /etc/xtrapool/covenant.env
    mkdir -p "$RUN/miner-$3"; chown nobody "$RUN/miner-$3"
    PORT="$COVENANT_PORT"; [ "${5:-}" != solo ] || PORT="$COVENANT_SOLO_PORT"
    ( cd "$RUN/miner-$3" && nohup runuser -u nobody -- timeout "${4:-600}" "$XMRIG" -o "127.0.0.1:$PORT" -u "$2.$3" -a rx/0 --keepalive \
        --no-color -t 1 --randomx-mode light -l "$RUN/miner-$3/xmrig.log" > /dev/null 2>&1 < /dev/null & )
    sleep 2
    pgrep -n -u nobody -f "xmrig .*-u $2.$3 " > "$RUN/miner-$3.pid"
    ;;
stop)
    for name in miner-*.pid relay.pid; do
        for file in "$RUN"/$name; do
            [ -s "$file" ] && kill "$(cat "$file")" 2>/dev/null
            rm -f "$file"
        done
    done
    [ -s /tmp/shear-lab/api-stub.pid ] && kill "$(cat /tmp/shear-lab/api-stub.pid)" 2>/dev/null
    rm -f /tmp/shear-lab/api-stub.pid
    pkill -x xtrapool-api 2>/dev/null
    pkill -u cvn-pool -f /xtrapool-covenant 2>/dev/null
    pkill -u cvn -x cvn_miner 2>/dev/null
    sleep 2
    pgrep -x nginx >/dev/null && nginx -s stop
    ip netns del "$NS" 2>/dev/null
    ip link del vxp0 2>/dev/null
    ;;
*)
    sed -n '2,17p' "${BASH_SOURCE[0]}"
    ;;
esac
