#!/bin/bash
# Posts the node-access form of the lab administration. Arguments: field=value ...
D=$(dirname "$0"); C=$D/lab_curl.sh; A=${ADMIN_URL:-https://pool.lan/admin}
CS=$($C -b /tmp/jar "$A/nodes" | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//')
ARGS=(--data-urlencode "csrf=$CS"); for kv in "$@"; do ARGS+=(--data-urlencode "$kv"); done
$C -b /tmp/jar -o /tmp/node.html -w 'HTTP %{http_code} en %{time_total}s\n' --max-time 400 "${ARGS[@]}" "$A/nodes"
python3 -I "$D/html_text.py" /tmp/node.html | cut -c1-600
