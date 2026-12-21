#!/usr/bin/env bash
# Lab only: plays, alone, the part of installation/install.sh that serves the pools running
# beside Miningcore (Lataris, FIZZY): include line, nginx files, firewall rule, external.json.
# The lines are taken from install.sh itself at each run, never copied here.
#
# Usage: fzy_install_part.sh [--fizzy-upstream IP:PORT] [--fizzy-port PORT] [--no-fizzy] [--no-lataris]
# xtrapool.conf must be in place (fzy_lab_up.sh writes it). nginx is reloaded at the end.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../installation" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
SITE=/etc/nginx/conf.d/xtrapool.conf
NO_LATARIS=0; LTR_MINER_READY=0; FIZZY_UPSTREAM=""; FIZZY_PORT=""; NO_FIZZY=0
say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
while [ $# -gt 0 ]; do
    case "$1" in
        --fizzy-upstream) FIZZY_UPSTREAM="$2"; shift 2 ;;
        --fizzy-port)     FIZZY_PORT="$2"; shift 2 ;;
        --no-fizzy)       NO_FIZZY=1; shift ;;
        --no-lataris)     NO_LATARIS=1; shift ;;
        *) die "option inconnue : $1" ;;
    esac
done
PART="$(mktemp /tmp/fzy-install-part.XXXXXX)"
sed -n '/^# Pools that run beside Miningcore\. Lataris, served by its own program ltr-pool$/,/^rm -rf "\$EXT_PARTS"$/p' "$HERE/install.sh" > "$PART"
[ "$(head -c 1 "$PART")" = '#' ] && grep -q '^rm -rf "\$EXT_PARTS"$' "$PART" || die "part of install.sh not found"
# shellcheck disable=SC1090
. "$PART"
rm -f "$PART"
nginx -t 2>/tmp/xtrapool-nginx-test.log || { cat /tmp/xtrapool-nginx-test.log >&2; die "nginx refuse sa configuration"; }
if pgrep -x nginx >/dev/null; then nginx -s reload; else nginx; fi
info "nginx rechargé"
