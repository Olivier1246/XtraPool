#!/bin/bash
# Lab stand-in for "systemctl restart miningcore" with the production file layout:
# Miningcore runs as user "miningcore", umask 0027, config read through /etc/miningcore/config.json.
# The program is the one the installation script builds (the pool's own copy of Miningcore).
MC=/opt/miningcore/Miningcore
if pgrep -f '/Miningcore -c' >/dev/null; then
  pkill -TERM -f '/Miningcore -c'
  for _ in $(seq 1 120); do pgrep -f '/Miningcore -c' >/dev/null || break; sleep 0.5; done
fi
# ConditionPathExists= of the fork unit: without a configuration, nothing is started.
[ -e /etc/miningcore/config.json ] || exit 0
TOKEN=$(cat /etc/miningcore/admin.token.lab)
cd /var/lib/miningcore
ulimit -n 65536 2>/dev/null || ulimit -n "$(ulimit -Hn)"   # LimitNOFILE of the fork unit (65536) when the host allows it
# Same environment as the fork's systemd unit gives (StateDirectory=, LogsDirectory=, User=).
( umask 0027; setsid nohup env -i PATH=/usr/bin:/bin HOME=/var/lib/miningcore \
    STATE_DIRECTORY=/var/lib/miningcore LOGS_DIRECTORY=/var/log/miningcore \
    DOTNET_CLI_TELEMETRY_OPTOUT=1 MININGCORE_ADMIN_API_TOKEN="$TOKEN" \
    setpriv --reuid miningcore --regid miningcore --init-groups \
    "$MC" -c /etc/miningcore/config.json \
    > /var/log/miningcore/console.out 2>&1 < /dev/null & ) > /dev/null 2>&1
exit 0
