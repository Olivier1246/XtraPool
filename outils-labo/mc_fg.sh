#!/bin/bash
# Run Miningcore in the foreground as the "miningcore" account, same environment as the
# fork's systemd unit. Extra arguments are passed to Miningcore.
TOKEN=$(cat /etc/miningcore/admin.token.lab)
cd /var/lib/miningcore
ulimit -n 65536 2>/dev/null || ulimit -n "$(ulimit -Hn)"   # LimitNOFILE of the fork unit (65536) when the host allows it
umask 0027
exec env -i PATH=/usr/bin:/bin HOME=/var/lib/miningcore TERM=${TERM:-xterm} \
    STATE_DIRECTORY=/var/lib/miningcore LOGS_DIRECTORY=/var/log/miningcore \
    DOTNET_CLI_TELEMETRY_OPTOUT=1 MININGCORE_ADMIN_API_TOKEN="$TOKEN" \
    setpriv --reuid miningcore --regid miningcore --init-groups \
    /home/claude/pool/build4/Miningcore -c /etc/miningcore/config.json "$@"
