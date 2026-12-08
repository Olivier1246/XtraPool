#!/bin/bash
# Drive the admin page like a browser would: admin_apply.sh "POOL NAME" coin [coin...]
# Uses the cookie jar /tmp/jar (log in first). Prints the preview, then the outcome.
A=${ADMIN_URL:-http://127.0.0.1:4100/admin}
NAME=$1; shift
CSRF=$(curl -sk -b /tmp/jar $A/ | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//')
ARGS=(--data-urlencode "csrf=$CSRF" --data-urlencode "pool_name=$NAME")
for c in "$@"; do ARGS+=(--data-urlencode "coin_$c=on"); done
echo "PREVIEW [$(curl -sk -b /tmp/jar -o /tmp/preview.html -w '%{http_code}' "${ARGS[@]}" $A/preview)]:"
python3 -I "$(dirname "$0")/html_text.py" /tmp/preview.html
if grep -q 'action="/admin/apply"' /tmp/preview.html; then
  echo "APPLY [$(curl -sk -b /tmp/jar -o /tmp/apply.html -w '%{http_code}' --max-time 200 "${ARGS[@]}" $A/apply)]:"
  python3 -I "$(dirname "$0")/html_text.py" /tmp/apply.html
fi
