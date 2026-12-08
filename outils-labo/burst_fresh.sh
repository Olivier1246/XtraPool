#!/bin/bash
# burst_fresh.sh CLIENTS PER PATH : restart Miningcore (empty connection pool), then api_burst.sh.
D=$(dirname "$0")
bash "$D/mc_restart_prodlike.sh"
for _ in $(seq 1 40); do curl -s -o /dev/null http://127.0.0.1:4000/api/pools && break; sleep 1; done; sleep 8
N(){ su postgres -c "psql -tA -c \"select count(*) from pg_stat_activity where usename='miningcore'\""; }
echo "au repos: $(N)"
L0=$(grep -c 'ConnectionLimit' /var/log/miningcore/miningcore.log)
bash "$D/api_burst.sh" "$@"
echo "erreurs ConnectionLimit: $(( $(grep -c 'ConnectionLimit' /var/log/miningcore/miningcore.log) - L0 ))"
