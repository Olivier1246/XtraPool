#!/bin/bash
# Posts the "add a coin" form of the lab administration. Arguments: field=value ...
# Needs a session (cookie jar /tmp/jar). Prints the HTTP status and the page as text.
C=/home/claude/pool/tools/lab_curl.sh; A=${ADMIN_URL:-https://pool.lan/admin}
CS=$($C -b /tmp/jar "$A/" | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//')
ARGS=(--data-urlencode "csrf=$CS"); for kv in "$@"; do ARGS+=(--data-urlencode "$kv"); done
$C -b /tmp/jar -o /tmp/add.html -w 'HTTP %{http_code} en %{time_total}s\n' --max-time 400 "${ARGS[@]}" "$A/coins/new"
python3 /home/claude/pool/tools/html_text.py /tmp/add.html | sed 's/ | fieldset.*//' | cut -c1-900
