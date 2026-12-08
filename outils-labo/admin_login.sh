#!/bin/bash
# Log in to the lab administration; cookie jar in /tmp/jar.
# The lab password is read from LAB_ADMIN_PASSWORD. ADMIN_URL defaults to the site set up
# by install.sh on the lab (name pool.lan, reached through lab_curl.sh).
D=$(dirname "$0"); C=$D/lab_curl.sh; A=${ADMIN_URL:-https://pool.lan/admin}; rm -f /tmp/jar
CS=$($C -c /tmp/jar "$A/login" | grep -o 'name="csrf" value="[0-9a-f]*"' | sed 's/.*value="//; s/"//')
$C -b /tmp/jar -c /tmp/jar -o /dev/null -w 'login %{http_code}\n' --data-urlencode "csrf=$CS" \
   --data-urlencode "password=${LAB_ADMIN_PASSWORD:?définir LAB_ADMIN_PASSWORD (mot de passe administrateur du laboratoire)}" "$A/login"
