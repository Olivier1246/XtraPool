#!/usr/bin/env bash
# Lab only: a private FIZZY chain with the node, the pool and the relay exactly as
# installation/fizzy/install-node.sh, install-wallet.sh and install-pool.sh leave them, on a
# machine without systemd, plus what the website needs to be tried against them.
#
# The three scripts must have been run first (no systemd: they write the units and the
# launcher but start nothing). This script then starts by hand what the units would start:
#   node   the command line of fizzy-node.service, plus --no-seeds
#   pool   /usr/local/lib/fizzy/run-pool, the launcher fizzy-pool.service runs
# Both get FIZZY_GENESIS_DIFF=20 and FIZZY_GENESIS_DIFF_RX=20: another genesis block, so a
# private chain where one CPU thread finds blocks. Never the real network.
#
# For the website, the same nginx also plays the pool server: xtrapool.conf written by the
# code of install.sh (--behind-proxy 8080), a stand-in for Miningcore's API with one pool,
# and a site.json. The FIZZY part of install.sh is then played by fzy_install_part.sh.
#
#   fzy_lab_up.sh          start everything
#   fzy_lab_up.sh stop     stop what this script started (nginx included)
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
RUN=/tmp/fzy-lab
mkdir -p "$RUN"

if [ "${1:-}" = stop ]; then
    for name in api pool node; do
        [ -s "$RUN/$name.pid" ] && kill -INT "$(cat "$RUN/$name.pid")" 2>/dev/null
        rm -f "$RUN/$name.pid"
    done
    pgrep -x nginx >/dev/null && nginx -s stop
    exit 0
fi

[ -x /usr/local/lib/fizzy/run-pool ] || { echo "run the three scripts of installation/fizzy first" >&2; exit 1; }

# Website files, site.json, and nginx's cache directory, as install.sh puts them.
install -d /var/www/xtrapool /var/lib/xtrapool-admin/public /var/lib/nginx/xtrapool_api
chown www-data /var/lib/nginx/xtrapool_api
install -m 0644 "$REPO/site-public/index.html" "$REPO/site-public/style.css" "$REPO/site-public/app.js" "$REPO/site-public/masthead.svg" /var/www/xtrapool/
[ -e /var/www/xtrapool/external.json ] || install -m 0644 "$REPO/site-public/external.json" /var/www/xtrapool/
cat > /var/lib/xtrapool-admin/public/site.json <<'EOF'
{"poolName": "XtraPool", "stratumHost": "pool.lan", "tlsFingerprint": null, "updated": 0,
 "coins": [{"coin": "monero", "label": "Monero", "state": "on",
            "pools": [{"id": "xmr1", "scheme": "PPLNS", "stratum": true, "minedVia": null, "directSolo": false}]}]}
EOF

# xtrapool.conf: the very code of install.sh, for --host pool.lan --behind-proxy 8080.
if [ ! -e /etc/nginx/conf.d/xtrapool.conf ]; then
    sed -n "/^    python3 - \"\$HERE\/nginx\/xtrapool.conf\" \"\$SITE\" <<'PY'\$/,/^PY\$/p" "$REPO/installation/install.sh" | sed '1d;$d' > "$RUN/site_conf.py"
    XP_ALLOW="" XP_HOST=pool.lan XP_CERT=unused XP_KEY=unused XP_IPV6=0 XP_BEHIND_PROXY=8080 \
        python3 "$RUN/site_conf.py" "$REPO/installation/nginx/xtrapool.conf" /etc/nginx/conf.d/xtrapool.conf || exit 1
fi

python3 - "$RUN" "$HERE" <<'PY'
import os, subprocess, sys, time
run, here = sys.argv[1], sys.argv[2]
lab = dict(FIZZY_GENESIS_DIFF="20", FIZZY_GENESIS_DIFF_RX="20")
def start(name, args, env=None, cwd=None):
    log = open(os.path.join(run, name + ".log"), "ab")
    # A session of its own and default signal handling, as under systemd: the stop signal of
    # fizzy-pool.service (SIGINT) can then be tried.
    p = subprocess.Popen(args, env=env, cwd=cwd, stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    open(os.path.join(run, name + ".pid"), "w").write(str(p.pid))
unit = open("/etc/systemd/system/fizzy-node.service").read()
node_cmd = [l for l in unit.splitlines() if l.startswith("ExecStart=")][0][len("ExecStart="):].split() + ["--no-seeds"]
node_env = dict(PATH="/usr/bin:/bin", HOME="/var/lib/fizzy", PYTHONUNBUFFERED="1", PYTHONDONTWRITEBYTECODE="1", PYTHONUTF8="1", **lab)
start("node", ["/usr/sbin/runuser", "-u", "fizzy", "--"] + node_cmd, env=node_env, cwd="/opt/fizzy/app")
time.sleep(2)
start("pool", ["/usr/local/lib/fizzy/run-pool"], env=dict(PATH="/usr/sbin:/usr/bin:/sbin:/bin", **lab))
start("api", [sys.executable, os.path.join(here, "fzy_api_stub.py"), "4000"])
PY
sleep 3
if nginx -t 2>"$RUN/nginx-t.log"; then pgrep -x nginx >/dev/null && nginx -s reload || nginx; echo "nginx: ok"; else cat "$RUN/nginx-t.log"; exit 1; fi
echo "node, pool and API stand-in started; logs in $RUN"
