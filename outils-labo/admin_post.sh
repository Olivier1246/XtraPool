#!/bin/bash
# Posts a form of the lab administration. Arguments: PATH field=value ...
# Needs a session (cookie jar /tmp/jar). Prints the HTTP status, where it redirects, and the page as text.
C=/home/claude/pool/tools/lab_curl.sh; A=${ADMIN_URL:-https://pool.lan/admin}; P=$1; shift
CS=$($C -b /tmp/jar "$A/" | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//')
ARGS=(--data-urlencode "csrf=${CSRF_OVERRIDE:-$CS}"); for kv in "$@"; do ARGS+=(--data-urlencode "$kv"); done
$C -b /tmp/jar -o /tmp/post.html -w 'HTTP %{http_code} en %{time_total}s %{redirect_url}\n' --max-time 400 "${ARGS[@]}" "$A$P"
python3 /home/claude/pool/tools/html_text.py /tmp/post.html | cut -c1-${TEXT_MAX:-500}
