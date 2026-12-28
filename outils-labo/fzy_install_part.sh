#!/usr/bin/env bash
# Lab only: plays, alone, the part of installation/install.sh that serves the pools running
# beside Miningcore (Lataris, FIZZY, Canary, Shear, Nostra): include line, nginx files, firewall rule,
# external.json; for Canary, Shear and Nostra also xtrapool-relay (built, installed, its settings written; not
# started where systemd is absent: canary_lab_up.sh relay starts it from those settings).
# The lines are taken from install.sh itself at each run, never copied here.
#
# Usage: fzy_install_part.sh [--fizzy-upstream IP:PORT] [--fizzy-port PORT] [--no-fizzy] [--no-lataris]
#                             [--fizzy-node-port PORT] [--no-fizzy-node]
#                             [--canary-upstream IP] [--canary-stats-port PORT]
#                             [--canary-max-per-address N] [--no-canary]
#                             [--shear-upstream IP] [--shear-stats-port PORT]
#                             [--shear-max-per-address N] [--no-shear]
#                             [--nostra-upstream IP] [--nostra-stats-port PORT]
#                             [--nostra-max-per-address N] [--no-nostra]
# xtrapool.conf must be in place (fzy_lab_up.sh writes it). nginx is reloaded at the end.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../installation" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
SITE=/etc/nginx/conf.d/xtrapool.conf
NO_LATARIS=0; LTR_MINER_READY=0; FIZZY_UPSTREAM=""; FIZZY_PORT=""; NO_FIZZY=0; FIZZY_NODE_PORT=""; NO_FIZZY_NODE=0
CANARY_UPSTREAM=""; CANARY_STATS_PORT=""; CANARY_MAX_PER_ADDRESS=""; NO_CANARY=0
SHEAR_UPSTREAM=""; SHEAR_STATS_PORT=""; SHEAR_MAX_PER_ADDRESS=""; NO_SHEAR=0
NOSTRA_UPSTREAM=""; NOSTRA_STATS_PORT=""; NOSTRA_MAX_PER_ADDRESS=""; NO_NOSTRA=0
# The name of the site, which install.sh has by then: Nostra's miner archive is written for it.
HOST=pool.lan
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
# The public API (xtrapool-api) is not part of this lab: its files are left out.
NO_PUBLIC_API=1
say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
while [ $# -gt 0 ]; do
    case "$1" in
        --fizzy-upstream) FIZZY_UPSTREAM="$2"; shift 2 ;;
        --fizzy-port)     FIZZY_PORT="$2"; shift 2 ;;
        --no-fizzy)       NO_FIZZY=1; shift ;;
        --fizzy-node-port) FIZZY_NODE_PORT="$2"; shift 2 ;;
        --no-fizzy-node)  NO_FIZZY_NODE=1; shift ;;
        --no-lataris)     NO_LATARIS=1; shift ;;
        --canary-upstream) CANARY_UPSTREAM="$2"; shift 2 ;;
        --canary-stats-port) CANARY_STATS_PORT="$2"; shift 2 ;;
        --canary-max-per-address) CANARY_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-canary)      NO_CANARY=1; shift ;;
        --shear-upstream) SHEAR_UPSTREAM="$2"; shift 2 ;;
        --shear-stats-port) SHEAR_STATS_PORT="$2"; shift 2 ;;
        --shear-max-per-address) SHEAR_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-shear)       NO_SHEAR=1; shift ;;
        --nostra-upstream) NOSTRA_UPSTREAM="$2"; shift 2 ;;
        --nostra-stats-port) NOSTRA_STATS_PORT="$2"; shift 2 ;;
        --nostra-max-per-address) NOSTRA_MAX_PER_ADDRESS="$2"; shift 2 ;;
        --no-nostra)      NO_NOSTRA=1; shift ;;
        *) die "option inconnue : $1" ;;
    esac
done
PART="$(mktemp /tmp/fzy-install-part.XXXXXX)"
# The headers file the relays include: install.sh writes it just before the part played here.
sed -n '/^PUBLIC_HEADERS=\/etc\/nginx\/xtrapool-public-headers\.inc$/,/^}$/p' "$HERE/install.sh" > "$PART"
grep -q '^write_public_headers() {$' "$PART" || die "write_public_headers not found in install.sh"
# shellcheck disable=SC1090
. "$PART"
write_public_headers || die "no add_header line in $SITE"
sed -n '/^# Pools that run beside Miningcore\. Lataris, served by its own program ltr-pool$/,/^rm -rf "\$EXT_PARTS"$/p' "$HERE/install.sh" > "$PART"
[ "$(head -c 1 "$PART")" = '#' ] && grep -q '^rm -rf "\$EXT_PARTS"$' "$PART" || die "part of install.sh not found"
# shellcheck disable=SC1090
. "$PART"
rm -f "$PART"
nginx -t 2>/tmp/xtrapool-nginx-test.log || { cat /tmp/xtrapool-nginx-test.log >&2; die "nginx refuse sa configuration"; }
if pgrep -x nginx >/dev/null; then nginx -s reload; else nginx; fi
info "nginx rechargé"
