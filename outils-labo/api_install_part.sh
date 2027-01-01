#!/usr/bin/env bash
# Lab only: plays, alone, the parts of installation/install.sh that set up the public API:
# the headers file of the read-only routes, the pools beside Miningcore (their relays now
# include that file), then the service xtrapool-api, its relay and the two lines added to a
# configuration written before this version. The lines are taken from install.sh itself at
# each run, never copied here.
#
# Usage: api_install_part.sh [--no-public-api] [--no-lataris] [--fizzy-upstream IP:PORT] [--no-fizzy]
#                             [--canary-upstream IP] [--no-canary]
#                             [--shear-upstream IP] [--no-shear]
#                             [--nostra-upstream IP] [--no-nostra]
#                             [--covenant-upstream IP] [--no-covenant]
#                             [--imoney-upstream IP] [--no-imoney]
# xtrapool.conf must be in place. Without systemd, as on the lab, the service is started
# here once its settings are written; nginx is reloaded at the end.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../installation" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
SITE=/etc/nginx/conf.d/xtrapool.conf
NO_LATARIS=0; LTR_MINER_READY=0; FIZZY_UPSTREAM=""; FIZZY_PORT=""; NO_FIZZY=0; NO_PUBLIC_API=0
FIZZY_NODE_PORT=""; NO_FIZZY_NODE=0
CANARY_UPSTREAM=""; CANARY_STATS_PORT=""; CANARY_MAX_PER_ADDRESS=""; NO_CANARY=0
SHEAR_UPSTREAM=""; SHEAR_STATS_PORT=""; SHEAR_MAX_PER_ADDRESS=""; NO_SHEAR=0
NOSTRA_UPSTREAM=""; NOSTRA_STATS_PORT=""; NOSTRA_MAX_PER_ADDRESS=""; NO_NOSTRA=0
COVENANT_UPSTREAM=""; COVENANT_STATS_PORT=""; COVENANT_MAX_PER_ADDRESS=""; NO_COVENANT=0
IMONEY_UPSTREAM=""; IMONEY_STATS_PORT=""; IMONEY_MAX_PER_ADDRESS=""; NO_IMONEY=0
# The name of the site, which install.sh has by then: Nostra's miner archive is written for it.
HOST=pool.lan
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
export PATH="/opt/rust/cargo/bin:/opt/rust/bin:$PATH"
say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
while [ $# -gt 0 ]; do
    case "$1" in
        --no-public-api)  NO_PUBLIC_API=1; shift ;;
        --no-lataris)     NO_LATARIS=1; shift ;;
        --fizzy-upstream) FIZZY_UPSTREAM="$2"; shift 2 ;;
        --no-fizzy)       NO_FIZZY=1; shift ;;
        --canary-upstream) CANARY_UPSTREAM="$2"; shift 2 ;;
        --no-canary)      NO_CANARY=1; shift ;;
        --shear-upstream) SHEAR_UPSTREAM="$2"; shift 2 ;;
        --shear-stats-port) SHEAR_STATS_PORT="$2"; shift 2 ;;
        --shear-max-per-address) SHEAR_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-shear)       NO_SHEAR=1; shift ;;
        --nostra-upstream) NOSTRA_UPSTREAM="$2"; shift 2 ;;
        --nostra-stats-port) NOSTRA_STATS_PORT="$2"; shift 2 ;;
        --nostra-max-per-address) NOSTRA_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-nostra)      NO_NOSTRA=1; shift ;;
        --covenant-upstream) COVENANT_UPSTREAM="$2"; shift 2 ;;
        --covenant-stats-port) COVENANT_STATS_PORT="$2"; shift 2 ;;
        --covenant-max-per-address) COVENANT_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-covenant)    NO_COVENANT=1; shift ;;
        --imoney-upstream) IMONEY_UPSTREAM="$2"; shift 2 ;;
        --imoney-stats-port) IMONEY_STATS_PORT="$2"; shift 2 ;;
        --imoney-max-per-address) IMONEY_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-imoney)      NO_IMONEY=1; shift ;;
        *) die "option inconnue : $1" ;;
    esac
done
PART="$(mktemp /tmp/api-install-part.XXXXXX)"
take() {   # $1, $2: first and last line of a part of install.sh, as regular expressions
    sed -n "/$1/,/$2/p" "$HERE/install.sh" > "$PART"
    [ -s "$PART" ] && tail -n 1 "$PART" | grep -q "$2" || die "part of install.sh not found: $1"
    # shellcheck disable=SC1090
    . "$PART"
}
take '^# The headers of the read-only routes: those the "server" block' '^}$'
write_public_headers || die "no add_header line in $SITE"
take '^# Pools that run beside Miningcore\. Lataris, served by its own program ltr-pool$' '^rm -rf "\$EXT_PARTS"$'
# The service cannot be started by systemd here: its program is started below, and the part
# that follows waits for it only once its settings exist.
if [ "$HAVE_SYSTEMD" -eq 0 ]; then
    pkill -x xtrapool-api 2>/dev/null || true
    ( while [ ! -s /etc/xtrapool/api.json ] || [ ! -x /usr/local/bin/xtrapool-api ]; do sleep 0.2; done
      sleep 0.3
      nohup /usr/local/bin/xtrapool-api serve /etc/xtrapool/api.json >> /tmp/xtrapool-api.lab.log 2>&1 < /dev/null & ) &
    STARTER=$!
fi
take '^say "API publique (xtrapool-api)"$' '^# Never reload a configuration nginx refuses'
[ "$HAVE_SYSTEMD" -eq 1 ] || kill "$STARTER" 2>/dev/null || true
rm -f "$PART"
nginx -t 2>/tmp/xtrapool-nginx-test.log || { cat /tmp/xtrapool-nginx-test.log >&2; die "nginx refuse sa configuration"; }
if pgrep -x nginx >/dev/null; then nginx -s reload; else nginx; fi
info "nginx rechargé"
