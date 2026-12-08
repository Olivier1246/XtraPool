#!/bin/bash
# Apply a coin-state file to the lab: regenerate the Miningcore configuration,
# restart Miningcore, wait until it answers, and report how long mining was down.
# Usage: lab_apply.sh COIN_STATE_JSON
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
STATE=$1

python3 -I tools/make_config.py addrs.all.env "$STATE" run/config.json

T0=$(date +%s.%N)
if pgrep -f build4/Miningcore >/dev/null; then
  pkill -TERM -f build4/Miningcore
  for _ in $(seq 1 120); do pgrep -f build4/Miningcore >/dev/null || break; sleep 0.5; done
fi
T1=$(date +%s.%N)
( cd run && setsid nohup ./start.sh > mc.out 2>&1 < /dev/null & ) > /dev/null 2>&1
for _ in $(seq 1 120); do
  if grep -a -q -E 'Stratum ports .* online|startup failed|Application is shutting down|Cluster cannot start' run/mc.out 2>/dev/null; then break; fi
  # A configuration with no Stratum pool never prints "Stratum ports": fall back to the API.
  if curl -s -o /dev/null --max-time 1 http://127.0.0.1:4000/api/pools && \
     ! grep -q '"enableInternalStratum": true' run/config.json; then break; fi
  sleep 0.5
done
sleep 2
T2=$(date +%s.%N)
printf 'stop %.1fs, start %.1fs, total %.1fs\n' "$(echo "$T1-$T0" | bc)" "$(echo "$T2-$T1" | bc)" "$(echo "$T2-$T0" | bc)"
echo "api pools: $(curl -s --max-time 5 http://127.0.0.1:4000/api/pools | jq -c '[.pools[].id]')"
echo "stratum ports open: $(python3 -I -c "
import socket
o=[]
for p in (3032,3042,3052,3062,3072,3082):
    s=socket.socket(); s.settimeout(1)
    try:
        s.connect(('127.0.0.1',p)); o.append(str(p))
    except OSError:
        pass
    finally:
        s.close()
print(' '.join(o) or 'none')")"
grep -a -E 'startup failed|Cluster cannot start|requires|\[E\]' run/mc.out | cut -c1-240 | head -5 || true
