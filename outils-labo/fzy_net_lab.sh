#!/usr/bin/env bash
# Lab only: the FIZZY pool's node and a second node that plays the project's seed node, on a
# private chain, to try what happens when the seed node goes away and comes back.
#
#   pool's node   127.0.0.1:8645   as installed by installation/fizzy/ (local only), peer: the seed
#   seed node     0.0.0.0:8745     reached at http://192.0.2.2:8745, so that it sees requests
#                                  coming from 192.0.2.2 and not from 127.0.0.1
#   relay         192.0.2.2:8656   the one install-pool.sh wrote ("machine of the pool")
#   public port   192.0.2.2:8647   the one install.sh writes ("public server"); 8645 is taken
#                                  on this single machine by the pool's node
#
# The three scripts of installation/fizzy/ must have been run. No systemd here: the guard is
# given a stand-in for systemctl (bin/systemctl below) that starts and stops the lab's pool.
#
# Usage: fzy_net_lab.sh up | stop | seed-stop | seed-start | pool-start | pool-stop
#                       | guard-start [minutes] | guard-stop | mine SECONDS [ALGO] | status
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN=/tmp/fzy-net
LAB_IP="${LAB_IP:-192.0.2.2}"
SEED_PORT=8745
SEED_URL="http://$LAB_IP:$SEED_PORT"
LAB_ENV=(FIZZY_GENESIS_DIFF=20 FIZZY_GENESIS_DIFF_RX=20 PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1)
mkdir -p "$RUN/bin" "$RUN/seed" "$RUN/guard"
chmod 755 "$RUN" "$RUN/seed"; chown fizzy "$RUN/seed" 2>/dev/null

alive() { [ -s "$RUN/$1.pid" ] && kill -0 "$(cat "$RUN/$1.pid")" 2>/dev/null; }
stop_one() {   # $1 name, $2 signal; the whole session started by start_bg, then by force if it stays
    local pid; pid="$(cat "$RUN/$1.pid" 2>/dev/null)"; [ -n "$pid" ] || return 0
    kill -"${2:-INT}" -- "-$pid" 2>/dev/null
    for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 -- "-$pid" 2>/dev/null || break; sleep 0.5; done
    kill -KILL -- "-$pid" 2>/dev/null
    rm -f "$RUN/$1.pid"
}
start_bg() {   # $1 name, rest: command
    local name="$1"; shift
    setsid "$@" >>"$RUN/$name.log" 2>&1 </dev/null &
    echo $! > "$RUN/$name.pid"
}
node_cmd() { sed -n 's/^ExecStart=//p' /etc/systemd/system/fizzy-node.service | head -n 1; }

seed_start() {
    alive seed && return 0
    start_bg seed /usr/sbin/runuser -u fizzy -- env -i PATH=/usr/bin:/bin HOME=/var/lib/fizzy "${LAB_ENV[@]}" \
        /usr/bin/python3 /opt/fizzy/app/fizzy_node.py --host 0.0.0.0 --port "$SEED_PORT" --datadir "$RUN/seed" --no-seeds
}
node_start() {
    alive node && return 0
    # shellcheck disable=SC2046
    (cd /opt/fizzy/app && start_bg node /usr/sbin/runuser -u fizzy -- env -i PATH=/usr/bin:/bin HOME=/var/lib/fizzy "${LAB_ENV[@]}" \
        $(node_cmd) --no-seeds --peers "$SEED_URL")
}
pool_start() {
    alive pool && return 0
    start_bg pool env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin "${LAB_ENV[@]}" /usr/local/lib/fizzy/run-pool
}

cat > "$RUN/bin/systemctl" <<EOF
#!/bin/sh
# Stand-in for systemctl, for the guard only: is-active, stop, start of the lab's pool.
case "\$1" in
    is-active) [ -s $RUN/pool.pid ] && kill -0 "\$(cat $RUN/pool.pid)" 2>/dev/null ;;
    stop)      echo "\$(date +%T) systemctl \$*" >> $RUN/systemctl.log; exec $HERE/fzy_net_lab.sh pool-stop ;;
    start)     echo "\$(date +%T) systemctl \$*" >> $RUN/systemctl.log; exec $HERE/fzy_net_lab.sh pool-start ;;
    *)         exit 1 ;;
esac
EOF
chmod 755 "$RUN/bin/systemctl"

case "${1:-}" in
up)
    [ -x /usr/local/lib/fizzy/run-pool ] || { echo "run the three scripts of installation/fizzy first" >&2; exit 1; }
    "$0" stop >/dev/null 2>&1
    # A new private chain and a new register at each "up".
    rm -f "$RUN"/*.log "$RUN/seed"/* /var/lib/fizzy/chain/chain.jsonl /var/lib/fizzy/chain/peers.json \
          /var/lib/fizzy-pool/state/pool_state.json "$RUN/guard"/*
    seed_start; sleep 2; node_start; sleep 2; pool_start; sleep 3
    if nginx -t 2>"$RUN/nginx-t.log"; then pgrep -x nginx >/dev/null && nginx -s reload || nginx; else cat "$RUN/nginx-t.log"; exit 1; fi
    "$0" status ;;
stop)
    stop_one guard TERM; stop_one pool INT; stop_one node TERM; stop_one seed TERM ;;
seed-stop)  stop_one seed TERM ;;
seed-start) seed_start ;;
pool-stop)  stop_one pool INT ;;
pool-start) pool_start ;;
guard-start)
    alive guard && exit 0
    start_bg guard env -i PATH="$RUN/bin:/usr/bin:/bin" PYTHONUNBUFFERED=1 PYTHONUTF8=1 \
        FIZZY_NODE_URL=http://127.0.0.1:8645 FIZZY_GUARD_MINUTES="${2:-1}" FIZZY_GUARD_BACK_SECONDS=20 \
        FIZZY_GUARD_EVERY_SECONDS=5 FIZZY_GUARD_MARK="$RUN/guard/stopped-by-guard" \
        /usr/bin/python3 /usr/local/lib/fizzy/fizzy-guard ;;
guard-stop) stop_one guard TERM ;;
mine)
    /usr/sbin/runuser -u fizzy -- env -i PATH=/usr/bin:/bin HOME=/var/lib/fizzy "${LAB_ENV[@]}" \
        timeout "${2:-30}" /usr/bin/python3 /opt/fizzy/app/fizzy_miner.py --pool "http://$LAB_IP:8656" \
        --address FZY2222222222222222222222222222222222222222 --worker lab --algo "${3:-fizzy}" --threads 1 >>"$RUN/miner.log" 2>&1
    true ;;
status)
    for n in seed node pool guard; do alive "$n" && printf '%s: running  ' "$n" || printf '%s: stopped  ' "$n"; done; echo
    python3 - "$SEED_URL" <<'PY'
import json, sys, urllib.request
def get(u):
    try:
        with urllib.request.urlopen(u, timeout=4) as r:
            return json.loads(r.read())
    except Exception as e:
        return None
for name, url in (("pool's node", "http://127.0.0.1:8645"), ("seed node", sys.argv[1])):
    i = get(url + "/info")
    print("%-12s %s" % (name, "no answer" if i is None else "height %s  tip %s  work %s  peers %s" % (i["height"], i["tip"][:12], i["work"], i["peers"])))
PY
    ;;
*)  sed -n '2,19p' "$0"; exit 1 ;;
esac
