#!/bin/bash
# Posts the "remove a coin" form of the lab administration. Argument: coin identifier.
D=$(dirname "$0"); C=$D/lab_curl.sh; A=${ADMIN_URL:-https://pool.lan/admin}
CS=$($C -b /tmp/jar "$A/coins/remove" | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//')
$C -b /tmp/jar -o /tmp/remove.html -w 'HTTP %{http_code} en %{time_total}s\n' --max-time 400 \
   --data-urlencode "csrf=$CS" --data-urlencode "coin=$1" ${2:+--data-urlencode "confirm=on"} "$A/coins/remove"
python3 -I "$D/html_text.py" /tmp/remove.html | cut -c1-700
