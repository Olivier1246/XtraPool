#!/bin/bash
# Test bench for the "Difficultés" page of the administration, without node nor Miningcore:
# the real xtrapool-admin, the pools of a server where Bitcoin and Monero were added from
# the page with every difficulty at 1, and fake_miningcore.py in place of Miningcore.
# Usage: difficulty_bench.sh XTRAPOOL_ADMIN_BINARY COINS.json [DIRECTORY]
# Then: BENCH=DIRECTORY LAB_ADMIN_PASSWORD=... python3 ui_difficulty_check.py http://127.0.0.1:4100
# Password of the bench in LAB_ADMIN_PASSWORD. Ports used: 4000, 4100, 3333 to 3336.
set -eu
BIN=$(realpath "${1:?chemin du binaire xtrapool-admin}"); COINS=$(realpath "${2:?chemin du coins.json de Miningcore}")
B=${3:-/tmp/xp-bench}; D=$(cd "$(dirname "$0")" && pwd)
pkill -x xtrapool-admin 2>/dev/null || true; [ -f "$B/mc.pid" ] && kill "$(cat "$B/mc.pid")" 2>/dev/null || true
rm -rf "$B"; mkdir -p "$B/state" "$B/mc" "$B/public"
cat > "$B/restart.sh" <<EOS
#!/bin/bash
# Stand-in for "systemctl restart miningcore".
cd "$B"; [ -f mc.pid ] && kill "\$(cat mc.pid)" 2>/dev/null; sleep 0.3
date +%s.%N >> restarts.log
[ -f mc/config.json ] || exit 0
( setsid nohup python3 -I "$D/fake_miningcore.py" mc/config.json 4000 > mc.out 2>&1 < /dev/null & echo \$! > mc.pid ) > /dev/null 2>&1
exit 0
EOS
chmod +x "$B/restart.sh"
echo '{ "logging": {"level": "info"}, "pools": [] }' > "$B/base.json"
python3 -I - "$B/state/pools.json" <<'EOP'
import json, sys
def port(name, extra):
    vardiff = {"minDiff": 1.0, "maxDiff": None, "targetTime": 15, "retargetTime": 90, "variancePercent": 30}; vardiff.update(extra)
    return {"name": name, "listenAddress": "*", "difficulty": 1.0, "varDiff": vardiff}
def btc(id, number, scheme):
    p = {"id": id, "enabled": True, "coin": "bitcoin", "address": "bc1q8slyyanx8w6a2jtqltj7rnjanr533uxtxnf4t9", "rewardRecipients": [],
         "enableInternalStratum": True, "blockRefreshInterval": 1000, "jobRebroadcastTimeout": 10, "clientConnectionTimeout": 600,
         "banning": {"enabled": True, "checkThreshold": 50, "invalidPercent": 50, "time": 600},
         "ports": {str(number): port(id.upper(), {"maxDelta": None})},
         "daemons": [{"host": "192.0.2.10", "port": 8332, "user": "u", "password": "p"}],
         "paymentProcessing": {"enabled": True, "minimumPayment": 0.1, "payoutScheme": scheme},
         "addressType": "BechSegwit", "bechPrefix": "bc"}
    if scheme == "PPLNS": p["paymentProcessing"]["payoutSchemeConfig"] = {"factor": 2.0}
    else: p["soloCoinbasePayout"] = False
    return p
def xmr(id, number, scheme):
    p = {"id": id, "enabled": True, "coin": "monero", "randomXRealm": "xmr",
         "address": "4AdUndXHHZ6cfufTMvppY6JwXNouMBzSkbLYfpAV5Usx3skxNgYeYTRj5UzqtReoS44qo9mtmXCqY45DJ852K5Jv2684Rge",
         "rewardRecipients": [], "enableInternalStratum": True, "blockRefreshInterval": 500, "jobRebroadcastTimeout": 0,
         "clientConnectionTimeout": 600, "vardiffIdleSweepInterval": 30,
         "banning": {"enabled": True, "time": 600, "invalidPercent": 50, "checkThreshold": 50},
         "ports": {str(number): port(id.upper(), {})},
         "daemons": [{"host": "192.0.2.11", "port": 18081}, {"host": "192.0.2.11", "port": 18082, "category": "wallet"}],
         "paymentProcessing": {"enabled": True, "minimumPayment": 0.1, "minimumPaymentToPaymentId": 0.1, "payoutScheme": scheme}}
    if scheme == "PPLNS": p["paymentProcessing"]["payoutSchemeConfig"] = {"factor": 2.0}
    return p
json.dump({"labels": {"bitcoin": "Bitcoin", "monero": "Monero"},
           "pools": [btc("btc-solo", 3334, "SOLO"), btc("btc-pplns", 3333, "PPLNS"), xmr("xmr-solo", 3336, "SOLO"), xmr("xmr-pplns", 3335, "PPLNS")]},
          open(sys.argv[1], "w"), indent=2)
EOP
HASH=$(printf '%s\n' "${LAB_ADMIN_PASSWORD:?définir LAB_ADMIN_PASSWORD (mot de passe du banc)}" | "$BIN" hash-password)
cat > "$B/admin.json" <<EOS
{ "listen": "127.0.0.1:4100", "password_hash": "$HASH", "cookie_secure": false,
  "miningcore_base_config": "$B/base.json", "miningcore_config": "$B/mc/config.json",
  "restart_command": ["$B/restart.sh"], "miningcore_api": "http://127.0.0.1:4000", "health_timeout_secs": 6,
  "state_file": "$B/state/state.json", "site_file": "$B/public/site.json",
  "default_pool_name": "XtraPool", "coins_file": "$COINS" }
EOS
( cd "$B" && setsid nohup "$BIN" serve "$B/admin.json" > admin.log 2>&1 < /dev/null & )
sleep 1; cat "$B/admin.log"
