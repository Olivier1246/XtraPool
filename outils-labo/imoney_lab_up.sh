#!/bin/bash
# Lab only: an Internet Money pool "on another machine" (a network namespace, 10.99.0.2),
# and what this machine does for it: nginx, the relay of the miners' ports, one miner.
#
# The pool is the one installation/imoney/ installs (the project's imoney-stratum beside its
# node, and xtrapool-imoney-front), on a private chain:
#   install-node.sh --devnet NAME --no-peers
#   install-pool.sh --listen 10.99.0.2 --gateway 10.99.0.1 --solo-port 3352
# where systemd is a stand-in. This script then starts the same commands inside the
# namespace, where the real units would run.
#
#   imoney_lab_up.sh netns            the namespace and its link (10.99.0.1 here, 10.99.0.2 there)
#   imoney_lab_up.sh there            the node, the pool, the solo port and the front, in the namespace
#   imoney_lab_up.sh here             this machine: site files, site.json, nginx (as shear_lab_up.sh here)
#   then: api_install_part.sh --no-lataris --imoney-upstream 10.99.0.2
#   imoney_lab_up.sh relay            what xtrapool-relay-imoney.service does
#   imoney_lab_up.sh miner ADDRESS NAME [SECONDS] [solo]   the project's miner through this machine's port
#   imoney_lab_up.sh stop             stop what this script started (nginx included)
#
# The project's miner only takes graphics cards. IMN_LAB_MINER is a copy of it built with
# CL_DEVICE_TYPE_ALL in place of CL_DEVICE_TYPE_GPU (one line of crates/imoney-gpu-miner),
# so that a software OpenCL (pocl) is accepted: for the lab only.
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN=/tmp/imoney-lab
NS=xplab
MINER="${IMN_LAB_MINER:-/home/claude/imn-lab/imoney-gpu-miner-labo}"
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
    # What the four units do, where systemd is absent.
    ip netns exec "$NS" sh -c "cd /var/lib/imoney && nohup runuser -u imoney -- $(unit_command imoney-node) > $RUN/node.log 2>&1 < /dev/null &"
    sleep 5
    ip netns exec "$NS" sh -c "cd /var/lib/imoney-pool && nohup runuser -u imoney-pool -- $(unit_command imoney-pool) > $RUN/pool.log 2>&1 < /dev/null &"
    if [ -e /etc/systemd/system/imoney-solo.service ]; then
        ip netns exec "$NS" sh -c "cd /var/lib/imoney-pool && nohup runuser -u imoney-pool -- $(unit_command imoney-solo) > $RUN/solo.log 2>&1 < /dev/null &"
    fi
    sleep 3
    # shellcheck disable=SC2046
    ip netns exec "$NS" sh -c "cd /tmp && nohup runuser -u imoney-pool -- env $(grep -v '^#' /etc/imoney/front.env | xargs) $(unit_command imoney-front) > $RUN/front.log 2>&1 < /dev/null &"
    sleep 3
    echo "front: $(curl -s -m 8 http://10.99.0.2:8662/pool/stats | head -c 200)"
    ;;
here)
    "$HERE/shear_lab_up.sh" here | sed 's/--shear-upstream 10.99.0.2, then shear_lab_up.sh relay/--imoney-upstream 10.99.0.2, then imoney_lab_up.sh relay/'
    ;;
relay)
    # What xtrapool-relay-imoney.service does, where systemd is absent.
    . /etc/xtrapool/imoney.env
    [ -s "$RUN/relay.pid" ] && kill "$(cat "$RUN/relay.pid")" 2>/dev/null && sleep 1
    # shellcheck disable=SC2086
    nohup runuser -u xtrapool-relay -- /usr/local/bin/xtrapool-relay $IMONEY_RELAY_OPTIONS > "$RUN/relay.log" 2>&1 < /dev/null &
    sleep 1
    pgrep -n -x xtrapool-relay -u xtrapool-relay > "$RUN/relay.pid"
    cat "$RUN/relay.log"
    ;;
miner)
    . /etc/xtrapool/imoney.env
    mkdir -p "$RUN/miner-$3"
    PORT="$IMONEY_PORT"; [ "${5:-}" != solo ] || PORT="$IMONEY_SOLO_PORT"
    ( cd "$RUN/miner-$3" && nohup "$MINER" --stratum "127.0.0.1:$PORT" --address "$2.$3" -i 14 --duration "${4:-600}" \
        --cache-dir "$RUN/cache" > "$RUN/miner-$3.log" 2>&1 < /dev/null & )
    sleep 2
    pgrep -n -f "imoney-gpu-miner-labo .*--address $2.$3 " > "$RUN/miner-$3.pid"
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
    pkill -u imoney-pool -f xtrapool-imoney-front 2>/dev/null
    pkill -u imoney-pool -x imoney-stratum 2>/dev/null
    pkill -INT -u imoney -x imoney-node 2>/dev/null
    sleep 2
    pgrep -x nginx >/dev/null && nginx -s stop
    ip netns del "$NS" 2>/dev/null
    ip link del vxp0 2>/dev/null
    ;;
*)
    sed -n '2,18p' "${BASH_SOURCE[0]}"
    ;;
esac
