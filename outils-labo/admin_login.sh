#!/bin/bash
# Log in to the lab administration; cookie jar in /tmp/jar. Prints the CSRF token.
# The lab password is read from LAB_ADMIN_PASSWORD.
A=${ADMIN_URL:-https://127.0.0.1:8443/admin}; rm -f /tmp/jar
CS=$(curl -sk -c /tmp/jar "$A/login" | grep -o 'name="csrf" value="[0-9a-f]*"' | sed 's/.*value="//; s/"//')
curl -sk -b /tmp/jar -c /tmp/jar -o /dev/null --data-urlencode "csrf=$CS" --data-urlencode "password=${LAB_ADMIN_PASSWORD:?définir LAB_ADMIN_PASSWORD (mot de passe administrateur du laboratoire)}" "$A/login"
curl -sk -b /tmp/jar "$A/" | grep -o 'name="csrf" value="[0-9a-f]*"' | head -1 | sed 's/.*value="//; s/"//'
