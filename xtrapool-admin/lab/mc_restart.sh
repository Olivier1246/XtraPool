#!/bin/bash
# Lab stand-in for "systemctl restart miningcore": stop Miningcore, start it detached.
cd "$(dirname "$0")/.."
if pgrep -f build4/Miningcore >/dev/null; then
  pkill -TERM -f build4/Miningcore
  for _ in $(seq 1 120); do pgrep -f build4/Miningcore >/dev/null || break; sleep 0.5; done
fi
( cd run && setsid nohup ./start.sh > mc.out 2>&1 < /dev/null & ) > /dev/null 2>&1
exit 0
