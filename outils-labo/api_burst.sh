#!/bin/bash
# api_burst.sh CLIENTS REQUESTS_PER_CLIENT PATH_PREFIX
# Each client uses its own loopback source address (127.0.1.N) and sends its requests
# all at once, each with a different query string so the nginx cache cannot answer.
# Prints the HTTP status counts and the peak number of PostgreSQL connections of Miningcore.
CLIENTS=$1; PER=$2; PREFIX=${3:-/api/pools}; B=https://127.0.0.1:8443
Q=/tmp/xp_sampler.sql
echo "select count(*) from pg_stat_activity where usename='miningcore' \\watch 0.05" > $Q; chmod 644 $Q
su postgres -c "psql -tA -f $Q" > /tmp/pgpeak.txt 2>/dev/null &
SAMPLER=$!
for c in $(seq 1 "$CLIENTS"); do
  for r in $(seq 1 "$PER"); do if [ -n "$SAME_URL" ]; then echo "127.0.1.$c $PREFIX"; else echo "127.0.1.$c $PREFIX?burst=$c-$r-$RANDOM"; fi; done
done | xargs -P $((CLIENTS * 4)) -n 2 sh -c 'curl -sk --noproxy "*" --interface "$0" -o /dev/null -w "%{http_code}\n" "https://127.0.0.1:8443$1"' | sort | uniq -c
sleep 0.5; pkill -f "$Q" 2>/dev/null
echo "pic de connexions PostgreSQL (miningcore): $(grep -E "^[0-9]+$" /tmp/pgpeak.txt | sort -n | tail -1)  (échantillons: $(grep -cE "^[0-9]+$" /tmp/pgpeak.txt))"
