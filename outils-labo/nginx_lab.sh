#!/bin/bash
# Install the nginx template on the lab: other ports, self-signed certificate, no IPv6
# (the sandbox has none). Everything else is the template, unchanged.
sed -e 's#listen 80;#listen 8080;#' -e 's#listen 443 ssl;#listen 8443 ssl;#' -e '/listen \[::\]/d' \
    -e 's#/etc/letsencrypt/live/pool.example.org/fullchain.pem#/etc/nginx/lab-tls/cert.pem#' \
    -e 's#/etc/letsencrypt/live/pool.example.org/privkey.pem#/etc/nginx/lab-tls/key.pem#' \
    /home/claude/install/nginx/xtrapool.conf > /etc/nginx/conf.d/xtrapool.conf
if nginx -t 2>/tmp/nginx-t.log; then pgrep -x nginx >/dev/null && nginx -s reload || nginx; echo "nginx: ok"; else cat /tmp/nginx-t.log; exit 1; fi
