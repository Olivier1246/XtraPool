#!/bin/bash
# Checks of the "--behind-proxy" layout on the lab: Caddy holds ports 80 and 443, nginx is
# behind it on a local port (install.sh --host NAME --behind-proxy PORT --admin-allow ALLOWED).
#
# Usage: behind_proxy_check.sh NAME PORT ALLOWED_ADDRESS REFUSED_ADDRESS [OTHER_SITE]
#   NAME             name of the pool in Caddy and in nginx (lab: xtrapool.test)
#   PORT             local port of nginx (lab: 8080)
#   ALLOWED_ADDRESS  client address given to --admin-allow (lab: 127.0.0.3)
#   REFUSED_ADDRESS  client address that is not allowed for /admin/ (lab: 127.0.0.2)
#   OTHER_SITE       name of another site served by the same Caddy, to see it still answers
#
# The client addresses are local ones (curl --interface): the lab has a single machine.
# Caddy is reached on 127.0.0.1:443 with its own lab certificate (curl -k), never through
# an outgoing proxy of the environment (--noproxy).
# What stands behind nginx may be the lab stand-ins (fake_miningcore.py, any server on
# 4100): only nginx and Caddy are checked here.
set -u
NAME="${1:?name}"; PORT="${2:?port}"; ALLOWED="${3:?allowed address}"; REFUSED="${4:?refused address}"; OTHER="${5:-}"
PASS=0; FAIL=0
ok()   { PASS=$((PASS+1)); printf 'ok    %s\n' "$1"; }
bad()  { FAIL=$((FAIL+1)); printf 'FAIL  %s  (%s)\n' "$1" "$2"; }
is()   { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "attendu $3, obtenu $2"; fi; }
via()  { local from="$1"; shift; curl -sk --noproxy '*' --max-time 10 --interface "$from" --resolve "$NAME:443:127.0.0.1" "$@"; }
code() { via "$@" -o /dev/null -w '%{http_code}'; }

# 1. Website, site.json and API through the front proxy
is "accueil du site par Caddy"            "$(code "$REFUSED" "https://$NAME/")" 200
is "site.json par Caddy"                  "$(code "$REFUSED" "https://$NAME/site.json")" 200
is "API publique par Caddy"               "$(code "$REFUSED" "https://$NAME/api/pools")" 200
is "API d'administration de Miningcore"   "$(code "$REFUSED" "https://$NAME/api/admin/stats")" 404
is "métriques de Miningcore"              "$(code "$REFUSED" "https://$NAME/metrics")" 404
is "écriture sur l'API (POST)"            "$(code "$REFUSED" -X POST "https://$NAME/api/pools/x/miners")" 403
HEAD="$(via "$REFUSED" -D - -o /dev/null "https://$NAME/")"
grep -qi '^strict-transport-security:' <<<"$HEAD" && ok "en-tête HSTS transmis" || bad "en-tête HSTS transmis" "absent"
grep -qi "^content-security-policy:.*script-src 'self'" <<<"$HEAD" && ok "politique de sécurité de contenu transmise" || bad "politique de sécurité de contenu" "absente"
ENC="$(via "$REFUSED" -H 'Accept-Encoding: gzip' -D - -o /dev/null "https://$NAME/app.js" | tr -d '\r' | awk -F': ' 'tolower($1)=="content-encoding"{print $2}')"
is "app.js compressé" "$ENC" gzip
# Caddy 2.11 adds a "Via" header to what it forwards (2.6 does not): nginx must still compress.
ENC="$(via "$REFUSED" -H 'Accept-Encoding: gzip' -H 'Via: 1.1 Caddy' -D - -o /dev/null "https://$NAME/app.js" | tr -d '\r' | awk -F': ' 'tolower($1)=="content-encoding"{print $2}')"
is "app.js compressé, demande portant un en-tête Via" "$ENC" gzip

# 2. Shared copy of the list of pools: the second request does not reach Miningcore
sleep 6
via "$REFUSED" -o /dev/null "https://$NAME/api/pools"; via "$ALLOWED" -o /dev/null "https://$NAME/api/pools?x=1"
LAST="$(grep '/api/pools' /var/log/nginx/xtrapool.access.log | tail -n 1)"
grep -q 'cache=HIT' <<<"$LAST" && ok "copie partagée de /api/pools (seconde demande servie par nginx)" || bad "copie partagée de /api/pools" "$LAST"

# 3. Administration: filtered on the address of the visitor, not on the address of Caddy
is "/admin/ depuis une adresse non autorisée"                  "$(code "$REFUSED" "https://$NAME/admin/")" 403
is "/admin/ depuis l'adresse autorisée"                        "$(code "$ALLOWED" "https://$NAME/admin/")" 200
is "/admin/ non autorisée, en-tête forgé (127.0.0.1)"          "$(code "$REFUSED" -H 'X-Forwarded-For: 127.0.0.1' "https://$NAME/admin/")" 403
is "/admin/ non autorisée, en-tête forgé (adresse autorisée)"  "$(code "$REFUSED" -H "X-Forwarded-For: $ALLOWED" "https://$NAME/admin/")" 403
is "/admin/ non autorisée, en-tête forgé (liste)"              "$(code "$REFUSED" -H "X-Forwarded-For: $ALLOWED, 127.0.0.1" "https://$NAME/admin/")" 403
is "/admin/ non autorisée, X-Real-IP forgé"                    "$(code "$REFUSED" -H 'X-Real-IP: 127.0.0.1' "https://$NAME/admin/")" 403
is "le site reste ouvert à l'adresse non autorisée"            "$(code "$REFUSED" "https://$NAME/")" 200
LOC="$(via "$ALLOWED" -D - -o /dev/null "https://$NAME/admin" | tr -d '\r' | awk -F': ' 'tolower($1)=="location"{print $2}')"
is "redirection de /admin sans nom ni port local" "$LOC" "/admin/"
LAST="$(grep '"GET /admin/ ' /var/log/nginx/xtrapool.access.log | tail -n 1 | awk '{print $1}')"
[ -n "$LAST" ] && [ "$LAST" != 127.0.0.1 ] && ok "journal nginx : adresse du visiteur ($LAST), pas celle de Caddy" || bad "journal nginx" "adresse de Caddy enregistrée"

# 4. Local port of nginx, reached directly on the machine
is "port local, sans en-tête : requête locale, /admin/ ouvert" "$(curl -s --noproxy '*' --max-time 10 -o /dev/null -w '%{http_code}' -H "Host: $NAME" "http://127.0.0.1:$PORT/admin/")" 200
EXT="$(ss -H -ltn "sport = :$PORT" | awk '{print $4}' | grep -v '^127\.0\.0\.1:' || true)"
[ -z "$EXT" ] && ok "port $PORT ouvert sur 127.0.0.1 seulement" || bad "port $PORT" "écoute aussi sur $EXT"

# 5. Per-address limit: one address is refused, another is served at the same moment
sleep 5
seq 1 200 | xargs -P 40 -I{} curl -sk --noproxy '*' --max-time 10 --interface "$REFUSED" --resolve "$NAME:443:127.0.0.1" -o /dev/null -w '%{http_code}\n' "https://$NAME/api/pools/p/blocks?n={}" > /tmp/behind-proxy-burst.txt &
BURST=$!
sleep 0.3
OTHER_CLIENT="$(code "$ALLOWED" "https://$NAME/api/pools/p/blocks?other=1")"
wait "$BURST"
SERVED="$(grep -c '^200$' /tmp/behind-proxy-burst.txt)"; LIMITED="$(grep -c '^429$' /tmp/behind-proxy-burst.txt)"
[ "$LIMITED" -gt 0 ] && [ "$SERVED" -gt 0 ] && ok "200 demandes d'une adresse : $SERVED servies, $LIMITED refusées (429)" || bad "limite par adresse" "$SERVED servies, $LIMITED refusées"
is "une autre adresse servie pendant ce temps" "$OTHER_CLIENT" 200

# 6. The front proxy keeps its ports and its other sites
is "port 80 : redirigé vers HTTPS par Caddy" "$(curl -s --noproxy '*' --max-time 10 -o /dev/null -w '%{http_code}' --resolve "$NAME:80:127.0.0.1" "http://$NAME/")" 308
for p in 80 443; do
    OWNER="$(ss -H -ltnp "sport = :$p" | grep -o '"[a-z]*"' | sort -u | tr -d '"\n')"
    is "port $p tenu par Caddy" "$OWNER" caddy
done
if [ -n "$OTHER" ]; then
    is "autre site de Caddy ($OTHER)" "$(curl -sk --noproxy '*' --max-time 10 -o /dev/null -w '%{http_code}' --resolve "$OTHER:443:127.0.0.1" "https://$OTHER/")" 200
fi

printf '\n%d réussis, %d en échec\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
