#!/usr/bin/env bash
# XtraPool installer: administration service, public website, nginx site, systemd unit,
# polkit rule and read-only PostgreSQL account.
#
# It also installs what they need: system packages (nginx, PostgreSQL, .NET, build tools),
# the Rust toolchain (rustup), the Miningcore database and Miningcore itself, built from
# the NINJAK1DD fork. It writes a starting reference configuration for Miningcore with no
# coin in it. It does NOT install the coin nodes: they may run on another machine, and the
# coins are added afterwards in the administration page ("Ajouter une monnaie").
# It can be run again: what is already there is kept, settings files are never overwritten.
#
# Pools that run beside Miningcore are relayed and listed on the website by this script too:
# Lataris where its pool program runs on this machine, FIZZY where --fizzy-upstream was given
# (its pool runs on a machine of the local network: installation/fizzy/), Canary where
# --canary-upstream was given (likewise: installation/canary/), Shear where --shear-upstream
# was given (likewise: installation/shear/), Nostra where --nostra-upstream was given
# (likewise: installation/nostra/), Covenant Standard where --covenant-upstream was given
# (likewise: installation/covenant/), Internet Money where --imoney-upstream was given
# (likewise: installation/imoney/).
#
# Usage (as root, from a copy of the repository):
#   sudo installation/install.sh --host pool.lan --self-signed --admin-allow 192.168.1.0/24
#
# On a machine where another web server already holds ports 80 and 443 (Caddy, for instance),
# nginx is put behind it, on a local port, and that server keeps HTTPS and the certificate:
#   sudo installation/install.sh --host pool.example.org --behind-proxy 8080 --admin-allow 203.0.113.7
#
# Update of an installed pool, after "git pull" in the copy of the repository:
#   sudo installation/install.sh
# Without --host on a machine that is already installed, the name and the database are read
# from the files in place; the administration service is rebuilt and restarted.
#
# Tested on Ubuntu 24.04. Starting the services through systemd could not be tested in the lab.

set -euo pipefail

HOST=""
SELF_SIGNED=0
BEHIND_PROXY=""
ADOPT_CONFIG=0
BINARY=""
ADMIN_ALLOW=()
DB_NAME="miningcore"
DB_GIVEN=0
SKIP_PACKAGES=0
SKIP_MININGCORE=0
UPGRADE_MININGCORE=0
NO_LATARIS=0
NO_PUBLIC_API=0
FIZZY_UPSTREAM=""
FIZZY_PORT=""
NO_FIZZY=0
FIZZY_NODE_PORT=""
NO_FIZZY_NODE=0
CANARY_UPSTREAM=""
CANARY_STATS_PORT=""
CANARY_MAX_PER_ADDRESS=""
NO_CANARY=0
SHEAR_UPSTREAM=""
SHEAR_STATS_PORT=""
SHEAR_MAX_PER_ADDRESS=""
NO_SHEAR=0
NOSTRA_UPSTREAM=""
NOSTRA_STATS_PORT=""
NOSTRA_MAX_PER_ADDRESS=""
NO_NOSTRA=0
COVENANT_UPSTREAM=""
COVENANT_STATS_PORT=""
COVENANT_MAX_PER_ADDRESS=""
NO_COVENANT=0
IMONEY_UPSTREAM=""
IMONEY_STATS_PORT=""
IMONEY_MAX_PER_ADDRESS=""
NO_IMONEY=0
# XtraPool's own copy of the NINJAK1DD fork: its "xtrapool" branch starts from the fork's
# v0.4.0-rc.3 and carries the pool's additions (hash algorithms). Each version is a branch
# named xtrapool-N that is never moved once published.
MININGCORE_TAG="xtrapool-6"
MININGCORE_REPO="https://github.com/Olivier1246/miningcore"
# Rust installed by a previous run of this script lives in /opt/rust.
use_own_rust() { export RUSTUP_HOME=/opt/rust/rustup CARGO_HOME=/opt/rust/cargo PATH="/opt/rust/cargo/bin:$PATH"; }
if [ -x /opt/rust/cargo/bin/cargo ]; then use_own_rust; fi

usage() {
    cat <<'EOF'
Usage: install.sh --host NAME [options]     first installation
       install.sh                           update of an installed pool (after "git pull")

  --host NAME          Name or IP address users and miners will type (required for a
                       first installation; read from the nginx file in place otherwise)
  --self-signed        Create a private certificate for NAME (local network)
                       Without it, the Let's Encrypt files for NAME must already exist
  --behind-proxy PORT  For a machine where another web server (the "front proxy": Caddy,
                       for instance) already holds ports 80 and 443. nginx then listens
                       on 127.0.0.1:PORT only, without HTTPS and without certificate: the
                       front proxy keeps both and forwards NAME to that port. The address
                       of each visitor is read from the X-Forwarded-For header the front
                       proxy sets. The lines to add to a Caddyfile are printed at the end
  --admin-allow CIDR   Address or range allowed to open /admin/ (can be repeated)
                       Without it, /admin/ answers only on the server itself
  --binary PATH        xtrapool-admin binary to install (default: built with cargo
                       from this copy of the repository, at every run)
  --adopt-config       If /etc/miningcore/config.json is a regular file, keep its content
                       as the reference configuration and hand the file over to the
                       administration service
  --db NAME            Miningcore database name (default: miningcore)
  --skip-packages      Do not install system packages (they must already be there)
  --skip-miningcore    Do not install the Miningcore database nor Miningcore
  --miningcore-tag TAG Version of XtraPool's copy of Miningcore to build (default: xtrapool-6)
  --upgrade-miningcore Replace an installed Miningcore by that version. It is built first,
                       then Miningcore is stopped, replaced and started again: mining is
                       interrupted during that restart only. The previous version is kept
                       and put back if the new one does not answer
  --no-lataris         Do not list Lataris on the website, even where its pool program
                       (service "lataris-pool") runs on this machine. Without this option
                       the coin is listed wherever that service is found, and nowhere else
  --no-public-api      Do not serve the public API (/api/v1/, service "xtrapool-api") and do
                       not let pages of other sites read the read-only routes. Without
                       this option both are set up at every run
  --fizzy-upstream IP:PORT
                       Open the FIZZY miners' port on this machine and list FIZZY on the
                       website. IP:PORT is the relay of the machine that runs the FIZZY
                       node, wallet and pool (installation/fizzy/install-pool.sh prints it),
                       reached through the tunnel. Kept in /etc/xtrapool/fizzy.env: later
                       runs need no option
  --fizzy-port PORT    Port the FIZZY miners connect to on this machine (default 3343)
  --no-fizzy           Close the FIZZY miners' port, remove its relays and forget
                       --fizzy-upstream. The firewall rule is left to remove by hand
  --fizzy-node-port PORT
                       Offer the pool's FIZZY node to the other FIZZY nodes on this port
                       (8645 is FIZZY's own), relayed to the machine of --fizzy-upstream,
                       and announce it to the network every minute. Without it, blocks
                       the pool finds while the project's seed node is out of reach never
                       get to the network. Needs installation/fizzy/install-pool.sh of
                       23/12/2026 or later on that machine. Kept in /etc/xtrapool/fizzy.env
  --no-fizzy-node      Close that port and stop the announcement. The firewall rule is
                       left to remove by hand
  --canary-upstream IP Open the Canary miners' ports on this machine (PPLNS and solo: the
                       pool's own port numbers, 3344 and 3345 unless changed there) and
                       list Canary on the website. IP is the machine that runs the Canary
                       node, wallet and pool (installation/canary/install-pool.sh), reached
                       through the tunnel. The miners' ports are served by xtrapool-relay,
                       not by nginx. Kept in /etc/xtrapool/canary.env: later runs need no
                       option
  --canary-stats-port PORT
                       Port of the pool's read-only figures on that machine (default 8657)
  --canary-max-per-address N
                       Connections one miner address may hold open at the same time
                       (default 64: one per mining computer)
  --no-canary          Close the Canary miners' ports, remove the relays and forget
                       --canary-upstream. The firewall rules are left to remove by hand
  --shear-upstream IP  Open the Shear miners' port on this machine (the pool's own port
                       number, 3346 unless changed there) and list Shear on the website.
                       IP is the machine that runs the Shear node and pool
                       (installation/shear/install-pool.sh), reached through the tunnel.
                       The miners' port is served by xtrapool-relay, not by nginx. Kept in
                       /etc/xtrapool/shear.env: later runs need no option
  --shear-stats-port PORT
                       Port of the pool's read-only figures on that machine (default 8658)
  --shear-max-per-address N
                       Connections one miner address may hold open at the same time
                       (default 64: one per mining computer, two for a moment at each new job)
  --no-shear           Close the Shear miners' port, remove the relays and forget
                       --shear-upstream. The firewall rule is left to remove by hand
  --nostra-upstream IP Open the Nostra miners' ports on this machine (PPLNS and solo: the
                       pool's own port numbers, 3349 and 3350 unless changed there), list
                       Nostra on the website and offer XtraPool's miner for it as a
                       download. IP is the machine that runs the Nostra node, wallet and
                       pool (installation/nostra/linux/install-pool.sh), reached through
                       the tunnel. The miners' ports are served by xtrapool-relay, not by
                       nginx. Kept in /etc/xtrapool/nostra.env: later runs need no option
  --nostra-stats-port PORT
                       Port of the pool's read-only figures on that machine (default 8660)
  --nostra-max-per-address N
                       Connections one miner address may hold open at the same time
                       (default 192: a mining computer holds three, so 64 computers
                       behind one address)
  --no-nostra          Close the Nostra miners' ports, remove the relays and the download,
                       and forget --nostra-upstream. The firewall rules are left to remove
                       by hand
  --covenant-upstream IP
                       Open the Covenant Standard (CVN) miners' ports on this machine (PPLNS
                       and solo: the pool's own port numbers, 3347 and 3348 unless changed
                       there) and list the coin on the website. IP is the machine that runs
                       the CVN node and the pool xtrapool-covenant
                       (installation/covenant/linux/install-pool.sh), reached through the
                       tunnel. The miners' ports are served by xtrapool-relay, not by nginx.
                       Kept in /etc/xtrapool/covenant.env: later runs need no option
  --covenant-stats-port PORT
                       Port of the pool's read-only figures on that machine (default 8661)
  --covenant-max-per-address N
                       Connections one miner address may hold open at the same time
                       (default 64: one per mining computer)
  --no-covenant        Close the CVN miners' ports, remove the relays and forget
                       --covenant-upstream. The firewall rule is left to remove by hand
  --imoney-upstream IP
                       Open the Internet Money (IMN) miners' ports on this machine (PPLNS
                       and solo: the pool's own port numbers, 3351 and 3352 unless changed
                       there) and list the coin on the website. IP is the machine that runs
                       the IMN node, the project's pool (imoney-stratum) and the figures
                       for the site, xtrapool-imoney-front
                       (installation/imoney/install-pool.sh), reached through the tunnel.
                       The miners' ports are served by xtrapool-relay, not by nginx.
                       Kept in /etc/xtrapool/imoney.env: later runs need no option
  --imoney-stats-port PORT
                       Port of the read-only figures on that machine (default 8662)
  --imoney-max-per-address N
                       Connections one miner address may hold open at the same time
                       (default 64: one per graphics card, the project's miner drives one
                       card per process)
  --no-imoney          Close the IMN miners' ports, remove the relays and forget
                       --imoney-upstream. The firewall rule is left to remove by hand
  -h, --help           This help

The administrator password is asked on the terminal (12 characters minimum), or read
from the XTRAPOOL_ADMIN_PASSWORD environment variable.
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --host)         HOST="${2:-}"; shift 2 ;;
        --self-signed)  SELF_SIGNED=1; shift ;;
        --behind-proxy) BEHIND_PROXY="${2:-}"; shift 2 ;;
        --admin-allow)  ADMIN_ALLOW+=("${2:-}"); shift 2 ;;
        --binary)       BINARY="${2:-}"; shift 2 ;;
        --adopt-config) ADOPT_CONFIG=1; shift ;;
        --db)           DB_NAME="${2:-}"; DB_GIVEN=1; shift 2 ;;
        --skip-packages)   SKIP_PACKAGES=1; shift ;;
        --skip-miningcore) SKIP_MININGCORE=1; shift ;;
        --miningcore-tag)  MININGCORE_TAG="${2:-}"; shift 2 ;;
        --upgrade-miningcore) UPGRADE_MININGCORE=1; shift ;;
        --no-lataris)   NO_LATARIS=1; shift ;;
        --no-public-api) NO_PUBLIC_API=1; shift ;;
        --fizzy-upstream) FIZZY_UPSTREAM="${2:-}"; shift 2 ;;
        --fizzy-port)   FIZZY_PORT="${2:-}"; shift 2 ;;
        --no-fizzy)     NO_FIZZY=1; shift ;;
        --fizzy-node-port) FIZZY_NODE_PORT="${2:-}"; shift 2 ;;
        --no-fizzy-node) NO_FIZZY_NODE=1; shift ;;
        --canary-upstream) CANARY_UPSTREAM="${2:-}"; shift 2 ;;
        --canary-stats-port) CANARY_STATS_PORT="${2:-}"; shift 2 ;;
        --canary-max-per-address) CANARY_MAX_PER_ADDRESS="${2:-}"; shift 2 ;;
        --no-canary)    NO_CANARY=1; shift ;;
        --shear-upstream) SHEAR_UPSTREAM="${2:-}"; shift 2 ;;
        --shear-stats-port) SHEAR_STATS_PORT="${2:-}"; shift 2 ;;
        --shear-max-per-address) SHEAR_MAX_PER_ADDRESS="${2:-}"; shift 2 ;;
        --no-shear)     NO_SHEAR=1; shift ;;
        --nostra-upstream) NOSTRA_UPSTREAM="${2:-}"; shift 2 ;;
        --nostra-stats-port) NOSTRA_STATS_PORT="${2:-}"; shift 2 ;;
        --nostra-max-per-address) NOSTRA_MAX_PER_ADDRESS="${2:-}"; shift 2 ;;
        --no-nostra)    NO_NOSTRA=1; shift ;;
        --covenant-upstream) COVENANT_UPSTREAM="${2:-}"; shift 2 ;;
        --covenant-stats-port) COVENANT_STATS_PORT="${2:-}"; shift 2 ;;
        --covenant-max-per-address) COVENANT_MAX_PER_ADDRESS="${2:-}"; shift 2 ;;
        --no-covenant)  NO_COVENANT=1; shift ;;
        --imoney-upstream) IMONEY_UPSTREAM="${2:-}"; shift 2 ;;
        --imoney-stats-port) IMONEY_STATS_PORT="${2:-}"; shift 2 ;;
        --imoney-max-per-address) IMONEY_MAX_PER_ADDRESS="${2:-}"; shift 2 ;;
        --no-imoney)    NO_IMONEY=1; shift ;;
        -h|--help)      usage; exit 0 ;;
        *)              usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root (sudo)."

# Already installed and no --host given: this run is an update. The name and the database
# are those of the installation in place, never defaults.
SITE=/etc/nginx/conf.d/xtrapool.conf
SETTINGS=/etc/xtrapool-admin/admin.json
UPDATE=0
if [ -z "$HOST" ] && [ -e "$SITE" ] && [ -e "$SETTINGS" ]; then
    UPDATE=1
    HOST="$(sed -n 's/^[[:space:]]*server_name[[:space:]]\{1,\}\([^;[:space:]]*\);.*/\1/p' "$SITE" | head -n 1)"
    [ -n "$HOST" ] || die "nom du site introuvable dans $SITE : relancer avec --host."
fi
if [ "$DB_GIVEN" -eq 0 ] && [ -e "$SETTINGS" ] && command -v python3 >/dev/null; then
    KNOWN_DB="$(python3 -c 'import json,sys; print((json.load(open(sys.argv[1])).get("database") or {}).get("database") or "")' "$SETTINGS" 2>/dev/null || true)"
    [ -z "$KNOWN_DB" ] || DB_NAME="$KNOWN_DB"
fi
[ -n "$HOST" ] || { usage >&2; die "--host est obligatoire pour une première installation."; }
[[ "$HOST" =~ ^[A-Za-z0-9.-]+$ ]] || die "--host : un nom ou une adresse IPv4, sans espace ni « : »."
[[ "$DB_NAME" =~ ^[A-Za-z0-9_]+$ ]] || die "--db : nom de base invalide."
[[ "$MININGCORE_TAG" =~ ^[A-Za-z0-9._-]+$ ]] || die "--miningcore-tag : version invalide."
for range in "${ADMIN_ALLOW[@]}"; do
    [[ "$range" =~ ^[0-9A-Fa-f:.]+(/[0-9]{1,3})?$ ]] || die "--admin-allow : adresse ou plage invalide : $range"
done
if [ -n "$FIZZY_UPSTREAM" ]; then
    [ "$NO_FIZZY" -eq 0 ] || die "--fizzy-upstream et --no-fizzy ne vont pas ensemble."
    [[ "$FIZZY_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}:[0-9]{2,5}$ ]] || die "--fizzy-upstream : une adresse IPv4 et un port, par exemple 192.168.0.45:8656."
    case "$FIZZY_UPSTREAM" in 127.*) die "--fizzy-upstream : l'adresse du relais sur le réseau local, pas 127.0.0.1." ;; esac
fi
if [ -n "$CANARY_UPSTREAM" ]; then
    [ "$NO_CANARY" -eq 0 ] || die "--canary-upstream et --no-canary ne vont pas ensemble."
    [[ "$CANARY_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--canary-upstream : une adresse IPv4, sans port, par exemple 192.168.0.46."
    case "$CANARY_UPSTREAM" in 127.*|0.*) die "--canary-upstream : l'adresse de la machine de la pool sur le réseau local, pas $CANARY_UPSTREAM." ;; esac
fi
if [ -n "$CANARY_STATS_PORT" ]; then
    [[ "$CANARY_STATS_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$CANARY_STATS_PORT" -ge 1024 ] && [ "$CANARY_STATS_PORT" -le 65535 ] \
        || die "--canary-stats-port : un numéro de port entre 1024 et 65535."
fi
if [ -n "$CANARY_MAX_PER_ADDRESS" ]; then
    [[ "$CANARY_MAX_PER_ADDRESS" =~ ^[0-9]{1,4}$ ]] && [ "$CANARY_MAX_PER_ADDRESS" -ge 1 ] || die "--canary-max-per-address : un nombre de 1 à 9999."
fi
if [ -n "$SHEAR_UPSTREAM" ]; then
    [ "$NO_SHEAR" -eq 0 ] || die "--shear-upstream et --no-shear ne vont pas ensemble."
    [[ "$SHEAR_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--shear-upstream : une adresse IPv4, sans port, par exemple 192.168.0.47."
    case "$SHEAR_UPSTREAM" in 127.*|0.*) die "--shear-upstream : l'adresse de la machine de la pool sur le réseau local, pas $SHEAR_UPSTREAM." ;; esac
fi
if [ -n "$SHEAR_STATS_PORT" ]; then
    [[ "$SHEAR_STATS_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$SHEAR_STATS_PORT" -ge 1024 ] && [ "$SHEAR_STATS_PORT" -le 65535 ] \
        || die "--shear-stats-port : un numéro de port entre 1024 et 65535."
fi
if [ -n "$SHEAR_MAX_PER_ADDRESS" ]; then
    [[ "$SHEAR_MAX_PER_ADDRESS" =~ ^[0-9]{1,4}$ ]] && [ "$SHEAR_MAX_PER_ADDRESS" -ge 1 ] || die "--shear-max-per-address : un nombre de 1 à 9999."
fi
if [ -n "$NOSTRA_UPSTREAM" ]; then
    [ "$NO_NOSTRA" -eq 0 ] || die "--nostra-upstream et --no-nostra ne vont pas ensemble."
    [[ "$NOSTRA_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--nostra-upstream : une adresse IPv4, sans port, par exemple 192.168.0.48."
    case "$NOSTRA_UPSTREAM" in 127.*|0.*) die "--nostra-upstream : l'adresse de la machine de la pool sur le réseau local, pas $NOSTRA_UPSTREAM." ;; esac
fi
if [ -n "$NOSTRA_STATS_PORT" ]; then
    [[ "$NOSTRA_STATS_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$NOSTRA_STATS_PORT" -ge 1024 ] && [ "$NOSTRA_STATS_PORT" -le 65535 ] \
        || die "--nostra-stats-port : un numéro de port entre 1024 et 65535."
fi
if [ -n "$NOSTRA_MAX_PER_ADDRESS" ]; then
    [[ "$NOSTRA_MAX_PER_ADDRESS" =~ ^[0-9]{1,4}$ ]] && [ "$NOSTRA_MAX_PER_ADDRESS" -ge 1 ] || die "--nostra-max-per-address : un nombre de 1 à 9999."
fi
if [ -n "$COVENANT_UPSTREAM" ]; then
    [ "$NO_COVENANT" -eq 0 ] || die "--covenant-upstream et --no-covenant ne vont pas ensemble."
    [[ "$COVENANT_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--covenant-upstream : une adresse IPv4, sans port, par exemple 192.168.0.51."
    case "$COVENANT_UPSTREAM" in 127.*|0.*) die "--covenant-upstream : l'adresse de la machine de la pool sur le réseau local, pas $COVENANT_UPSTREAM." ;; esac
fi
if [ -n "$COVENANT_STATS_PORT" ]; then
    [[ "$COVENANT_STATS_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$COVENANT_STATS_PORT" -ge 1024 ] && [ "$COVENANT_STATS_PORT" -le 65535 ] \
        || die "--covenant-stats-port : un numéro de port entre 1024 et 65535."
fi
if [ -n "$COVENANT_MAX_PER_ADDRESS" ]; then
    [[ "$COVENANT_MAX_PER_ADDRESS" =~ ^[0-9]{1,4}$ ]] && [ "$COVENANT_MAX_PER_ADDRESS" -ge 1 ] || die "--covenant-max-per-address : un nombre de 1 à 9999."
fi
if [ -n "$IMONEY_UPSTREAM" ]; then
    [ "$NO_IMONEY" -eq 0 ] || die "--imoney-upstream et --no-imoney ne vont pas ensemble."
    [[ "$IMONEY_UPSTREAM" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--imoney-upstream : une adresse IPv4, sans port, par exemple 192.168.0.52."
    case "$IMONEY_UPSTREAM" in 127.*|0.*) die "--imoney-upstream : l'adresse de la machine de la pool sur le réseau local, pas $IMONEY_UPSTREAM." ;; esac
fi
if [ -n "$IMONEY_STATS_PORT" ]; then
    [[ "$IMONEY_STATS_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$IMONEY_STATS_PORT" -ge 1024 ] && [ "$IMONEY_STATS_PORT" -le 65535 ] \
        || die "--imoney-stats-port : un numéro de port entre 1024 et 65535."
fi
if [ -n "$IMONEY_MAX_PER_ADDRESS" ]; then
    [[ "$IMONEY_MAX_PER_ADDRESS" =~ ^[0-9]{1,4}$ ]] && [ "$IMONEY_MAX_PER_ADDRESS" -ge 1 ] || die "--imoney-max-per-address : un nombre de 1 à 9999."
fi
if [ -n "$FIZZY_PORT" ]; then
    [[ "$FIZZY_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$FIZZY_PORT" -ge 1024 ] && [ "$FIZZY_PORT" -le 65535 ] \
        || die "--fizzy-port : un numéro de port entre 1024 et 65535."
    case "$FIZZY_PORT" in
        4000|4001|4002|4100|4102) die "--fizzy-port : le port $FIZZY_PORT est celui d'un service de la pool." ;;
    esac
fi
if [ -n "$FIZZY_NODE_PORT" ]; then
    [ "$NO_FIZZY_NODE" -eq 0 ] && [ "$NO_FIZZY" -eq 0 ] || die "--fizzy-node-port ne va ni avec --no-fizzy-node ni avec --no-fizzy."
    [[ "$FIZZY_NODE_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$FIZZY_NODE_PORT" -ge 1024 ] && [ "$FIZZY_NODE_PORT" -le 65535 ] \
        || die "--fizzy-node-port : un numéro de port entre 1024 et 65535."
    case "$FIZZY_NODE_PORT" in
        4000|4001|4002|4100|4102) die "--fizzy-node-port : le port $FIZZY_NODE_PORT est celui d'un service de la pool." ;;
    esac
    [ "$FIZZY_NODE_PORT" != "$FIZZY_PORT" ] || die "--fizzy-node-port et --fizzy-port doivent différer."
fi
if [ -n "$BEHIND_PROXY" ]; then
    [[ "$BEHIND_PROXY" =~ ^[0-9]{4,5}$ ]] && [ "$BEHIND_PROXY" -ge 1024 ] && [ "$BEHIND_PROXY" -le 65535 ] \
        || die "--behind-proxy : un numéro de port entre 1024 et 65535."
    case "$BEHIND_PROXY" in
        4000|4001|4002|4100) die "--behind-proxy : le port $BEHIND_PROXY est celui d'un service de la pool (4000, 4001, 4002 : Miningcore ; 4100 : administration)." ;;
    esac
    [ "$SELF_SIGNED" -eq 0 ] || die "--behind-proxy et --self-signed ne vont pas ensemble : derrière un proxy frontal, nginx n'a pas de certificat."
    if [ ! -e "$SITE" ]; then
        # Refused before anything is changed, unless nginx itself holds the port (its
        # configuration was put aside to be written again). Without "ss" the check is
        # left to nginx.
        if command -v ss >/dev/null && [ -n "$(ss -H -ltnp "sport = :$BEHIND_PROXY" 2>/dev/null | grep -v '"nginx"')" ]; then
            die "--behind-proxy : le port $BEHIND_PROXY est déjà utilisé sur cette machine (ss -ltnp)."
        fi
    fi
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
for needed in "$HERE/nginx/xtrapool.conf" "$HERE/systemd/xtrapool-admin.service" \
              "$HERE/polkit/50-xtrapool-admin.rules" "$HERE/postgres/admin_readonly_role.sql" \
              "$HERE/postgres/admin_payout_role.sql" \
              "$REPO/site-public/index.html" "$REPO/site-public/external.json" "$REPO/site-public/masthead.svg" \
              "$HERE/nginx/locations/lataris.conf" "$HERE/systemd/xtrapool-ltr.service" \
              "$HERE/nginx/locations/fizzy.conf" "$HERE/nginx/fizzy-miners.conf" \
              "$HERE/nginx/fizzy-node.conf" "$HERE/fizzy/xtrapool-fizzy-hello" \
              "$HERE/nginx/locations/api-v1.conf" "$HERE/systemd/xtrapool-api.service" \
              "$HERE/lataris/xtrapool-ltr-gate" "$REPO/xtrapool-ltr/Cargo.toml" \
              "$REPO/xtrapool-admin/admin.example.json"; do
    [ -f "$needed" ] || die "fichier manquant : $needed (lancer le script depuis une copie complète du dépôt)."
done

# The site Ubuntu's nginx package enables listens on port 80.
disable_default_site() {
    local default_site=/etc/nginx/sites-enabled/default
    if [ -L "$default_site" ] && [ "$(readlink -f "$default_site")" = /etc/nginx/sites-available/default ]; then
        rm "$default_site"
        info "site par défaut d'Ubuntu désactivé (son fichier reste dans /etc/nginx/sites-available)"
    fi
}

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : ce script installe les paquets sur Ubuntu ou Debian seulement (sinon --skip-packages)."
    # polkitd: without it the administration service is refused when it restarts Miningcore
    # (Ubuntu Server does not always install it).
    # acl: lets the administration service read Miningcore's log file, and nothing else of it.
    PACKAGES=(nginx openssl python3 curl ca-certificates git build-essential pkg-config polkitd acl)
    if [ "$SKIP_MININGCORE" -eq 0 ]; then
        # List used for the lab build of the fork (test-regtest/Procedure_test_regtest.md).
        PACKAGES+=(dotnet-sdk-10.0 cmake ninja-build libssl-dev libboost-all-dev libsodium-dev
                   libzmq5 libzmq3-dev libgmp-dev file postgresql postgresql-contrib jq)
    fi
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    if [ -n "$BEHIND_PROXY" ] && ! command -v nginx >/dev/null; then
        # The nginx package starts nginx with a default site that listens on port 80: the
        # port of the front proxy. It normally fails (port taken) and the package goes on,
        # but if the front proxy happened to be stopped at that moment nginx would take its
        # port. So nginx is installed alone, with the start of services forbidden for that
        # one command (the Debian policy-rc.d mechanism); it is started further down, once
        # its default site is disabled and it listens on the local port only.
        POLICY=/usr/sbin/policy-rc.d
        if [ -e "$POLICY" ]; then
            apt-get install -y -qq nginx >/dev/null
        else
            printf '#!/bin/sh\nexit 101\n' > "$POLICY"; chmod 0755 "$POLICY"
            trap 'rm -f /usr/sbin/policy-rc.d' EXIT
            apt-get install -y -qq nginx >/dev/null
            rm -f "$POLICY"; trap - EXIT
        fi
        info "nginx installé sans être démarré (les ports 80 et 443 restent au proxy frontal)"
    fi
    # Behind a front proxy the default site must not outlive this step: if a later step
    # fails, a reboot would let nginx compete with the front proxy for port 80.
    [ -z "$BEHIND_PROXY" ] || disable_default_site
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi

say "Vérifications"
missing=()
for tool in nginx openssl python3; do command -v "$tool" >/dev/null || missing+=("$tool"); done
[ ${#missing[@]} -eq 0 ] || die "programmes absents : ${missing[*]}. Sur Ubuntu : apt install ${missing[*]}"
id www-data >/dev/null 2>&1 || die "compte www-data absent (nginx est-il installé par le paquet Ubuntu ?)."
[ -d /etc/nginx/conf.d ] || die "/etc/nginx/conf.d absent."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
info "nginx, openssl, python3 : présents"
[ "$HAVE_SYSTEMD" -eq 1 ] && info "systemd : actif" || info "systemd : inactif sur cette machine (le service ne sera pas démarré)"

# Asked before anything is changed, so that a refused password leaves the machine untouched.
PASSWORD=""
if [ ! -e "$SETTINGS" ]; then
    PASSWORD="${XTRAPOOL_ADMIN_PASSWORD:-}"
    if [ -z "$PASSWORD" ]; then
        [ -t 0 ] || die "mot de passe administrateur : terminal absent, définir XTRAPOOL_ADMIN_PASSWORD."
        read -r -s -p "   Mot de passe administrateur (12 caractères minimum) : " PASSWORD; echo
        read -r -s -p "   Encore une fois : " PASSWORD2; echo
        [ "$PASSWORD" = "$PASSWORD2" ] || die "les deux saisies diffèrent."
    fi
    [ ${#PASSWORD} -ge 12 ] || die "mot de passe trop court (12 caractères minimum)."
fi

say "Comptes et dossiers"
id miningcore >/dev/null 2>&1 || { useradd --system --home-dir /var/lib/miningcore --shell /usr/sbin/nologin miningcore; info "compte miningcore créé"; }
id xtrapool-admin >/dev/null 2>&1 || { useradd --system --home-dir /var/lib/xtrapool-admin --shell /usr/sbin/nologin xtrapool-admin; info "compte xtrapool-admin créé"; }
install -d -m 0750 -o root -g miningcore /etc/miningcore
install -d -m 0750 -o miningcore -g miningcore /var/lib/miningcore /var/log/miningcore
install -d -m 0750 -o root -g xtrapool-admin /etc/xtrapool-admin
install -d -m 0755 -o root -g root /var/lib/xtrapool-admin
install -d -m 0750 -o xtrapool-admin -g xtrapool-admin /var/lib/xtrapool-admin/state
install -d -m 2750 -o xtrapool-admin -g miningcore /var/lib/xtrapool-admin/miningcore
install -d -m 2750 -o xtrapool-admin -g www-data /var/lib/xtrapool-admin/public
info "dossiers en place"

say "Configuration de Miningcore"
LIVE=/etc/miningcore/config.json
GENERATED=/var/lib/xtrapool-admin/miningcore/config.json
REFERENCE=/etc/xtrapool-admin/config.base.json
if [ -L "$LIVE" ]; then
    [ "$(readlink "$LIVE")" = "$GENERATED" ] || die "$LIVE est un lien vers $(readlink "$LIVE") : à corriger à la main."
    info "$LIVE pointe déjà vers le fichier de l'administration"
elif [ -e "$LIVE" ]; then
    [ "$ADOPT_CONFIG" -eq 1 ] || die "$LIVE existe déjà. Relancer avec --adopt-config pour en faire la configuration de référence et confier ce fichier à l'administration (une copie de l'original est gardée)."
    if [ ! -e "$REFERENCE" ]; then
        install -m 0640 -o root -g xtrapool-admin "$LIVE" "$REFERENCE"
        info "configuration actuelle copiée comme référence : $REFERENCE"
    fi
    [ -e "$GENERATED" ] || install -m 0640 -o xtrapool-admin -g miningcore "$LIVE" "$GENERATED"
    mv "$LIVE" "$LIVE.before-xtrapool"
    ln -s "$GENERATED" "$LIVE"
    info "original gardé : $LIVE.before-xtrapool ; $LIVE est maintenant un lien"
else
    ln -s "$GENERATED" "$LIVE"
    info "lien créé : $LIVE -> $GENERATED"
fi

if [ "$SKIP_MININGCORE" -eq 1 ]; then
    say "Miningcore"
    info "étape sautée (--skip-miningcore)"
else
    SRC=/opt/miningcore-src
    # What an installed Miningcore was built from: written next to it by this script.
    WANTED="$MININGCORE_REPO $MININGCORE_TAG"
    INSTALLED=""
    [ -f /opt/miningcore/.xtrapool-source ] && INSTALLED="$(cat /opt/miningcore/.xtrapool-source)"
    fetch_miningcore() { # destination
        # Full history and a named branch: the fork's version tool needs both.
        git -c advice.detachedHead=false clone --quiet --branch "$MININGCORE_TAG" "$MININGCORE_REPO" "$1"
        git -C "$1" switch --quiet -c xtrapool-build
    }
    build_miningcore() { # sources, destination
        local build
        . /etc/os-release
        build="$1/build-${ID}-${VERSION_ID}.sh"
        [ -f "$build" ] || die "Miningcore n'a pas de script de compilation pour ${ID} ${VERSION_ID} (voir $1/build-*.sh)."
        if ! (cd "$1" && bash "$build" "$2") > /var/log/xtrapool-miningcore-build.log 2>&1; then
            # Each version of Miningcore is built for one servicing level of .NET. When
            # Ubuntu publishes a newer one, an older version of Miningcore asks NuGet for
            # build files of its own level, which do not exist there.
            if grep -q "NU1101.*Microsoft.NETCore.App.Host" /var/log/xtrapool-miningcore-build.log; then
                info "Le .NET installé par Ubuntu ($(dotnet --version 2>/dev/null || echo inconnu)) est plus récent que celui pour lequel"
                info "$MININGCORE_TAG a été préparé. Mettre à jour la copie du dépôt (git pull) : une"
                info "version plus récente de Miningcore y est proposée. Puis relancer ce script."
            fi
            die "compilation de Miningcore en échec : voir /var/log/xtrapool-miningcore-build.log"
        fi
        [ -f "$2/Miningcore.dll" ] || die "compilation terminée sans $2/Miningcore.dll : voir /var/log/xtrapool-miningcore-build.log"
        chown -R root:root "$2"
        printf '%s\n' "$WANTED" > "$2/.xtrapool-source"
    }
    miningcore_answers() { # waits until Miningcore's public API answers, 150 s at most
        local api
        api="$(python3 -c 'import json; print(json.load(open("/etc/xtrapool-admin/admin.json")).get("miningcore_api", ""))' 2>/dev/null || true)"
        [ -n "$api" ] || api="http://127.0.0.1:4000"
        for _ in $(seq 1 75); do
            curl -s -o /dev/null --max-time 2 "$api/api/pools" && return 0
            sleep 2
        done
        return 1
    }

    say "Sources de Miningcore ($MININGCORE_TAG)"
    if [ -d "$SRC/.git" ] && [ ! -f /opt/miningcore/Miningcore.dll ]; then
        # No program installed: these sources were left by a build that failed. They are
        # kept only if they are those of the wanted version (asked to the repository;
        # without an answer they are kept).
        HAVE_COMMIT="$(git -C "$SRC" rev-parse HEAD 2>/dev/null || true)"
        WANTED_COMMIT="$(git ls-remote "$MININGCORE_REPO" "refs/heads/$MININGCORE_TAG" "refs/tags/$MININGCORE_TAG^{}" "refs/tags/$MININGCORE_TAG" 2>/dev/null | head -n 1 | cut -f 1)"
        if [ -n "$WANTED_COMMIT" ] && [ "$HAVE_COMMIT" != "$WANTED_COMMIT" ]; then
            rm -rf "$SRC"
            fetch_miningcore "$SRC"
            info "sources d'une autre version, laissées par une compilation en échec : remplacées par $MININGCORE_TAG"
        else
            info "déjà présentes : $SRC"
        fi
    elif [ -d "$SRC/.git" ]; then
        info "déjà présentes : $SRC"
    else
        fetch_miningcore "$SRC"
        info "récupérées dans $SRC"
    fi

    say "Base de données Miningcore"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then systemctl start postgresql; fi
    PSQL=(runuser -u postgres -- psql -X -v ON_ERROR_STOP=1)
    "${PSQL[@]}" -tAc "select 1" >/dev/null 2>&1 || die "PostgreSQL ne répond pas."
    if "${PSQL[@]}" -tAc "select 1 from pg_roles where rolname='miningcore'" | grep -q 1; then
        info "compte PostgreSQL miningcore déjà présent : mot de passe inchangé"
    else
        MC_DB_PASSWORD="$(openssl rand -hex 24)"
        "${PSQL[@]}" -q -c "CREATE ROLE miningcore WITH LOGIN ENCRYPTED PASSWORD '$MC_DB_PASSWORD'"
        install -m 0600 -o root -g root /dev/null /etc/miningcore/postgres-password
        printf '%s\n' "$MC_DB_PASSWORD" > /etc/miningcore/postgres-password
        info "compte PostgreSQL miningcore créé ; son mot de passe est dans /etc/miningcore/postgres-password"
    fi
    if "${PSQL[@]}" -tAc "select 1 from pg_database where datname='$DB_NAME'" | grep -q 1; then
        info "base « $DB_NAME » déjà présente : non modifiée"
    else
        SQL="$SRC/src/Miningcore/Persistence/Postgres/Scripts"
        "${PSQL[@]}" -q -c "CREATE DATABASE $DB_NAME OWNER miningcore"
        DB_LOG=/var/log/xtrapool-install-db.log
        "${PSQL[@]}" -q -d "$DB_NAME" --single-transaction -f - < "$SQL/createdb.sql" >"$DB_LOG" 2>&1 \
            || die "création du schéma en échec : voir $DB_LOG"
        # Payout control, applied by the database administrator for the application role.
        "${PSQL[@]}" -q -d "$DB_NAME" \
            -c "SELECT set_config('miningcore.wallet_control_app_role','miningcore',false)" \
            -f - < "$SQL/add_wallet_payout_control.sql" >>"$DB_LOG" 2>&1 \
            || die "installation du contrôle des paiements en échec : voir $DB_LOG"
        info "base « $DB_NAME » créée, schéma et contrôle des paiements appliqués"
        info "les paiements sont suspendus au départ : c'est le réglage d'origine du fork"
    fi

    say "Programme Miningcore"
    if [ ! -f /opt/miningcore/Miningcore.dll ]; then
        info "compilation (plusieurs minutes)…"
        build_miningcore "$SRC" /opt/miningcore
        info "installé : /opt/miningcore ($MININGCORE_TAG)"
    elif [ "$INSTALLED" = "$WANTED" ]; then
        info "déjà installé : /opt/miningcore ($MININGCORE_TAG)"
    elif [ "$UPGRADE_MININGCORE" -eq 0 ]; then
        [ -n "$INSTALLED" ] || INSTALLED="version d'origine du fork NINJAK1DD"
        info "déjà installé : /opt/miningcore ($INSTALLED) ; non modifié"
        info "version proposée par ce script : $MININGCORE_TAG de $MININGCORE_REPO"
        info "pour y passer : relancer avec --upgrade-miningcore (le minage est coupé le temps du redémarrage de Miningcore)"
    else
        # Built aside first, so that Miningcore keeps running during the long part.
        rm -rf /opt/miningcore.new /opt/miningcore-src.new /opt/miningcore.failed /opt/miningcore-src.failed
        info "récupération de $MININGCORE_TAG…"
        fetch_miningcore /opt/miningcore-src.new
        info "compilation (plusieurs minutes) ; le Miningcore en place continue de tourner…"
        build_miningcore /opt/miningcore-src.new /opt/miningcore.new
        WAS_ACTIVE=0
        if [ "$HAVE_SYSTEMD" -eq 1 ] && systemctl is-active --quiet miningcore; then
            WAS_ACTIVE=1
            info "arrêt de Miningcore : les mineurs sont déconnectés jusqu'à son redémarrage"
            systemctl stop miningcore
        fi
        rm -rf /opt/miningcore.previous /opt/miningcore-src.previous
        mv /opt/miningcore /opt/miningcore.previous
        mv /opt/miningcore.new /opt/miningcore
        mv "$SRC" /opt/miningcore-src.previous
        mv /opt/miningcore-src.new "$SRC"
        info "remplacé par $MININGCORE_TAG ; version précédente gardée dans /opt/miningcore.previous"
        if [ "$WAS_ACTIVE" -eq 1 ]; then
            systemctl start miningcore
            if miningcore_answers; then
                info "Miningcore redémarré : il répond"
            else
                systemctl stop miningcore || true
                mv /opt/miningcore /opt/miningcore.failed
                mv /opt/miningcore.previous /opt/miningcore
                mv "$SRC" /opt/miningcore-src.failed
                mv /opt/miningcore-src.previous "$SRC"
                systemctl start miningcore
                journalctl -u miningcore -n 20 --no-pager >&2 || true
                die "la nouvelle version de Miningcore ne répond pas : la précédente a été remise en place et relancée. La nouvelle est gardée dans /opt/miningcore.failed."
            fi
        else
            info "Miningcore n'était pas en marche : il n'a pas été démarré"
        fi
    fi
    install -m 0644 -o root -g root "$SRC/packaging/systemd/miningcore.service" /etc/systemd/system/miningcore.service
    if [ ! -e /etc/miningcore/miningcore.env ]; then
        install -m 0600 -o root -g root /dev/null /etc/miningcore/miningcore.env
        printf 'MININGCORE_ADMIN_API_TOKEN=%s\n' "$(openssl rand -hex 32)" > /etc/miningcore/miningcore.env
        info "jeton d'administration de Miningcore créé : /etc/miningcore/miningcore.env"
    fi
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet miningcore
        info "unité miningcore.service installée et activée ; Miningcore démarrera à la première application depuis l'administration"
    else
        info "unité miningcore.service installée (systemd inactif sur cette machine)"
    fi

    # PostgreSQL must stop after Miningcore. Otherwise Miningcore cannot clear its payout
    # ownership marker when both are stopped together (a reboot, or the automatic restarts
    # that follow a system update), and it then refuses to start until an operator runs
    # its recovery assistant: seen on the server on 22/12/2026. The fork ships the tool
    # that orders the two units; it writes one drop-in, reloads systemd and restarts nothing.
    ORDERING="$SRC/packaging/systemd/configure-postgresql-ordering.sh"
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -f "$ORDERING" ]; then
        if ORDERED="$(bash "$ORDERING" 2>&1)"; then
            info "$(printf '%s\n' "$ORDERED" | head -n 1)"
        else
            printf '%s\n' "$ORDERED" | sed 's/^/      /' >&2
            info "ATTENTION : l'ordre d'arrêt entre Miningcore et PostgreSQL n'a pas pu être réglé (voir ci-dessus)."
            info "            Sans lui, un redémarrage de la machine peut laisser Miningcore à l'arrêt : installation/README.md, « Miningcore refuse de démarrer »."
        fi
    fi

    # Ubuntu restarts by itself the services that use a library it has just updated
    # (needrestart, after the unattended upgrades). A PostgreSQL restarted under a running
    # Miningcore leaves the same marker, so both are taken out of those automatic restarts:
    # the updates are still installed, and the two services take them at their next restart,
    # which the operator chooses. Nothing else of needrestart is changed.
    if [ -d /etc/needrestart/conf.d ]; then
        cat > /etc/needrestart/conf.d/xtrapool.conf <<'NEEDRESTART'
# Written by XtraPool's installation/install.sh; rewritten at each run.
# Miningcore and its database are never restarted by needrestart: restarting PostgreSQL
# under a running Miningcore stops the pool until an operator recovers it by hand
# (installation/README.md, "Miningcore refuse de démarrer").
$nrconf{override_rc}{qr(^miningcore\.service$)} = 0;
$nrconf{override_rc}{qr(^postgresql(@.+)?\.service$)} = 0;
NEEDRESTART
        chmod 0644 /etc/needrestart/conf.d/xtrapool.conf
        info "needrestart : Miningcore et PostgreSQL ne sont plus redémarrés automatiquement après une mise à jour du système (/etc/needrestart/conf.d/xtrapool.conf)"
    fi
fi

say "Configuration de référence de Miningcore"
# The starting point of a new installation: Miningcore's general settings and no pool.
# Coins are then added from the administration page, which never rewrites this file.
if [ -e "$REFERENCE" ]; then
    info "déjà présente : $REFERENCE (non modifiée)"
elif [ ! -r /etc/miningcore/postgres-password ]; then
    info "À FAIRE : le mot de passe PostgreSQL de Miningcore n'a pas été créé par ce script ;"
    info "          écrire $REFERENCE à la main (root:xtrapool-admin, 0640)"
else
    install -m 0640 -o root -g xtrapool-admin /dev/null "$REFERENCE"
    XP_DB_NAME="$DB_NAME" python3 - "$REFERENCE" <<'PY'
import json, os, sys

# Values of the fork's config.example.json, except where a comment says otherwise.
config = {
    "clusterName": "xtrapool",
    "logging": {
        "level": "info",
        "enableConsoleLog": True,
        "enableConsoleColors": False,                 # read through the systemd journal
        "logFile": "miningcore.log",
        "logBaseDirectory": "/var/log/miningcore",    # LogsDirectory of the unit
        "perPoolLogFile": False,
    },
    "api": {
        "enabled": True,
        "listenAddress": "127.0.0.1",
        "port": 4000,
        "adminPort": 4001,
        "metricsPort": 4002,
        "adminIpWhitelist": ["127.0.0.1"],
        "metricsIpWhitelist": ["127.0.0.1"],
        "rateLimiting": {
            "disabled": False,
            "ipWhitelist": ["127.0.0.1"],
            "rules": [{"endpoint": "*", "period": "1s", "limit": 20}],
        },
    },
    "banning": {
        "manager": "Integrated",
        "banOnJunkReceive": True,
        "banOnInvalidShares": True,
        "banOnLoginFailure": True,
    },
    "persistence": {
        "postgres": {
            "host": "127.0.0.1",
            "port": 5432,
            "user": "miningcore",
            "password": open("/etc/miningcore/postgres-password").read().strip(),
            "database": os.environ["XP_DB_NAME"],
            "commandTimeout": 60,
        }
    },
    "paymentProcessing": {
        "paused": False,
        "enabled": True,
        "interval": 600,
        "shareAccountingPruneBatchSize": 50000,
        "shareAccountingRetentionDays": 30,
    },
    "shareRecoveryFile": "/var/lib/miningcore/recovered-shares.txt",  # StateDirectory of the unit
    "pools": [],
}
with open(sys.argv[1], "w") as out:
    json.dump(config, out, indent=2)
    out.write("\n")
PY
    info "créée sans aucune monnaie : $REFERENCE"
    info "les monnaies s'ajoutent depuis la page d'administration"
fi

say "Programme xtrapool-admin"
if [ -z "$BINARY" ]; then
    BINARY="$REPO/xtrapool-admin/target/release/xtrapool-admin"
    if ! command -v cargo >/dev/null; then
        info "installation de Rust (rustup, profil minimal) dans /opt/rust…"
        use_own_rust
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/xtrapool-rustup-init.sh \
            || die "téléchargement de l'installateur de Rust impossible."
        sh /tmp/xtrapool-rustup-init.sh -y --profile minimal --no-modify-path >/dev/null 2>&1 \
            || die "installation de Rust impossible."
        rm -f /tmp/xtrapool-rustup-init.sh
        command -v cargo >/dev/null || die "cargo introuvable après l'installation de Rust."
        info "Rust installé : $(cargo --version)"
    fi
    # At every run: after an update of the sources the program must be rebuilt; when
    # nothing changed, cargo has nothing to do.
    info "compilation (cargo build --release)…"
    (cd "$REPO/xtrapool-admin" && cargo build --release --quiet) \
        || die "compilation de xtrapool-admin en échec."
fi
[ -x "$BINARY" ] || die "binaire introuvable ou non exécutable : $BINARY"
if cmp -s "$BINARY" /usr/local/bin/xtrapool-admin; then
    info "déjà à jour : /usr/local/bin/xtrapool-admin"
else
    install -m 0755 -o root -g root "$BINARY" /usr/local/bin/xtrapool-admin
    info "installé : /usr/local/bin/xtrapool-admin"
fi

say "Site public"
install -d -m 0755 -o root -g root /var/www/xtrapool
install -m 0644 -o root -g root "$REPO/site-public/index.html" "$REPO/site-public/style.css" "$REPO/site-public/app.js" "$REPO/site-public/masthead.svg" /var/www/xtrapool/
# The list of pools that run beside Miningcore is decided further down (Lataris): the file in
# place is kept until then, so that a listed pool does not leave the site during this run.
# The picture of the header had another name for one version (27/12/2026).
rm -f /var/www/xtrapool/miners.svg
[ -e /var/www/xtrapool/external.json ] || install -m 0644 -o root -g root "$REPO/site-public/external.json" /var/www/xtrapool/
info "installé : /var/www/xtrapool"

say "Compte PostgreSQL en lecture seule"
DB_PASSWORD=""
if command -v psql >/dev/null && id postgres >/dev/null 2>&1 \
   && runuser -u postgres -- psql -tAc "select 1 from pg_database where datname='$DB_NAME'" 2>/dev/null | grep -q 1; then
    if [ -e /etc/xtrapool-admin/admin.json ]; then
        info "réglages déjà présents : compte laissé tel quel"
    else
        DB_PASSWORD="$(openssl rand -hex 24)"
        install -m 0644 "$HERE/postgres/admin_readonly_role.sql" /tmp/xtrapool_admin_readonly_role.sql
        runuser -u postgres -- psql -q -d "$DB_NAME" -v ON_ERROR_STOP=1 -v role_password="$DB_PASSWORD" \
            -f /tmp/xtrapool_admin_readonly_role.sql >/dev/null
        rm -f /tmp/xtrapool_admin_readonly_role.sql
        info "compte xtrapool_admin_ro créé sur la base $DB_NAME"
    fi
else
    info "base « $DB_NAME » introuvable sur cette machine : étape sautée."
    info "Le service lira la base avec le compte de la configuration de Miningcore."
fi

say "Réglages du service"
if [ -e "$SETTINGS" ]; then
    info "$SETTINGS existe : non modifié"
else
    HASH="$(printf '%s\n' "$PASSWORD" | /usr/local/bin/xtrapool-admin hash-password | tail -n 1)"
    case "$HASH" in '$argon2'*) ;; *) die "hachage du mot de passe impossible." ;; esac
    XP_HASH="$HASH" XP_HOST="$HOST" XP_DB_PASSWORD="$DB_PASSWORD" XP_DB_NAME="$DB_NAME" \
    python3 - "$REPO/xtrapool-admin/admin.example.json" "$SETTINGS" <<'PY'
import json, os, sys
settings = json.load(open(sys.argv[1]))
settings["password_hash"] = os.environ["XP_HASH"]
settings["stratum_host"] = os.environ["XP_HOST"]
if os.environ["XP_DB_PASSWORD"]:
    settings["database"]["password"] = os.environ["XP_DB_PASSWORD"]
    settings["database"]["database"] = os.environ["XP_DB_NAME"]
else:
    settings.pop("database", None)
with open(sys.argv[2], "w") as out:
    json.dump(settings, out, indent=2, ensure_ascii=False)
    out.write("\n")
PY
    chown root:xtrapool-admin "$SETTINGS"; chmod 0640 "$SETTINGS"
    info "créé : $SETTINGS"
fi

say "Compte PostgreSQL des paiements"
# A second account, able to do one thing: suspend and resume the payments from the
# administration page (Miningcore's own operator function). Created once, also on an
# installation made before this account existed; its password goes into the settings.
if ! [ -e "$SETTINGS" ]; then
    info "réglages absents : étape sautée"
elif python3 -c 'import json,sys; sys.exit(0 if "payout_database" in json.load(open(sys.argv[1])) else 1)' "$SETTINGS" 2>/dev/null; then
    info "compte déjà réglé dans $SETTINGS : laissé tel quel"
elif command -v psql >/dev/null && id postgres >/dev/null 2>&1 \
   && runuser -u postgres -- psql -tAc "select 1 from pg_database where datname='$DB_NAME'" 2>/dev/null | grep -q 1 \
   && runuser -u postgres -- psql -d "$DB_NAME" -tAc "select 1 from pg_namespace where nspname='miningcore_payout_control'" 2>/dev/null | grep -q 1; then
    PAY_PASSWORD="$(openssl rand -hex 24)"
    install -m 0644 "$HERE/postgres/admin_payout_role.sql" /tmp/xtrapool_admin_payout_role.sql
    runuser -u postgres -- psql -q -d "$DB_NAME" -v ON_ERROR_STOP=1 -v role_password="$PAY_PASSWORD" \
        -f /tmp/xtrapool_admin_payout_role.sql >/dev/null
    rm -f /tmp/xtrapool_admin_payout_role.sql
    XP_PAY_PASSWORD="$PAY_PASSWORD" XP_DB_NAME="$DB_NAME" python3 - "$SETTINGS" <<'PY'
import json, os, sys
path = sys.argv[1]
settings = json.load(open(path))
settings["payout_database"] = {
    "host": "127.0.0.1", "port": 5432, "user": "xtrapool_admin_pay",
    "password": os.environ["XP_PAY_PASSWORD"], "database": os.environ["XP_DB_NAME"],
}
with open(path + ".new", "w") as out:
    json.dump(settings, out, indent=2, ensure_ascii=False)
    out.write("\n")
os.chmod(path + ".new", 0o640)
os.replace(path + ".new", path)
PY
    chown root:xtrapool-admin "$SETTINGS"; chmod 0640 "$SETTINGS"
    info "compte xtrapool_admin_pay créé sur la base $DB_NAME et ajouté à $SETTINGS"
    info "il ne peut que suspendre et reprendre les paiements ; la page redemande le mot de passe administrateur"
else
    info "base « $DB_NAME » ou contrôle des paiements introuvable sur cette machine : étape sautée."
    info "La page montrera l'état des paiements sans pouvoir le changer."
fi

say "Lecture du journal de Miningcore"
# The administration page shows the end of Miningcore's log. Its directory belongs to the
# miningcore account alone (0750): the service account gets the right to read it, by an
# access-control entry on this one directory, and on the files created in it afterwards.
MC_LOG_DIR=/var/log/miningcore
if ! command -v setfacl >/dev/null; then
    info "ATTENTION : setfacl introuvable (paquet acl) : la page ne pourra pas afficher le journal."
elif ! [ -d "$MC_LOG_DIR" ]; then
    info "$MC_LOG_DIR n'existe pas encore (Miningcore le crée à son premier démarrage) : relancer ce script ensuite."
elif setfacl -m u:xtrapool-admin:rx "$MC_LOG_DIR" 2>/dev/null \
     && setfacl -d -m u:xtrapool-admin:r "$MC_LOG_DIR" 2>/dev/null; then
    find "$MC_LOG_DIR" -maxdepth 1 -type f -name '*.log' -exec setfacl -m u:xtrapool-admin:r {} +
    info "le compte xtrapool-admin peut lire $MC_LOG_DIR (lecture seule)"
else
    info "ATTENTION : droits de lecture non posés sur $MC_LOG_DIR (système de fichiers sans ACL ?) :"
    info "la page ne pourra pas afficher le journal."
fi

say "Certificat"
if [ -e "$SITE" ]; then
    info "configuration nginx en place : son certificat est gardé"
elif [ -n "$BEHIND_PROXY" ]; then
    CERT=""; KEY=""
    info "aucun pour nginx : HTTPS et certificat sont tenus par le proxy frontal"
else
    CERT="/etc/letsencrypt/live/$HOST/fullchain.pem"
    KEY="/etc/letsencrypt/live/$HOST/privkey.pem"
    if [ "$SELF_SIGNED" -eq 1 ]; then
        install -d -m 0755 -o root -g root /etc/ssl/xtrapool
        CERT="/etc/ssl/xtrapool/$HOST.crt"; KEY="/etc/ssl/xtrapool/$HOST.key"
        if [ -e "$CERT" ] && [ -e "$KEY" ]; then
            info "certificat privé déjà présent : $CERT"
        else
            if [[ "$HOST" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then SAN="IP:$HOST"; else SAN="DNS:$HOST"; fi
            openssl req -x509 -newkey rsa:2048 -nodes -days 825 -subj "/CN=$HOST" \
                -addext "subjectAltName=$SAN" -keyout "$KEY" -out "$CERT" 2>/dev/null
            chmod 0600 "$KEY"
            info "certificat privé créé pour $HOST (825 jours) : le navigateur affichera un avertissement"
        fi
    else
        [ -e "$CERT" ] && [ -e "$KEY" ] || die "certificat introuvable : $CERT. L'obtenir d'abord, ou utiliser --self-signed."
        info "certificat trouvé : $CERT"
    fi
fi

say "Certificat des ports de minage chiffrés"
# A private, long-lived certificate for the encrypted mining ports (Miningcore reads a
# PKCS#12 file). It lives next to the configuration the administration service writes,
# where Miningcore can read it. Never replaced: miners may have pinned its fingerprint.
TLS_PFX="/var/lib/xtrapool-admin/miningcore/stratum-tls.pfx"
TLS_FINGERPRINT="/var/lib/xtrapool-admin/miningcore/stratum-tls.fingerprint"
if [ -e "$TLS_PFX" ] && [ -e "$TLS_FINGERPRINT" ]; then
    info "$TLS_PFX existe : non modifié"
elif [ -e "$TLS_PFX" ]; then
    info "ATTENTION : $TLS_PFX existe sans son empreinte ($TLS_FINGERPRINT) : laissé tel quel."
else
    TLS_TMP="$(mktemp -d)"
    if [[ "$HOST" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then TLS_SAN="IP:$HOST"; else TLS_SAN="DNS:$HOST"; fi
    openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -subj "/CN=$HOST" \
        -addext "subjectAltName=$TLS_SAN" \
        -keyout "$TLS_TMP/key.pem" -out "$TLS_TMP/cert.pem" 2>/dev/null \
        || die "création du certificat des ports chiffrés impossible."
    openssl pkcs12 -export -inkey "$TLS_TMP/key.pem" -in "$TLS_TMP/cert.pem" \
        -out "$TLS_TMP/stratum-tls.pfx" -passout pass: \
        || die "création du fichier PKCS#12 des ports chiffrés impossible."
    openssl x509 -in "$TLS_TMP/cert.pem" -noout -fingerprint -sha256 \
        | sed 's/.*=//; s/://g' | tr 'A-F' 'a-f' > "$TLS_TMP/stratum-tls.fingerprint"
    install -m 0640 -o xtrapool-admin -g miningcore "$TLS_TMP/stratum-tls.pfx" "$TLS_PFX"
    install -m 0640 -o xtrapool-admin -g miningcore "$TLS_TMP/stratum-tls.fingerprint" "$TLS_FINGERPRINT"
    rm -rf "$TLS_TMP"
    info "certificat privé créé pour $HOST (10 ans) : $TLS_PFX"
    info "empreinte SHA-256 : $(cat "$TLS_FINGERPRINT")"
    info "les ports chiffrés s'ouvrent ensuite par monnaie, dans la page d'administration"
fi

# The headers of the read-only routes: those the "server" block of $SITE sends, copied
# because an "add_header" inside a location replaces them, plus the one that lets a page
# of another site read these routes (left out with --no-public-api). Written from the
# configuration in place, so a file adapted by hand keeps its own headers.
PUBLIC_HEADERS=/etc/nginx/xtrapool-public-headers.inc
PUBLIC_HEADERS_LINE="        include $PUBLIC_HEADERS;"
write_public_headers() {
    XP_CORS="$([ "$NO_PUBLIC_API" -eq 1 ] && echo 0 || echo 1)" python3 - "$SITE" "$PUBLIC_HEADERS" <<'PY'
import os, sys
lines = open(sys.argv[1]).read().splitlines()
# Server level: four spaces. Those of /admin/, deeper, are its own.
headers = [line[4:] for line in lines if line.startswith("    add_header ") and line.rstrip().endswith(";")]
if not headers:
    sys.exit(1)
out = ["# Written by install.sh at every run; do not edit. The headers of the \"server\" block of",
       "# xtrapool.conf, for the read-only routes that include this file."]
out += headers
# Miningcore answers a request that names its origin with a header of its own: only the
# one written here, or none, reaches the browser.
out += ["proxy_hide_header Access-Control-Allow-Origin;"]
if os.environ["XP_CORS"] == "1":
    out += ["# A page of another site may read these routes: no cookie, no login, GET only.",
            'add_header Access-Control-Allow-Origin "*" always;']
tmp = sys.argv[2] + ".tmp"
with open(tmp, "w") as f:
    f.write("\n".join(out) + "\n")
os.chmod(tmp, 0o644)
os.replace(tmp, sys.argv[2])
PY
}

say "nginx"
# The site Ubuntu enables by default answers on port 80 for any name this configuration
# does not list (the server reached by its IP address, for instance) with its own page.
disable_default_site
if [ -e "$SITE" ]; then
    info "$SITE existe : non modifié"
    write_public_headers || info "ATTENTION : aucune ligne « add_header » trouvée dans $SITE ; $PUBLIC_HEADERS non écrit."
    if [ -n "$BEHIND_PROXY" ] && ! grep -q "listen 127.0.0.1:$BEHIND_PROXY;" "$SITE"; then
        info "ATTENTION : --behind-proxy $BEHIND_PROXY n'a pas d'effet sur une configuration en place."
        info "            Pour la refaire : mettre $SITE de côté, puis relancer avec --host et --behind-proxy."
    fi
else
    ALLOW_LINES=""
    for range in "${ADMIN_ALLOW[@]}"; do ALLOW_LINES+="        allow $range;"$'\n'; done
    XP_ALLOW="$ALLOW_LINES" XP_HOST="$HOST" XP_CERT="$CERT" XP_KEY="$KEY" \
    XP_IPV6="$([ -s /proc/net/if_inet6 ] && echo 1 || echo 0)" XP_BEHIND_PROXY="$BEHIND_PROXY" \
    python3 - "$HERE/nginx/xtrapool.conf" "$SITE" <<'PY'
import os, sys
text = open(sys.argv[1]).read()
host = os.environ["XP_HOST"]
port = os.environ["XP_BEHIND_PROXY"]
if port:
    # Behind a front proxy: same template, same protections. Only what belongs to the
    # public ports changes: no port 80 server, no TLS, one local port, and the address of
    # the visitor taken from the header the front proxy sets.
    start = text.index("server {\n    listen 80;")
    end = text.index("\n}\n", start) + len("\n}\n")
    text = text[:start] + text[end:].lstrip("\n")
    public = "    listen 443 ssl;\n    listen [::]:443 ssl;\n"
    assert text.count(public) == 1, "listen lines not found in the nginx template"
    text = text.replace(public, (
        "    # Generated by install.sh --behind-proxy %s. Reached only through the front proxy\n"
        "    # of this machine, which holds ports 80 and 443, HTTPS and the certificate.\n"
        "    listen 127.0.0.1:%s;\n"
        "\n"
        "    # Every request comes from the front proxy (127.0.0.1). The address used below for\n"
        "    # the per-client limits and for the \"allow\" lines of /admin/ is the one the front\n"
        "    # proxy writes in X-Forwarded-For (the last one, if there are several). The front\n"
        "    # proxy MUST set this header itself and must not pass on the one a client sends:\n"
        "    # Caddy does both by default, as long as no \"trusted_proxies\" covers the clients.\n"
        "    # A request that reaches this port directly, without the header, is a local one.\n"
        "    set_real_ip_from 127.0.0.1;\n"
        "    real_ip_header   X-Forwarded-For;\n"
        "    real_ip_recursive off;\n"
        "\n"
        "    # Redirects without scheme, name or port: nginx only knows its local port.\n"
        "    absolute_redirect off;\n"
        "    # Compress also the answers to requests that carry a \"Via\" header: Caddy 2.11\n"
        "    # adds one, and without this line nginx sends the site uncompressed.\n"
        "    gzip_proxied any;\n"
    ) % (port, port))
    lines = text.splitlines(keepends=True)
    tls = [line for line in lines if line.startswith("    ssl_")]
    assert len(tls) == 6, "TLS lines of the nginx template: %d found, 6 expected" % len(tls)
    text = "".join(line for line in lines if not line.startswith("    ssl_")).replace("\n\n\n", "\n\n")
    listens = [line.strip() for line in text.splitlines() if line.strip().startswith("listen ")]
    assert listens == ["listen 127.0.0.1:%s;" % port], "unexpected listen lines: %r" % listens
text = text.replace("/etc/letsencrypt/live/pool.example.org/fullchain.pem", os.environ["XP_CERT"])
text = text.replace("/etc/letsencrypt/live/pool.example.org/privkey.pem", os.environ["XP_KEY"])
text = text.replace("server_name pool.example.org;", "server_name %s;" % host)
marker = "        # allow 203.0.113.7;\n"
assert marker in text, "allow marker not found in the nginx template"
text = text.replace(marker, marker + os.environ["XP_ALLOW"])
if os.environ["XP_IPV6"] != "1":
    text = "".join(line for line in text.splitlines(keepends=True) if "listen [::]" not in line)
open(sys.argv[2], "w").write(text)
PY
    chmod 0644 "$SITE"
    write_public_headers || die "lignes « add_header » introuvables dans le gabarit nginx."
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        info "créé : $SITE"
    else
        mv "$SITE" "$SITE.rejected"
        cat /tmp/xtrapool-nginx-test.log >&2
        die "nginx refuse la configuration ; elle a été mise de côté dans $SITE.rejected."
    fi
fi
# Lataris, part one: the read-only service that gives figures per miner (xtrapool-ltr).
# Only where ltr-pool runs on this machine. Any failure here leaves the rest of the
# installation as it is: the site then lists Lataris without its "My miner" page.
LTR_MINER_READY=0
if [ "$NO_LATARIS" -eq 0 ] && [ -f /etc/systemd/system/lataris-pool.service ] && [ -r /etc/lataris/pool.env ]; then
    say "Lataris : service des mineurs (xtrapool-ltr)"
    LTR_LEDGER="$(sed -n 's/^ExecStart=.*--ledger[= ]\(\/[A-Za-z0-9._\/-]*\)\([[:space:]].*\)\{0,1\}$/\1/p' /etc/systemd/system/lataris-pool.service | tail -n 1)"
    if ! grep -q '^ExecStart=.*--network[= ]main\([[:space:]]\|$\)' /etc/systemd/system/lataris-pool.service; then
        info "ltr-pool n'est pas sur le réseau principal : service non installé"
    elif ! id lataris-pool >/dev/null 2>&1 || [ -z "$LTR_LEDGER" ]; then
        info "compte lataris-pool ou registre (--ledger) introuvable : service non installé"
    elif ! grep -q '^LTR_NODE_URL=http://' /etc/lataris/pool.env || [ ! -e /etc/lataris/rpc/pool ]; then
        info "LTR_NODE_URL ou /etc/lataris/rpc/pool introuvable : service non installé"
    elif ! command -v cargo >/dev/null; then
        info "cargo absent (installation faite avec --binary) : service non installé"
    elif ! (cd "$REPO/xtrapool-ltr" && cargo build --release --quiet); then
        info "ATTENTION : compilation de xtrapool-ltr en échec ; service non installé"
    else
        if cmp -s "$REPO/xtrapool-ltr/target/release/xtrapool-ltr" /usr/local/bin/xtrapool-ltr; then
            info "déjà à jour : /usr/local/bin/xtrapool-ltr"
        else
            install -m 0755 -o root -g root "$REPO/xtrapool-ltr/target/release/xtrapool-ltr" /usr/local/bin/xtrapool-ltr
            info "installé : /usr/local/bin/xtrapool-ltr"
        fi
        id xtrapool-ltr >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /var/lib/xtrapool-ltr --shell /usr/sbin/nologin xtrapool-ltr; info "compte xtrapool-ltr créé"; }

        # Where the payer's copy of the payout journal arrives. It comes through the SSH
        # key that already reads the ledger (account "ltr-ledger"): its forced command
        # becomes a small script that still gives the ledger, and accepts that one file.
        install -d -m 0755 -o root -g root /usr/local/libexec
        install -m 0755 -o root -g root "$HERE/lataris/xtrapool-ltr-gate" /usr/local/libexec/xtrapool-ltr-gate
        LTR_KEYS=/home/ltr-ledger/.ssh/authorized_keys
        LTR_OLD_COMMAND='command="cat /var/lib/lataris-pool/ledger.jsonl",restrict '
        LTR_NEW_COMMAND='command="/usr/local/libexec/xtrapool-ltr-gate",restrict '
        if id ltr-ledger >/dev/null 2>&1; then
            install -d -m 2750 -o ltr-ledger -g xtrapool-ltr /var/lib/lataris-payouts
            if [ -f "$LTR_KEYS" ] && grep -qF "$LTR_NEW_COMMAND" "$LTR_KEYS"; then
                info "clé SSH du registre : passe déjà par /usr/local/libexec/xtrapool-ltr-gate"
            elif [ -f "$LTR_KEYS" ] && grep -qF "$LTR_OLD_COMMAND" "$LTR_KEYS" && [ "$LTR_LEDGER" = /var/lib/lataris-pool/ledger.jsonl ]; then
                cp -p "$LTR_KEYS" "$LTR_KEYS.before-gate"
                # Written through the file in place: its owner and mode do not change.
                XP_OLD="$LTR_OLD_COMMAND" XP_NEW="$LTR_NEW_COMMAND" python3 - "$LTR_KEYS" <<'PY'
import os, sys
path = sys.argv[1]
text = open(path).read()
with open(path, "r+") as out:
    out.write(text.replace(os.environ["XP_OLD"], os.environ["XP_NEW"]))
    out.truncate()
PY
                info "clé SSH du registre : sa commande imposée est maintenant /usr/local/libexec/xtrapool-ltr-gate"
                info "   (elle lit toujours le registre, et accepte en plus la copie du journal des paiements ;"
                info "    ancien fichier : $LTR_KEYS.before-gate)"
            else
                info "clé SSH du registre : ligne attendue introuvable dans $LTR_KEYS ; non modifié."
                info "   Les paiements ne seront pas affichés tant que le payeur n'envoie pas sa copie du journal."
            fi
        else
            install -d -m 0750 -o root -g xtrapool-ltr /var/lib/lataris-payouts
            info "compte ltr-ledger absent : les paiements ne seront pas affichés (Paiements_pool_Lataris.md)"
        fi

        sed "s|--ledger /var/lib/lataris-pool/ledger.jsonl |--ledger $LTR_LEDGER |" "$HERE/systemd/xtrapool-ltr.service" > /etc/systemd/system/xtrapool-ltr.service
        chmod 0644 /etc/systemd/system/xtrapool-ltr.service
        if [ "$HAVE_SYSTEMD" -eq 1 ]; then
            systemctl daemon-reload
            systemctl enable --quiet xtrapool-ltr
            systemctl restart xtrapool-ltr || true
        fi
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            if curl -s -o /dev/null --max-time 2 http://127.0.0.1:4102/pool; then LTR_MINER_READY=1; break; fi
            sleep 1
        done
        if [ "$LTR_MINER_READY" -eq 1 ]; then
            info "service xtrapool-ltr démarré, il répond (127.0.0.1:4102)"
        else
            info "ATTENTION : le service xtrapool-ltr ne répond pas ; « My miner » ne proposera pas Lataris."
            [ "$HAVE_SYSTEMD" -eq 0 ] || journalctl -u xtrapool-ltr -n 15 --no-pager 2>&1 | sed 's/^/      /'
        fi
    fi
fi

# Pools that run beside Miningcore. Lataris, served by its own program ltr-pool
# (Installer_pool_Lataris.md): nothing is done for it on a machine without that service.
# FIZZY, served by its project's pool program on a machine of the local network
# (installation/fizzy/): nothing is done for it unless --fizzy-upstream was given, now or
# at an earlier run. Nothing here touches the front proxy or any other nginx file than
# XtraPool's own. Each pool that ends up listed leaves its entry in $EXT_PARTS; external.json
# is written once, further down, from what is there.
EXT_PARTS="$(mktemp -d /tmp/xtrapool-external.XXXXXX)"
LTR_UNIT_FILE=/etc/systemd/system/lataris-pool.service
LTR_ENV_FILE=/etc/lataris/pool.env
LOCATIONS=/etc/nginx/xtrapool-locations
INCLUDE_LINE="    include $LOCATIONS/*.conf;"
WANT_LATARIS=0
if [ "$NO_LATARIS" -eq 1 ]; then
    info "Lataris : non affichée (--no-lataris)"
elif [ -f "$LTR_UNIT_FILE" ] && [ -r "$LTR_ENV_FILE" ]; then
    LTR_PORT="$(sed -n 's/^LTR_POOL_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$LTR_ENV_FILE" | tail -n 1)"
    # ltr-pool only listens on a loopback address for its statistics; the port is the one of its unit.
    LTR_STATS_PORT="$(sed -n 's/^ExecStart=.*--metrics[= ]127\.0\.0\.1:\([0-9]\{1,5\}\)\([[:space:]].*\)\{0,1\}$/\1/p' "$LTR_UNIT_FILE" | tail -n 1)"
    LTR_MAX_PER_IP="$(sed -n 's/^ExecStart=.*--max-per-ip[= ]\([0-9]\{1,4\}\)\([[:space:]].*\)\{0,1\}$/\1/p' "$LTR_UNIT_FILE" | tail -n 1)"
    LTR_VERSION="$(/usr/local/bin/ltr-pool --version 2>/dev/null | sed -n 's/^ltr-pool \([0-9][0-9A-Za-z.-]*\)$/\1/p' | head -n 1 || true)"
    if [ -z "$LTR_PORT" ] || [ "$LTR_PORT" -lt 1 ] || [ "$LTR_PORT" -gt 65535 ]; then
        info "Lataris : LTR_POOL_PORT introuvable dans $LTR_ENV_FILE ; non affichée"
    elif [ -z "$LTR_STATS_PORT" ] || [ "$LTR_STATS_PORT" -lt 1 ] || [ "$LTR_STATS_PORT" -gt 65535 ]; then
        info "Lataris : « --metrics=127.0.0.1:PORT » introuvable dans $LTR_UNIT_FILE ; non affichée"
    else
        WANT_LATARIS=1
    fi
else
    info "Lataris : service lataris-pool absent de cette machine ; rien à faire"
fi

# FIZZY: the settings of an earlier run, replaced by the options of this one.
FIZZY_ENV=/etc/xtrapool/fizzy.env
FIZZY_MINERS=/etc/nginx/conf.d/xtrapool-fizzy.conf
WANT_FIZZY=0
if [ "$NO_FIZZY" -eq 1 ]; then
    rm -f "$FIZZY_ENV"
    info "FIZZY : non servie (--no-fizzy)"
else
    if [ -r "$FIZZY_ENV" ]; then
        [ -n "$FIZZY_UPSTREAM" ] || FIZZY_UPSTREAM="$(sed -n 's/^FIZZY_UPSTREAM=\([0-9.]\{7,15\}:[0-9]\{2,5\}\)[[:space:]]*$/\1/p' "$FIZZY_ENV" | tail -n 1)"
        [ -n "$FIZZY_PORT" ] || FIZZY_PORT="$(sed -n 's/^FIZZY_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$FIZZY_ENV" | tail -n 1)"
        [ -n "$FIZZY_NODE_PORT" ] || [ "$NO_FIZZY_NODE" -eq 1 ] || FIZZY_NODE_PORT="$(sed -n 's/^FIZZY_NODE_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$FIZZY_ENV" | tail -n 1)"
        FIZZY_HELLO_TO="$(sed -n 's/^FIZZY_HELLO_TO=\(.*\)$/\1/p' "$FIZZY_ENV" | tail -n 1)"
    fi
    [ -n "$FIZZY_PORT" ] || FIZZY_PORT=3343
    if [ -z "$FIZZY_UPSTREAM" ]; then
        info "FIZZY : --fizzy-upstream jamais donné sur cette machine ; rien à faire"
    elif [ ! -e "$FIZZY_MINERS" ] && command -v ss >/dev/null && [ -n "$(ss -H -ltnp "sport = :$FIZZY_PORT" 2>/dev/null | grep -v '"nginx"')" ]; then
        info "ATTENTION : FIZZY : le port $FIZZY_PORT est déjà utilisé sur cette machine (ss -ltnp) ; rien n'est fait."
        info "            Relancer avec --fizzy-port et un port libre."
    else
        install -d -m 0755 -o root -g root /etc/xtrapool
        [ "$FIZZY_NODE_PORT" != "$FIZZY_PORT" ] || { info "ATTENTION : FIZZY : le port du nœud égale celui des mineurs ($FIZZY_PORT) ; le nœud n'est pas offert."; FIZZY_NODE_PORT=""; }
        {
            printf '# Written by install.sh (--fizzy-upstream, --fizzy-port, --fizzy-node-port). No secret here.\n'
            printf 'FIZZY_UPSTREAM=%s\nFIZZY_PORT=%s\n' "$FIZZY_UPSTREAM" "$FIZZY_PORT"
            printf '# Port on which the pool node is offered to the other FIZZY nodes; empty: not offered.\n'
            printf 'FIZZY_NODE_PORT=%s\n' "$FIZZY_NODE_PORT"
            printf '# Nodes the announcement is sent to instead of the seed nodes of the project (URLs, spaces between).\n'
            printf 'FIZZY_HELLO_TO=%s\n' "${FIZZY_HELLO_TO:-}"
        } > "$FIZZY_ENV"
        chmod 0644 "$FIZZY_ENV"
        WANT_FIZZY=1
    fi
fi

# Canary, served by XtraPool's own pool program on a machine of the local network
# (installation/canary/): nothing is done for it unless --canary-upstream was given, now or
# at an earlier run. The settings of an earlier run, replaced by the options of this one.
CANARY_ENV=/etc/xtrapool/canary.env
CANARY_SITE="$LOCATIONS/canary.conf"
CANARY_UNIT=/etc/systemd/system/xtrapool-relay-canary.service
CANARY_KEPT_PPLNS=""; CANARY_KEPT_SOLO=""; CANARY_KEPT_PROXY=""
WANT_CANARY=0
CANARY_NO_SITE=0      # set where nginx cannot take the relays of the site: the miners are served all the same
if [ "$NO_CANARY" -eq 1 ]; then
    rm -f "$CANARY_ENV"
    info "Canary : non servie (--no-canary)"
else
    if [ -r "$CANARY_ENV" ]; then
        [ -n "$CANARY_UPSTREAM" ] || CANARY_UPSTREAM="$(sed -n 's/^CANARY_UPSTREAM=\([0-9.]\{7,15\}\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
        [ -n "$CANARY_STATS_PORT" ] || CANARY_STATS_PORT="$(sed -n 's/^CANARY_STATS_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
        [ -n "$CANARY_MAX_PER_ADDRESS" ] || CANARY_MAX_PER_ADDRESS="$(sed -n 's/^CANARY_MAX_PER_ADDRESS=\([0-9]\{1,4\}\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
        # What the pool said at the last run that reached it.
        CANARY_KEPT_PPLNS="$(sed -n 's/^CANARY_PPLNS_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
        CANARY_KEPT_SOLO="$(sed -n 's/^CANARY_SOLO_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
        CANARY_KEPT_PROXY="$(sed -n 's/^CANARY_PROXY=\([01]\)[[:space:]]*$/\1/p' "$CANARY_ENV" | tail -n 1)"
    fi
    [ -n "$CANARY_STATS_PORT" ] || CANARY_STATS_PORT=8657
    [ -n "$CANARY_MAX_PER_ADDRESS" ] || CANARY_MAX_PER_ADDRESS=64
    if [ -z "$CANARY_UPSTREAM" ]; then
        info "Canary : --canary-upstream jamais donné sur cette machine ; rien à faire"
    else
        WANT_CANARY=1
    fi
fi

# Shear, served by the Shear project's own pool server on a machine of the local network
# (installation/shear/): nothing is done for it unless --shear-upstream was given, now or
# at an earlier run.
SHEAR_ENV=/etc/xtrapool/shear.env
SHEAR_SITE="$LOCATIONS/shear.conf"
SHEAR_UNIT=/etc/systemd/system/xtrapool-relay-shear.service
SHEAR_KEPT_PORT=""
WANT_SHEAR=0
SHEAR_NO_SITE=0       # set where nginx cannot take the relays of the site: the miners are served all the same
if [ "$NO_SHEAR" -eq 1 ]; then
    rm -f "$SHEAR_ENV"
    info "Shear : non servie (--no-shear)"
else
    if [ -r "$SHEAR_ENV" ]; then
        [ -n "$SHEAR_UPSTREAM" ] || SHEAR_UPSTREAM="$(sed -n 's/^SHEAR_UPSTREAM=\([0-9.]\{7,15\}\)[[:space:]]*$/\1/p' "$SHEAR_ENV" | tail -n 1)"
        [ -n "$SHEAR_STATS_PORT" ] || SHEAR_STATS_PORT="$(sed -n 's/^SHEAR_STATS_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$SHEAR_ENV" | tail -n 1)"
        [ -n "$SHEAR_MAX_PER_ADDRESS" ] || SHEAR_MAX_PER_ADDRESS="$(sed -n 's/^SHEAR_MAX_PER_ADDRESS=\([0-9]\{1,4\}\)[[:space:]]*$/\1/p' "$SHEAR_ENV" | tail -n 1)"
        # What the pool said at the last run that reached it.
        SHEAR_KEPT_PORT="$(sed -n 's/^SHEAR_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$SHEAR_ENV" | tail -n 1)"
    fi
    [ -n "$SHEAR_STATS_PORT" ] || SHEAR_STATS_PORT=8658
    [ -n "$SHEAR_MAX_PER_ADDRESS" ] || SHEAR_MAX_PER_ADDRESS=64
    if [ -z "$SHEAR_UPSTREAM" ]; then
        info "Shear : --shear-upstream jamais donné sur cette machine ; rien à faire"
    else
        WANT_SHEAR=1
    fi
fi

# Nostra, served by XtraPool's own pool program for it (xtrapool-nostra) on a machine of the
# local network (installation/nostra/): nothing is done for it unless --nostra-upstream was
# given, now or at an earlier run. The settings of an earlier run, replaced by the options
# of this one.
NOSTRA_ENV=/etc/xtrapool/nostra.env
NOSTRA_SITE="$LOCATIONS/nostra.conf"
NOSTRA_UNIT=/etc/systemd/system/xtrapool-relay-nostra.service
NOSTRA_KEPT_PPLNS=""; NOSTRA_KEPT_SOLO=""; NOSTRA_KEPT_PROXY=""
WANT_NOSTRA=0
NOSTRA_NO_SITE=0      # set where nginx cannot take the relays of the site: the miners are served all the same
if [ "$NO_NOSTRA" -eq 1 ]; then
    rm -f "$NOSTRA_ENV"
    info "Nostra : non servie (--no-nostra)"
else
    if [ -r "$NOSTRA_ENV" ]; then
        [ -n "$NOSTRA_UPSTREAM" ] || NOSTRA_UPSTREAM="$(sed -n 's/^NOSTRA_UPSTREAM=\([0-9.]\{7,15\}\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
        [ -n "$NOSTRA_STATS_PORT" ] || NOSTRA_STATS_PORT="$(sed -n 's/^NOSTRA_STATS_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
        [ -n "$NOSTRA_MAX_PER_ADDRESS" ] || NOSTRA_MAX_PER_ADDRESS="$(sed -n 's/^NOSTRA_MAX_PER_ADDRESS=\([0-9]\{1,4\}\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
        # What the pool said at the last run that reached it.
        NOSTRA_KEPT_PPLNS="$(sed -n 's/^NOSTRA_PPLNS_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
        NOSTRA_KEPT_SOLO="$(sed -n 's/^NOSTRA_SOLO_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
        NOSTRA_KEPT_PROXY="$(sed -n 's/^NOSTRA_PROXY=\([01]\)[[:space:]]*$/\1/p' "$NOSTRA_ENV" | tail -n 1)"
    fi
    [ -n "$NOSTRA_STATS_PORT" ] || NOSTRA_STATS_PORT=8660
    # XtraPool's miner speaks HTTP and holds three connections (measured on the lab): the
    # default leaves room for 64 mining computers behind one address, as for Canary.
    [ -n "$NOSTRA_MAX_PER_ADDRESS" ] || NOSTRA_MAX_PER_ADDRESS=192
    if [ -z "$NOSTRA_UPSTREAM" ]; then
        info "Nostra : --nostra-upstream jamais donné sur cette machine ; rien à faire"
    else
        WANT_NOSTRA=1
    fi
fi

# Covenant Standard (CVN), served by XtraPool's pool for it (xtrapool-covenant) on a machine of the local
# network (installation/covenant/): nothing is done for it unless --covenant-upstream was given, now or
# at an earlier run.
COVENANT_ENV=/etc/xtrapool/covenant.env
COVENANT_SITE="$LOCATIONS/covenant.conf"
COVENANT_UNIT=/etc/systemd/system/xtrapool-relay-covenant.service
COVENANT_KEPT_PORT=""
COVENANT_KEPT_SOLO=""
COVENANT_SOLO=0
WANT_COVENANT=0
COVENANT_NO_SITE=0       # set where nginx cannot take the relays of the site: the miners are served all the same
if [ "$NO_COVENANT" -eq 1 ]; then
    rm -f "$COVENANT_ENV"
    info "Covenant Standard : non servie (--no-covenant)"
else
    if [ -r "$COVENANT_ENV" ]; then
        [ -n "$COVENANT_UPSTREAM" ] || COVENANT_UPSTREAM="$(sed -n 's/^COVENANT_UPSTREAM=\([0-9.]\{7,15\}\)[[:space:]]*$/\1/p' "$COVENANT_ENV" | tail -n 1)"
        [ -n "$COVENANT_STATS_PORT" ] || COVENANT_STATS_PORT="$(sed -n 's/^COVENANT_STATS_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$COVENANT_ENV" | tail -n 1)"
        [ -n "$COVENANT_MAX_PER_ADDRESS" ] || COVENANT_MAX_PER_ADDRESS="$(sed -n 's/^COVENANT_MAX_PER_ADDRESS=\([0-9]\{1,4\}\)[[:space:]]*$/\1/p' "$COVENANT_ENV" | tail -n 1)"
        # What the pool said at the last run that reached it.
        COVENANT_KEPT_PORT="$(sed -n 's/^COVENANT_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$COVENANT_ENV" | tail -n 1)"
        COVENANT_KEPT_SOLO="$(sed -n 's/^COVENANT_SOLO_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$COVENANT_ENV" | tail -n 1)"
    fi
    [ -n "$COVENANT_STATS_PORT" ] || COVENANT_STATS_PORT=8661
    [ -n "$COVENANT_MAX_PER_ADDRESS" ] || COVENANT_MAX_PER_ADDRESS=64
    if [ -z "$COVENANT_UPSTREAM" ]; then
        info "Covenant Standard : --covenant-upstream jamais donné sur cette machine ; rien à faire"
    else
        WANT_COVENANT=1
    fi
fi
# Internet Money (IMN), served by the project's own pool on a machine of the local
# network (installation/imoney/): nothing is done for it unless --imoney-upstream was given, now or
# at an earlier run.
IMONEY_ENV=/etc/xtrapool/imoney.env
IMONEY_SITE="$LOCATIONS/imoney.conf"
IMONEY_UNIT=/etc/systemd/system/xtrapool-relay-imoney.service
IMONEY_KEPT_PORT=""
IMONEY_KEPT_SOLO=""
IMONEY_SOLO=0
WANT_IMONEY=0
IMONEY_NO_SITE=0       # set where nginx cannot take the relays of the site: the miners are served all the same
if [ "$NO_IMONEY" -eq 1 ]; then
    rm -f "$IMONEY_ENV"
    info "Internet Money : non servie (--no-imoney)"
else
    if [ -r "$IMONEY_ENV" ]; then
        [ -n "$IMONEY_UPSTREAM" ] || IMONEY_UPSTREAM="$(sed -n 's/^IMONEY_UPSTREAM=\([0-9.]\{7,15\}\)[[:space:]]*$/\1/p' "$IMONEY_ENV" | tail -n 1)"
        [ -n "$IMONEY_STATS_PORT" ] || IMONEY_STATS_PORT="$(sed -n 's/^IMONEY_STATS_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$IMONEY_ENV" | tail -n 1)"
        [ -n "$IMONEY_MAX_PER_ADDRESS" ] || IMONEY_MAX_PER_ADDRESS="$(sed -n 's/^IMONEY_MAX_PER_ADDRESS=\([0-9]\{1,4\}\)[[:space:]]*$/\1/p' "$IMONEY_ENV" | tail -n 1)"
        # What the pool said at the last run that reached it.
        IMONEY_KEPT_PORT="$(sed -n 's/^IMONEY_PORT=\([0-9]\{4,5\}\)[[:space:]]*$/\1/p' "$IMONEY_ENV" | tail -n 1)"
        IMONEY_KEPT_SOLO="$(sed -n 's/^IMONEY_SOLO_PORT=\([0-9]\{1,5\}\)[[:space:]]*$/\1/p' "$IMONEY_ENV" | tail -n 1)"
    fi
    [ -n "$IMONEY_STATS_PORT" ] || IMONEY_STATS_PORT=8662
    [ -n "$IMONEY_MAX_PER_ADDRESS" ] || IMONEY_MAX_PER_ADDRESS=64
    if [ -z "$IMONEY_UPSTREAM" ]; then
        info "Internet Money : --imoney-upstream jamais donné sur cette machine ; rien à faire"
    else
        WANT_IMONEY=1
    fi
fi

# The one line that makes xtrapool.conf read the files of $LOCATIONS. A configuration
# written before this version does not have it: it is added once, the previous file is
# kept beside it, and put back if nginx refuses the result.
WANT_API=$((1 - NO_PUBLIC_API))
if { [ "$WANT_LATARIS" -eq 1 ] || [ "$WANT_FIZZY" -eq 1 ] || [ "$WANT_CANARY" -eq 1 ] || [ "$WANT_SHEAR" -eq 1 ] || [ "$WANT_NOSTRA" -eq 1 ] || [ "$WANT_COVENANT" -eq 1 ] || [ "$WANT_IMONEY" -eq 1 ] || [ "$WANT_API" -eq 1 ]; } && ! grep -qF "$INCLUDE_LINE" "$SITE"; then
    cp -p "$SITE" "$SITE.before-lataris"
    if XP_INCLUDE="$INCLUDE_LINE" python3 - "$SITE" <<'PY'
import os, sys
path = sys.argv[1]
text = open(path).read()
anchor = "    # Website: three static files.\n"
if text.count(anchor) != 1:
    sys.exit(1)
added = ("    # Pools that run beside Miningcore (Lataris, FIZZY): one file per pool, put there by install.sh\n"
         "    # only where that pool exists. An empty or missing directory is not an error.\n"
         + os.environ["XP_INCLUDE"] + "\n\n")
open(path, "w").write(text.replace(anchor, added + anchor))
PY
    then
        if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
            info "$SITE : ligne « include » ajoutée (ancien fichier : $SITE.before-lataris)"
        else
            mv "$SITE.before-lataris" "$SITE"
            cat /tmp/xtrapool-nginx-test.log >&2
            info "ATTENTION : nginx refuse la ligne ajoutée ; $SITE remis comme avant. Lataris et FIZZY non affichées, API publique non servie."
            WANT_LATARIS=0
            WANT_FIZZY=0
            CANARY_NO_SITE=1
            SHEAR_NO_SITE=1
            NOSTRA_NO_SITE=1
            COVENANT_NO_SITE=1
            IMONEY_NO_SITE=1
            WANT_API=0
        fi
    else
        rm -f "$SITE.before-lataris"
        info "ATTENTION : repère introuvable dans $SITE (fichier modifié à la main ?) ; il n'est pas touché. Lataris et FIZZY non affichées, API publique non servie."
        WANT_LATARIS=0
        WANT_FIZZY=0
        CANARY_NO_SITE=1
        SHEAR_NO_SITE=1
        NOSTRA_NO_SITE=1
        COVENANT_NO_SITE=1
        IMONEY_NO_SITE=1
        WANT_API=0
    fi
fi

if [ ! -s "$PUBLIC_HEADERS" ] && { [ "$WANT_LATARIS" -eq 1 ] || [ "$WANT_FIZZY" -eq 1 ] || [ "$WANT_CANARY" -eq 1 ] || [ "$WANT_SHEAR" -eq 1 ] || [ "$WANT_NOSTRA" -eq 1 ] || [ "$WANT_COVENANT" -eq 1 ] || [ "$WANT_IMONEY" -eq 1 ] || [ "$WANT_API" -eq 1 ]; }; then
    info "ATTENTION : $PUBLIC_HEADERS absent ; Lataris et FIZZY non affichées, API publique non servie."
    WANT_LATARIS=0
    WANT_FIZZY=0
    CANARY_NO_SITE=1
    SHEAR_NO_SITE=1
    NOSTRA_NO_SITE=1
    COVENANT_NO_SITE=1
    IMONEY_NO_SITE=1
    WANT_API=0
fi
if [ "$WANT_LATARIS" -eq 1 ]; then
    install -d -m 0755 -o root -g root "$LOCATIONS"
    [ ! -e "$LOCATIONS/lataris.conf" ] || cp -p "$LOCATIONS/lataris.conf" "$LOCATIONS/lataris.conf.previous~"
    sed "s|proxy_pass http://127.0.0.1:47351;|proxy_pass http://127.0.0.1:$LTR_STATS_PORT;|" \
        "$HERE/nginx/locations/lataris.conf" > "$LOCATIONS/lataris.conf"
    chmod 0644 "$LOCATIONS/lataris.conf"
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$LOCATIONS/lataris.conf.previous~"
        XP_PORT="$LTR_PORT" XP_PER_IP="${LTR_MAX_PER_IP:-4}" XP_VERSION="$LTR_VERSION" XP_MINER="$LTR_MINER_READY" \
        python3 - "$EXT_PARTS/1-lataris.json" <<'PY'
import json, os, sys
version = os.environ["XP_VERSION"]
pool = {
    "id": "lataris", "kind": "ltr-pool", "label": "Lataris", "symbol": "LTR",
    "algorithm": "RandomX-LTR", "stats": "/lataris/stats",
    "port": int(os.environ["XP_PORT"]),
    # Lataris aims at one block every 60 seconds.
    "blockSeconds": 60,
    # ltr-pool's own limit, 4 unless its unit says otherwise.
    "maxPerIp": int(os.environ["XP_PER_IP"]),
    # The operator's payout rule (Paiements_pool_Lataris.md): the payer runs elsewhere and
    # cannot be read from this machine.
    "payoutEvery": "once a day", "minPayout": 10, "maturityBlocks": 1000,
}
if os.environ["XP_MINER"] == "1":
    # xtrapool-ltr answers: figures per miner address, and a measured network hashrate.
    pool["miner"] = "/lataris/miner/"
    pool["pool"] = "/lataris/pool"
if version:
    pool["minerVersion"] = version
    pool["minerUrl"] = "https://github.com/lataris-network/lataris/releases/tag/v" + version
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
        info "Lataris : affichée sur le site (port des mineurs $LTR_PORT, statistiques lues sur 127.0.0.1:$LTR_STATS_PORT)"
        [ "$LTR_MINER_READY" -eq 0 ] || info "Lataris : proposée dans « My miner »"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        if [ -e "$LOCATIONS/lataris.conf.previous~" ]; then
            mv "$LOCATIONS/lataris.conf.previous~" "$LOCATIONS/lataris.conf"
        else
            rm -f "$LOCATIONS/lataris.conf"
        fi
        info "ATTENTION : nginx refuse $LOCATIONS/lataris.conf ; retiré. Lataris non affichée."
    fi
elif [ -e "$LOCATIONS/lataris.conf" ]; then
    # No longer wanted on this machine: the relay goes, and the site lists no such pool.
    rm -f "$LOCATIONS/lataris.conf"
    info "Lataris : relais nginx retiré ($LOCATIONS/lataris.conf)"
fi

# FIZZY: the miners' port (a server block of its own) and the read-only relays of the
# website. Each file is tried by nginx as soon as it is written, and what was there before
# is put back if nginx refuses it.
FIZZY_SITE="$LOCATIONS/fizzy.conf"
fizzy_restore() {   # $1: the file; puts back its previous version, or removes it
    if [ -e "$1.previous~" ]; then mv "$1.previous~" "$1"; else rm -f "$1"; fi
}
fizzy_list() {      # $1: the miners' port; leaves FIZZY's entry for external.json
    XP_PORT="$1" python3 - "$EXT_PARTS/2-fizzy.json" <<'PY'
import json, os, sys
pool = {
    "id": "fizzy", "kind": "fizzy-pool", "label": "FIZZY", "symbol": "FZY",
    "algorithm": "RandomX + FIZZYHASH",
    # The pool's own figures, the node's (difficulty of both algorithms), one miner address.
    "stats": "/fizzy/stats", "pool": "/fizzy/node", "miner": "/fizzy/miner/",
    "port": int(os.environ["XP_PORT"]),
    # FIZZY aims at one block every 20 minutes for each of its two algorithms.
    "blockSeconds": 1200,
    "minerUrl": "https://github.com/brucebogue35-web/FIZZY/releases",
}
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
if [ "$WANT_FIZZY" -eq 1 ]; then
    install -d -m 0755 -o root -g root "$LOCATIONS"
    [ ! -e "$FIZZY_MINERS" ] || cp -p "$FIZZY_MINERS" "$FIZZY_MINERS.previous~"
    [ ! -e "$FIZZY_SITE" ] || cp -p "$FIZZY_SITE" "$FIZZY_SITE.previous~"
    XP_UPSTREAM="$FIZZY_UPSTREAM" XP_PORT="$FIZZY_PORT" XP_IPV6="$([ -s /proc/net/if_inet6 ] && echo 1 || echo 0)" \
    python3 - "$HERE/nginx/fizzy-miners.conf" "$FIZZY_MINERS" "$HERE/nginx/locations/fizzy.conf" "$FIZZY_SITE" <<'PY'
import os, sys
upstream, port = os.environ["XP_UPSTREAM"], os.environ["XP_PORT"]
miners = open(sys.argv[1]).read()
assert miners.count("http://192.0.2.1:8656;") == 6, "upstream lines of fizzy-miners.conf"
assert miners.count("    listen 3343;\n    listen [::]:3343;\n") == 1, "listen lines of fizzy-miners.conf"
miners = miners.replace("http://192.0.2.1:8656;", "http://%s;" % upstream)
miners = miners.replace("    listen 3343;\n    listen [::]:3343;\n",
                        "    listen %s;\n" % port + ("    listen [::]:%s;\n" % port if os.environ["XP_IPV6"] == "1" else ""))
site = open(sys.argv[3]).read()
assert site.count("http://192.0.2.1:8656") == 3, "upstream lines of locations/fizzy.conf"
site = site.replace("http://192.0.2.1:8656", "http://%s" % upstream)
for path, text in ((sys.argv[2], miners), (sys.argv[4], site)):
    with open(path, "w") as out:
        out.write(text)
    os.chmod(path, 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$FIZZY_MINERS.previous~" "$FIZZY_SITE.previous~"
        fizzy_list "$FIZZY_PORT"
        info "FIZZY : port des mineurs $FIZZY_PORT, relayé vers $FIZZY_UPSTREAM ; affichée sur le site"
        # The firewall of this machine refuses what is not opened. Opening one TCP port
        # changes nothing for the other services; an existing rule is left as it is.
        if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
            if ufw allow "$FIZZY_PORT/tcp" comment 'XtraPool FIZZY' >/dev/null 2>&1; then
                info "FIZZY : port $FIZZY_PORT/tcp ouvert dans ufw"
            else
                info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $FIZZY_PORT/tcp comment 'XtraPool FIZZY'"
            fi
        else
            info "FIZZY : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir le port $FIZZY_PORT/tcp"
        fi
        # Read-only question to the relay of the pool's machine, through the tunnel.
        FIZZY_ANSWER="$(curl -s -m 5 "http://$FIZZY_UPSTREAM/pool/stats" 2>/dev/null || true)"
        if printf '%s' "$FIZZY_ANSWER" | grep -q '"name": *"FIZZY pool"'; then
            info "FIZZY : le relais $FIZZY_UPSTREAM répond (pool jointe par le tunnel)"
        else
            info "ATTENTION : FIZZY : le relais $FIZZY_UPSTREAM ne répond pas depuis cette machine."
            info "            Vérifier le couple « ${FIZZY_UPSTREAM%:*} . ${FIZZY_UPSTREAM#*:} » dans la liste de la passerelle,"
            info "            le pare-feu de la machine de la pool, et le service fizzy-pool. Le site"
            info "            indiquera « statistics unavailable » d'ici là."
        fi
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$FIZZY_MINERS"
        fizzy_restore "$FIZZY_SITE"
        # The files of an earlier run, put back, keep serving: FIZZY stays listed, with their port.
        FIZZY_KEPT="$([ -e "$FIZZY_MINERS" ] && [ -e "$FIZZY_SITE" ] && sed -n 's/^    listen \([0-9]\{4,5\}\);$/\1/p' "$FIZZY_MINERS" | head -n 1 || true)"
        if [ -n "$FIZZY_KEPT" ]; then
            fizzy_list "$FIZZY_KEPT"
            info "ATTENTION : nginx refuse les nouveaux fichiers de FIZZY ; ceux d'avant sont remis et restent en service (port $FIZZY_KEPT)."
        else
            info "ATTENTION : nginx refuse les fichiers de FIZZY ; ils sont retirés. FIZZY non servie."
        fi
    fi
else
    # Not wanted (or no longer) on this machine: the miners' port closes, the relays go.
    for file in "$FIZZY_MINERS" "$FIZZY_SITE"; do
        if [ -e "$file" ]; then
            rm -f "$file"
            info "FIZZY : retiré $file"
        fi
    done
    [ "$NO_FIZZY" -eq 0 ] || info "FIZZY : la règle du pare-feu, s'il y en a une, reste à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# FIZZY: the pool's node offered to the other FIZZY nodes (--fizzy-node-port), and its
# announcement. A server block of its own on its own port: nothing else is touched. Tried by
# nginx as soon as written; what was there before is put back if nginx refuses it.
FIZZY_NODE_CONF=/etc/nginx/conf.d/xtrapool-fizzy-node.conf
FIZZY_HELLO=/usr/local/libexec/xtrapool-fizzy-hello
FIZZY_HELLO_UNITS="/etc/systemd/system/xtrapool-fizzy-hello.service /etc/systemd/system/xtrapool-fizzy-hello.timer"
fizzy_node_kept() {   # the settings must name the port really served: the announcement reads them
    local kept
    kept="$([ -e "$FIZZY_NODE_CONF" ] && sed -n 's/^    listen \([0-9]\{4,5\}\);$/\1/p' "$FIZZY_NODE_CONF" | head -n 1 || true)"
    [ ! -e "$FIZZY_ENV" ] || sed -i "s/^FIZZY_NODE_PORT=.*$/FIZZY_NODE_PORT=$kept/" "$FIZZY_ENV"
    [ -z "$kept" ] || info "            Le port $kept, déjà en service, reste offert."
}
fizzy_node_off() {
    local file gone=0
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e /etc/systemd/system/xtrapool-fizzy-hello.timer ]; then
        systemctl disable --quiet --now xtrapool-fizzy-hello.timer 2>/dev/null || true
    fi
    for file in "$FIZZY_NODE_CONF" "$FIZZY_HELLO" $FIZZY_HELLO_UNITS; do
        if [ -e "$file" ]; then rm -f "$file"; gone=1; fi
    done
    if [ "$gone" -eq 1 ]; then
        [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
        info "FIZZY : nœud retiré du réseau public (port fermé dans nginx, annonce arrêtée)"
        info "FIZZY : la règle du pare-feu, s'il y en a une, reste à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
    fi
}
if [ "$WANT_FIZZY" -eq 1 ] && [ -n "${FIZZY_NODE_PORT:-}" ] && [ -e "$FIZZY_MINERS" ]; then
    if ! grep -qs "^    listen $FIZZY_NODE_PORT;\$" "$FIZZY_NODE_CONF" && command -v ss >/dev/null && [ -n "$(ss -H -ltnp "sport = :$FIZZY_NODE_PORT" 2>/dev/null | grep -v '"nginx"')" ]; then
        info "ATTENTION : FIZZY : le port $FIZZY_NODE_PORT est déjà utilisé sur cette machine (ss -ltnp) ; le nœud n'est pas offert."
        info "            Relancer avec --fizzy-node-port et un port libre."
        fizzy_node_kept
    elif [ "$(curl -s -m 5 -o /dev/null -w '%{http_code}' "http://$FIZZY_UPSTREAM/peer/info" 2>/dev/null || true)" != 200 ]; then
        info "ATTENTION : FIZZY : le relais $FIZZY_UPSTREAM ne répond pas à /peer/info ; le nœud n'est pas offert."
        info "            Sur la machine de la pool, relancer installation/fizzy/install-pool.sh (version du 23/12/2026 ou après),"
        info "            puis relancer ce script."
        fizzy_node_kept
    else
        [ ! -e "$FIZZY_NODE_CONF" ] || cp -p "$FIZZY_NODE_CONF" "$FIZZY_NODE_CONF.previous~"
        XP_UPSTREAM="$FIZZY_UPSTREAM" XP_PORT="$FIZZY_NODE_PORT" XP_IPV6="$([ -s /proc/net/if_inet6 ] && echo 1 || echo 0)" \
        python3 - "$HERE/nginx/fizzy-node.conf" "$FIZZY_NODE_CONF" <<'PY'
import os, sys
upstream, port = os.environ["XP_UPSTREAM"], os.environ["XP_PORT"]
conf = open(sys.argv[1]).read()
assert conf.count("http://192.0.2.1:8656/peer/") == 7, "upstream lines of fizzy-node.conf"
assert conf.count("    listen 8645;\n    listen [::]:8645;\n") == 1, "listen lines of fizzy-node.conf"
conf = conf.replace("http://192.0.2.1:8656/peer/", "http://%s/peer/" % upstream)
conf = conf.replace("    listen 8645;\n    listen [::]:8645;\n",
                    "    listen %s;\n" % port + ("    listen [::]:%s;\n" % port if os.environ["XP_IPV6"] == "1" else ""))
with open(sys.argv[2], "w") as out:
    out.write(conf)
os.chmod(sys.argv[2], 0o644)
PY
        if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
            rm -f "$FIZZY_NODE_CONF.previous~"
            info "FIZZY : nœud de la pool offert aux autres nœuds sur le port $FIZZY_NODE_PORT (relayé vers $FIZZY_UPSTREAM)"
            if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
                if ufw allow "$FIZZY_NODE_PORT/tcp" comment 'XtraPool FIZZY node' >/dev/null 2>&1; then
                    info "FIZZY : port $FIZZY_NODE_PORT/tcp ouvert dans ufw"
                else
                    info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $FIZZY_NODE_PORT/tcp comment 'XtraPool FIZZY node'"
                fi
            else
                info "FIZZY : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir le port $FIZZY_NODE_PORT/tcp"
            fi
            # The announcement: an unprivileged program that reads the node through the relay
            # and says hello to the seed nodes, once a minute.
            install -d -m 0755 -o root -g root /usr/local/libexec
            install -m 0755 -o root -g root "$HERE/fizzy/xtrapool-fizzy-hello" "$FIZZY_HELLO"
            cat > /etc/systemd/system/xtrapool-fizzy-hello.service <<EOF
[Unit]
Description=XtraPool: announce the pool's FIZZY node to the FIZZY network
After=network-online.target nginx.service
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/bin/python3 $FIZZY_HELLO
DynamicUser=yes
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
TimeoutStartSec=120
EOF
            cat > /etc/systemd/system/xtrapool-fizzy-hello.timer <<EOF
[Unit]
Description=XtraPool: announce the pool's FIZZY node every minute

[Timer]
OnBootSec=1min
OnUnitActiveSec=1min
AccuracySec=5s

[Install]
WantedBy=timers.target
EOF
            chmod 0644 $FIZZY_HELLO_UNITS
            if [ "$HAVE_SYSTEMD" -eq 1 ]; then
                systemctl daemon-reload
                systemctl enable --quiet --now xtrapool-fizzy-hello.timer
                info "FIZZY : annonce du nœud au réseau, chaque minute (journalctl -u xtrapool-fizzy-hello)"
            else
                info "FIZZY : systemd inactif : annonce non démarrée ($FIZZY_HELLO)"
            fi
        else
            cat /tmp/xtrapool-nginx-test.log >&2
            fizzy_restore "$FIZZY_NODE_CONF"
            if [ -e "$FIZZY_NODE_CONF" ]; then
                info "ATTENTION : nginx refuse le nouveau fichier du nœud FIZZY ; celui d'avant est remis."
            else
                info "ATTENTION : nginx refuse le fichier du nœud FIZZY ; il est retiré. Le nœud n'est pas offert."
            fi
            fizzy_node_kept
        fi
    fi
else
    fizzy_node_off
fi

# Canary: the miners' ports (xtrapool-relay), the relays of the site, the entry of the
# website. The pool itself says which ports it serves and whether it expects a PROXY line
# (its read-only figures, through the tunnel): nothing of that is typed twice. Without an
# answer, the values of the last run that got one are kept; with none, nothing is served.
CANARY_RELAY_BIN=/usr/local/bin/xtrapool-relay
canary_list() {     # $1: PPLNS port, $2: solo port (0: mode not offered); leaves Canary's entry for external.json
    XP_PPLNS="$1" XP_SOLO="$2" python3 - "$EXT_PARTS/3-canary.json" <<'PY'
import json, os, sys
pplns, solo = int(os.environ["XP_PPLNS"]), int(os.environ["XP_SOLO"])
pool = {
    "id": "canary", "kind": "canary-pool", "label": "Canary", "symbol": "CANARY",
    "algorithm": "Lattice PoW",
    # The pool's own figures (they carry the network's height and difficulty), one miner address.
    "stats": "/canary/stats", "miner": "/canary/miner/",
    # The miners' ports on this machine: the pool's own numbers. 0: that mode is not offered.
    "port": pplns or solo, "pplnsPort": pplns, "soloPort": solo,
    # Canary aims at one block every 2 minutes.
    "blockSeconds": 120,
    "minerUrl": "https://github.com/CrimsonLuckyLabs/Canary-Coin/releases",
}
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
canary_off() {      # the miners' ports close, the relay of the site goes
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e "$CANARY_UNIT" ]; then
        systemctl disable --now --quiet xtrapool-relay-canary 2>/dev/null || true
    fi
    for file in "$CANARY_UNIT" "$CANARY_SITE"; do
        if [ -e "$file" ]; then rm -f "$file"; info "Canary : retiré $file"; fi
    done
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
}
if [ "$WANT_CANARY" -eq 1 ]; then
    # Read-only question to the pool, through the tunnel.
    CANARY_ANSWER="$(curl -s -m 5 "http://$CANARY_UPSTREAM:$CANARY_STATS_PORT/pool/stats" 2>/dev/null || true)"
    CANARY_SAID="$(printf '%s' "$CANARY_ANSWER" | python3 -c '
import json, sys
try:
    s = json.load(sys.stdin)
    assert s["pool"] == "xtrapool-canary"
    port = lambda mode: int(s["modes"][mode]["port"] or 0)
    pplns, solo = port("pplns"), port("solo")
    assert all(p == 0 or 1024 <= p <= 65535 for p in (pplns, solo)) and (pplns or solo)
    name = lambda key: "".join(c for c in str(s.get(key))[:16] if c.isalnum() or c in ".-") or "?"
    # A pool older than 0.1.1 does not say whether it expects the PROXY line: it is not
    # sent, which is right unless that pool was started with --proxy-protocol.
    print(pplns, solo, 1 if s.get("proxy_protocol") is True else 0, name("network"), name("version"))
except Exception:
    pass
' 2>/dev/null || true)"
    CANARY_NOTE=""
    if [ -n "$CANARY_SAID" ]; then
        read -r CANARY_PPLNS CANARY_SOLO CANARY_PROXY CANARY_NETWORK CANARY_VERSION <<< "$CANARY_SAID"
        info "Canary : la pool $CANARY_UPSTREAM répond (xtrapool-canary $CANARY_VERSION, réseau $CANARY_NETWORK) : PPLNS $CANARY_PPLNS, solo $CANARY_SOLO (0 = fermé), ligne PROXY $([ "$CANARY_PROXY" -eq 1 ] && echo attendue || echo "non attendue")"
        [ "$CANARY_NETWORK" = mainnet ] || info "ATTENTION : Canary : cette pool n'est pas sur le réseau principal ($CANARY_NETWORK)."
    elif [ -n "$CANARY_KEPT_PPLNS$CANARY_KEPT_SOLO" ] && [ -n "$CANARY_KEPT_PROXY" ]; then
        CANARY_PPLNS="${CANARY_KEPT_PPLNS:-0}"; CANARY_SOLO="${CANARY_KEPT_SOLO:-0}"; CANARY_PROXY="$CANARY_KEPT_PROXY"
        CANARY_NOTE="unreachable"
        info "ATTENTION : Canary : la pool $CANARY_UPSTREAM:$CANARY_STATS_PORT ne répond pas depuis cette machine ;"
        info "            les ports du dernier passage sont gardés (PPLNS $CANARY_PPLNS, solo $CANARY_SOLO)."
    else
        WANT_CANARY=0
        info "ATTENTION : Canary : la pool $CANARY_UPSTREAM:$CANARY_STATS_PORT ne répond pas depuis cette machine ; rien n'est servi."
        info "            Vérifier les couples « $CANARY_UPSTREAM . PORT » dans la liste de la passerelle (ports des"
        info "            mineurs et $CANARY_STATS_PORT), le pare-feu de la machine de la pool, et le service canary-pool ;"
        info "            puis relancer ce script. L'adresse est notée : l'option n'est plus à redonner."
        install -d -m 0755 -o root -g root /etc/xtrapool
        printf '# Written by install.sh (--canary-upstream). No secret here.\nCANARY_UPSTREAM=%s\nCANARY_STATS_PORT=%s\nCANARY_MAX_PER_ADDRESS=%s\n' \
            "$CANARY_UPSTREAM" "$CANARY_STATS_PORT" "$CANARY_MAX_PER_ADDRESS" > "$CANARY_ENV"
        chmod 0644 "$CANARY_ENV"
    fi
fi
if [ "$WANT_CANARY" -eq 1 ]; then
    CANARY_PORTS=()
    [ "$CANARY_PPLNS" -eq 0 ] || CANARY_PORTS+=("$CANARY_PPLNS")
    [ "$CANARY_SOLO" -eq 0 ] || CANARY_PORTS+=("$CANARY_SOLO")
    # First time on this machine: a miners' port already taken by another program than the
    # relay, and nothing is done. Later runs leave that to the service, whose journal says it.
    CANARY_BUSY=""
    if [ ! -e "$CANARY_UNIT" ] && command -v ss >/dev/null; then
        for port in "${CANARY_PORTS[@]}"; do
            [ -z "$(ss -H -ltnp "sport = :$port" 2>/dev/null | grep -v '"xtrapool-relay"')" ] || CANARY_BUSY="$CANARY_BUSY $port"
        done
    fi
    if [ -n "$CANARY_BUSY" ]; then
        WANT_CANARY=0
        info "ATTENTION : Canary : port(s)$CANARY_BUSY déjà utilisé(s) sur cette machine par un autre programme (ss -ltnp) ; rien n'est fait."
        info "            Changer les ports de la pool (install-pool.sh --pplns-port, --solo-port), puis relancer ce script."
    elif ! command -v cargo >/dev/null; then
        WANT_CANARY=0
        info "ATTENTION : Canary : cargo absent (installation faite avec --binary) : xtrapool-relay ne peut pas être compilé ; rien n'est servi."
    elif ! (cd "$REPO/xtrapool-relay" && cargo build --release --locked --quiet); then
        WANT_CANARY=0
        info "ATTENTION : Canary : compilation de xtrapool-relay en échec ; rien n'est servi."
    fi
fi
if [ "$WANT_CANARY" -eq 1 ]; then
    if cmp -s "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$CANARY_RELAY_BIN"; then
        info "Canary : déjà à jour : $CANARY_RELAY_BIN"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$CANARY_RELAY_BIN.new"
        mv -f "$CANARY_RELAY_BIN.new" "$CANARY_RELAY_BIN"
        info "Canary : installé : $CANARY_RELAY_BIN"
    fi
    id xtrapool-relay >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-relay; info "compte xtrapool-relay créé"; }
    # One socket serves IPv4 and IPv6 where this machine has IPv6 and lets it (the default).
    CANARY_LISTEN="0.0.0.0"
    if [ -s /proc/net/if_inet6 ] && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null || echo 1)" = 0 ]; then CANARY_LISTEN="[::]"; fi
    CANARY_OPTIONS=""
    for port in "${CANARY_PORTS[@]}"; do
        CANARY_OPTIONS="$CANARY_OPTIONS --route $CANARY_LISTEN:$port=$CANARY_UPSTREAM:$port$([ "$CANARY_PROXY" -eq 1 ] && echo ,proxy || true)"
    done
    CANARY_OPTIONS="${CANARY_OPTIONS# } --max-per-address $CANARY_MAX_PER_ADDRESS"
    # shellcheck disable=SC2086
    "$CANARY_RELAY_BIN" --check $CANARY_OPTIONS >/dev/null || die "Canary : options du relais refusées par xtrapool-relay : $CANARY_OPTIONS"
    install -d -m 0755 -o root -g root /etc/xtrapool
    {
        printf '# Written by install.sh (--canary-upstream, --canary-stats-port, --canary-max-per-address). No secret here.\n'
        printf 'CANARY_UPSTREAM=%s\nCANARY_STATS_PORT=%s\nCANARY_MAX_PER_ADDRESS=%s\n' "$CANARY_UPSTREAM" "$CANARY_STATS_PORT" "$CANARY_MAX_PER_ADDRESS"
        printf '# What the pool itself said at the last run that reached it: the ports of its miners\n'
        printf '# (0: mode not offered) and whether it expects a PROXY line.\n'
        printf 'CANARY_PPLNS_PORT=%s\nCANARY_SOLO_PORT=%s\nCANARY_PROXY=%s\n' "$CANARY_PPLNS" "$CANARY_SOLO" "$CANARY_PROXY"
        printf '# Read by xtrapool-relay-canary.service.\n'
        printf 'CANARY_RELAY_OPTIONS="%s"\n' "$CANARY_OPTIONS"
    } > "$CANARY_ENV.tmp"
    chmod 0644 "$CANARY_ENV.tmp"; mv -f "$CANARY_ENV.tmp" "$CANARY_ENV"
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-relay-canary.service" "$CANARY_UNIT"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-relay-canary
        systemctl restart xtrapool-relay-canary || true
        sleep 1
        if systemctl is-active --quiet xtrapool-relay-canary; then
            info "Canary : service xtrapool-relay-canary démarré : ports ${CANARY_PORTS[*]} relayés vers $CANARY_UPSTREAM, $CANARY_MAX_PER_ADDRESS connexions au plus par adresse"
        else
            info "ATTENTION : Canary : le service xtrapool-relay-canary ne démarre pas. Dernières lignes de son journal :"
            journalctl -u xtrapool-relay-canary -n 10 --no-pager 2>&1 | sed 's/^/      /'
        fi
    else
        info "Canary : systemd inactif : relais des mineurs non démarré ($CANARY_UNIT)"
    fi

    # The relay of the site, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    if [ "$CANARY_NO_SITE" -eq 1 ]; then
        rm -f "$CANARY_SITE"
        info "ATTENTION : Canary : les mineurs sont servis, mais le site n'affiche pas Canary (voir plus haut, nginx)."
    else
    [ ! -e "$CANARY_SITE" ] || cp -p "$CANARY_SITE" "$CANARY_SITE.previous~"
    XP_UPSTREAM="$CANARY_UPSTREAM:$CANARY_STATS_PORT" python3 - "$HERE/nginx/locations/canary.conf" "$CANARY_SITE" <<'PY'
import os, sys
site = open(sys.argv[1]).read()
assert site.count("http://192.0.2.1:8657") == 2, "upstream lines of locations/canary.conf"
with open(sys.argv[2], "w") as out:
    out.write(site.replace("http://192.0.2.1:8657", "http://%s" % os.environ["XP_UPSTREAM"]))
os.chmod(sys.argv[2], 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$CANARY_SITE.previous~"
        canary_list "$CANARY_PPLNS" "$CANARY_SOLO"
        info "Canary : affichée sur le site (/canary/stats, /canary/miner/ADRESSE)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$CANARY_SITE"
        if [ -e "$CANARY_SITE" ]; then
            canary_list "$CANARY_PPLNS" "$CANARY_SOLO"
            info "ATTENTION : nginx refuse le nouveau relais du site pour Canary ; celui d'avant est remis."
        else
            info "ATTENTION : nginx refuse le relais du site pour Canary ; il est retiré. Les mineurs sont servis, le site n'affiche pas Canary."
        fi
    fi
    fi
    # The firewall of this machine refuses what is not opened. Opening TCP ports changes
    # nothing for the other services; an existing rule is left as it is.
    if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
        for port in "${CANARY_PORTS[@]}"; do
            if ufw allow "$port/tcp" comment 'XtraPool Canary' >/dev/null 2>&1; then
                info "Canary : port $port/tcp ouvert dans ufw"
            else
                info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $port/tcp comment 'XtraPool Canary'"
            fi
        done
    else
        info "Canary : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir les ports ${CANARY_PORTS[*]} (tcp)"
    fi
    # One miner's first question, through the relay of this machine, the tunnel and the
    # gateway, to the pool: the whole path a miner takes from here on.
    if [ "$CANARY_NOTE" != unreachable ]; then
        for port in "${CANARY_PORTS[@]}"; do
            if command -v ss >/dev/null && [ -z "$(ss -H -ltn "sport = :$port" 2>/dev/null)" ]; then
                [ "$HAVE_SYSTEMD" -eq 0 ] || info "ATTENTION : Canary : port $port : rien n'écoute sur cette machine ; mineurs non servis."
            elif python3 - "$port" <<'PY' 2>/dev/null
import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=5) as s:
    s.settimeout(5)
    s.sendall(b'{"id":1,"method":"mining.subscribe","params":[]}\n')
    answer = b""
    while b"\n" not in answer and len(answer) < 4096:
        chunk = s.recv(1024)
        if not chunk:
            break
        answer += chunk
sys.exit(0 if b'"result"' in answer else 1)
PY
            then
                info "Canary : port $port : la pool répond à un mineur par le relais"
            else
                info "ATTENTION : Canary : port $port : pas de réponse de la pool par le relais (journalctl -u xtrapool-relay-canary)."
                info "            Vérifier le couple « $CANARY_UPSTREAM . $port » dans la liste de la passerelle."
            fi
        done
    fi
else
    canary_off
    [ "$NO_CANARY" -eq 0 ] || info "Canary : les règles du pare-feu, s'il y en a, restent à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# Shear: the miners' port (xtrapool-relay), the relays of the site, the entry of the website.
# The pool's front says itself which port it serves (its read-only figures, through the
# tunnel): nothing of that is typed twice. Without an answer, the port of the last run that
# got one is kept; with none, nothing is served. The Shear pool reads no PROXY line.
SHEAR_RELAY_BIN=/usr/local/bin/xtrapool-relay
shear_list() {      # $1: miners' port; leaves Shear's entry for external.json
    XP_PORT="$1" python3 - "$EXT_PARTS/4-shear.json" <<'PY'
import json, os, sys
pool = {
    "id": "shear", "kind": "shear-pool", "label": "Shear", "symbol": "SHE",
    "algorithm": "ShearHash v3 (RandomX)",
    # The front's own document (the pool's figures inside it), and one worker name.
    "stats": "/shear/stats", "miner": "/shear/miner/",
    # The miners' port on this machine: the pool's own number. One port: the chain itself
    # shares every block among all the shares of the network.
    "port": int(os.environ["XP_PORT"]),
    # Shear aims at one block every 90 seconds.
    "blockSeconds": 90,
    "minerUrl": "https://github.com/r45ku1/SHEAR/releases",
}
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
shear_off() {       # the miners' port closes, the relay of the site goes
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e "$SHEAR_UNIT" ]; then
        systemctl disable --now --quiet xtrapool-relay-shear 2>/dev/null || true
    fi
    for file in "$SHEAR_UNIT" "$SHEAR_SITE"; do
        if [ -e "$file" ]; then rm -f "$file"; info "Shear : retiré $file"; fi
    done
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
}
if [ "$WANT_SHEAR" -eq 1 ]; then
    say "Shear (pool sur $SHEAR_UPSTREAM)"
    SHEAR_ANSWER="$(curl -s -m 5 "http://$SHEAR_UPSTREAM:$SHEAR_STATS_PORT/pool/stats" 2>/dev/null || true)"
    SHEAR_SAID="$(printf '%s' "$SHEAR_ANSWER" | python3 -c '
import json, sys
try:
    s = json.load(sys.stdin)
    assert s["pool"] == "xtrapool-shear"
    port = s["port"]
    assert isinstance(port, int) and 1024 <= port <= 65535
    assert s["proxy_protocol"] is False
    fee = s["fee_percent"]
    assert fee in (0, 0.5, 1, 1.5, 2)
    version = s["version"]
    assert isinstance(version, str) and version.replace(".", "").isalnum() and len(version) <= 16
    network = s["network"] if isinstance(s["network"], str) and s["network"].isalnum() else "-"
    # The front says since 0.2.0 what its pool is doing ("state"); before, only whether it answered.
    state = s.get("state") if s.get("state") in ("ready", "syncing", "down") else ("ready" if s["up"] is True else "down")
    at = s.get("sync_height")
    print(port, fee, network, version, 1 if s["up"] is True else 0, state, at if isinstance(at, int) and at >= 0 else "-")
except Exception:
    pass
' 2>/dev/null || true)"
    SHEAR_NOTE=""
    if [ -n "$SHEAR_SAID" ]; then
        read -r SHEAR_PORT SHEAR_FEE SHEAR_NETWORK SHEAR_VERSION SHEAR_UP SHEAR_STATE SHEAR_AT <<< "$SHEAR_SAID"
        info "Shear : la machine $SHEAR_UPSTREAM répond (relais local xtrapool-shear $SHEAR_VERSION, réseau $SHEAR_NETWORK) : port des mineurs $SHEAR_PORT, frais $SHEAR_FEE %"
        if [ "$SHEAR_STATE" = syncing ]; then
            if [ "$SHEAR_AT" != "-" ]; then SHEAR_AT_TEXT=" (bloc $SHEAR_AT pour l'instant)"; else SHEAR_AT_TEXT=""; fi
            info "Shear : la pool reprend sa chaîne auprès de son nœud$SHEAR_AT_TEXT : elle ne donne pas encore de travail."
            info "        Cela dure des heures après chaque démarrage de la pool ; le site l'affiche « syncing its chain »."
        elif [ "$SHEAR_UP" -ne 1 ]; then
            info "ATTENTION : Shear : le relais local de la pool répond, mais la pool elle-même est arrêtée (là-bas : shearctl status)."
        fi
        [ "$SHEAR_NETWORK" = mainnet ] || [ "$SHEAR_UP" -eq 0 ] || info "ATTENTION : Shear : cette pool n'est pas sur le réseau principal ($SHEAR_NETWORK)."
    elif [ -n "$SHEAR_KEPT_PORT" ]; then
        SHEAR_PORT="$SHEAR_KEPT_PORT"
        SHEAR_NOTE="unreachable"
        info "ATTENTION : Shear : la pool $SHEAR_UPSTREAM:$SHEAR_STATS_PORT ne répond pas depuis cette machine ;"
        info "            le port du dernier passage est gardé ($SHEAR_PORT)."
    else
        WANT_SHEAR=0
        info "ATTENTION : Shear : la pool $SHEAR_UPSTREAM:$SHEAR_STATS_PORT ne répond pas depuis cette machine ; rien n'est servi."
        info "            Vérifier les couples « $SHEAR_UPSTREAM . PORT » dans la liste de la passerelle (port des"
        info "            mineurs et $SHEAR_STATS_PORT), le pare-feu de la machine de la pool, et le service shear-front ;"
        info "            puis relancer ce script (l'adresse est notée : plus besoin de l'option)."
        install -d -m 0755 -o root -g root /etc/xtrapool
        printf '# Written by install.sh (--shear-upstream). No secret here.\nSHEAR_UPSTREAM=%s\nSHEAR_STATS_PORT=%s\nSHEAR_MAX_PER_ADDRESS=%s\n' \
            "$SHEAR_UPSTREAM" "$SHEAR_STATS_PORT" "$SHEAR_MAX_PER_ADDRESS" > "$SHEAR_ENV"
        chmod 0644 "$SHEAR_ENV"
    fi
fi
if [ "$WANT_SHEAR" -eq 1 ]; then
    # First time on this machine: a miners' port already taken by another program than the
    # relay, and nothing is done. Later runs leave that to the service, whose journal says it.
    if [ ! -e "$SHEAR_UNIT" ] && command -v ss >/dev/null && [ -n "$(ss -H -ltnp "sport = :$SHEAR_PORT" 2>/dev/null | grep -v '"xtrapool-relay"')" ]; then
        WANT_SHEAR=0
        info "ATTENTION : Shear : port $SHEAR_PORT déjà utilisé sur cette machine par un autre programme (ss -ltnp) ; rien n'est fait."
        info "            Changer le port de la pool (install-pool.sh --port), puis relancer ce script."
    elif ! command -v cargo >/dev/null; then
        WANT_SHEAR=0
        info "ATTENTION : Shear : cargo absent (installation faite avec --binary) : xtrapool-relay ne peut pas être compilé ; rien n'est servi."
    elif ! (cd "$REPO/xtrapool-relay" && cargo build --release --locked --quiet); then
        WANT_SHEAR=0
        info "ATTENTION : Shear : compilation de xtrapool-relay en échec ; rien n'est servi."
    fi
fi
if [ "$WANT_SHEAR" -eq 1 ]; then
    if cmp -s "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$SHEAR_RELAY_BIN"; then
        info "Shear : déjà à jour : $SHEAR_RELAY_BIN"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$SHEAR_RELAY_BIN.new"
        mv -f "$SHEAR_RELAY_BIN.new" "$SHEAR_RELAY_BIN"
        info "Shear : installé : $SHEAR_RELAY_BIN"
    fi
    id xtrapool-relay >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-relay; info "compte xtrapool-relay créé"; }
    # One socket serves IPv4 and IPv6 where this machine has IPv6 and lets it (the default).
    SHEAR_LISTEN="0.0.0.0"
    if [ -s /proc/net/if_inet6 ] && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null || echo 1)" = 0 ]; then SHEAR_LISTEN="[::]"; fi
    # The project's miner asks for each job on a new connection (one a minute at least, one
    # more at each new block), and closes the one before once it has it: the count of new
    # connections a minute follows the count of connections held.
    SHEAR_NEW_PER_MINUTE=$((SHEAR_MAX_PER_ADDRESS * 4))
    [ "$SHEAR_NEW_PER_MINUTE" -ge 120 ] || SHEAR_NEW_PER_MINUTE=120
    SHEAR_OPTIONS="--route $SHEAR_LISTEN:$SHEAR_PORT=$SHEAR_UPSTREAM:$SHEAR_PORT --max-per-address $SHEAR_MAX_PER_ADDRESS --new-per-minute $SHEAR_NEW_PER_MINUTE"
    # shellcheck disable=SC2086
    "$SHEAR_RELAY_BIN" --check $SHEAR_OPTIONS >/dev/null || die "Shear : options du relais refusées par xtrapool-relay : $SHEAR_OPTIONS"
    install -d -m 0755 -o root -g root /etc/xtrapool
    {
        printf '# Written by install.sh (--shear-upstream, --shear-stats-port, --shear-max-per-address). No secret here.\n'
        printf 'SHEAR_UPSTREAM=%s\nSHEAR_STATS_PORT=%s\nSHEAR_MAX_PER_ADDRESS=%s\n' "$SHEAR_UPSTREAM" "$SHEAR_STATS_PORT" "$SHEAR_MAX_PER_ADDRESS"
        printf '# What the pool itself said at the last run that reached it: the port of its miners.\n'
        printf 'SHEAR_PORT=%s\n' "$SHEAR_PORT"
        printf '# Read by xtrapool-relay-shear.service.\n'
        printf 'SHEAR_RELAY_OPTIONS="%s"\n' "$SHEAR_OPTIONS"
    } > "$SHEAR_ENV.tmp"
    chmod 0644 "$SHEAR_ENV.tmp"; mv -f "$SHEAR_ENV.tmp" "$SHEAR_ENV"
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-relay-shear.service" "$SHEAR_UNIT"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-relay-shear
        systemctl restart xtrapool-relay-shear || true
        sleep 1
        if systemctl is-active --quiet xtrapool-relay-shear; then
            info "Shear : service xtrapool-relay-shear démarré : port $SHEAR_PORT relayé vers $SHEAR_UPSTREAM, $SHEAR_MAX_PER_ADDRESS connexions au plus par adresse"
        else
            info "ATTENTION : Shear : le service xtrapool-relay-shear ne démarre pas. Dernières lignes de son journal :"
            journalctl -u xtrapool-relay-shear -n 10 --no-pager 2>&1 | sed 's/^/      /'
        fi
    else
        info "Shear : systemd inactif : relais des mineurs non démarré ($SHEAR_UNIT)"
    fi

    # The relay of the site, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    if [ "$SHEAR_NO_SITE" -eq 1 ]; then
        rm -f "$SHEAR_SITE"
        info "ATTENTION : Shear : les mineurs sont servis, mais le site n'affiche pas Shear (voir plus haut, nginx)."
    else
    [ ! -e "$SHEAR_SITE" ] || cp -p "$SHEAR_SITE" "$SHEAR_SITE.previous~"
    XP_UPSTREAM="$SHEAR_UPSTREAM:$SHEAR_STATS_PORT" python3 - "$HERE/nginx/locations/shear.conf" "$SHEAR_SITE" <<'PY'
import os, sys
site = open(sys.argv[1]).read()
assert site.count("http://192.0.2.1:8658") == 2, "upstream lines of locations/shear.conf"
with open(sys.argv[2], "w") as out:
    out.write(site.replace("http://192.0.2.1:8658", "http://%s" % os.environ["XP_UPSTREAM"]))
os.chmod(sys.argv[2], 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$SHEAR_SITE.previous~"
        shear_list "$SHEAR_PORT"
        info "Shear : affichée sur le site (/shear/stats, /shear/miner/NOM)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$SHEAR_SITE"
        if [ -e "$SHEAR_SITE" ]; then
            shear_list "$SHEAR_PORT"
            info "ATTENTION : nginx refuse le nouveau relais du site pour Shear ; celui d'avant est remis."
        else
            info "ATTENTION : nginx refuse le relais du site pour Shear ; il est retiré. Les mineurs sont servis, le site n'affiche pas Shear."
        fi
    fi
    fi
    # The firewall of this machine refuses what is not opened. Opening a TCP port changes
    # nothing for the other services; an existing rule is left as it is.
    if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
        if ufw allow "$SHEAR_PORT/tcp" comment 'XtraPool Shear' >/dev/null 2>&1; then
            info "Shear : port $SHEAR_PORT/tcp ouvert dans ufw"
        else
            info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $SHEAR_PORT/tcp comment 'XtraPool Shear'"
        fi
    else
        info "Shear : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir le port $SHEAR_PORT (tcp)"
    fi
    # One miner's first line, through the relay of this machine, the tunnel and the gateway,
    # to the pool: the whole path a miner takes from here on. The pool answers with a job, or
    # says it is still syncing; it counts the name as a machine seen once.
    if [ "$SHEAR_NOTE" != unreachable ]; then
        if command -v ss >/dev/null && [ -z "$(ss -H -ltn "sport = :$SHEAR_PORT" 2>/dev/null)" ]; then
            [ "$HAVE_SYSTEMD" -eq 0 ] || info "ATTENTION : Shear : port $SHEAR_PORT : rien n'écoute sur cette machine ; mineurs non servis."
        else
            SHEAR_FIRST="$(python3 - "$SHEAR_PORT" <<'PY' 2>/dev/null || true
import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=5) as s:
    s.settimeout(8)
    s.sendall(b'{"worker":"xtrapool-check"}\n')
    answer = b""
    while b"\n" not in answer and len(answer) < 65536:
        chunk = s.recv(4096)
        if not chunk:
            break
        answer += chunk
line = answer.split(b"\n")[0]
print("job" if line.startswith(b'{"ok":true') else "syncing" if b"pool_syncing" in line else "other" if line else "")
PY
)"
            case "$SHEAR_FIRST" in
                job)     info "Shear : port $SHEAR_PORT : la pool donne du travail à un mineur par le relais" ;;
                syncing) info "Shear : port $SHEAR_PORT : la pool répond par le relais, mais elle rattrape encore son nœud (« pool_syncing »)" ;;
                other)   info "ATTENTION : Shear : port $SHEAR_PORT : réponse inattendue de la pool par le relais (shearctl log pool, là-bas)." ;;
                *)       info "ATTENTION : Shear : port $SHEAR_PORT : pas de réponse de la pool par le relais (journalctl -u xtrapool-relay-shear)."
                         info "            Vérifier le couple « $SHEAR_UPSTREAM . $SHEAR_PORT » dans la liste de la passerelle." ;;
            esac
        fi
    fi
else
    shear_off
    [ "$NO_SHEAR" -eq 0 ] || info "Shear : la règle du pare-feu, s'il y en a une, reste à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# Nostra: the miners' ports (xtrapool-relay), the relays of the site, the entry of the
# website, and the miner to download. Nostra's miners speak HTTP, to a program written for
# XtraPool (xtrapool-nostra-miner): their ports go through xtrapool-relay all the same, as
# plain TCP, so that the pool is told each miner's real address the way Canary's is. The
# pool itself says which ports it serves and whether it expects a PROXY line (its read-only
# figures, through the tunnel): nothing of that is typed twice. Without an answer, the
# values of the last run that got one are kept; with none, nothing is served.
NOSTRA_RELAY_BIN=/usr/local/bin/xtrapool-relay
NOSTRA_DOWNLOADS=/var/www/xtrapool/downloads
NOSTRA_ZIP_NAME=xtrapool-nostra-miner.zip
NOSTRA_MINER_FILES="xtrapool-nostra-miner.mjs pool-miner.cmd pool-miner.sh README.txt"
nostra_list() {     # $1: PPLNS port, $2: solo port (0: mode not offered); leaves Nostra's entry for external.json
    XP_PPLNS="$1" XP_SOLO="$2" XP_ZIP="$([ -s "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME" ] && echo "/downloads/$NOSTRA_ZIP_NAME" || true)" \
        python3 - "$EXT_PARTS/5-nostra.json" <<'PY'
import json, os, sys
pplns, solo = int(os.environ["XP_PPLNS"]), int(os.environ["XP_SOLO"])
pool = {
    "id": "nostra", "kind": "nostra-pool", "label": "Nostra", "symbol": "N",
    "algorithm": "RandomX",
    # The pool's own figures (they carry the network's height and difficulty), one miner address.
    "stats": "/nostra/stats", "miner": "/nostra/miner/",
    # The miners' ports on this machine: the pool's own numbers. 0: that mode is not offered.
    "port": pplns or solo, "pplnsPort": pplns, "soloPort": solo,
    # Nostra aims at one block every minute.
    "blockSeconds": 60,
    # The Nostra project's own page: its installer brings the code the miner computes with.
    "projectUrl": "https://nostra.sh/",
}
# XtraPool's miner for this pool, served by the site itself: listed only where it is there.
if os.environ["XP_ZIP"]:
    pool["minerDownload"] = os.environ["XP_ZIP"]
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
nostra_off() {      # the miners' ports close, the relay of the site and the download go
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e "$NOSTRA_UNIT" ]; then
        systemctl disable --now --quiet xtrapool-relay-nostra 2>/dev/null || true
    fi
    for file in "$NOSTRA_UNIT" "$NOSTRA_SITE" "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME"; do
        if [ -e "$file" ]; then rm -f "$file"; info "Nostra : retiré $file"; fi
    done
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
}
if [ "$WANT_NOSTRA" -eq 1 ]; then
    # Read-only question to the pool, through the tunnel.
    NOSTRA_ANSWER="$(curl -s -m 5 "http://$NOSTRA_UPSTREAM:$NOSTRA_STATS_PORT/pool/stats" 2>/dev/null || true)"
    NOSTRA_SAID="$(printf '%s' "$NOSTRA_ANSWER" | python3 -c '
import json, sys
try:
    s = json.load(sys.stdin)
    assert s["pool"] == "xtrapool-nostra"
    port = lambda mode: int(s["modes"][mode]["port"] or 0)
    pplns, solo = port("pplns"), port("solo")
    assert all(p == 0 or 1024 <= p <= 65535 for p in (pplns, solo)) and (pplns or solo)
    name = lambda key: "".join(c for c in str(s.get(key))[:16] if c.isalnum() or c in ".-") or "?"
    print(pplns, solo, 1 if s.get("proxy_protocol") is True else 0, name("network"), name("version"))
except Exception:
    pass
' 2>/dev/null || true)"
    NOSTRA_NOTE=""
    if [ -n "$NOSTRA_SAID" ]; then
        read -r NOSTRA_PPLNS NOSTRA_SOLO NOSTRA_PROXY NOSTRA_NETWORK NOSTRA_VERSION <<< "$NOSTRA_SAID"
        info "Nostra : la pool $NOSTRA_UPSTREAM répond (xtrapool-nostra $NOSTRA_VERSION, réseau $NOSTRA_NETWORK) : PPLNS $NOSTRA_PPLNS, solo $NOSTRA_SOLO (0 = fermé), ligne PROXY $([ "$NOSTRA_PROXY" -eq 1 ] && echo attendue || echo "non attendue")"
        # The pool gives the name its node gives; none while that node has not answered it yet.
        case "$NOSTRA_NETWORK" in
            nostra-mainnet-1) ;;
            None) info "ATTENTION : Nostra : la pool répond, mais son nœud ne lui a pas encore répondu (là-bas : journalctl -u nostra-pool)." ;;
            *) info "ATTENTION : Nostra : cette pool n'est pas sur le réseau principal ($NOSTRA_NETWORK)." ;;
        esac
    elif [ -n "$NOSTRA_KEPT_PPLNS$NOSTRA_KEPT_SOLO" ] && [ -n "$NOSTRA_KEPT_PROXY" ]; then
        NOSTRA_PPLNS="${NOSTRA_KEPT_PPLNS:-0}"; NOSTRA_SOLO="${NOSTRA_KEPT_SOLO:-0}"; NOSTRA_PROXY="$NOSTRA_KEPT_PROXY"
        NOSTRA_NOTE="unreachable"
        info "ATTENTION : Nostra : la pool $NOSTRA_UPSTREAM:$NOSTRA_STATS_PORT ne répond pas depuis cette machine ;"
        info "            les ports du dernier passage sont gardés (PPLNS $NOSTRA_PPLNS, solo $NOSTRA_SOLO)."
    else
        WANT_NOSTRA=0
        info "ATTENTION : Nostra : la pool $NOSTRA_UPSTREAM:$NOSTRA_STATS_PORT ne répond pas depuis cette machine ; rien n'est servi."
        info "            Vérifier les couples « $NOSTRA_UPSTREAM . PORT » dans la liste de la passerelle (ports des"
        info "            mineurs et $NOSTRA_STATS_PORT), le pare-feu de la machine de la pool, et le service nostra-pool ;"
        info "            puis relancer ce script. L'adresse est notée : l'option n'est plus à redonner."
        install -d -m 0755 -o root -g root /etc/xtrapool
        printf '# Written by install.sh (--nostra-upstream). No secret here.\nNOSTRA_UPSTREAM=%s\nNOSTRA_STATS_PORT=%s\nNOSTRA_MAX_PER_ADDRESS=%s\n' \
            "$NOSTRA_UPSTREAM" "$NOSTRA_STATS_PORT" "$NOSTRA_MAX_PER_ADDRESS" > "$NOSTRA_ENV"
        chmod 0644 "$NOSTRA_ENV"
    fi
fi
if [ "$WANT_NOSTRA" -eq 1 ]; then
    NOSTRA_PORTS=()
    [ "$NOSTRA_PPLNS" -eq 0 ] || NOSTRA_PORTS+=("$NOSTRA_PPLNS")
    [ "$NOSTRA_SOLO" -eq 0 ] || NOSTRA_PORTS+=("$NOSTRA_SOLO")
    # First time on this machine: a miners' port already taken by another program than the
    # relay, and nothing is done. Later runs leave that to the service, whose journal says it.
    NOSTRA_BUSY=""
    if [ ! -e "$NOSTRA_UNIT" ] && command -v ss >/dev/null; then
        for port in "${NOSTRA_PORTS[@]}"; do
            [ -z "$(ss -H -ltnp "sport = :$port" 2>/dev/null | grep -v '"xtrapool-relay"')" ] || NOSTRA_BUSY="$NOSTRA_BUSY $port"
        done
    fi
    if [ -n "$NOSTRA_BUSY" ]; then
        WANT_NOSTRA=0
        info "ATTENTION : Nostra : port(s)$NOSTRA_BUSY déjà utilisé(s) sur cette machine par un autre programme (ss -ltnp) ; rien n'est fait."
        info "            Changer les ports de la pool (install-pool.sh --pplns-port, --solo-port), puis relancer ce script."
    elif ! command -v cargo >/dev/null; then
        WANT_NOSTRA=0
        info "ATTENTION : Nostra : cargo absent (installation faite avec --binary) : xtrapool-relay ne peut pas être compilé ; rien n'est servi."
    elif ! (cd "$REPO/xtrapool-relay" && cargo build --release --locked --quiet); then
        WANT_NOSTRA=0
        info "ATTENTION : Nostra : compilation de xtrapool-relay en échec ; rien n'est servi."
    fi
fi
if [ "$WANT_NOSTRA" -eq 1 ]; then
    if cmp -s "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$NOSTRA_RELAY_BIN"; then
        info "Nostra : déjà à jour : $NOSTRA_RELAY_BIN"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$NOSTRA_RELAY_BIN.new"
        mv -f "$NOSTRA_RELAY_BIN.new" "$NOSTRA_RELAY_BIN"
        info "Nostra : installé : $NOSTRA_RELAY_BIN"
    fi
    id xtrapool-relay >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-relay; info "compte xtrapool-relay créé"; }
    # One socket serves IPv4 and IPv6 where this machine has IPv6 and lets it (the default).
    NOSTRA_LISTEN="0.0.0.0"
    if [ -s /proc/net/if_inet6 ] && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null || echo 1)" = 0 ]; then NOSTRA_LISTEN="[::]"; fi
    NOSTRA_OPTIONS=""
    for port in "${NOSTRA_PORTS[@]}"; do
        NOSTRA_OPTIONS="$NOSTRA_OPTIONS --route $NOSTRA_LISTEN:$port=$NOSTRA_UPSTREAM:$port$([ "$NOSTRA_PROXY" -eq 1 ] && echo ,proxy || true)"
    done
    # A mining computer holds two connections (one waits for work, one sends shares) and
    # opens one again after a minute without a share: the count of new connections a minute
    # follows the count of connections held.
    NOSTRA_NEW_PER_MINUTE=$((NOSTRA_MAX_PER_ADDRESS * 2))
    [ "$NOSTRA_NEW_PER_MINUTE" -ge 120 ] || NOSTRA_NEW_PER_MINUTE=120
    NOSTRA_OPTIONS="${NOSTRA_OPTIONS# } --max-per-address $NOSTRA_MAX_PER_ADDRESS --new-per-minute $NOSTRA_NEW_PER_MINUTE"
    # shellcheck disable=SC2086
    "$NOSTRA_RELAY_BIN" --check $NOSTRA_OPTIONS >/dev/null || die "Nostra : options du relais refusées par xtrapool-relay : $NOSTRA_OPTIONS"
    install -d -m 0755 -o root -g root /etc/xtrapool
    {
        printf '# Written by install.sh (--nostra-upstream, --nostra-stats-port, --nostra-max-per-address). No secret here.\n'
        printf 'NOSTRA_UPSTREAM=%s\nNOSTRA_STATS_PORT=%s\nNOSTRA_MAX_PER_ADDRESS=%s\n' "$NOSTRA_UPSTREAM" "$NOSTRA_STATS_PORT" "$NOSTRA_MAX_PER_ADDRESS"
        printf '# What the pool itself said at the last run that reached it: the ports of its miners\n'
        printf '# (0: mode not offered) and whether it expects a PROXY line.\n'
        printf 'NOSTRA_PPLNS_PORT=%s\nNOSTRA_SOLO_PORT=%s\nNOSTRA_PROXY=%s\n' "$NOSTRA_PPLNS" "$NOSTRA_SOLO" "$NOSTRA_PROXY"
        printf '# Read by xtrapool-relay-nostra.service.\n'
        printf 'NOSTRA_RELAY_OPTIONS="%s"\n' "$NOSTRA_OPTIONS"
    } > "$NOSTRA_ENV.tmp"
    chmod 0644 "$NOSTRA_ENV.tmp"; mv -f "$NOSTRA_ENV.tmp" "$NOSTRA_ENV"
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-relay-nostra.service" "$NOSTRA_UNIT"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-relay-nostra
        systemctl restart xtrapool-relay-nostra || true
        sleep 1
        if systemctl is-active --quiet xtrapool-relay-nostra; then
            info "Nostra : service xtrapool-relay-nostra démarré : ports ${NOSTRA_PORTS[*]} relayés vers $NOSTRA_UPSTREAM, $NOSTRA_MAX_PER_ADDRESS connexions au plus par adresse"
        else
            info "ATTENTION : Nostra : le service xtrapool-relay-nostra ne démarre pas. Dernières lignes de son journal :"
            journalctl -u xtrapool-relay-nostra -n 10 --no-pager 2>&1 | sed 's/^/      /'
        fi
    else
        info "Nostra : systemd inactif : relais des mineurs non démarré ($NOSTRA_UNIT)"
    fi

    # XtraPool's miner for this pool, as one archive the site serves: the files of
    # installation/nostra/miner/, with fixed dates so that the same files give the same archive.
    # The launchers and the notice are written in the repository for xtrapool.net and the
    # pool's default ports (3349 PPLNS, 3350 solo): here they get the names of this site and
    # the ports this pool has just said, and nothing about a mode it does not offer.
    install -d -m 0755 -o root -g root "$NOSTRA_DOWNLOADS"
    # shellcheck disable=SC2086
    if (cd "$HERE/nostra/miner" && XP_HOST="${HOST:-}" XP_PPLNS="$NOSTRA_PPLNS" XP_SOLO="$NOSTRA_SOLO" \
        python3 - "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME.new" $NOSTRA_MINER_FILES <<'PY'
import json, os, re, sys, zipfile
name = lambda value: value if isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9.-]{1,253}", value) else ""
site = name(os.environ["XP_HOST"]) or "xtrapool.net"
# The name miners connect to is the one the site shows in its commands: the operator may
# have typed another one than the site's in the administration.
try:
    host = name(json.load(open("/var/lib/xtrapool-admin/public/site.json")).get("stratumHost")) or site
except Exception:
    host = site
pplns, solo = int(os.environ["XP_PPLNS"]), int(os.environ["XP_SOLO"])
def adapted(text):
    A, B = "\x00P", "\x00S"
    text = text.replace("https://xtrapool.net", "https://" + site).replace("xtrapool.net", host).replace("3349", A).replace("3350", B)
    lines = []
    for line in text.split("\n"):
        if not pplns:
            if line.lstrip().startswith(A):
                continue
            line = line.replace("Port %s: PPLNS (blocks are shared). " % A, "").replace(A, B)
        if not solo:
            if line.lstrip().startswith(B):
                continue
            line = line.replace(" Port %s: solo (the block you find is yours)." % B, "")
        lines.append(line)
    return "\n".join(lines).replace(A, str(pplns)).replace(B, str(solo))
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as archive:
    for name in sys.argv[2:]:
        data = open(name, "rb").read()
        if not name.endswith(".mjs"):
            data = adapted(data.decode("ascii")).encode("ascii")
        entry = zipfile.ZipInfo("xtrapool-nostra-miner/" + name, date_time=(2026, 1, 1, 0, 0, 0))
        entry.compress_type = zipfile.ZIP_DEFLATED
        entry.external_attr = (0o755 if name.endswith(".sh") else 0o644) << 16
        archive.writestr(entry, data)
PY
    ); then
        chmod 0644 "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME.new"
        mv -f "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME.new" "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME"
        info "Nostra : mineur à télécharger : $NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME"
    else
        rm -f "$NOSTRA_DOWNLOADS/$NOSTRA_ZIP_NAME.new"
        info "ATTENTION : Nostra : l'archive du mineur n'a pas pu être écrite (fichiers de installation/nostra/miner/) ; le site ne la propose pas."
    fi

    # The relay of the site, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    if [ "$NOSTRA_NO_SITE" -eq 1 ]; then
        rm -f "$NOSTRA_SITE"
        info "ATTENTION : Nostra : les mineurs sont servis, mais le site n'affiche pas Nostra (voir plus haut, nginx)."
    else
    [ ! -e "$NOSTRA_SITE" ] || cp -p "$NOSTRA_SITE" "$NOSTRA_SITE.previous~"
    XP_UPSTREAM="$NOSTRA_UPSTREAM:$NOSTRA_STATS_PORT" python3 - "$HERE/nginx/locations/nostra.conf" "$NOSTRA_SITE" <<'PY'
import os, sys
site = open(sys.argv[1]).read()
assert site.count("http://192.0.2.1:8660") == 2, "upstream lines of locations/nostra.conf"
with open(sys.argv[2], "w") as out:
    out.write(site.replace("http://192.0.2.1:8660", "http://%s" % os.environ["XP_UPSTREAM"]))
os.chmod(sys.argv[2], 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$NOSTRA_SITE.previous~"
        nostra_list "$NOSTRA_PPLNS" "$NOSTRA_SOLO"
        info "Nostra : affichée sur le site (/nostra/stats, /nostra/miner/ADRESSE)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$NOSTRA_SITE"
        if [ -e "$NOSTRA_SITE" ]; then
            nostra_list "$NOSTRA_PPLNS" "$NOSTRA_SOLO"
            info "ATTENTION : nginx refuse le nouveau relais du site pour Nostra ; celui d'avant est remis."
        else
            info "ATTENTION : nginx refuse le relais du site pour Nostra ; il est retiré. Les mineurs sont servis, le site n'affiche pas Nostra."
        fi
    fi
    fi
    # The firewall of this machine refuses what is not opened. Opening TCP ports changes
    # nothing for the other services; an existing rule is left as it is.
    if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
        for port in "${NOSTRA_PORTS[@]}"; do
            if ufw allow "$port/tcp" comment 'XtraPool Nostra' >/dev/null 2>&1; then
                info "Nostra : port $port/tcp ouvert dans ufw"
            else
                info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $port/tcp comment 'XtraPool Nostra'"
            fi
        done
    else
        info "Nostra : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir les ports ${NOSTRA_PORTS[*]} (tcp)"
    fi
    # One miner's first question (the pool's settings, /v1/info), through the relay of this
    # machine, the tunnel and the gateway, to the pool: the whole path a miner takes from here on.
    if [ "$NOSTRA_NOTE" != unreachable ]; then
        for port in "${NOSTRA_PORTS[@]}"; do
            if command -v ss >/dev/null && [ -z "$(ss -H -ltn "sport = :$port" 2>/dev/null)" ]; then
                [ "$HAVE_SYSTEMD" -eq 0 ] || info "ATTENTION : Nostra : port $port : rien n'écoute sur cette machine ; mineurs non servis."
            elif python3 - "$port" <<'PY' 2>/dev/null
import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=5) as s:
    s.settimeout(5)
    s.sendall(b"GET /v1/info HTTP/1.1\r\nHost: xtrapool\r\nConnection: close\r\n\r\n")
    answer = b""
    while len(answer) < 8192:
        chunk = s.recv(2048)
        if not chunk:
            break
        answer += chunk
sys.exit(0 if answer.startswith(b"HTTP/1.1 200") and b'"pool":"xtrapool-nostra"' in answer else 1)
PY
            then
                info "Nostra : port $port : la pool répond à un mineur par le relais"
            else
                info "ATTENTION : Nostra : port $port : pas de réponse de la pool par le relais (journalctl -u xtrapool-relay-nostra)."
                info "            Vérifier le couple « $NOSTRA_UPSTREAM . $port » dans la liste de la passerelle."
            fi
        done
    fi
else
    nostra_off
    [ "$NO_NOSTRA" -eq 0 ] || info "Nostra : les règles du pare-feu, s'il y en a, restent à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# Covenant Standard (CVN): the miners' ports (xtrapool-relay), the relays of the site, the
# entry of the website. The pool (xtrapool-covenant) says itself which ports it serves (its
# read-only figures, through the tunnel): nothing of that is typed twice. Without an answer,
# the ports of the last run that got one are kept; with none, nothing is served. The pool is
# asked for no PROXY line: the limits per miner address are those of xtrapool-relay, on this
# machine. The pool of before (the CVN program's own, behind xtrapool-covenant-front) had
# one port and no solo mode: it is still read, with its solo port as 0.
COVENANT_RELAY_BIN=/usr/local/bin/xtrapool-relay
covenant_list() {   # $1: PPLNS port, $2: solo port (0: mode not offered), $3: network the pool is on; leaves the entry for external.json
    XP_PORT="$1" XP_SOLO="$2" XP_NETWORK="$3" python3 - "$EXT_PARTS/6-covenant.json" <<'PY'
import json, os, sys
pool = {
    "id": "covenant", "kind": "covenant-pool", "label": "Covenant Standard", "symbol": "CVN",
    "algorithm": "RandomX (CVN)",
    # The front's own document (the pool's figures inside it), and one miner address.
    "stats": "/covenant/stats", "miner": "/covenant/miner/",
    # The miners' ports on this machine: the pool's own numbers.
    "port": int(os.environ["XP_PORT"]), "pplnsPort": int(os.environ["XP_PORT"]), "soloPort": int(os.environ["XP_SOLO"]),
    # CVN aims at one block every 45 seconds.
    "blockSeconds": 45,
    # The project's releases: XMRig "CVN edition" is in its packages.
    "minerUrl": "https://github.com/kalashnikovski/cvn_rust/releases",
    "projectUrl": "https://covenantstandard.online/",
}
network = os.environ["XP_NETWORK"]
if network and network != "-":
    pool["network"] = network
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
covenant_off() {       # the miners' port closes, the relay of the site goes
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e "$COVENANT_UNIT" ]; then
        systemctl disable --now --quiet xtrapool-relay-covenant 2>/dev/null || true
    fi
    for file in "$COVENANT_UNIT" "$COVENANT_SITE"; do
        if [ -e "$file" ]; then rm -f "$file"; info "Covenant Standard : retiré $file"; fi
    done
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
}
if [ "$WANT_COVENANT" -eq 1 ]; then
    say "Covenant Standard (pool sur $COVENANT_UPSTREAM)"
    COVENANT_ANSWER="$(curl -s -m 5 "http://$COVENANT_UPSTREAM:$COVENANT_STATS_PORT/pool/stats" 2>/dev/null || true)"
    COVENANT_SAID="$(printf '%s' "$COVENANT_ANSWER" | python3 -c '
import json, sys
try:
    s = json.load(sys.stdin)
    assert s["pool"] == "xtrapool-covenant"
    port = s["modes"]["pplns"]["port"]
    assert isinstance(port, int) and 1024 <= port <= 65535
    solo = (s["modes"].get("solo") or {}).get("port", 0)
    assert isinstance(solo, int) and (solo == 0 or 1024 <= solo <= 65535) and solo != port
    assert s["proxy_protocol"] is False
    fee = s["fee_percent"]
    assert isinstance(fee, (int, float)) and not isinstance(fee, bool) and 0 <= fee <= 5
    version = s["version"]
    assert isinstance(version, str) and version.replace(".", "").isalnum() and len(version) <= 16
    network = s["network"]
    assert isinstance(network, str) and network.replace("_", "").isalnum() and 1 <= len(network) <= 24
    print(port, solo, fee, network, version, 1 if s["payouts"] is True else 0)
except Exception:
    pass
' 2>/dev/null || true)"
    COVENANT_NOTE=""
    if [ -n "$COVENANT_SAID" ]; then
        read -r COVENANT_PORT COVENANT_SOLO COVENANT_FEE COVENANT_NETWORK COVENANT_VERSION COVENANT_PAYS <<< "$COVENANT_SAID"
        info "Covenant Standard : la machine $COVENANT_UPSTREAM répond (xtrapool-covenant $COVENANT_VERSION, réseau $COVENANT_NETWORK) : PPLNS $COVENANT_PORT, solo $COVENANT_SOLO (0 = fermé), frais $COVENANT_FEE %"
        [ "$COVENANT_PAYS" -eq 1 ] || info "ATTENTION : Covenant Standard : les paiements ne sont pas en route là-bas ; les soldes sont comptés et attendent."
        case "$COVENANT_NETWORK" in
            *testnet*|devnet) info "ATTENTION : Covenant Standard : cette pool est sur un réseau d'essai ($COVENANT_NETWORK) : ses pièces n'ont aucune valeur. Le site le dit." ;;
        esac
    elif [ -n "$COVENANT_KEPT_PORT" ]; then
        COVENANT_PORT="$COVENANT_KEPT_PORT"
        COVENANT_SOLO="${COVENANT_KEPT_SOLO:-0}"
        COVENANT_NOTE="unreachable"
        info "ATTENTION : Covenant Standard : la pool $COVENANT_UPSTREAM:$COVENANT_STATS_PORT ne répond pas depuis cette machine ;"
        info "            les ports du dernier passage sont gardés (PPLNS $COVENANT_PORT, solo $COVENANT_SOLO)."
    else
        WANT_COVENANT=0
        info "ATTENTION : Covenant Standard : la pool $COVENANT_UPSTREAM:$COVENANT_STATS_PORT ne répond pas depuis cette machine ; rien n'est servi."
        info "            Vérifier les couples « $COVENANT_UPSTREAM . PORT » dans la liste de la passerelle (ports des"
        info "            mineurs et $COVENANT_STATS_PORT), le pare-feu de la machine de la pool, et le service cvn-pool ;"
        info "            puis relancer ce script (l'adresse est notée : plus besoin de l'option)."
        install -d -m 0755 -o root -g root /etc/xtrapool
        printf '# Written by install.sh (--covenant-upstream). No secret here.\nCOVENANT_UPSTREAM=%s\nCOVENANT_STATS_PORT=%s\nCOVENANT_MAX_PER_ADDRESS=%s\n' \
            "$COVENANT_UPSTREAM" "$COVENANT_STATS_PORT" "$COVENANT_MAX_PER_ADDRESS" > "$COVENANT_ENV"
        chmod 0644 "$COVENANT_ENV"
    fi
fi
if [ "$WANT_COVENANT" -eq 1 ]; then
    # First time on this machine: a miners' port already taken by another program than the
    # relay, and nothing is done. Later runs leave that to the service, whose journal says it.
    COVENANT_TAKEN=""
    for port in "$COVENANT_PORT" "$COVENANT_SOLO"; do
        [ "$port" != 0 ] || continue
        # The solo port is new with xtrapool-covenant 0.2: looked at even where the relay is already installed.
        if { [ ! -e "$COVENANT_UNIT" ] || [ "$port" != "$COVENANT_KEPT_PORT" ]; } && command -v ss >/dev/null \
            && [ -n "$(ss -H -ltnp "sport = :$port" 2>/dev/null | grep -v '"xtrapool-relay"')" ]; then COVENANT_TAKEN="$port"; fi
    done
    if [ -n "$COVENANT_TAKEN" ]; then
        WANT_COVENANT=0
        info "ATTENTION : Covenant Standard : port $COVENANT_TAKEN déjà utilisé sur cette machine par un autre programme (ss -ltnp) ; rien n'est fait."
        info "            Changer le port de la pool (install-pool.sh --pplns-port, --solo-port), puis relancer ce script."
    elif ! command -v cargo >/dev/null; then
        WANT_COVENANT=0
        info "ATTENTION : Covenant Standard : cargo absent (installation faite avec --binary) : xtrapool-relay ne peut pas être compilé ; rien n'est servi."
    elif ! (cd "$REPO/xtrapool-relay" && cargo build --release --locked --quiet); then
        WANT_COVENANT=0
        info "ATTENTION : Covenant Standard : compilation de xtrapool-relay en échec ; rien n'est servi."
    fi
fi
if [ "$WANT_COVENANT" -eq 1 ]; then
    if cmp -s "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$COVENANT_RELAY_BIN"; then
        info "Covenant Standard : déjà à jour : $COVENANT_RELAY_BIN"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$COVENANT_RELAY_BIN.new"
        mv -f "$COVENANT_RELAY_BIN.new" "$COVENANT_RELAY_BIN"
        info "Covenant Standard : installé : $COVENANT_RELAY_BIN"
    fi
    id xtrapool-relay >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-relay; info "compte xtrapool-relay créé"; }
    # One socket serves IPv4 and IPv6 where this machine has IPv6 and lets it (the default).
    COVENANT_LISTEN="0.0.0.0"
    if [ -s /proc/net/if_inet6 ] && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null || echo 1)" = 0 ]; then COVENANT_LISTEN="[::]"; fi
    # The project's miner asks for each job on a new connection (one a minute at least, one
    # more at each new block), and closes the one before once it has it: the count of new
    # connections a minute follows the count of connections held.
    COVENANT_NEW_PER_MINUTE=$((COVENANT_MAX_PER_ADDRESS * 4))
    [ "$COVENANT_NEW_PER_MINUTE" -ge 120 ] || COVENANT_NEW_PER_MINUTE=120
    COVENANT_ROUTES="--route $COVENANT_LISTEN:$COVENANT_PORT=$COVENANT_UPSTREAM:$COVENANT_PORT"
    [ "$COVENANT_SOLO" = 0 ] || COVENANT_ROUTES="$COVENANT_ROUTES --route $COVENANT_LISTEN:$COVENANT_SOLO=$COVENANT_UPSTREAM:$COVENANT_SOLO"
    COVENANT_OPTIONS="$COVENANT_ROUTES --max-per-address $COVENANT_MAX_PER_ADDRESS --new-per-minute $COVENANT_NEW_PER_MINUTE"
    # shellcheck disable=SC2086
    "$COVENANT_RELAY_BIN" --check $COVENANT_OPTIONS >/dev/null || die "Covenant : options du relais refusées par xtrapool-relay : $COVENANT_OPTIONS"
    install -d -m 0755 -o root -g root /etc/xtrapool
    {
        printf '# Written by install.sh (--covenant-upstream, --covenant-stats-port, --covenant-max-per-address). No secret here.\n'
        printf 'COVENANT_UPSTREAM=%s\nCOVENANT_STATS_PORT=%s\nCOVENANT_MAX_PER_ADDRESS=%s\n' "$COVENANT_UPSTREAM" "$COVENANT_STATS_PORT" "$COVENANT_MAX_PER_ADDRESS"
        printf '# What the pool itself said at the last run that reached it: the ports of its miners (solo: 0 = not offered).\n'
        printf 'COVENANT_PORT=%s\nCOVENANT_SOLO_PORT=%s\n' "$COVENANT_PORT" "$COVENANT_SOLO"
        printf '# Read by xtrapool-relay-covenant.service.\n'
        printf 'COVENANT_RELAY_OPTIONS="%s"\n' "$COVENANT_OPTIONS"
    } > "$COVENANT_ENV.tmp"
    chmod 0644 "$COVENANT_ENV.tmp"; mv -f "$COVENANT_ENV.tmp" "$COVENANT_ENV"
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-relay-covenant.service" "$COVENANT_UNIT"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-relay-covenant
        systemctl restart xtrapool-relay-covenant || true
        sleep 1
        if systemctl is-active --quiet xtrapool-relay-covenant; then
            info "Covenant Standard : service xtrapool-relay-covenant démarré : port $COVENANT_PORT$([ "$COVENANT_SOLO" = 0 ] || printf ' et %s' "$COVENANT_SOLO") relayé vers $COVENANT_UPSTREAM, $COVENANT_MAX_PER_ADDRESS connexions au plus par adresse"
        else
            info "ATTENTION : Covenant Standard : le service xtrapool-relay-covenant ne démarre pas. Dernières lignes de son journal :"
            journalctl -u xtrapool-relay-covenant -n 10 --no-pager 2>&1 | sed 's/^/      /'
        fi
    else
        info "Covenant Standard : systemd inactif : relais des mineurs non démarré ($COVENANT_UNIT)"
    fi

    # The relay of the site, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    if [ "$COVENANT_NO_SITE" -eq 1 ]; then
        rm -f "$COVENANT_SITE"
        info "ATTENTION : Covenant Standard : les mineurs sont servis, mais le site n'affiche pas Covenant (voir plus haut, nginx)."
    else
    [ ! -e "$COVENANT_SITE" ] || cp -p "$COVENANT_SITE" "$COVENANT_SITE.previous~"
    XP_UPSTREAM="$COVENANT_UPSTREAM:$COVENANT_STATS_PORT" python3 - "$HERE/nginx/locations/covenant.conf" "$COVENANT_SITE" <<'PY'
import os, sys
site = open(sys.argv[1]).read()
assert site.count("http://192.0.2.1:8661") == 2, "upstream lines of locations/covenant.conf"
with open(sys.argv[2], "w") as out:
    out.write(site.replace("http://192.0.2.1:8661", "http://%s" % os.environ["XP_UPSTREAM"]))
os.chmod(sys.argv[2], 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$COVENANT_SITE.previous~"
        covenant_list "$COVENANT_PORT" "$COVENANT_SOLO" "${COVENANT_NETWORK:--}"
        info "Covenant Standard : affichée sur le site (/covenant/stats, /covenant/miner/ADRESSE)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$COVENANT_SITE"
        if [ -e "$COVENANT_SITE" ]; then
            covenant_list "$COVENANT_PORT" "$COVENANT_SOLO" "${COVENANT_NETWORK:--}"
            info "ATTENTION : nginx refuse le nouveau relais du site pour Covenant ; celui d'avant est remis."
        else
            info "ATTENTION : nginx refuse le relais du site pour Covenant ; il est retiré. Les mineurs sont servis, le site n'affiche pas Covenant."
        fi
    fi
    fi
    # The firewall of this machine refuses what is not opened. Opening a TCP port changes
    # nothing for the other services; an existing rule is left as it is.
    for port in "$COVENANT_PORT" "$COVENANT_SOLO"; do
        [ "$port" != 0 ] || continue
        if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
            if ufw allow "$port/tcp" comment 'XtraPool Covenant Standard' >/dev/null 2>&1; then
                info "Covenant Standard : port $port/tcp ouvert dans ufw"
            else
                info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $port/tcp comment 'XtraPool Covenant Standard'"
            fi
        else
            info "Covenant Standard : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir le port $port (tcp)"
        fi
    done
    # One miner's first line, through the relay of this machine, the tunnel and the gateway,
    # to the pool: the whole path a miner takes from here on. The name sent is no CVN
    # address: the pool answers with its refusal of it, and counts nothing.
    for port in "$COVENANT_PORT" "$COVENANT_SOLO"; do
        [ "$port" != 0 ] && [ "$COVENANT_NOTE" != unreachable ] || continue
        if command -v ss >/dev/null && [ -z "$(ss -H -ltn "sport = :$port" 2>/dev/null)" ]; then
            [ "$HAVE_SYSTEMD" -eq 0 ] || info "ATTENTION : Covenant Standard : port $port : rien n'écoute sur cette machine ; mineurs non servis."
        else
            COVENANT_FIRST="$(python3 - "$port" <<'PY' 2>/dev/null || true
import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=5) as s:
    s.settimeout(8)
    s.sendall(b'{"id":1,"jsonrpc":"2.0","method":"login","params":{"login":"xtrapool-check","pass":"x","agent":"xtrapool-check"}}\n')
    answer = b""
    while b"\n" not in answer and len(answer) < 65536:
        chunk = s.recv(4096)
        if not chunk:
            break
        answer += chunk
line = answer.split(b"\n")[0]
print("pool" if b"CVN" in line and b"address" in line else "other" if line else "")
PY
)"
            case "$COVENANT_FIRST" in
                pool)  info "Covenant Standard : port $port : la pool répond à un mineur par le relais" ;;
                other) info "ATTENTION : Covenant Standard : port $port : réponse inattendue de la pool par le relais (là-bas : journalctl -u cvn-pool -n 30)." ;;
                *)     info "ATTENTION : Covenant Standard : port $port : pas de réponse de la pool par le relais (journalctl -u xtrapool-relay-covenant)."
                       info "            Vérifier le couple « $COVENANT_UPSTREAM . $port » dans la liste de la passerelle." ;;
            esac
        fi
    done
else
    covenant_off
    [ "$NO_COVENANT" -eq 0 ] || info "Covenant Standard : la règle du pare-feu, s'il y en a une, reste à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# Internet Money (IMN): the miners' ports (xtrapool-relay), the relays of the site, the
# entry of the website. The pool is the Internet Money project's own (imoney-stratum); the
# figures come from xtrapool-imoney-front beside it, which says which ports the pool serves
# (read-only, through the tunnel): nothing of that is typed twice. Without an answer, the
# ports of the last run that got one are kept; with none, nothing is served. The pool is
# asked for no PROXY line: the limits per miner address are those of xtrapool-relay, on this
# machine (all miners reach the pool from one address, the gateway's).
IMONEY_RELAY_BIN=/usr/local/bin/xtrapool-relay
imoney_list() {   # $1: PPLNS port, $2: solo port (0: mode not offered), $3: network the pool is on; leaves the entry for external.json
    XP_PORT="$1" XP_SOLO="$2" XP_NETWORK="$3" python3 - "$EXT_PARTS/7-imoney.json" <<'PY'
import json, os, sys
pool = {
    "id": "imoney", "kind": "imoney-pool", "label": "Internet Money", "symbol": "IMN",
    "algorithm": "Hallmark (FishHash)",
    # The front's own document (the pool's figures inside it), and one miner address.
    "stats": "/imoney/stats", "miner": "/imoney/miner/",
    # The miners' ports on this machine: the pool's own numbers.
    "port": int(os.environ["XP_PORT"]), "pplnsPort": int(os.environ["XP_PORT"]), "soloPort": int(os.environ["XP_SOLO"]),
    # IMN aims at one block every 5 seconds.
    "blockSeconds": 5,
    # The project's releases: its miner for graphics cards, imoney-gpu-miner, is there.
    "minerUrl": "https://gitlab.com/internet-money-network/imoney/-/releases",
    "projectUrl": "https://internetmoneynetwork.org/",
}
network = os.environ["XP_NETWORK"]
if network and network != "-":
    pool["network"] = network
with open(sys.argv[1], "w") as out:
    json.dump(pool, out)
PY
}
imoney_off() {       # the miners' port closes, the relay of the site goes
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e "$IMONEY_UNIT" ]; then
        systemctl disable --now --quiet xtrapool-relay-imoney 2>/dev/null || true
    fi
    for file in "$IMONEY_UNIT" "$IMONEY_SITE"; do
        if [ -e "$file" ]; then rm -f "$file"; info "Internet Money : retiré $file"; fi
    done
    [ "$HAVE_SYSTEMD" -eq 0 ] || systemctl daemon-reload
}
if [ "$WANT_IMONEY" -eq 1 ]; then
    say "Internet Money (pool sur $IMONEY_UPSTREAM)"
    IMONEY_ANSWER="$(curl -s -m 5 "http://$IMONEY_UPSTREAM:$IMONEY_STATS_PORT/pool/stats" 2>/dev/null || true)"
    IMONEY_SAID="$(printf '%s' "$IMONEY_ANSWER" | python3 -c '
import json, sys
try:
    s = json.load(sys.stdin)
    assert s["pool"] == "xtrapool-imoney-front"
    port = s["modes"]["pplns"]["port"]
    assert isinstance(port, int) and 1024 <= port <= 65535
    solo = (s["modes"].get("solo") or {}).get("port", 0)
    assert isinstance(solo, int) and (solo == 0 or 1024 <= solo <= 65535) and solo != port
    assert s["proxy_protocol"] is False
    fee = s["fee_percent"]
    assert isinstance(fee, (int, float)) and not isinstance(fee, bool) and 0 <= fee <= 5
    version = s["version"]
    assert isinstance(version, str) and version.replace(".", "").isalnum() and len(version) <= 16
    network = s["network"]
    assert isinstance(network, str) and network.replace("_", "").isalnum() and 1 <= len(network) <= 24
    print(port, solo, fee, network, version, 1 if s["payouts"] is True else 0)
except Exception:
    pass
' 2>/dev/null || true)"
    IMONEY_NOTE=""
    if [ -n "$IMONEY_SAID" ]; then
        read -r IMONEY_PORT IMONEY_SOLO IMONEY_FEE IMONEY_NETWORK IMONEY_VERSION IMONEY_PAYS <<< "$IMONEY_SAID"
        info "Internet Money : la machine $IMONEY_UPSTREAM répond (xtrapool-imoney-front $IMONEY_VERSION, réseau $IMONEY_NETWORK) : PPLNS $IMONEY_PORT, solo $IMONEY_SOLO (0 = fermé), frais $IMONEY_FEE %"
        [ "$IMONEY_PAYS" -eq 1 ] || info "ATTENTION : Internet Money : les paiements ne sont pas en route là-bas ; les soldes sont comptés et attendent."
        case "$IMONEY_NETWORK" in
            *testnet*|devnet) info "ATTENTION : Internet Money : cette pool est sur un réseau d'essai ($IMONEY_NETWORK) : ses pièces n'ont aucune valeur. Le site le dit." ;;
        esac
    elif [ -n "$IMONEY_KEPT_PORT" ]; then
        IMONEY_PORT="$IMONEY_KEPT_PORT"
        IMONEY_SOLO="${IMONEY_KEPT_SOLO:-0}"
        IMONEY_NOTE="unreachable"
        info "ATTENTION : Internet Money : la pool $IMONEY_UPSTREAM:$IMONEY_STATS_PORT ne répond pas depuis cette machine ;"
        info "            les ports du dernier passage sont gardés (PPLNS $IMONEY_PORT, solo $IMONEY_SOLO)."
    else
        WANT_IMONEY=0
        info "ATTENTION : Internet Money : la pool $IMONEY_UPSTREAM:$IMONEY_STATS_PORT ne répond pas depuis cette machine ; rien n'est servi."
        info "            Vérifier les couples « $IMONEY_UPSTREAM . PORT » dans la liste de la passerelle (ports des"
        info "            mineurs et $IMONEY_STATS_PORT), le pare-feu de la machine de la pool, et le service imoney-front ;"
        info "            puis relancer ce script (l'adresse est notée : plus besoin de l'option)."
        install -d -m 0755 -o root -g root /etc/xtrapool
        printf '# Written by install.sh (--imoney-upstream). No secret here.\nIMONEY_UPSTREAM=%s\nIMONEY_STATS_PORT=%s\nIMONEY_MAX_PER_ADDRESS=%s\n' \
            "$IMONEY_UPSTREAM" "$IMONEY_STATS_PORT" "$IMONEY_MAX_PER_ADDRESS" > "$IMONEY_ENV"
        chmod 0644 "$IMONEY_ENV"
    fi
fi
if [ "$WANT_IMONEY" -eq 1 ]; then
    # First time on this machine: a miners' port already taken by another program than the
    # relay, and nothing is done. Later runs leave that to the service, whose journal says it.
    IMONEY_TAKEN=""
    for port in "$IMONEY_PORT" "$IMONEY_SOLO"; do
        [ "$port" != 0 ] || continue
        # A solo port added later there is looked at even where the relay is already installed.
        if { [ ! -e "$IMONEY_UNIT" ] || [ "$port" != "$IMONEY_KEPT_PORT" ]; } && command -v ss >/dev/null \
            && [ -n "$(ss -H -ltnp "sport = :$port" 2>/dev/null | grep -v '"xtrapool-relay"')" ]; then IMONEY_TAKEN="$port"; fi
    done
    if [ -n "$IMONEY_TAKEN" ]; then
        WANT_IMONEY=0
        info "ATTENTION : Internet Money : port $IMONEY_TAKEN déjà utilisé sur cette machine par un autre programme (ss -ltnp) ; rien n'est fait."
        info "            Changer le port de la pool (install-pool.sh --pplns-port, --solo-port), puis relancer ce script."
    elif ! command -v cargo >/dev/null; then
        WANT_IMONEY=0
        info "ATTENTION : Internet Money : cargo absent (installation faite avec --binary) : xtrapool-relay ne peut pas être compilé ; rien n'est servi."
    elif ! (cd "$REPO/xtrapool-relay" && cargo build --release --locked --quiet); then
        WANT_IMONEY=0
        info "ATTENTION : Internet Money : compilation de xtrapool-relay en échec ; rien n'est servi."
    fi
fi
if [ "$WANT_IMONEY" -eq 1 ]; then
    if cmp -s "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$IMONEY_RELAY_BIN"; then
        info "Internet Money : déjà à jour : $IMONEY_RELAY_BIN"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-relay/target/release/xtrapool-relay" "$IMONEY_RELAY_BIN.new"
        mv -f "$IMONEY_RELAY_BIN.new" "$IMONEY_RELAY_BIN"
        info "Internet Money : installé : $IMONEY_RELAY_BIN"
    fi
    id xtrapool-relay >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-relay; info "compte xtrapool-relay créé"; }
    # One socket serves IPv4 and IPv6 where this machine has IPv6 and lets it (the default).
    IMONEY_LISTEN="0.0.0.0"
    if [ -s /proc/net/if_inet6 ] && [ "$(cat /proc/sys/net/ipv6/bindv6only 2>/dev/null || echo 1)" = 0 ]; then IMONEY_LISTEN="[::]"; fi
    # The project's miner asks for each job on a new connection (one a minute at least, one
    # more at each new block), and closes the one before once it has it: the count of new
    # connections a minute follows the count of connections held.
    IMONEY_NEW_PER_MINUTE=$((IMONEY_MAX_PER_ADDRESS * 4))
    [ "$IMONEY_NEW_PER_MINUTE" -ge 120 ] || IMONEY_NEW_PER_MINUTE=120
    IMONEY_ROUTES="--route $IMONEY_LISTEN:$IMONEY_PORT=$IMONEY_UPSTREAM:$IMONEY_PORT"
    [ "$IMONEY_SOLO" = 0 ] || IMONEY_ROUTES="$IMONEY_ROUTES --route $IMONEY_LISTEN:$IMONEY_SOLO=$IMONEY_UPSTREAM:$IMONEY_SOLO"
    IMONEY_OPTIONS="$IMONEY_ROUTES --max-per-address $IMONEY_MAX_PER_ADDRESS --new-per-minute $IMONEY_NEW_PER_MINUTE"
    # shellcheck disable=SC2086
    "$IMONEY_RELAY_BIN" --check $IMONEY_OPTIONS >/dev/null || die "Internet Money : options du relais refusées par xtrapool-relay : $IMONEY_OPTIONS"
    install -d -m 0755 -o root -g root /etc/xtrapool
    {
        printf '# Written by install.sh (--imoney-upstream, --imoney-stats-port, --imoney-max-per-address). No secret here.\n'
        printf 'IMONEY_UPSTREAM=%s\nIMONEY_STATS_PORT=%s\nIMONEY_MAX_PER_ADDRESS=%s\n' "$IMONEY_UPSTREAM" "$IMONEY_STATS_PORT" "$IMONEY_MAX_PER_ADDRESS"
        printf '# What the pool itself said at the last run that reached it: the ports of its miners (solo: 0 = not offered).\n'
        printf 'IMONEY_PORT=%s\nIMONEY_SOLO_PORT=%s\n' "$IMONEY_PORT" "$IMONEY_SOLO"
        printf '# Read by xtrapool-relay-imoney.service.\n'
        printf 'IMONEY_RELAY_OPTIONS="%s"\n' "$IMONEY_OPTIONS"
    } > "$IMONEY_ENV.tmp"
    chmod 0644 "$IMONEY_ENV.tmp"; mv -f "$IMONEY_ENV.tmp" "$IMONEY_ENV"
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-relay-imoney.service" "$IMONEY_UNIT"
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-relay-imoney
        systemctl restart xtrapool-relay-imoney || true
        sleep 1
        if systemctl is-active --quiet xtrapool-relay-imoney; then
            info "Internet Money : service xtrapool-relay-imoney démarré : port $IMONEY_PORT$([ "$IMONEY_SOLO" = 0 ] || printf ' et %s' "$IMONEY_SOLO") relayé vers $IMONEY_UPSTREAM, $IMONEY_MAX_PER_ADDRESS connexions au plus par adresse"
        else
            info "ATTENTION : Internet Money : le service xtrapool-relay-imoney ne démarre pas. Dernières lignes de son journal :"
            journalctl -u xtrapool-relay-imoney -n 10 --no-pager 2>&1 | sed 's/^/      /'
        fi
    else
        info "Internet Money : systemd inactif : relais des mineurs non démarré ($IMONEY_UNIT)"
    fi

    # The relay of the site, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    if [ "$IMONEY_NO_SITE" -eq 1 ]; then
        rm -f "$IMONEY_SITE"
        info "ATTENTION : Internet Money : les mineurs sont servis, mais le site n'affiche pas Internet Money (voir plus haut, nginx)."
    else
    [ ! -e "$IMONEY_SITE" ] || cp -p "$IMONEY_SITE" "$IMONEY_SITE.previous~"
    XP_UPSTREAM="$IMONEY_UPSTREAM:$IMONEY_STATS_PORT" python3 - "$HERE/nginx/locations/imoney.conf" "$IMONEY_SITE" <<'PY'
import os, sys
site = open(sys.argv[1]).read()
assert site.count("http://192.0.2.1:8662") == 2, "upstream lines of locations/imoney.conf"
with open(sys.argv[2], "w") as out:
    out.write(site.replace("http://192.0.2.1:8662", "http://%s" % os.environ["XP_UPSTREAM"]))
os.chmod(sys.argv[2], 0o644)
PY
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$IMONEY_SITE.previous~"
        imoney_list "$IMONEY_PORT" "$IMONEY_SOLO" "${IMONEY_NETWORK:--}"
        info "Internet Money : affichée sur le site (/imoney/stats, /imoney/miner/ADRESSE)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        fizzy_restore "$IMONEY_SITE"
        if [ -e "$IMONEY_SITE" ]; then
            imoney_list "$IMONEY_PORT" "$IMONEY_SOLO" "${IMONEY_NETWORK:--}"
            info "ATTENTION : nginx refuse le nouveau relais du site pour Internet Money ; celui d'avant est remis."
        else
            info "ATTENTION : nginx refuse le relais du site pour Internet Money ; il est retiré. Les mineurs sont servis, le site n'affiche pas Internet Money."
        fi
    fi
    fi
    # The firewall of this machine refuses what is not opened. Opening a TCP port changes
    # nothing for the other services; an existing rule is left as it is.
    for port in "$IMONEY_PORT" "$IMONEY_SOLO"; do
        [ "$port" != 0 ] || continue
        if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
            if ufw allow "$port/tcp" comment 'XtraPool Internet Money' >/dev/null 2>&1; then
                info "Internet Money : port $port/tcp ouvert dans ufw"
            else
                info "ATTENTION : ufw a refusé la règle ; à passer à la main : ufw allow $port/tcp comment 'XtraPool Internet Money'"
            fi
        else
            info "Internet Money : ufw absent ou inactif ; si un autre pare-feu protège cette machine, y ouvrir le port $port (tcp)"
        fi
    done
    # One miner's first line, through the relay of this machine, the tunnel and the gateway,
    # to the pool: the whole path a miner takes from here on. It only subscribes, without
    # an address: the pool answers with its network, and counts nothing.
    for port in "$IMONEY_PORT" "$IMONEY_SOLO"; do
        [ "$port" != 0 ] && [ "$IMONEY_NOTE" != unreachable ] || continue
        if command -v ss >/dev/null && [ -z "$(ss -H -ltn "sport = :$port" 2>/dev/null)" ]; then
            [ "$HAVE_SYSTEMD" -eq 0 ] || info "ATTENTION : Internet Money : port $port : rien n'écoute sur cette machine ; mineurs non servis."
        else
            IMONEY_FIRST="$(python3 - "$port" <<'PY' 2>/dev/null || true
import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=5) as s:
    s.settimeout(8)
    s.sendall(b'{"id":1,"method":"mining.subscribe","params":["xtrapool-check"]}\n')
    answer = b""
    while b"\n" not in answer and len(answer) < 65536:
        chunk = s.recv(4096)
        if not chunk:
            break
        answer += chunk
line = answer.split(b"\n")[0]
print("pool" if b"mining.notify" in line and b"genesis_hash" in line else "other" if line else "")
PY
)"
            case "$IMONEY_FIRST" in
                pool)  info "Internet Money : port $port : la pool répond à un mineur par le relais" ;;
                other) info "ATTENTION : Internet Money : port $port : réponse inattendue de la pool par le relais (là-bas : imnctl log pool 30)." ;;
                *)     info "ATTENTION : Internet Money : port $port : pas de réponse de la pool par le relais (journalctl -u xtrapool-relay-imoney)."
                       info "            Vérifier le couple « $IMONEY_UPSTREAM . $port » dans la liste de la passerelle." ;;
            esac
        fi
    done
else
    imoney_off
    [ "$NO_IMONEY" -eq 0 ] || info "Internet Money : la règle du pare-feu, s'il y en a une, reste à retirer (ufw status numbered, puis ufw delete NUMÉRO)"
fi

# One list for the website, from the pools that ended up served; empty where there is none.
python3 - /var/www/xtrapool/external.json "$EXT_PARTS" <<'PY'
import json, os, sys
parts = sys.argv[2]
pools = [json.load(open(os.path.join(parts, name))) for name in sorted(os.listdir(parts)) if name.endswith(".json")]
tmp = sys.argv[1] + ".tmp"
with open(tmp, "w") as out:
    if pools:
        json.dump({"pools": pools}, out, indent=1)
        out.write("\n")
    else:
        out.write('{"pools":[]}\n')
os.chmod(tmp, 0o644)
os.replace(tmp, sys.argv[1])
PY
rm -rf "$EXT_PARTS"

# The public API: every coin in one format, read-only (xtrapool-api, 127.0.0.1:4103), and
# the header that lets pages of other sites read the read-only routes. The service reads
# what the pool's programs already publish on this machine and nothing else; a failure
# here leaves the site and the pools as they are.
say "API publique (xtrapool-api)"
API_RELAY="$LOCATIONS/api-v1.conf"
API_SETTINGS=/etc/xtrapool/api.json
api_off() {
    [ ! -e "$API_RELAY" ] || { rm -f "$API_RELAY"; info "retiré : $API_RELAY"; }
    if [ "$HAVE_SYSTEMD" -eq 1 ] && [ -e /etc/systemd/system/xtrapool-api.service ]; then
        systemctl disable --now --quiet xtrapool-api 2>/dev/null || true
    fi
}
install -d -m 0755 -o root -g root /etc/xtrapool
# Where each document of a pool beside Miningcore is read on this machine: the very
# addresses its relay of $LOCATIONS uses. No secret in this file. Written at every run,
# also where the public API is not served: the administration service reads it too, to
# show those pools.
XP_LTR_STATS="$([ "$WANT_LATARIS" -eq 1 ] && echo "${LTR_STATS_PORT:-}" || true)" \
XP_FIZZY="$([ "$WANT_FIZZY" -eq 1 ] && echo "${FIZZY_UPSTREAM:-}" || true)" \
XP_CANARY="$([ "$WANT_CANARY" -eq 1 ] && [ -e "$CANARY_SITE" ] && echo "$CANARY_UPSTREAM:$CANARY_STATS_PORT" || true)" \
XP_SHEAR="$([ "$WANT_SHEAR" -eq 1 ] && [ -e "$SHEAR_SITE" ] && echo "$SHEAR_UPSTREAM:$SHEAR_STATS_PORT" || true)" \
XP_NOSTRA="$([ "$WANT_NOSTRA" -eq 1 ] && [ -e "$NOSTRA_SITE" ] && echo "$NOSTRA_UPSTREAM:$NOSTRA_STATS_PORT" || true)" \
XP_COVENANT="$([ "$WANT_COVENANT" -eq 1 ] && [ -e "$COVENANT_SITE" ] && echo "$COVENANT_UPSTREAM:$COVENANT_STATS_PORT" || true)" \
XP_IMONEY="$([ "$WANT_IMONEY" -eq 1 ] && [ -e "$IMONEY_SITE" ] && echo "$IMONEY_UPSTREAM:$IMONEY_STATS_PORT" || true)" \
python3 - "$API_SETTINGS" <<'PY'
import json, os, sys
sources = {}
ltr, fizzy, canary = os.environ["XP_LTR_STATS"], os.environ["XP_FIZZY"], os.environ["XP_CANARY"]
shear, nostra, covenant = os.environ["XP_SHEAR"], os.environ["XP_NOSTRA"], os.environ["XP_COVENANT"]
if covenant:
    sources["/covenant/stats"] = {"url": "http://%s/pool/stats" % covenant}
imoney = os.environ["XP_IMONEY"]
if imoney:
    sources["/imoney/stats"] = {"url": "http://%s/pool/stats" % imoney}
if nostra:
    sources["/nostra/stats"] = {"url": "http://%s/pool/stats" % nostra}
if canary:
    sources["/canary/stats"] = {"url": "http://%s/pool/stats" % canary}
if shear:
    sources["/shear/stats"] = {"url": "http://%s/pool/stats" % shear}
if ltr:
    # ltr-pool only answers to the name "localhost".
    sources["/lataris/stats"] = {"url": "http://127.0.0.1:%s/stats" % ltr, "host": "localhost"}
    sources["/lataris/pool"] = {"url": "http://127.0.0.1:4102/pool"}
if fizzy:
    sources["/fizzy/stats"] = {"url": "http://%s/pool/stats" % fizzy}
    sources["/fizzy/node"] = {"url": "http://%s/node/info" % fizzy}
settings = {
    "listen": "127.0.0.1:4103",
    "miningcore": "http://127.0.0.1:4000",
    "site_file": "/var/lib/xtrapool-admin/public/site.json",
    "external_file": "/var/www/xtrapool/external.json",
    "sources": sources,
}
tmp = sys.argv[1] + ".tmp"
with open(tmp, "w") as out:
    json.dump(settings, out, indent=1)
    out.write("\n")
os.chmod(tmp, 0o644)
os.replace(tmp, sys.argv[1])
PY
if [ "$NO_PUBLIC_API" -eq 1 ]; then
    api_off
    info "API publique non servie (--no-public-api) ; les routes de lecture ne sont pas ouvertes aux pages d'autres sites"
elif [ "$WANT_API" -eq 0 ]; then
    api_off
elif ! command -v cargo >/dev/null; then
    api_off
    info "cargo absent (installation faite avec --binary) : API publique non servie"
elif ! (cd "$REPO/xtrapool-api" && cargo build --release --quiet); then
    api_off
    info "ATTENTION : compilation de xtrapool-api en échec ; API publique non servie"
else
    if cmp -s "$REPO/xtrapool-api/target/release/xtrapool-api" /usr/local/bin/xtrapool-api; then
        info "déjà à jour : /usr/local/bin/xtrapool-api"
    else
        install -m 0755 -o root -g root "$REPO/xtrapool-api/target/release/xtrapool-api" /usr/local/bin/xtrapool-api
        info "installé : /usr/local/bin/xtrapool-api"
    fi
    id xtrapool-api >/dev/null 2>&1 || { useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin xtrapool-api; info "compte xtrapool-api créé"; }
    install -m 0644 -o root -g root "$HERE/systemd/xtrapool-api.service" /etc/systemd/system/xtrapool-api.service
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        systemctl daemon-reload
        systemctl enable --quiet xtrapool-api
        systemctl restart xtrapool-api || true
    fi
    API_READY=0
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        if curl -s -o /dev/null --max-time 2 http://127.0.0.1:4103/api/v1; then API_READY=1; break; fi
        sleep 1
    done
    if [ "$API_READY" -eq 1 ]; then
        info "service xtrapool-api démarré, il répond (127.0.0.1:4103)"
    else
        info "ATTENTION : le service xtrapool-api ne répond pas ; son relais est posé quand même (502 d'ici là)."
        [ "$HAVE_SYSTEMD" -eq 0 ] || journalctl -u xtrapool-api -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi

    # The relay, kept only if nginx accepts it.
    install -d -m 0755 -o root -g root "$LOCATIONS"
    [ ! -e "$API_RELAY" ] || cp -p "$API_RELAY" "$API_RELAY.previous~"
    install -m 0644 -o root -g root "$HERE/nginx/locations/api-v1.conf" "$API_RELAY"
    if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
        rm -f "$API_RELAY.previous~"
        info "relais posé : /api/v1/ (liste : /api/v1/pools)"
    else
        cat /tmp/xtrapool-nginx-test.log >&2
        if [ -e "$API_RELAY.previous~" ]; then mv "$API_RELAY.previous~" "$API_RELAY"; else rm -f "$API_RELAY"; fi
        info "ATTENTION : nginx refuse le relais de l'API publique ; il est retiré (ou celui d'avant est remis)."
    fi
fi

# The two routes of Miningcore's own API, in a configuration written before this version:
# one line each, so that they send the headers of $PUBLIC_HEADERS like the other read-only
# routes. Added once; the previous file is put back if nginx refuses the result.
if [ -s "$PUBLIC_HEADERS" ] && [ "$(grep -cF "$PUBLIC_HEADERS_LINE" "$SITE")" -lt 2 ]; then
    cp -p "$SITE" "$SITE.before-public-headers"
    if XP_LINE="$PUBLIC_HEADERS_LINE" python3 - "$SITE" <<'PY'
import os, sys
path = sys.argv[1]
text = open(path).read()
line = os.environ["XP_LINE"] + "\n"
anchors = ['        proxy_cache_key "xtrapool-pools";\n', "        proxy_cache_key $request_uri;\n"]
if line in text or any(text.count(anchor) != 1 for anchor in anchors):
    sys.exit(1)
for anchor in anchors:
    text = text.replace(anchor, anchor + line)
open(path, "w").write(text)
PY
    then
        if nginx -t 2>/tmp/xtrapool-nginx-test.log; then
            info "$SITE : en-têtes des routes de lecture de l'API de Miningcore (ancien fichier : $SITE.before-public-headers)"
        else
            mv "$SITE.before-public-headers" "$SITE"
            cat /tmp/xtrapool-nginx-test.log >&2
            info "ATTENTION : nginx refuse les lignes ajoutées ; $SITE remis comme avant. Les routes /api/pools… ne sont pas ouvertes aux pages d'autres sites."
        fi
    else
        rm -f "$SITE.before-public-headers"
        info "ATTENTION : repères introuvables dans $SITE (fichier modifié à la main ?) ; il n'est pas touché. Les routes /api/pools… ne sont pas ouvertes aux pages d'autres sites."
    fi
fi

# Never reload a configuration nginx refuses: the one in memory keeps serving.
nginx -t 2>/tmp/xtrapool-nginx-test.log || { cat /tmp/xtrapool-nginx-test.log >&2; die "nginx refuse sa configuration ; rien n'a été rechargé, le site en place continue de répondre."; }

if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl reload nginx 2>/dev/null || systemctl restart nginx
    info "nginx rechargé"
elif pgrep -x nginx >/dev/null; then
    nginx -s reload 2>/dev/null; info "nginx rechargé"
else
    info "nginx n'est pas démarré sur cette machine"
fi

say "Service et droit de redémarrage"
install -m 0644 -o root -g root "$HERE/systemd/xtrapool-admin.service" /etc/systemd/system/xtrapool-admin.service
install -d -m 0755 /etc/polkit-1/rules.d
install -m 0644 -o root -g root "$HERE/polkit/50-xtrapool-admin.rules" /etc/polkit-1/rules.d/50-xtrapool-admin.rules
info "unité systemd et règle polkit installées"
# Asks polkit itself, for a process of the service account, the question systemd will ask
# when the administration page restarts Miningcore. Nothing is restarted by this check.
if command -v pkcheck >/dev/null; then
    setpriv --reuid xtrapool-admin --regid xtrapool-admin --init-groups sleep 5 &
    PROBE=$!
    sleep 0.5
    if pkcheck --action-id org.freedesktop.systemd1.manage-units --process "$PROBE" \
               --detail unit miningcore.service --detail verb restart >/dev/null 2>&1; then
        info "droit de redémarrer Miningcore depuis l'administration : vérifié auprès de polkit"
    else
        info "ATTENTION : polkit n'accorde pas au compte xtrapool-admin le redémarrage de Miningcore ;"
        info "            l'ajout d'une monnaie échouera (journalctl -u polkit)"
    fi
    kill "$PROBE" 2>/dev/null || true
    wait "$PROBE" 2>/dev/null || true
else
    info "ATTENTION : polkit n'est pas installé (paquet polkitd) : l'administration ne pourra pas"
    info "            redémarrer Miningcore, et l'ajout d'une monnaie échouera"
fi
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet xtrapool-admin
    # Restarted at every run so that an updated program is the one that runs. Only the
    # administrator's session is lost; Miningcore and the miners are not touched.
    systemctl restart xtrapool-admin || true
    LISTEN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("listen") or "")' "$SETTINGS" 2>/dev/null || true)"
    [ -n "$LISTEN" ] || LISTEN=127.0.0.1:4100
    STARTED=0
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        if curl -s -o /dev/null --max-time 2 "http://$LISTEN/admin/healthz"; then STARTED=1; break; fi
        sleep 1
    done
    if [ "$STARTED" -eq 1 ]; then
        info "service xtrapool-admin démarré, il répond"
    else
        info "ATTENTION : le service xtrapool-admin ne répond pas. Dernières lignes de son journal :"
        journalctl -u xtrapool-admin -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi
else
    info "systemd inactif : service non démarré"
fi

say "Terminé"
[ "$UPDATE" -eq 0 ] || info "Mise à jour faite. Miningcore lui-même n'a pas été touché."
info "Site           : https://$HOST/"
info "Administration : https://$HOST/admin/"
if [ "$UPDATE" -eq 0 ] && [ ${#ADMIN_ALLOW[@]} -eq 0 ] && ! grep -q '^[[:space:]]*allow [0-9]' "$SITE" 2>/dev/null; then
    info "                 joignable seulement depuis ce serveur (aucun --admin-allow donné)"
fi
if [ -n "$BEHIND_PROXY" ] && grep -q "listen 127.0.0.1:$BEHIND_PROXY;" "$SITE" 2>/dev/null; then
    info "nginx écoute sur 127.0.0.1:$BEHIND_PROXY, derrière le proxy frontal. À ajouter à sa"
    info "configuration ; pour Caddy, dans son Caddyfile ou dans un fichier qu'il importe,"
    info "puis « systemctl reload caddy » :"
    info ""
    info "    $HOST {"
    info "        reverse_proxy 127.0.0.1:$BEHIND_PROXY"
    info "    }"
    info ""
    info "Contrôle à faire ensuite depuis une adresse qui n'est PAS autorisée pour /admin/ :"
    info "    curl -s -o /dev/null -w '%{http_code}\\n' https://$HOST/admin/      (attendu : 403)"
fi
if [ "$UPDATE" -eq 0 ]; then
    info "Reste à faire :"
    [ -e "$REFERENCE" ] || info " - écrire la configuration de référence de Miningcore dans $REFERENCE"
    info " - installer le nœud de chaque monnaie, sur cette machine ou une autre"
    info " - ouvrir l'administration et utiliser « Ajouter une monnaie » : aucun fichier à modifier"
fi
