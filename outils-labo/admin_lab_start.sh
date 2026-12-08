#!/bin/bash
# Lab stand-in for "systemctl restart xtrapool-admin": installs the freshly built binary
# and runs it as the service account with the unit's umask and a clean environment.
BIN=${1:?chemin du binaire xtrapool-admin}
pkill -x xtrapool-admin 2>/dev/null; sleep 0.5
install -m 0755 -o root -g root "$BIN" /usr/local/bin/xtrapool-admin
cd /var/lib/xtrapool-admin
( umask 0027; setsid nohup env -i PATH=/usr/bin:/bin setpriv --reuid xtrapool-admin --regid xtrapool-admin --init-groups \
    /usr/local/bin/xtrapool-admin serve /etc/xtrapool-admin/admin.json >> /tmp/xp-admin.log 2>&1 < /dev/null & )
sleep 1; tail -1 /tmp/xp-admin.log
