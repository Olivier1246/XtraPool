#!/usr/bin/env bash
# Nostra (N) pool for XtraPool: on the machine of the node (install-node.sh must have been
# run there first).
#
# The Nostra project ships no pool server. This one, xtrapool-nostra, was written for
# XtraPool, in JavaScript like Nostra itself (Node.js 22, no other dependency). Its source
# is carried at the end of this script (a copy of the folder "pool", put there by
# pool/pack.sh): this file is all there is to copy to the machine. It runs beside the node,
# asks it for work through its local API, checks every share with Nostra's own code, keeps
# the register of what is owed (PPLNS and solo) and pays from its own wallet with Nostra's
# own wallet command. The key never leaves this machine: the pool server (VPS) only relays
# the miners' ports to it.
#
# What it installs:
#   /opt/nostra-pool/app             a copy of the Nostra release the node runs, owned by
#                                    root: the pool never runs a file the node's account
#                                    can change. Run this script again after update-node.sh
#   /opt/nostra-pool/pool            the pool's source, owned by root (pool.mjs, ledger.mjs,
#                                    and register.mjs to read or correct the register)
#   account "nostra-pool"            runs the pool; in /var/lib/nostra-pool: the register
#                                    (state.json), the pool's wallet (wallet.json) and the
#                                    wallet's own list of payments sent
#   /etc/nostra/pool.env             the settings
#   /etc/nostra/pool.pass            the wallet password (mode 0600, root only): the pool
#                                    needs it to pay
#   /usr/local/lib/nostra/run-pool   the launcher: reads the password as root, then hands
#                                    over to the account "nostra-pool"
#   nostra-pool.service              the pool: PPLNS port, solo port, read-only figures
#
# Run again, it keeps the settings and the wallet in place and changes only what is asked.
#
# Usage (as root):   ./install-pool.sh

set -euo pipefail
GIVEN_PASSWORD="${NOSTRA_POOL_WALLET_PASSWORD:-}"
unset NOSTRA_POOL_WALLET_PASSWORD
CALLER_NODE="$(command -v node 2>/dev/null || true)"
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
ARCHIVE_MARK='#__XTRAPOOL_NOSTRA_POOL_SOURCE__'
POOL_FILES="pool.mjs ledger.mjs ledger.test.mjs register.mjs"
NODE_USER=nostra
NODE_APP="/home/$NODE_USER/nostra/app"
BASE=/opt/nostra-pool
APP="$BASE/app"
POOL_SRC="$BASE/pool"
LIBEXEC=/usr/local/lib/nostra
ETC=/etc/nostra
ENV_FILE="$ETC/pool.env"
PASS_FILE="$ETC/pool.pass"
POOL_USER=nostra-pool
POOL_HOME=/var/lib/nostra-pool
WALLET="$POOL_HOME/wallet.json"

usage() {
    cat <<'EOF2'
Usage: install-pool.sh [options]          (as root)

  --listen ADDRESS      Address of this machine the pool listens on (default: its first
                        address). The miners arrive there through the gateway
  --pplns-port PORT     Port of the PPLNS miners (default 3349); 0 = no PPLNS
  --solo-port PORT      Port of the solo miners (default 3350); 0 = no solo
  --stats-port PORT     Read-only figures in JSON, for the site (default 8660)
  --fee PERCENT         Pool fee (default 1)
  --min-payout N        A balance is paid from this amount (default 1)
  --confirmations N     Blocks, the found one counted, before a block is credited
                        (default 31; the chain allows nothing under 20)
  --gateway ADDRESS     The only machine allowed to reach these ports when ufw is active
                        (default 192.168.0.38)
  --proxy-protocol      Every miner connection starts with a PROXY line (to be set only
                        when the relay of the pool server sends one)
  --no-proxy-protocol   Back to plain connections
  --new-password        Ask the wallet password again and rewrite its file
  --network NAME        mainnet (default), testnet or local: the network of the node
  --api-port PORT       The node's local API (default 4210)
  -h, --help            This help

An option that is not given keeps the value already in place.
The wallet password is asked on the terminal, or read from NOSTRA_POOL_WALLET_PASSWORD.
EOF2
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

# Settings already in place, then the defaults, then the options.
LISTEN=""; PPLNS_PORT=3349; SOLO_PORT=3350; STATS_PORT=8660; FEE=1; MIN_PAYOUT=1
CONFIRMATIONS=31; GATEWAY=192.168.0.38; PROXY_PROTOCOL=0; NETWORK=mainnet; API_PORT=4210
if [ -f "$ENV_FILE" ]; then
    while IFS='=' read -r key value; do
        case "$key" in
            LISTEN|PPLNS_PORT|SOLO_PORT|STATS_PORT|FEE|MIN_PAYOUT|CONFIRMATIONS|GATEWAY|PROXY_PROTOCOL|NETWORK|API_PORT)
                [[ "$value" =~ ^[0-9A-Za-z.]*$ ]] && printf -v "$key" '%s' "$value" ;;
        esac
    done < "$ENV_FILE"
fi
NEW_PASSWORD=0
while [ $# -gt 0 ]; do
    case "$1" in
        --listen)             LISTEN="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --pplns-port)         PPLNS_PORT="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --solo-port)          SOLO_PORT="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --stats-port)         STATS_PORT="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --fee)                FEE="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --min-payout)         MIN_PAYOUT="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --confirmations)      CONFIRMATIONS="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --gateway)            GATEWAY="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --proxy-protocol)     PROXY_PROTOCOL=1; shift ;;
        --no-proxy-protocol)  PROXY_PROTOCOL=0; shift ;;
        --new-password)       NEW_PASSWORD=1; shift ;;
        --network)            NETWORK="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        --api-port)           API_PORT="${2:-}"; shift 2 || die "$1 : il manque la valeur de cette option (exemple : $1 VALEUR ; --help pour la liste)." ;;
        -h|--help)            usage; exit 0 ;;
        *)                    usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
is_ip()   { [[ "$1" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]]; }
is_port() { [[ "$1" =~ ^[0-9]{1,5}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ]; }
[ -n "$LISTEN" ] || LISTEN="$(hostname -I 2>/dev/null | awk '{print $1}')"
is_ip "$LISTEN" || die "--listen : une adresse IPv4 de cette machine (${LISTEN:-aucune trouvée})."
is_ip "$GATEWAY" || die "--gateway : une adresse IPv4."
[ "$PPLNS_PORT" = 0 ] || is_port "$PPLNS_PORT" || die "--pplns-port : entre 1024 et 65535, ou 0."
[ "$SOLO_PORT" = 0 ] || is_port "$SOLO_PORT" || die "--solo-port : entre 1024 et 65535, ou 0."
is_port "$STATS_PORT" || die "--stats-port : entre 1024 et 65535."
is_port "$API_PORT" || die "--api-port : entre 1024 et 65535."
[ "$PPLNS_PORT" != 0 ] || [ "$SOLO_PORT" != 0 ] || die "il faut au moins un des deux ports, PPLNS ou solo."
[ "$PPLNS_PORT" != "$SOLO_PORT" ] && [ "$PPLNS_PORT" != "$STATS_PORT" ] && [ "$SOLO_PORT" != "$STATS_PORT" ] || die "les trois ports doivent être différents."
[[ "$FEE" =~ ^[0-9]{1,2}(\.[0-9]{1,2})?$ ]] || die "--fee : un pourcentage, par exemple 1 ou 0.5."
[[ "$MIN_PAYOUT" =~ ^[0-9]{1,6}(\.[0-9]{1,8})?$ ]] && [[ "$MIN_PAYOUT" =~ ^0*[1-9]|\.[1-9] ]] || die "--min-payout : un montant en N, 0.1 au moins."
[[ "$CONFIRMATIONS" =~ ^[0-9]{2,5}$ ]] && [ "$CONFIRMATIONS" -ge 20 ] || die "--confirmations : 20 au moins (la chaîne interdit de dépenser une récompense avant 20 blocs)."
case "$NETWORK" in
    mainnet) NETWORK_ID=nostra-mainnet-1 ;;
    testnet) NETWORK_ID=nostra-testnet-1 ;;
    local)   NETWORK_ID=nostra-local ;;
    *)       die "--network : mainnet, testnet ou local." ;;
esac
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1
CHANGED=0   # 1 as soon as something the running pool uses is replaced: it is then restarted
# Puts a freshly written file in place only if it differs from the one there.
put_file() {   # $1: the new file, $2: its place, $3: mode
    chmod "$3" "$1"
    if cmp -s "$1" "$2"; then rm -f "$1"; return 1; fi
    mv -f "$1" "$2"; CHANGED=1
}

for tool in runuser setpriv install sha256sum curl tar gzip base64 mktemp cmp; do
    command -v "$tool" >/dev/null || die "outil absent : $tool."
done
[ -f "$NODE_APP/chain/wallet.js" ] && [ -f "$NODE_APP/chain/randomx.js" ] && [ -f "$NODE_APP/package.json" ] \
    || die "Nostra n'est pas installé dans $NODE_APP : lancer d'abord install-node.sh sur cette machine."
# Node.js: the one the node's service runs with (install-node.sh writes its folder first
# in the unit's PATH), else the usual places, else the caller's.
NODE_BIN=""
UNIT_DIR=""
[ ! -f /etc/systemd/system/nostra.service ] || UNIT_DIR="$(sed -n 's/^Environment=PATH=\([^:]*\).*/\1/p' /etc/systemd/system/nostra.service | head -n 1)"
for candidate in ${UNIT_DIR:+"$UNIT_DIR/node"} /usr/bin/node /usr/local/bin/node "$CALLER_NODE"; do
    [ -n "$candidate" ] && [ -x "$candidate" ] || continue
    NODE_BIN="$(readlink -f "$candidate")"
    break
done
[ -n "$NODE_BIN" ] || die "Node.js absent : il est installé par install-node.sh."
NODE_MAJOR="$("$NODE_BIN" -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)"
[ "$NODE_MAJOR" -ge 22 ] 2>/dev/null || die "Node.js $("$NODE_BIN" --version 2>/dev/null) ($NODE_BIN) : il faut la version 22 ou plus."

# The pool's source, carried at the end of this script.
UNPACKED="$(mktemp -d)"
trap 'rm -rf "$UNPACKED"' EXIT
grep -qx "$ARCHIVE_MARK" "$SELF" || die "ce script est incomplet (le code de la pool manque à la fin) : le recopier en entier."
WANTED_SUM="$(sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -n '2s/^#sha256 //p')"
sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -e '1,2d' -e 's/^#//' | tr -d '\r' | base64 -d > "$UNPACKED/pool.tar.gz" 2>/dev/null \
    || die "le code de la pool à la fin de ce script est abîmé : le recopier en entier."
[ -n "$WANTED_SUM" ] && [ "$(sha256sum "$UNPACKED/pool.tar.gz" | cut -c1-64)" = "$WANTED_SUM" ] \
    || die "le code de la pool à la fin de ce script est abîmé (somme de contrôle) : le recopier en entier."
PSRC="$UNPACKED/pool"
mkdir "$PSRC"
tar -xzf "$UNPACKED/pool.tar.gz" -C "$PSRC" --no-same-owner --no-same-permissions
for f in $POOL_FILES; do [ -f "$PSRC/$f" ] || die "le code de la pool est incomplet : $f manque."; done

tree_sum() { (cd "$1" && find . -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum | cut -c1-64); }
app_version() { "$NODE_BIN" -p 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")).version' "$1/package.json" 2>/dev/null || echo "?"; }
# Runs Nostra's wallet command as the pool's account. The password comes on standard
# input and goes to the wallet in its environment (NOSTRA_PASSWORD, the wallet's own way):
# it is never on a command line.
pool_wallet() {
    (cd "$POOL_HOME" && setpriv --reuid "$POOL_USER" --regid "$POOL_USER" --init-groups --inh-caps=-all \
        env -i HOME="$POOL_HOME" PATH=/usr/bin:/bin NODE_BIN="$NODE_BIN" WALLET_JS="$APP/chain/wallet.js" \
        /bin/bash -c 'IFS= read -r NOSTRA_PASSWORD || true; export NOSTRA_PASSWORD; exec "$NODE_BIN" "$WALLET_JS" "$@" </dev/null' _ "$@")
}
opens_wallet() {   # the password on standard input: a locked copy is the wallet's own check of it
    local ok=1 copy="$POOL_HOME/.password-check.json"
    rm -f "$copy"
    pool_wallet export-backup "$copy" --file "$WALLET" --network "$NETWORK" --json >/dev/null 2>&1 && ok=0
    rm -f "$copy"
    return "$ok"
}

say "Copie de Nostra pour la pool"
install -d -m 0755 -o root -g root "$BASE" "$LIBEXEC" "$ETC"
NODE_VERSION="$(app_version "$NODE_APP")"
if [ -d "$APP" ] && [ "$(tree_sum "$APP")" = "$(tree_sum "$NODE_APP")" ]; then
    info "$APP : déjà la version du nœud (Nostra $NODE_VERSION)"
else
    [ ! -d "$APP" ] || info "la copie était Nostra $(app_version "$APP") : remplacée par celle du nœud"
    rm -rf "$APP.new"
    cp -R -P "$NODE_APP" "$APP.new"
    chown -R -h root:root "$APP.new"
    chmod -R u=rwX,go=rX "$APP.new"
    rm -rf "$APP.old"
    [ ! -d "$APP" ] || mv "$APP" "$APP.old"
    mv "$APP.new" "$APP"
    rm -rf "$APP.old"
    CHANGED=1
    info "$APP : Nostra $NODE_VERSION, copie appartenant à root"
fi
RX_PROBLEM="$("$NODE_BIN" --input-type=module -e 'const { randomxProblem } = await import(process.argv[1]); console.log(randomxProblem({ hash: true }) ?? "");' "file://$APP/chain/randomx.js" 2>&1 || echo "le module RandomX de Nostra ne se charge pas")"
[ -z "$RX_PROBLEM" ] || die "RandomX ne fonctionne pas sur cette machine : $RX_PROBLEM"
info "RandomX (le module de Nostra) : fonctionne sur cette machine"

say "Code de la pool"
SAME=1
for f in $POOL_FILES; do cmp -s "$PSRC/$f" "$POOL_SRC/$f" 2>/dev/null || SAME=0; done
if [ "$SAME" -eq 1 ]; then
    info "$POOL_SRC : déjà ce code"
else
    # The pool's own tests: amounts, PPLNS split, fees, payments, the register file.
    if ! (cd "$PSRC" && "$NODE_BIN" --test --test-reporter=tap ledger.test.mjs > "$UNPACKED/tests.log" 2>&1); then
        grep -E '^not ok|^# (pass|fail)' "$UNPACKED/tests.log" | head -n 20 | sed 's/^/   /'
        die "les tests de la pool échouent. Rien n'a été installé."
    fi
    info "tests de la pool : $(sed -n 's/^# pass //p' "$UNPACKED/tests.log") réussis, $(sed -n 's/^# fail //p' "$UNPACKED/tests.log") en échec"
    "$NODE_BIN" --check "$PSRC/pool.mjs" || die "le code de la pool ne se lit pas avec ce Node.js. Rien n'a été installé."
    install -d -m 0755 -o root -g root "$POOL_SRC"
    for f in $POOL_FILES; do install -m 0644 -o root -g root "$PSRC/$f" "$POOL_SRC/$f.new"; mv -f "$POOL_SRC/$f.new" "$POOL_SRC/$f"; done
    CHANGED=1
    info "$POOL_SRC installé (xtrapool-nostra $(sed -n "s/^export const POOL_VERSION = '\(.*\)';/\1/p" "$POOL_SRC/pool.mjs"))"
fi

say "Compte et portefeuille de la pool"
if id "$POOL_USER" >/dev/null 2>&1; then
    info "compte $POOL_USER : déjà là"
else
    useradd --system --home-dir "$POOL_HOME" --shell /usr/sbin/nologin "$POOL_USER"
    info "compte $POOL_USER créé"
fi
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$POOL_HOME"
(cd "$POOL_HOME" && setpriv --reuid "$POOL_USER" --regid "$POOL_USER" --init-groups --inh-caps=-all "$NODE_BIN" --version >/dev/null 2>&1) \
    || die "le compte $POOL_USER ne peut pas lancer $NODE_BIN (dossier fermé aux autres comptes ?)."

ask_password() {   # $1: 1 = a new wallet (asked twice)
    if [ -n "$GIVEN_PASSWORD" ]; then
        PASSWORD="$GIVEN_PASSWORD"
    else
        [ -t 0 ] || die "pas de terminal pour saisir le mot de passe (ou donner NOSTRA_POOL_WALLET_PASSWORD)."
        IFS= read -r -s -p "   Mot de passe du portefeuille de la pool : " PASSWORD; printf '\n'
        if [ "$1" -eq 1 ]; then
            local again
            IFS= read -r -s -p "   Le même, une seconde fois : " again; printf '\n'
            [ "$PASSWORD" = "$again" ] || die "les deux saisies sont différentes. Rien n'a été créé."
        fi
    fi
    case "$PASSWORD" in ''|*$'\n'*|*$'\r'*) die "mot de passe vide ou avec un retour à la ligne." ;; esac
}
write_password() {
    ( umask 077; printf '%s\n' "$PASSWORD" > "$PASS_FILE.tmp" )
    chown root:root "$PASS_FILE.tmp"; chmod 0600 "$PASS_FILE.tmp"; mv -f "$PASS_FILE.tmp" "$PASS_FILE"
    CHANGED=1
}
NEW_WALLET=0
if [ ! -f "$WALLET" ]; then
    info "pas encore de portefeuille : il est créé maintenant, avec la commande de Nostra."
    info "Choisir un mot de passe de 16 caractères au moins (règle du portefeuille de Nostra)."
    ask_password 1
    [ "${#PASSWORD}" -ge 16 ] || die "mot de passe trop court : 16 caractères au moins. Rien n'a été créé."
    CREATED="$(printf '%s\n' "$PASSWORD" | pool_wallet new --file "$WALLET" --network "$NETWORK" --json 2>&1)" \
        || die "le portefeuille n'a pas été créé : $(printf '%s' "$CREATED" | tail -n 1)"
    [ -f "$WALLET" ] || die "la commande de Nostra n'a pas écrit $WALLET."
    printf '%s\n' "$PASSWORD" | opens_wallet || die "le portefeuille créé ne s'ouvre pas avec ce mot de passe."
    write_password
    NEW_WALLET=1
    info "portefeuille créé : $WALLET"
    info "mot de passe contrôlé et écrit dans $PASS_FILE (root seul, mode 0600)"
elif [ "$NEW_PASSWORD" -eq 0 ] && [ -s "$PASS_FILE" ] && opens_wallet < "$PASS_FILE"; then
    info "le mot de passe de $PASS_FILE ouvre le portefeuille : rien à faire"
else
    [ ! -s "$PASS_FILE" ] || [ "$NEW_PASSWORD" -eq 1 ] || info "$PASS_FILE n'ouvre pas le portefeuille : le saisir de nouveau."
    ask_password 0
    printf '%s\n' "$PASSWORD" | opens_wallet || die "ce mot de passe n'ouvre pas le portefeuille. Rien n'a été changé."
    write_password
    info "mot de passe contrôlé et écrit dans $PASS_FILE (root seul, mode 0600)"
fi
unset PASSWORD GIVEN_PASSWORD
POOL_ADDRESS="$(pool_wallet address --file "$WALLET" --network "$NETWORK" --json </dev/null 2>/dev/null | sed -n 's/.*"address": *"\(0x[0-9a-f]\{64\}\)".*/\1/p' | head -n 1)"
[ -n "$POOL_ADDRESS" ] || die "l'adresse du portefeuille $WALLET ne se lit pas."
info "adresse de la pool : $POOL_ADDRESS"

say "Réglages et lanceur"
cat > "$ENV_FILE.tmp" <<EOF2
# Nostra pool settings, written by install-pool.sh. Change them with its options.
LISTEN=$LISTEN
PPLNS_PORT=$PPLNS_PORT
SOLO_PORT=$SOLO_PORT
STATS_PORT=$STATS_PORT
FEE=$FEE
MIN_PAYOUT=$MIN_PAYOUT
CONFIRMATIONS=$CONFIRMATIONS
GATEWAY=$GATEWAY
PROXY_PROTOCOL=$PROXY_PROTOCOL
NETWORK=$NETWORK
API_PORT=$API_PORT
POOL_ADDRESS=$POOL_ADDRESS
EOF2
put_file "$ENV_FILE.tmp" "$ENV_FILE" 0644 || true
info "réglages : frais $FEE %, paiement dès $MIN_PAYOUT N, $CONFIRMATIONS confirmations, réseau $NETWORK"
info "ports sur $LISTEN : PPLNS $PPLNS_PORT, solo $SOLO_PORT, chiffres $STATS_PORT (0 = fermé)"

# The launcher runs as root only long enough to read the password, then becomes the pool's
# account (exec: one process, no root left). The password goes in on standard input, never
# on a command line.
cat > "$LIBEXEC/run-pool.tmp" <<EOF2
#!/bin/bash
set -u
. $ENV_FILE
ARGS=(--nostra-app $APP/chain --network "\$NETWORK" --api "\$API_PORT" --pool-address "\$POOL_ADDRESS"
      --state $POOL_HOME/state.json --stats "\$LISTEN:\$STATS_PORT" --fee "\$FEE" --min-payout "\$MIN_PAYOUT"
      --confirmations "\$CONFIRMATIONS" --wallet-file $WALLET --wallet-home $POOL_HOME --password-stdin)
[ "\$PPLNS_PORT" = 0 ] || ARGS+=(--listen-pplns "\$LISTEN:\$PPLNS_PORT")
[ "\$SOLO_PORT" = 0 ] || ARGS+=(--listen-solo "\$LISTEN:\$SOLO_PORT")
[ "\$PROXY_PROTOCOL" != 1 ] || ARGS+=(--proxy-protocol)
cd $POOL_HOME || exit 1
exec setpriv --reuid $POOL_USER --regid $POOL_USER --init-groups --inh-caps=-all \\
    env -i HOME=$POOL_HOME PATH=/usr/bin:/bin $NODE_BIN $POOL_SRC/pool.mjs "\${ARGS[@]}" \\
    < <(head -n 1 $PASS_FILE 2>/dev/null || echo)
EOF2
if put_file "$LIBEXEC/run-pool.tmp" "$LIBEXEC/run-pool" 0755; then info "lanceur écrit : $LIBEXEC/run-pool"; else info "lanceur : déjà en place"; fi

say "Service"
install -d -m 0755 /etc/systemd/system
cat > /etc/systemd/system/nostra-pool.service.tmp <<EOF2
[Unit]
Description=XtraPool Nostra pool (xtrapool-nostra)
After=network-online.target nostra.service
Wants=network-online.target nostra.service

[Service]
Type=exec
ExecStart=$LIBEXEC/run-pool
# SIGTERM goes to the pool alone: it lets a payment being sent finish, writes its
# register, then stops.
KillMode=mixed
TimeoutStopSec=90
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF2
if put_file /etc/systemd/system/nostra-pool.service.tmp /etc/systemd/system/nostra-pool.service 0644; then info "unité écrite : /etc/systemd/system/nostra-pool.service"; else info "unité : déjà en place"; fi

say "Pare-feu"
PORTS=(); [ "$PPLNS_PORT" = 0 ] || PORTS+=("$PPLNS_PORT"); [ "$SOLO_PORT" = 0 ] || PORTS+=("$SOLO_PORT"); PORTS+=("$STATS_PORT")
UFW_STATE=""; command -v ufw >/dev/null && UFW_STATE="$(ufw status 2>/dev/null || true)"
if [[ "$UFW_STATE" == "Status: active"* ]]; then
    for port in "${PORTS[@]}"; do
        ufw allow from "$GATEWAY" to any port "$port" proto tcp comment 'XtraPool Nostra - passerelle' >/dev/null
    done
    info "ufw actif : ports ${PORTS[*]} ouverts à la passerelle $GATEWAY seulement"
else
    info "ufw inactif : les ports ${PORTS[*]} sont joignables par tout le réseau local."
    info "Pour les réserver à la passerelle (autoriser d'abord votre poste pour SSH s'il y a lieu) :"
    for port in "${PORTS[@]}"; do
        info "  ufw allow from $GATEWAY to any port $port proto tcp"
    done
    info "  ufw enable"
fi

NODE_STATUS="$(curl -s -m 5 --noproxy 127.0.0.1 "http://127.0.0.1:$API_PORT/api/status" || true)"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet nostra-pool
    say "Contrôles"
    if [ "$CHANGED" -eq 0 ] && systemctl is-active --quiet nostra-pool; then
        info "rien n'a changé et la pool est en marche : elle n'est pas redémarrée"
    else
        # A payment being sent is given time to finish (TimeoutStopSec) before the pool stops.
        systemctl restart nostra-pool
        info "service nostra-pool (re)démarré"
    fi
    STATS=""
    for _ in $(seq 1 30); do
        STATS="$(curl -s -m 3 --noproxy "$LISTEN" "http://$LISTEN:$STATS_PORT/pool/stats" || true)"
        [ -z "$STATS" ] || break
        sleep 1
    done
    if [ -n "$STATS" ]; then
        # "network":null: the node has not answered yet, the pause below says so.
        if [[ "$STATS" == *"\"network\":\"$NETWORK_ID\""* ]]; then info "la pool répond : réseau $NETWORK_ID"
        elif [[ "$STATS" == *'"network":null'* ]]; then info "la pool répond"
        else info "ATTENTION : la pool ne dit pas « $NETWORK_ID »."; fi
        if [[ "$STATS" == *'"payouts":true'* ]]; then info "paiements : actifs"; else info "ATTENTION : paiements inactifs (voir le journal : journalctl -u nostra-pool)."; fi
        if [[ "$STATS" == *'"paused":null'* ]]; then
            info "le nœud donne du travail : la pool sert les mineurs"
        else
            info "ATTENTION : la pool est en pause : $(printf '%s' "$STATS" | sed -n 's/.*"paused":"\([^"]*\)".*/\1/p')"
            info "            (nœud arrêté, sans pair ou pas à jour ; elle reprend seule quand il suit le réseau)"
        fi
    else
        info "ATTENTION : la pool ne répond pas sur $LISTEN:$STATS_PORT. Dernières lignes de son journal :"
        journalctl -u nostra-pool -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi
else
    say "Contrôles"
    info "systemd inactif sur cette machine : service non démarré"
fi
if [ -z "$NODE_STATUS" ]; then
    info "ATTENTION : le nœud ne répond pas sur 127.0.0.1:$API_PORT (systemctl status nostra)."
elif [[ "$NODE_STATUS" != *"\"network\":\"$NETWORK_ID\""* ]]; then
    info "ATTENTION : le nœud n'est pas sur le réseau $NETWORK_ID."
fi

say "Terminé"
info "Suivre la pool    : journalctl -u nostra-pool -f"
info "Chiffres          : curl -s http://$LISTEN:$STATS_PORT/pool/stats"
info "Registre          : $POOL_HOME/state.json (à sauvegarder : c'est le seul compte de ce qui est dû)"
info "Lire le registre  : $NODE_BIN $POOL_SRC/register.mjs show --state $POOL_HOME/state.json"
info "Portefeuille      : $WALLET et $WALLET.sent.json (à sauvegarder aussi)"
if [ "$NEW_WALLET" -eq 1 ]; then
    info ""
    info "À FAIRE MAINTENANT : noter les 24 mots du portefeuille de la pool. Sans eux, un disque"
    info "perdu est un portefeuille perdu. La commande demande le mot de passe et les affiche :"
    info "  runuser -u $POOL_USER -- env HOME=$POOL_HOME $NODE_BIN $APP/chain/wallet.js export-backup --words --file $WALLET --network $NETWORK"
fi
info "Passerelle ($GATEWAY), une ligne par port dans la liste « noeuds » de /etc/nftables.conf :"
for port in "${PORTS[@]}"; do
    info "            $LISTEN . $port,"
done
info "Un mineur (une fois le relais du serveur de la pool en place), avec xtrapool-nostra-miner.mjs :"
[ "$PPLNS_PORT" = 0 ] || info "  node xtrapool-nostra-miner.mjs --pool xtrapool.net:$PPLNS_PORT --address 0x...     (PPLNS)"
[ "$SOLO_PORT" = 0 ] || info "  node xtrapool-nostra-miner.mjs --pool xtrapool.net:$SOLO_PORT --address 0x...     (solo)"

# Nothing below this line is run: it is the pool's source (see pool/pack.sh).
exit 0
#__XTRAPOOL_NOSTRA_POOL_SOURCE__
#sha256 38cffca9cfa2e92b13bd3f7271b039d812b49c51a3ca03b92affdbf877461ff9
#H4sIAAAAAAACA+Rba3fbNpPu5/wKxOutyFqmLr4kkavkOInbeNvYPpb75n3XTWNKgizGEsklKV/W
#1X/fZ2YAEpSdtHtOu19WOScWAXAwGDxzBZQmySyYf86/+Rs/bXx2t7f5Lz71v52tzm63/U1np9Pd
#2dra3ub2Z9tb7W9U+5v/g88iL8JMqW/+n37+7WlrkWetYRS3dHyt4mSsn7Ra6rbIwhTQ2IyTHF97
#KlT0qHKdXetMTZJMHXGP8o78prrJoqLQMbf/E60nhCrQIVJnU23HplnyWY8KlU+jNMdcNZphPC6b
#5lGsswCvRrlKYq2yRZyroc6jsQYnQo1oE7vKEx75wWcyRTi7ylWRqKjI1SwZhTO1f3IISrO7Hr2m
#1I8HZ0q1wjRq3STZ1Suer/89zx2Ox5nO85cYVYD1qQ7H4A7EaJCQR3OsC3qzgWnC7FIXQvbkeHBW
#kVVf+IQl0WlYqEyHo6n+MtXDQk0xay6jK3ZoPPOdq5uomIIzpcM8ok5+t6lAdgQ5aEj3DjIPM80j
#iaiIEPMkN7EasRTzUXaX4i1s4SnmS+b/xBRZsric8lSZnoG8xisQUBJj06+0TnPTdxnlhc6Isndy
#8vPRgOWUJ7OkqWZ6fInNhI2RzUnDu1xNsmTOr5LIQfMmnM10IQuh5mQyiUYR9m2UzOd4iyivyaDg
#cw7IxOO1AKtQY53iu45Hd2q4KNAy1jSg2y13Koqh4XhxbFFoVmLx+V5kmKc6vFLvzs5O+M3/GBwf
#KW9FDTYFl7SUGo6uO63PyfCVQU6/fRsE39I+AlNxONfn3+ZojpK4j/ZpeK3732P4y494/yYkiJLa
#xPpG0TsukEA3XwznUaHU/ZqhsdZbC4K15hoo2K9xEo80Hjq7gMft2nKFtSieJNT0Q3S5AH88Gwkm
#jwrdJPiNN0kzsPMxlp6gK8O2ZEVPtWjtLYivyJvmgSXQ+t4qSfAkmtNYda/0rR79EM20WsruNkgf
#e6NpNBt/guKPMLyxVw3PGGOv7wpwVH+DYJi4Q/Ut0JUP7uKRsEuzmKe5/CX7o21zndzEmXVaFKnb
#R89VL5TP7cSjy0R4HUazcDjTJ2FGcJpF+bw+U1Jb3+ckiuv9aVhM3RET8PvL6c9nyQk6moq6z5If
#pLH+5iKbuS+mYZbr/exyRXCLIqoN+8AIbKoofx9G8dmUREfTZDouTjCkqQSjb8MirFOS9k8Fv0Kr
#eqJvmegogTIBnMc/f/rHwengEDrSV4120AnaGCW97w723x6cor3Tebb3wPYBh0Pe82RSWnI1hI2+
#MqbNUDk6Pnpz8Gn/DHQMwU31fM+hwuaSgI/1iZ0P8dpzoW6IvD88OjgVIrsv9h5hpbShYtYI0k21
#1a0ROftw3N3ZBYlurL77TuF7bJd6dIDO058G6LxXcwgZmOmRDMVYSMNmp9FUIFfUOk0Dd7KHqrr4
#saGWdpb3+4dHmOnTjwdHB4NDmqwxGnaebXUnO9329nCyNXyxtTVudya74YvdyfNut/vsxWg07nSG
#Iz3SwxejsNsejZ8Nw1B3w8mz7ovdZ+VmDQ7/8+DTh8Ozd59+OvgXke5sfep22nFTegbvjk/PeCs/
#dXeex3sks5As+BwYgsxYTj0WYzgaJQtunEQZKMNtQ5boicWgk1nJn5hpjcfuKy9M0yZrgq/6L5Vg
#16upgkea5IzzA8By4gOUYGYTH+Pa2NtF8SUAHxtkK4NgHva//TyJJsp76iqPr+6fKKMD51DD5OZd
#mE/Vslmas1tp+IiVhWTa1QmUKoKvgcXwzmXVXqV1Aa+qwfCH12rAqX5pjKHPoz5i8cpR5CCJvcYc
#2A0vNeDk3asIih7OLhOYxemcPDWsu4kclixoWgjiG8QF8s0ua0r896t3Vb/fLydvqFfuOj2HrK96
#Vh6eadkzhB0+UyzuvfBpmKT5evx/UCSDIsP+eZ1dH1zK60s1CovRVHk6y5LML7n9KlEe21OGHD8F
#Rjzq1StlSJVT4H/6vgQ4YUNy9YaARCFBudvZYlQkmWCQUW4ZKRCgBrTRmAhiIx/+Pkw9Q5l7Y31b
#oKvtNBWLLF5pkv3O0bqfZeFdQMYYq5np+LKAgHhSAprn7J7dM4N1mV6MvlfzLZ6oFWQAOMGX+ATY
#CmE98m5pClkvy02T3seBRbtlhFxDU8XRmGL2fk06ASJSLxqXE9RlF4wRkxW6PoD1j0j58Poks3qX
#2UYaEGSa8gqPBHBAzabT31N6lms7BvHotfZeR5eHceFdtG/X72kpywu/nPRRATCthl0xLZdDKM9Z
#K5xZbTnX4Wyhc8+vsydM7dWHjhCMZkCMM7es1rBgQMqdgKhi8XuPK7eFpXAWjbEHGxslCoWSIU6i
#MsbJ84xoKLoiRmt7WmM2501ke1d/xeHexfN5ifeNDfXvta5AsP3xEf39ouV6IIvRLAH/dtlmaa7N
#rc04h2paZXlpdxhpCyKAEODzfUN46biWOaiAgVlK2rn5V31KN3hDPpDl/R6KGkxmCcALpdQB+tDR
#Up12uw2+agHYLCFrU7BlecltyUwHaPUu1u9pZ9/yemBSDwfHxgz6QGE6C0faa5wBzA3V8IN8FuG5
#3VSdF/5SqfV7Igl9sNFBPqU5+zY0oskwgXly3m77yyBY7djc9pcXlhIJ+3hCTHNuSpRMXIWM0bRt
#qE7sPxoxImXKyHhjJYgcQ0ukCK/KKE2aeIpxRMnjYlbc1adx2r/HVHBm+K/nDPcRY3bK4G4KXJ7I
#+q2kK/c/gUEm9Wr95gUbfs/7dXzfae4s/fVWQHmQx2/A1zQajCk2ZfLO77+ro8V8SDaans+7H31i
#59H2l2p3Z2drx+dE/EZV5u1izezVGkW/yNnU/tu3pweDQe8EAdsFz2m04Z4X0hOOzzsfSxi0fvv1
#/PdfP663EDE1KPSQnO8BE4hDl06wZZP2v04ZSqUwGA9zSuImi3hUIN9VVJ8rqKDkJSk15G4Ydq9+
#5vJCk0zyPCz25+QpOaS+epfMxtQj6ZLp4IcfNGWpNkYzQWcjaFWlCtk2mWM0IW2jAPBNEk+iS8tH
#s0zFHtB23r5XY00Fln2jQ9W8JtQDeRPjWf2pT1/GlrBrSD/nX6PgRokVBfT9A+aLhNnnwkbAnHpu
#Li1RdkUpDUdXUDlQSmICR2NRTJ43EHxfC6WKOoFB0vi+er2YTCBAjl5qy2bKNNI8+w57qVlXf2Wh
#8AYSHiL+sjIlRTLjH9EKW7caJ1q0gqtwScyOBwnaaIpcrwc7Z0iwqXvCJuY4NrAm184lR1PTotJn
#jqVAdan5JlnMuIYlJZRwrtUwnIXIQ2GYLpEqBOW6OKntk8WkxVMVRS8Daryo1j5ljGJUBViPvpaL
#lQGPrNWtuyl3Cs6HY7VA3DO8cwo6WJtn6jAYL3SXvtiKWv2EGWgS32Z4kEbj5a/xBQF+TvUB1U52
#2+0azEV1sBDRR6wzHHslUzzQCZqiuED4TmGTUblFbAIKJFnsx072//X+4OhMnR2rN+8O3vxEu+aq
#uCckAqoEwncdUUV0/d40kiItlceWQ4+V4xPNgEJ9J4617iKXvqk5W4dnjGsaIpbi3VWYOprVip40
#aJRkGaIgzAWRU7X2wrUfNp+QCN2mF5Wy0Rc7yHnPst9XHAtQB9VIx1FGnk1NQoS2TYxK0lTSD25x
#3ofbROvN9G4l47NCpwHuHtVJ71kPQuq39zATk306PfjxcHB2cKqOjs/Uh9PDs7ODI+Wt32PWpU+b
#Vku/SOEsWTMJp19WC0sPw4X9v9K3qFW3QjNwoYFQPUzGiDOLaK6TBTn8522CN5V1lvWYGqhI8UWX
#JniiIRTvgiqJvVar030WtPGv0xONDNNoyccB0CVMtSQVMmEykrFpMu7x1AhFGlTxbSAcafx4gPjM
#DJLINy9H3asG+CAIbxZ3qW5gOBCEcCukNbXYWIPvHmA61hMYu7GlRARKMuwDcgZ9NLnzqNV/7KU8
#uoypMrU/hIMc8ENghOSZv37ziZs4EUDDOL+xeYvgTVrqzkfEZ+UZUDTjUcJmcXZvTN7xkPKLAIk5
#5vdWDCDDRKiznpfkCNGLfNlk9aVZLzjpleaeWhlH7DMQTaRWdidX/h+wIZO/CiQ5RMT3p/j6Q27c
#fKaS59JVE/Ztf3UIVtksMnZU1iyitKfixWxGeVh0OUWIiJA/1QxL+hbC0wDHDTZXQBSSi8/J0L6D
#rxhXFkZgr7SOpWGAZNI3BRXysyAW5ldEq01p5U2YjS0Vcy4mj2QuytoHQFSZVqbIRcpZAouYJrMZ
#Jpf86jqJxs5rV7rMvGrp/GVCXuk8CAJDGhHwZcL5uROx0JolJswpqLLWlcDDkgtEKlw9k0H1GkZ9
#kBnidkFstCas1uiV+MRfBgdve4wnemF5YYBCyxEHIZZ0xdRlegKITcs8mZRUoOYqqQFfFVvCPjak
#sdFkILDC99R2W3z/Iy7BIJYX5mhoGY8ZQ+CtugUKQ4wCyvrNhoMb4cA21MSnZefNCH50+wWu1QB5
#3it3qk5ZPcVe2YL+ORlv0/HR/9Ky+HAau1EntGxKuMkRV0RnlQUDbP3+UerlJjJ4qg6pvJozhIb6
#9lu7jEsd6xx0id+Vo4EVThsPN4BOH+XUQwibYj1XoBv+A9nMoxgafcI4XSFuRlCcR9EHPJgrlxxR
#0kzZTurhPWEHV45DdE8n/hKgcgsda4ezK/y1zJTmKL5kVTHTwiqxAGSn8VSx/tQOhsgqZcKDU1bZ
#ND1sb5B+k9yNlrzP66rKx9Il8kRVDDQdRblwrhGI63eSHY56/rSyXEbXvFkyy1dVRVIIqY7Vky96
#NzA9XIZABjfVt+4WS68pw7EwzUHb77+rp6YzXwxDqkd79iStWZ2pbaitrh/o/1ogjvPKJNDn11u/
#nbc3X4Sbk4/3u9vL9VZAx13ClKndSG3ki4C9JJyyACpdKkFMcQpQizDbXQ9Trw4uaEENudPA2vNY
#tz3X+KKGAx9yXr6GiLZGYLnWRGQdjaYOg6MwJvY4lL+o4TfN9HWUsHVdlexOU20986vTj9VtKl+t
#wZ3wU4I7r4rI0kY+1iksOzaR9KZfsuNaS1GFvqMl7gI40e3X9al8MECzWKid/7AxoZfxwlPX7a04
#RKeIR1B2avQOapZ1qYqTtAF1hGjB29iQOUxQ4ch1a9e3leRmeUOmqv31TInSFCN9pwrdW8GOjY6v
#tHkrwDcYwAf6x8Vr2U+1GkMZkVEJ5hcsdav7+sDrUBHObA147EneZwLslegg51o8CZ8q5vhrQ4Ep
#XcHw3HHRf2v1UnW6vvu2OXBxWsBt7vl8UoA/fILhPwxJ8P/eo7GOydtZZzlV7plj/fV7gQitG75R
#His9KoM7t24rg6qGauPrgVMVIDkhkBskm0szufo7guSS+MrJH7kMEuMJXEp0W9a12D56W3656dhy
#RLpbTspPy5K3dD2mpfJJmbnqm4HM7FE1plndXLgxNz4Igr4Tk1pGDRb67O/m4a0hU3o8R57jBBam
#tgjPedpQHV99q9q3E/6QdzPAc1cQwME7b9ljttoQ8O4OcdW7igFLAL5yMEEuxBQvsuItmmv2Sla2
#Yh7cfYA+rBrdpvqKPFk1wWLPkYpte6drzbWjbIB1PCAWvV0Yg3bDt+bDtT21dUBZ7dJfld9WxjSV
#TpPRlFOlKM8XlDU5SVamRzqGATn/2KSLGTotyrTqM9ep5MUYWh7x9zLhj0fa2h2+UVM+cKA4oJsW
#/C71VU83pO7I8zG88h/QbO7MFzChbTq9LpIrHeeUQdjv+ytvkBobU+mavQrA0AbzwIbPfK8nzKZR
#jIGjOOMsSa3m2BcNPsoJjF2s5ngMtCuDUhe7tpFW8iqwJokt0ge6wBnKhSOOZprVPUi+w5LLQbKW
#u0wTBII0eAG4VlXlDNLiYy47PYSQhoT0rXbbr+eiTy0z1eaVqt6uOV5bZDQc9dGyyXRrSrWgHktT
#MIY/48VIe15I3i1nBjzE52RlmNQrRSeoG/ZcCcIjZ4g2zNVe2TfQb8lBKIyT10FoJA8R9gu8NIWr
#h2uyqS9LeT+a52UVX64GyQ1YViB6HnA5/xHpM/yrDZBEoofmW2zME3tjbK6YZixXYxPsSJTLW45x
#CukG1Ijqswm2fELkZN8jYm42S27gwKLYOVzIFDQ9MGtgZXbIySXhvLqwJldl6d4bXzCBbazFo4Q+
#Bk0J/mIR61XUm2IIV3pK3EaQ8zx/JBJ8UN2gSL80zRSR3lAcSVia53v8INdc+KuAp23Lv+Qy+AK3
#MoUdZIGcKiZqrsN8kWmHQz0LU3H4HjjbNPPY0/HmY57CcRROHhciKBw7KQOzCKTu0lqqxw5Fq3ZS
#4y5d5Kjv1C5yFyFXhasVcg1wMzpE9Ty7fAfbhjhUIOjugNR3D+bwrbvkGywVt1QWaP8Z/ir27NY6
#eGqpbbnNR9gWJaH6jrlKbjajB9zSVfNETRG8Vcy4gfuf2fJK3sKR5NuAMXkyh0+n9cE7pU90xtdq
#QjX6ndgZ1qkZsYxK5Wg19khGEZSsgXogLAf+8jLoBzu0BfL4Epu4+6yezzwi8n4NfnYAu/GNja/5
#Diec5Yg6/xuqvisVQz79f02TVV6GTUz9ntEfVPvdQiL/rMEetVCsIJTKRGglFONowRYcOzufvlhy
#fFJeEhnQIR1fCCbjby4VO6e3gvJ5aIxpdX5rss6hxnva/Azj1pwdj5K52FE3FeaLVRe1vObhQZe9
#DlVZTUQJbDYpkSciJmMKDWdw/ev3fOOmxKAJRP3lV38kwut9NNeiX0SUtQw7fVQ8eixn11hjVRhd
#uZdWHjOqWh1qaM67zeEieBcA2TNjuyiJsSdRzNu/slQbc1cdNga3ibOgy6yxyWG9aaJ4ELIh89FT
#dRdQZdPl4YpgVa7eymFDZcg9t7InOtdavy+noRuD5h33wEqEwYeqcqVX1MgWc3izX/98/OYnVdKy
#6JGrQcO7LyMgQE9NIksqDboyXfokDeXyuX5fW99TSZgRkl00V4/T3YF0nn5BldpGCYzyCCHgxXrm
#5GTlpIpPiq3NWr3Go4tiphkSuVcPQOgXPHKCbbAjIuf7esIY5SpjfSvRpdk104YN9RELzgrYbttl
#rqXKmuy5BhX8zExufe2pabOF0Cqokc2p23XnpGiVDVJgQ6uyS5X2m9MIY8PtIxJp4w5HdLeINkQS
#cjrmReivre6RqU3iN0SqvGjJCDaNK+XoErTubI/XoR9eqrUiI0O13d4uz/qtjanRVGXJk7LKx877
#y6UYc0Gfiuuq5KDKfuLEjHgVRHKMJpNGY/9Lt40Ndowcxfbw1jStWhuSFuVy8WKi9es0d64dmxMH
#5DWRxA/m6Nfc6eULvdKb+2X2g1AH5Bh1FPVsqBFCu9ih+hUBGo5FfDWltEzwBZeSI77pYpjiol2d
#JcHx0lYxPJ37D7Td3Epmq7CpatNc6bSo3MFSIr5K5EbKSZYiOXKE/OeWyvdp+HBWZ3IvyxwMYb+Z
#ol9lApYrhxlbpXBMrJiV0sguVyMm81uVvzhmMkU+EEeAcpQUhD86Y0GDcxWnaX7WeHzl4Nze/OV3
#youlUuqvyJHqUafVPf6+V5+Q2kifa8fh/DNK+l1NdpmXIRTj0r3xbS5bVdUC++M9e0OMb7HK79LO
#V24Glr/CpIJZEAQyU2Nzk35z0BClkjFEkHvCNEKHCfDMvRife2wsI6+ZJ+7huywfq/syZinITcNb
#qbT3yHZ+r7pIAEc3454z8TtEbbakpeNrCjdP9s/e9VS5uvg6oBY+hrI/gO7Rf+Dk3fH7gwfU1NHx
#4Ox0/9PJ/mDw4fj0rQxIwzwHx2M5zkLQKiBsGkNKt7PGzDT+oqV2sd78NNpsmThtk3+RQeMfoCas
#5VRE+J/2vra7jRtLsz/7V1S87iGrXaRIvdgWZdnHTtzbnk0cnzi92V1ZI1EibXEikRoWFVmj5v72
#xXNfgAtUFSU57p6Zs/Y53RGrUCgUcHFxX597Nmb9bPgBIWfD7HTCaQfnp0NOdxolYipF2UQkJpHL
#bN+RxSC66tIO/vFDu3WNNV3M0vuwhrzWNku314hcqaenThl1R+YCWhGbna0pWc4ouWSif6LuOV6c
#jayuIxiXo0CgqMel2gQzzUFoX1MG80ASNJ7rKfbrhLJ+4Zlm2oH3mW9RxrNbsz5sUY5+SM3gkfGK
#5ZTuYa5h9Qqn8F0OIPnzheVh133GmROKyvPTyaLdej9t5U4bbnf6eZqtkNcFZtCx+QsRQNva67+x
#tEWGlcBH4tg88IYWc4VykP345z8jG15pylPn5bAkt/I0b8WBTiGzth1v2/zGtx42vRVsAOYvdoOH
#Lquea7gpvdzCDdt7GgWNvf+od8DZD+EZn4pAT3fdCJ6rkMzNZFtxXAMWHonxkpyYzZyAhgQCM9Qi
#uy/P39eE+YlJRNc57IZJU5n8jjMEad2N2NGNiRYLHxFfcoRGPGUROMRoMjIxNC07nRiWTgy5iZNg
#6zuO1LyUFnNSSgCLvIMiXMYBqaFkkSSNejADRPa+n2Xvx8dqZOFl3ewFhUG7PXs8O7+idgMsxqQ0
#rRSzAEsl5nJ9ha4VzgiEl4ydVi1a/XB6paIApffPx2ez39yLxEzbtbEmePdu5k89ewi0/K7s0AAk
#PF6UoDPeSO75goPK4Esxwev6Bnw3SZYJ5XP+Q+doePzrxTmORNeT2wX9dbsNbvEWEp/pHczoQBK9
#u5OrdBETrFyMSVYu3o1ozWBUb8zSgbwRG32FlxxGtjEK3qeHMjK5dokFqFXYSfggFDL6KA2ApIa/
#ArFEXQCaBi7R/N0qt3bPRlxahD13+vkYbCiP/rvcj5sCHk4d+w2qi+sQAANtsYO+pS+yqiqai3wf
#9+blzjCTNreXAD9YqoYUSEFpbhLYZUu4IfNTAIeY2ZmOJxSWRS4KFrWnbrE111VkdyibXaO0fcMU
#TXvjrUje7TzN35QMamHKhcR0NSZNQ5+VttBoq8FVRRysKPnR8uEv2PrFYCVuu5/N3Lv7Pf8lXkFw
#JEIeI8CJzLtG7Z7PSGLyrihxnvPyONH3iVOhxHgsiqaMlmIp3oC/IOIsvUfXQ+opBWXCfgASCKYo
#be5v5fEsgriduO/bQSF8t5jNSfAxOfyDJNUfLgd5hYTUuZ7ejuf/42XuBLDt7e2pulf8shnbx543
#18l22adcDkeeqUGBJu/pLkuJuk/y7Gg+Hv4a5/NKT2jshlK1gMStnoXJAmeDPuUZB63twJwZiMzi
#9qkiHDqB7judXRbeBBeMr4jzvBxXnpWh0JNtVqbL7GJKe2W9p7Z6FtjdWCZipM2bbCIqFFFioX5n
#B5Oxk6rfR+OPxB9AuW2/Fni0QPuCbZ1pLrXozXIiehgHkvXUaotIf+3YjZPmVQVMXj/YKaL8l2NK
#iQKXPxorElTh1XjIniW9ZkdWvfLJYsBJTkN8TcsEY8TrhrQf0hOvxghPhio566ADyI0bPXti6vez
#mQTMwPvQ6BKdZbFhycSdzjnu1CT6tfUpbBkJZMR/ooXiDS1haKr+K+RIANDQBpOpRUOSzTwIxvtf
#3YKSYCoCi3kPq1jhTZHxWrmb45t+1GLAZvAUN27VqyIzdkRuHybTSXmiZGE6KnSGCg0f0MA7OxNM
#d6q5erKLJovP/Ul1g0b5XenObNszPjWe8cjwcF74oy2dBzuIxJwTfYLnzJ1d3qIP9dNtM3C7Tmcn
#pqOEi1U2PPuTaFixrBWoM76kcpYZIQlBp1ek67D7bTKtCs1kJigEaY0gWsC2EURwH34xCg4/glKG
#DXsfkUVYL7IwkEdoeNpNBh8cRWF3UWitV7ndLkOq0kw34MpPzNlMz6lJ9Ow3a9WR/Q3Ji6UE3sq6
#Qmj+m+M105bbI0czcnyF22sTjkAmt1vMFeQL4t1fzw0rJK0vx2SWFZq2Z1I9+epzMPxiaBE9Vkyv
#fljlBZHjLQbm3kqyWM1muzHBMt55qvoNdAd5RhqWepXoD3rc0mgmGGKI7J1MYB+hqO/pzGsLXzYb
#M91+kQyyXAk3E4sXGATmoNmPuoR/033TlQGsuUqSNGNj9Z8pJkjB+nT9+PtYBT6MPESH2chJtLrL
#Sc/gjV0CXs8RNgR9YDCRx/uI5NqFRBc5ocKI9fVSPYVo4bWXY7Zb83MUfkqaQUF8Q48dzvf4MB+P
#VWMnDYNXacgmFQgCk4/QfNsC5QcLHpD8BtJ/ZpKqEaSJd5DsBnw6pGZNpnT65d3sr7LyQ3bUl0Hg
#MBoOvP/up+9dp5WTuKEARh+hiIGnM8avUslmTPCU8/nkt/HNM0Hs0CZe8ztJfqmsIcuIA/1MepMf
#Lb+xCwBIyl53+w1JbDRMvHFI+9RNy7gk9heBQsaarOvwW8ZAJMPWIVPjIYBNRhSiRhNpdiJpgPjs
#+YWjicvJ8diaSurMmEHdi3y7ZOOxGi41UoftOSzT35x3xYtDDP+8i6+0ai/6SNReo+hKBCMlNlhX
#q0lIFevfrsTgU2ZEpCwb1UZpBOqge2/gAaSgscXS+iwlec6aMiuil/wpEsdnuWDjpGmOnGM2GTxm
#btEgJxrh210Bo6pxr2LA6Zt1mB9B+xos4Fi0XhefNcWvwEipDnJNGw/zaTYb9xbPWZZ2GXUYn8/m
#hh8TZAq33h37FLnSJRYu8aVf+9cpnclY45HHklkktdmZq8wGjcm+xX8US9bJS7B42L7MfU/HHxaB
#hUc0pWT7/HlMWCttITV+E5Nob4I+Tyhq7zAiTlj9IhlA7zGrCdKAvw6ghTyKddJbrF6YFau1fzg9
#Xq5Hz+UrSXO3OuVCZEgEbFxU9MNkEz3VQDNVsQtsSWWuMGkrpC88sELy+p8/vqZkXizFUtmtxHnp
#4ay8Xk8XHKINJwwOCn8oTORIEPkgORLq5aHbEL1lDTXzX0vwNd0gEv8cQnf6TjTSFE3fmqQEShns
#ASvpEdmylYkLdVcNKsnTBkWDsy+qPGuVNYIllZZXJN3KV0zzv1+jC7KvnZDEcJF7K7lotExAl8Oa
#4IqphN6pLFYECct1GujABxmvSVKu9q5Z/SQ4rBktym6R2JUdBsFGV9jiJkCIAXmSeObVk0QCK1QE
#E8QerIT7D/ZRt3J0CA1Vzp1ojwGV5Mc32c9/eeX+/O6V327+Tc2D7gY2x7xs14fPtWiredsNawR0
#9A7EMTVhN5NoIrGGIkoJVE++QoDSlBpdkfXoxclGp7xp9l6YuWstV0TtxJvlXp2GqlbTlKwmDVQl
#32dMf4HKavTZpYkXlXOJBlUJcQ6w5q2M8N6/bM4e0M+w79sKulFQ8ECRMQiKj88QqZLBO+vwUjTw
#UaA7CEHpL2OAHlF3t0FqKUIblm5dK0kihfrzPV3jGAk0xcnQwQPz2WmL4II7JSz9rWyZdx1zkiAh
#TYXR7x2O/plAKtyf/3YxLhdpLNAK9EcSeZEyuBunC507ngAX/N6+zgL1TGiZo+FiSGxyLmEn1MFD
#sqCq84rjRyQxdbO3/YjT4RMMzxYyD44mH1s5gQbxK0bu/+azK8prZiqnwXTPL8qTNv40SJp2WMy8
#FfBDw1I4fsTEpcj0u890C0X9lSZNME/jUtIRK9pMixvWDkTQRGWyNTgkmP8XYLelRydpX5NV2K13
#Akbv+hAstkGEyA2CxhZsvWkZ4JQIVoOcBAfn4zlnCYYwSHb5FNiAB8wWBrHdPXZNFlkkNQ2qgpQG
#vnhd8V9nR3+ezdNEpJtSizyWoTwXwsMnowBBg3OgEDCVQZwqLIcr2YqvgKexrCaS+/fZW1ECR01W
#x7Mk0tydDsmFQc1jUZorp9ZLPoFjmp0Q103ZIZpLYJRUJJw7BdVPAmWASgZ37lEwNLMbabjunkYp
#dVr5Xm/ftUsel6xG1zJJZZT7yL3EYAtCtz+y2fMpZJGePLXLxehA1JGm1MaZlH9BzK7mhxh8gUq6
#rknRj5LKowx93HF/PK+kmIjrQ9EABhFC6LPd+oWVlIuBBxw1D+V5U+bvZpz6K/JSSOSAcV5HoQmi
#Z8M53IeanRVKhUA4EVvfGMleE7WzTWDLz84uyoVKS/KGA+07fMEtR2qTlKW9+d6QlRHSToq6dI+Q
#y1uXGoDQtH+eHUk2u2OV86tCeWbhj9gIvcind/vEXeBL06P0V0uu8zK3ImgbeRaIOmaMZNY4oxIy
#ofdgtLDptHkCwB1i0uwINI5NR+Bm/PuZE+2/HQKyuAiw3eYZvtYiEJXWp1ZsY4oBNdWLUKPwk4xj
#BJxNsPRrhUXXgQ1C/QVjYO99Isp6tIlSIuTiGh4vSBgLGGkyG2v/svei83+GnX/vdbYPup39636x
#sR6BvYznAeHlhkFp2k8fBoaNdawyXgsm83GCKIvRDHgdgKd3bJARYI5F+LG6kl+LujC4O84P6SAS
#fIZ+3stO1ZU1rzYkcyM6g0oDJWLdoJ8OdYSglMrdMyek6xfYLw3U2PBZW70N+1k+ZA/hfMz3HFkx
#5zgdQoMw30NK1MOqy6rLeCySfsRpRxqi5ROz3c/gCYlOEkqrjjTxKC3ZHosnjF5pNgeuJLBQF/M5
#6/YiKzXLENDa+DoULWCy+kzh2iPXAiVhJN/sBksWDw0Exu9vG2VYDHWrYu3D+D/ODAgdqUM/G3RF
#QMULCJ2ezR9n7prNEvU2F5VlFajOvoY6I1650P4/zgrZHqenP9jsF30hcDnwNn8jeevHWbgV4BKn
#gBcnUHYne5rH4z2akLiI9GmEXEzlLMUYWIZGsl+Pd/PFlBTzjh4IUd2HVZRZ228ivuZNRxrUc8Im
#ECaw8jSDPhklJQKlUy1QqsDprK2CElvN2OJCGMtKMHbtkSqHPobU1SaC3VU9GCnGq/5MXb1YAaNE
#EmduXL3mdbOBCdhekokhYCdqBIlSMQKkBaOjaD42f50+6Xb+w4eeAuWikxPXez5DrnOXBM4BosS0
#H0ag8IAmXNkAjuta1JJwEt9pQgPtRwoIW7cyu9Q+OKgiuJhVNyhv/Uf+4FcDvl/xDwTtdjQcdegW
#qiHNPbYUIjQlKHNTYTg0ZRsErG7HQQqw8UEc5gYRY+zYs8/iHooQTCGgKkOPY9m69HZ27++ER5RM
#5ztIE5gDRhSN2crGj0zjRbOx42hKJkmaRMmI3t0VzbQWVUOJgvFwbJwpUHKSuw+zNiNgxNdfeCwM
#hHVu1vb8QkAaUjlYu37KqBff8CdUlm8xm3WAYtJaPezhp3Z11J2sH+1N1ieNPi0KZspv6Niu8Bp5
#Ojrd+XSQbvhMr1IgygCOo9RfokcGVSp/cYpju6KH3pqONSe4ohi7z+Rx7SR0Eun8gwfX1Knq+sEg
#wi5O93V4pjqc0QUbFdPhhGdxktOztmcGGw91XQQXbJ1I6O7y5NFFecXxpyw0834j2bKVJD/UwlUG
#JV/aisZPVlXmKIUvCRdDWeIARZkAe4BqFasQjI6PpcI5sZ1AjQMe2KLZOR9hNUR271XJzzFywm1n
#NHTP3oQwp6n4wvKp+9pnX8B6USEux2A7oUFMYXizsDsSiWkM5h3/CU/LBOsqZmR6YqZYLB7oDI6m
#+FZAoHLcqHKXwHAqyC4Ci/PQA9BUcGYSfC0ybF9nUH4HdRY3y8rlEUEyeEbb2cpkfH+vt99dOH4P
#MIJH2O/x7SrElwTrUP0fgfbCsxve8Um04OMBz89PpzB7XBsoEJaFK2AfEUJHkdIsgyK5KRvNLqG4
#lP0eHXPTvN7HTLK0oJAYT5ffI093EwLFrwDNGuOrakcC838DIE6jMnujfMaigUBJrDa3RZWv+ByB
#NPOO6yezpJ16sEq9iQoFAAlwRwU/4IgKrs4Xp5Pfxj8r1A5nXHp9JblOmc01qkylJN3F/FTgK1HA
#UfU9dxW8m0slUKh74jgXEC9tzyUSmKhQFQFL5vroopQCW81xR6rvIvw0NiSiael06uMTlGw9K+u0
#MK/DDmrfykUZGl/LxXnx5pv1vRvetPr7UMIXr9HMKNX2G6ir2+2qH6ntUS3VS/LSTfx4OE3AW5e5
#HeFN79nsbdqDCycVY92gH1tCT+BiTOk84vwshatD8sNwctoEHhLXY5B6GO/GU8JlSU/TSPGnk5S9
#bazsRgnZmewMiKzfzqbT8fFCoFwTbFTHhdZ3kszs+ezTlZuixex4dpoH1En057Wal+OTiYQYzMen
#wyuFdjQlzwcKTOjfz+EWBgXg/tuffvxf/xsLep9S/rV3Rx4KrK6xPbAjqrFRg0ZhPKA82BDvMB+X
#EjMq4aJU8lomwzAOJ5dx1Mx4EbMNttrYPW8iI0WoGzrd7LidxsXU2KHY+BUbgkCyW9WomtmUChXv
#BteysU3Zl4vzdg9X2RG9X4F34SQrko89+MH7+ftpK8kOQLunnDzrgxHt8Zo3Ge7ST4Jg6ZEP47iM
#5NHwVdzF7MMH71XnOai2YdzyyldSvod+p0ccd7sEof3GH3Y6dLyi3/I4Blk6DdSRkxs4t4NoMoCm
#Vz41ehT0Mylfv5U+1vc99HuN/Xs301Y7lUSTclH5Es7DWa9kdJgsWXnJxbQ8mXxY0L3IqElkPz7D
#V4dt2CrkuepMuw4uzsxUe2Orrta0abFMA40BSFC09L+09bpUrHw3Yisa0In7O5W6SR+4vrsp6Z59
#odCZkALtmNc7lINPorwNfuxi5tTsMoR88+/YOMeCSibeZKSNIhi5IkVIdvQeHWdik9TKqvuJVOrF
#T/SZ6l3XUtuQ3/S8S2UGvfuXo41CTRrKsgb2mHStSklOarL6cUruTgiNq+ICm3dgoT+pRYQRVRqM
#KIbybZeEhJsrKUW2OQ1cVxCzZwlEmkzCEcGdWagz/lPRoIKqHLDWelVIsyNTkY1fwMEER7UgahBX
#jhJsudy/wGk4RwFiqu3/9mnHBnyLrVcHIdk4CSNI5BkwygH0hYtz+RMWMa6WphW0D3xsTKh+WGQe
#WUCFIE3Wz4N8ZOWigs5aohKkyZxcZdbqIX6m9rDMfGzO8XA6nF+pLEWSwsG5iAqCGWSlh0A3BxdT
#hN+1/rKGfFYT2WDAz0P5CiVeLSbmqL8EzBHpXgP63RZFjB09TPpvcQVFmGanM22Fv6NG79yFXLGM
#QgyBuvptjoUPMDqI0MyN001Bn2pweUNRBMQTHkhJKVPbx9cuI1I8EMqSatjtAOZXaAuDpCZt/BXT
#ipHGTCO9EMIekO6dRD4xH+viDohFxxKHywv8X0E5avUd4E5eEMxafQPcCQmr5cFidkBWoEG1VqIy
#n2ieBgmLkGq8Wz2g1WFXoDIw2NuRhJfpwoYIDi67yaUlOJrjKIHtPOryXwGv88gjdfKedHp2qOLl
#d3+IoaX/JDNwFKD5tDaasp4k1OxgOh6PxqP6iDO/jDqHg0r+UeOknMuk8Eec4yN8PMA5HQWFxNin
#a69JEhRcV7kJSAM3NZ9AFuc0sTrt537aEfEbWJPkQYXvWVYA7Vn9p/M4gBJZsCSf+KSWGEkdIVO7
#f+Q5CgtKasDAnQtKvvjLjRt13qbxsRTK1d/qcLZBGfrWcMK2r6Oa64Os9KQkoURCfLVHrD9E81rz
#SdmN4pWC3aX0Fj9bFaH0PsBCiyGgagbZn2EJPCi55kFp7IJ/+5stWJDXR8J5k1f4CC1LHskHl0Y+
#uOxqYwgITUeFdOOZgK5jRICadaOYFU0cTPcJ33Tz6sdtj+ta/qavEAbHhFPbArfSPVplc5PyJaNB
#eUK9eVvbtELerTHN3Wnb/wfvcl8EdlG+W2XES011/duZ6jSSe3FyO0udt0oZNPTYjvWN2rFWBFpt
#WQuNa0uZva3ImM1DIssX3rxGM9BaHUFg9JJI0Qhl2t9TZ+/XiGW+X2v3PtkKZb5uO15uxkLPr361
#4cFaYj1vsP2uspoZkEBfuwgS7d+hzHoVenJksjrmyH+e/crYaBY9DToT4ec5znUy02y1EXvgRffk
#vueU/qh4H/wZTnEPgXSSET7hrG3H104/qPwOExSZCJNo9+zBtQ1yd9T9Rq8HAX9ZSPdy3tQmSOoL
#GDIkjX1fZn9UNUHj2lYEwC+zN4V0Egkhy1haKbK3b79/8y5jVwYqQbLvp+LeYEVomX2yQO/mWOPh
#G7+mgkeGyx6p29TmJrGetT5O2bDXuZQMmAkqiJCtEJk/+R3yRMSMwuFfSYKDKBVt6po0b3lN92QG
#1qThb36Q7PHiLvMdXitJRuL0LX0WTvPQq5SWDlFwJrUiYKFpkU2rDsnEyTiNS0U1qLyiQhXZIa8o
#2w6EzqxiR1libbbeElbr+NM5yRWc6NWqlP20ulfzgEhZy1NtzQ0HN77gaIjpJgMxR1GR+UbunJDN
#jwNBDE85GxDrfenG4CDeKcEOo+XPKcuD6Im8um2KeKTfOI+eh6tsRk2c/HrXYiWyb60eK5GrO9P4
#Et8a2+ap5AwLWUliFGIeYkejdwQsXiMjz0nDbQ4LVBonWwoei7DQ1CwsHbJHU1LAOQnVvbydN5Zg
#R037+XR4qgdLnRtlGQ8X0sFZmeaKkQGahHrGhMYEeGq4KH8g0yJxF5FVuAWX5yiy6FujcNgY+z/J
#Fr8bbmIt1mEWTVcCR7Fj0VhSHBbNS4w+iNF3weDxye6v+HPFRdqusVhW0owjWudYBSkvXVWa0px3
#W+yKwhyfsbv+86InyskpnPsYUL+nQDwrIiY4ua7Gox0nhrMfHoAM2R+zjR7CyBBRwHnw4/lkNpoc
#e3B2msf9nbDHaLfCyV4hHS5CnGwRPmwUbDNCuyTS7bqvezU8PmmTX0U3YaVI9pdjQbbVi9NT40ik
#8j01T9W1WoZARQ9nNcYXlgLGSdjNnBjkVg2OO0ZkG2THTkwhIoAkRXHDjG2DqFnJBwLCRDd8NaG7
#cI0m2Qtu8SaUVu8uTR4+zFfHsBvnnRcInNykMi+vPNaodXsmvIqHE8K1AA8WIYlacAZbgYd5Wz89
#TidUIQpioQBJuuloVxcRX/K8Db25Y8AtxyvsdwZSUTEWZicowxzyZeRjj7ciWLj3TPX14ehbSIMf
#27OCOJBHEiz4x5/HmAoifK18ycXO2D/CpVjDCUK/SUNCGoyjBI6GDJcVtyVcAUIhn3QhWfWw03lw
#jTdQjrdb5hKQQLnHBKano7L3Tuw/HSfjIgWIQPnT2oNO5xpd94ttHxgsFhn+HEpxEjFYPvApuqpe
#fsadrxg+Mt4QiDeUEU7peRXfXadLRi1x/ZiCNvSR0auS4zBUlZv5ouzwXWpNdrSkL5VaHCfD8sfL
#aVurvHvbeF47eO1RB89gfIOktId2lncJjxop47l8g5j4zs9Jfx+PkH0MjajjLsH7uGd/swc8xXyn
#PrmqA9fpQFEHruBd30oKZt/YztSIaPh6P7QBa3BLhVGA4nOftut9xHiPmDf7VLX52LH2cmynwOh3
#IYqdZ4QUSE3XojmJruznNcHtQryxgUBp2KaTVT+s1enY/u+YYWc+STTSXc8f2jMPNtpv+WFqMw+I
#UzMgMlMNM0n2RuYH7YsetgTlelOsiQIjO5pEnuHkzElHdkBe5U2gUN2MulsdlpZa++kAzWOGL4Wr
#T8VaRa6/2uGH3gcEbinwNlMo3r1uHwMHQSzsYEXNJrMPWNDGsv2++36UP9dVBB1AjetwSxn3OlI1
#rWlZmENz6z+RsDNgcAQp0Yg3P0VhiTriMN0QNh0zqtPJr+NsHR5G1BVsc6GPegNA3qro9aSQgknt
#tfgCvwbDzKAmv4WIWLkZnG9BjYw6IU2zoQ++p134TWPHg1QCq9JWZgMyTdbp2FEV4XdJWi3q2s0W
#J9Haegx4Hi3/5toz+wEVNbK+E0/y0AdmCxey0YpAkkUWqflGx5auJgM+ZdotrmozQzEbevHmer/n
#LvSL7NHW1saWKA3QnVDSmPgR/aCH6C/TxDELvlhGU66KuK2J7CQThEKXATZM4V0hRXl4Z/G4AVcQ
#4Czngv+YpZgN8jXRVRpi7FbDF270WwXV2+kLwHKhNUCDCWug/n2+Gj5xLpX59Da/lm5QkDnzZ/Ob
#lxORYDyr29vbB/I/NZZLtdC0UzCN0KX/JexpRX+2iKqfGbrY4ZQkOUXiS9Lvliy+nxfVIX1PfKEz
#EcVETqTkIvf2iEa5VWRPHh1scl4P1brlz/bo875rd0n4pAzRXuAun/D4nuS+E41xjHpRGTl046+k
#KxKTgcrvgaTkAlOT/EAXckZX6uVS1lORDX8bTk4Btoy4Xbe93SY8I0Swfg7fE+Z4U6fYWrmCVwXT
#ijsdDb1w3KowVSe4MlWo7DEwrOTE/eYvtdWiUBSKq0Utzpx4JevLtUCwdW0lqLBV1XASaIkudM5K
#T+3y009tq+Bj+ZGdWlFNTEdyxfdkfnsy1856AahMBk5Zv4Es3U/fkf6QUy70gqBM3wfrSMySf3z7
#8+sf37yD3SgWQVuhupcwy1Qg8wwxPp3CbwlOabETCLbGMTU3QgejKEW8Kz6vMd6Yz1gGUdneNbs0
#2V3pNrGEHh1I4ScRlXyHrn+8hmHid3Ri//Lq+7fIErvBFULiXYgqJjWfxc7CcX7C0PJyKBfsuJex
#swdPAXwsswJ59t3rn7JYkHUya7frrtFqZX9+/f2r5OTOXnz33U+v3r0bvEWtib3ZOa3EPl5U6Vph
#62vlfFydTJGpB5jOWObP2v93jftac32t0bM5v0HkpDcv3Cb1/0RPy9pOSR464QmeWSf94ZKbIafv
#DE/paZzfNO7on3rE3NlKTbMXb1/7rjKc9fzu6jzp03qRDck+z/SMFPbFbBDcYRaknTo1E50MSQ0g
#1CxegsFbCaOgwkfWP6ER5vYhchj4Z+Qh40WInmHBJLTW6EqNM1UPwISLvA0y47ot5Ad1u/ZUZuUZ
#9Qud5u2rn74FVJ/B4cec4Jaf7j7Pddj12ZvQfOiLZVBM3mSkRX0mHg4z7SgWbbSvIzEEkUOTPMcC
#Aj2leBCRrBje2lfj9F1v9CEbeYVEqMMwoux/+VhipFsKtVvPILLUq0L/BK4Vfcs692u4jCETU0LC
#1O/aYRXPDUZrV5WLkSk4ATml5DmbLGzvYFpmyw51n4biX8MrMsTBJMkA15WSA4AYLHkq4rcbGrI4
#jP4c9YWZuJKb1jt0JDUdQa6dTM8veLTxSa8d867jRJOGBIthZjxi7aYsjVx3gJwf0DyZFMOv6Azh
#S8kpkr179e2Pb757R8+G08S1Zco2Jwo/7+WlN4fuQCAcgvIHx9F+PqEpc/qViifD+cff9vr7uITl
#/utP3/88Q+nO9uQMjlGEZwwR0cHFFZKn2OwYHKSax8xeCUpfZn1//rH0gVrC3wecaiT2KizYq6mT
#7MZlW0QCCq3hTKZn2Z5ihwEPcRCKPCz3IdSl8togNDxioQ7lNXE4WypqanYyPj2vuVWwrdxdOWkB
#nq+Iwu69bbXs4vlcSma6R7swQuM0RglWXyB1skCGi0nE5Yf30jHup3hRgiq5GiqGkctPT7kUiX8t
#dYlo6FfT49mIsjcuFh+etPJ68EV0INiLcIlXoBDVYe7a5XlNbkJ0f8fguMhE+e3KhUZtIUykmSIC
#Zng8bq+9nz9YK8gMLdFy1frxtOV0Vmi7vXVXZFKjqB54A1KnkTxHEo13z1TXake1BrrOAQvvXv/3
#n1/99AOow3Wch6uv3/ysF5u92UoiYzZtJrJac1J4NLa+JHYu7/3hH/xPIuicEPj3ewd0iEebm/Rf
#9y/57/rjR/3NP/S3+utbGxubm3T98eON3h+y3j9iAi5Aaln2h/9P/62tZRWSNWKEhyjO3jE2S63U
#IqXOSGbi6CEnIsGDhmh5uQB4aghnnIl4qfUmaNcT5HI3Y5tySTFobNDJEOnqpJ++k9F2SQnt8f/Q
#Od3LITKdjc9mwDJzHYvxOuPTpVQAdByMXadPqEpBaNoE+oIwckqR7Lo+0e07nFfzi9Mxob0kiR2D
#e1SbowPZgaaA8SDg+qC6sizoOb3aqSsk5VEJJYTzuomzEt2Oh57RcqjcsxNczs4XnGfCve2EV3od
#4r4E6N4PFWIACj2ezi4+nsQGvh0unkKg2hMKu1PRVV/Yvu+zJO7nZHRVaO32fU2NuJ9DQ7AF2wMo
#9AlF85lhmjKS4qZ1H3k5jQVo8m23JwR/nLu194WrCOmSwXiO3VLoKN0B/puYxVWxKnFCkn7bvq+V
#jtxAb1kUyH9+BMNd8xkLJV8a8tGFqdXCiJx+Zdo3QPXrK51akUc43wPZNKjYNPs1yL6q2BzPzqTI
#S/ceS3Xq54bnrciCF86J4TgW+U/4ovkvyIwweukvyGL8N8nv+BNhMnhvizDjP5QtJ3ZyRVo5dr/9
#8bXsQu+y2YlbiEUCjXbIg36/v97dup91nmWOuwvbn7p9CEeQpycSh8T75108Xe3ZlF8NbidCujYO
#8xDn2yaPT399mbefD953+eeTZU7OHwrxjUqPc/3u4PeLA35VUJGfYmT2Yb7Zn3hOHuodueVzXIGr
#+mo6aj9hUNVcAwvMZGBueJa62S9Vpkik9nHmts6p4yv/Pp7PsvYwqmxLW39Elb5m0FaqExfFrwrT
#DFMnJZl8wVFuUGjwgN5/ihyQ51lHfg7kejU4gJ9bo5lRSTSzrv/sj3TPgM7K9ARpsfdQpEUz+ai6
#Hg2l1ZHYReD0I58zozBRN4plly8tDzOxcQJWaSkUyeTY67ntVMJg4Fg3jBT3e0KpWz1LoJNAmo0+
#VNIm0XmdF7WBkOHTvYmKNyIiXv+dRCwpnuRWFs+mpWR8x0O90UTI656Q/bqgw6e7mnXwnH6rX5Cn
#HKHmIu0yL+XyfUPPntnE5tgnLBldDhTSg+MopFzy2YSeB9kQHYcCOmCxvGsWLHxkVJCkjYs4U44v
#UKZI645zFko0LorCoCJm6JhiSai79veT6cUn2LNcw5q9hSH8hawiFODEq0l2jMnIRx7jR5h0y4ol
#KkpVOF3IKqSv1OjUFeaukFfvjpqPyHhBDglKNU1GhOQmf1qFn5okNKE4+JLeYAZ2SF+M2lWT0XLt
#+GwEI8lhGOpkenx6MXKqfkuNyOQ9x0sHaUXR9CO85+Bo8tFzjF1fCYh/U7UXcwSdOk0z+560lbBl
#5hfHC6d1jRgY4nqpShlsf11BE9zN6L7+dP3u7UfZZ9mQssEIYMmNCCljMBUPCOvI53NRlyLoapfy
#03R5FCW0dbvdo8Knot+UCol3hwxIDSBF+AbfoeSikJTLjk/Fy+vKFdqwBsD7krKOUEu9xkrDl8by
#86grjSkhcMkf1N5zE3O5T0o2/sRQLvP9kGPJ0uQtXyCNKy84jl9wHF4Qz7/mL0rK0g/u+eQdtC6+
#Wfqe38J7TMYjXvmbTY2j5Da+GmWz8SVKXyOzlRmZLyOutOEvGOrQLDNHF+chwQy9pnllfI3TyUbj
#o4lvRj/QZ/SU49zhiTxMmuAtkpANIMLw/gnD9XG3k67UU/bvnlBPJkrefWLIO/YfaS6ZzxSh3jzq
#RxBMP1G4K2RlE/LqRUM2w2rVaYlwlVrISXArBSNjTPL2dMycVsI3o4Z2nMi9BnqnmwFqQrnYdv9f
#MPaNp76cavGpQuKkByqvRDohKNLbkxWpmiN40w5/4Lje3azT90kI8J1Mjt0BMxxxVpqNrTRRd3Qv
#MHY3LmaSMeKGcEhT6STi9ujE83ZjDqVJECQFyu8TCb8mps/rWpC9FifLgVYnQcFY082ykMq889nH
#+fBMcshCW/VqJoGa5sNGiqpC87SY4aNSPBK2sDpiBMXfzJlcw3ouoYJrvt+Q1+thJrT6ii89gfx+
#FdOUtjzXVA5VyzaRHhCxu/2bOJgOs8LE/I2Ij/mrgZWlGALmuIvAAuhIu8Vh5s8ln9FPvMVfZtbm
#TycsWDiAkOCkx4rckd95fXp/xIJXsFp5fcpt/eWI4fqr9Dt6M7OOQcTc/umf2B1irimPtWTAdyKG
#W3Obua++LnCxQYWtEcOt4evS6aTuTZ67+w9i4WhgBacmESkk1kdSUlrjw7HFX1SG5yAEtcO5ETqe
#A8MgGaXYGDHKoL1SrbghZTWwfUWsPpQhGhQGcHxKNLCMUXf+2bnWtXRcyIlFl4dRRrBEDoplpI32
#CNNoFVlv9siDjgWHWBYsJG0efVINjKZMuVBAv/NmGHqqsS60N+JEzYTTqJVGRumTkxlxnplDivwQ
#F7yN2EiE+mAw7eR+nrQuQ+vCdHkLqIiYVcqjljJejEgBtCZUMt7OZ+ds4oNKxUWYIRhczdzNQzaH
#HkKrqzGo5lLnONipoQH6uOtpKHwoWTR4KZ33Qy40SOc1VTdWuNImmFKJbIzo7kyPcApk+3A6c2fi
#IltDsUqDkcqNcJBWTn+4G83FLqUwQb6okxO4oxjXluWNqOeGBeeWyNkyu90rdHTXSRQ8HyO4D9PC
#VVF1QUW0Jkgv4hRh3gbx1AW0NPtmEszwfB7dlU+IqNC0CpCvhJujHy59NmJuObbldrrmsl2egB20
#7ZMe3Y/g0Lnvju0bfk1CMlYykDbxABhuLu+OPNlz81/4hEvkFVW8oMNWM9RYiPR959p8z23Wfcji
#0W8oztOcPzXah9Iq2odiuA7p/4KJAmPkLPuIkp3iznGc69MYoNSXmC91TkgmP0VllGSfcfe4bwYI
#yoanVMVzSrFFRM5jOY7Z0UMJio77Xxix3/s5vGNC9iUj8F5nFowoFNZRhA04mUQdpv2qMgrLJsum
#qQ8IxhR1mAEVZ4/fsT/I+o6vZXJAJktpWKnN3VFhxmMR6jJJnzCTT+3ZpJDDd/i+Qch3od+5+WA5
#88GaFU3JY2Z50ctIWtdL3Z9W+KPdSX/HXJ0uWVr62buGiKv6dRyQmVrARqHQFQGHlAiaPCQ8nG72
#V3L4nZIVdSZwErBFkm64QLwRIne0q+49H87OpEFgntEEALAmWnCdZfORe/TYvllHbvS3v3FrW409
#wI6lxjSTvMMFRmO8uyasO59sRsjHgpfnGkfV7YXFCXlJyjCPzZNZM46Q4XhgmJxOWosAuBeqVVG3
#++A9qRknem0a3MLkRFmC7lV/kn7w1fQRNvlbm6Ko8bRaC5rfI+SpA8Ou4UvRYZEKQ6oI4fSKm/PH
#J5f5MOEXem7Bf+yYW7yyfm0i2tjNDNicvV/l7cHU8NAsOQ1sxRZjV6wh838YWaff6fHyVn9m7VdU
#UZ3kK6R1qt6Us7Mx6zeTKp5TmJtL12FUINARfi2BqxyrR6qXdjUNP88Enz+BzIohHi7OIkUHR6QY
#g8mJkElhDY2JnMxjp7xkaVMOFMepejnbHbRDd2oKlA5zSqIQ14pqIYHn1eBzxaxu5RwwFegMKNDn
#tdmZzeQRiCfW/Kvb9zM41xD5aMy5KHAt4lzxgQ0rne3E84eoeJi0RaIqDaRplMx9o+/q6Czclo9n
#SjirGN9yBRW9ZEIjYG5KTz+afPxI+OiIgOUQiUrkg6MK8oA5+YkIY3iFxJmQeJlsr6ppSV0VAp3W
#3ktVPjY4JbsB8m9I40SyH1svKrtbkVDVglXbeeWyvmbfP14iHa4N/wBX+hsi4vVpdoT/PHeyutM6
#8OczvdLBpZ4p0OYm+BCmkEO1KWi4MoUIFxnwoA41q8462LnSug/JIBVShocZPxp/pHmA6SnsRryJ
#9qQTdqzl1th4anIio9CZ4SlMo1fGLh5XMSXsawzw2eojsOY9+pbh0ey3sQ00adUa7a+J7oxeZ78u
#NvkcUq2eQ4kh49e0QkyMiTp3V2XExPS8BgKeSDpFmz29cNgS3yMFn3EvdLonfhSFr2LGzOi6zv1h
#vsrWk2pajenMLkd1GVKMzWgVxI6HKQuVziAiE0mFeHegn59eURr4RycJI6IeKrPCF6ClYwGTM0aM
#1AARHxc0nCJyTLqnABCJFcK2dBy+Js6uENOatJDQJF9GwJC2dx6Qz2k3M6ZLT3opX3heuTKoPieo
#H0lDp0HTm+K7lNDxMHp53ABmJzTw/QbxqlM35o59i6Ig8jKD1AXw1Y86hnw13QnpUWeskynWo4Ia
#k41M6LLBPs7F8iK9y5uxpaQ9/brBmSbcXRrHGn4UxtYQuSaVKATEBFAswynIEX4aRyYceJZRqFrY
#e3mCJKlzGH8FlFgF5JSIBPeo2X/6IEIW+E+BxGxQrxo2nD5rdlxKYBQIz62aCK0TmvCS19CaaVND
#cw/THhzZmeaO/GrGYD88wjVqXtiXHMVYUHVECVMiPsl7/miM4EmGztAZ9lLDIDucuINQA5xG7qV0
#KHLPbe6MjPMahiPBu3nB9GufBINuW6YENb30EI/EtkWc/6uX61VR/xwOHrSDqoKjzLxCO3c8fKvc
#vqKYnBOWrHxH31A07Yxkq8qpw1drDzHY7YLzJ0yIzzCRTwrnF3sBjpxgpF1F4S8VNmENNRJrC787
#bC2D6FQBJYlhnElBEUINiomnJfLFXABeYJQOg1YkmnSL41Xrn7etd276Fi0tYXQe2sS73h3x2Trg
#dabnjmUPO5keNpYhJAt0Lejx1DUrpoVEvqO1Qr8HjrH8j8r9MPkfC8Lx/TslgdyU/7G18SjO/+j3
#Hvf7X/M//kH5Hz+7tS9t4mOU9/HTxXTAknmnAyrJEorRePRhWY7nCxtCzlfW4Ck9BlqWD1w/+3UE
#h2ZtZPqZiUrXyzWR6b6vxdn5aDKPW8yiFsjNiO/Djxpa0EeZu/htn+dA5u8FSM4GUxdNWG7SXXct
#ZFe1fFb/C7ine58eXLeGLYQ8j4eL9qPNfHlYZC/9raP01rf+1nF8a0e6/enVLy9++s61enKw3X9y
#sPHY/Xd7c0rxSU+2u/0n7oq7gOTSoU+NJ+FPOmBzEY9YKtJ7TMu0lo+31hGDcxKOyumZyuPZgpgb
#pdzdI9Cllvf6uNOEGsH9Q8mslBEkksb40/B4cXrVsgCbTEnd8b9dDE/bNg+ghch54OH2D9a3DJLU
#zsqHel3hQH169KbmZvbQnieanrE2NfcZQPZsAcqh38X/d7f47/76xubWI/c8fnb6dHG8QaAYR8f0
#K1tHkmjjCFzfIngVeE91uFGEv4zP9RsNfPVDbhIQ2m0mZnX7rakkP+CxrZta97j3m5p1+ttbB+s9
#bt3BYNyF9Ruf2rBj6Wy0GpYTEfctXnEJ82ho02OS2lrdqEVVm1a9qtfjlx1oLbs6cnGtuj2mCflP
#15FLoJRP+L966sBbqqRBIPK84dJEvcZkNNqAnG/C1q9L75wro40ouGPCIyrRhinA6IQA3gRVNC0G
#O8n+mK07hfiF04Zf0qJMGa3GMY+JW9FHhDgjmzk2JktXia+frMelsR5bX380fdSP6V1ujtwMvKIG
#8oLEz4uQu70X+wNUvnVj3Xu5j6LEHPCixnoC6v0w+c3pWC8cP6f/2TUpm8JT8NNEpviIlN87/1tN
#8/8Csz0lvCqacjDRiIGmD7z0D/R7lcbR/MbroxXS1j9rrrfCXPd9bFHztzxKhqbrMkVEqI++vcVo
#N+K9lGZrVtI0Oa/VIoNQ3iVpysExeIfFrPnGDd0jvFFWLFNNu9hNGJ6yMRWDzBcN00pPL0OJJ4qS
#UyMXaACRX8ShfDQCrxbd7slaRXNtHUuFcTo2kZDqT3elssSVy2diUw/Bm/aCDwe3SnKMZh0VrKg6
#xBSZUhtTOHU2o9mPghB6KiSEo8a6mep7bhqc2rdeeIN+oR6maCCrnn1pnsWj9Q+5g0EejKUcaTT7
#VbslrfXZbjIzd5jdFa1XTSQfdLyn2Yi5uJwcj2/3HVUezAZRYNxoqRLd4pwlRjZQ5A/CCgKMnN+5
#e/urd+8N+/DF792H6Yi+LbJtHtGjuhE1LUQvvwulVsmo9pFvzSM0jIjzEioVrw1BFSFCyEaXAea7
#lDo0BA/3ZVeJMjwsntaqZRPAuhu5Z19W7ep2q9a4LbZ6d9r9nvcof/sTupgaZ/adlndFczCJYuVr
#ojXm6eVF5jxYhmiaykErEqwWrg4k8HnL/bmbbV2W7d9/57L1PmcbVQ6jeA6nEiKkEX3gYicc7Pdf
#n23Z6KfmuZO4p95+EDFCcc/VB97vPJPsSviARUGxoHptJYMOltC2CLrkbsuykDCgYNKuE/bXfQ0H
#NYnHy7nnlsOxpG/396B9bewXGtTSdxpAuw216/F2fzt3N7cf56wqqzrWL3gP7yQ9xwSAfreQnc+E
#kFVZYhgDvW8rl5HUksmEqUTzVnJDK4+3UlIJtcIjsS/gM+B9/fWNx9ZZ497e71NRlZrFnoRQ0j4e
#84vgA/d8pZQaOp2oH7KR6KQ7RX+yDFGcUYNKPErk3/cBLO+D6/6LcMRk0Rq3cd0u7svC3I0XqmGE
#fVBpydKIHXIcZv+gv7518CSWnSt6pUZEiYFoD+Sn0UX7dnxRIE9oxMG44qWMT1tyIZZtnuyGXjAX
#4GlbYBVrEtOzZt8bewNbkxHsPvy2/pc6jE1z9kRFH3ebx9h1lTSum2zy+jsOTEh/jqP3NZ7ihcl4
#rplazXLWryGy4smoj6vgWP67ajE30sd+Kpk0BktB2Z+PPwDj53O2XGUFGVtnelcC4+MZ/yMKS0e5
#1ri6mqNYPcCGtMNO3KwzHtPU14ujwIAQELcivIjux8FFX26SeJYa5VzXaCtuI4ndW9HFdCq3t1nS
#mao/v2mHtmCKmZKtQe1LEs6lcVwbPS5t2e992Q1sZfmt3o3i90bvJj2/v7VVFcaFqj3psyrsBUpg
#l1GGhkQRlEgTsvEBFBjwpZbbuxpuWvKNmobpEm9qGxFmk5WOoynuwnyDQ6TRDmIZTWKuuvVoo+Zp
#2MVnjhckHMV71Nl8QmTvi/xO/HTPyXp+ZeTErRtktao9LU0tK14VypbgqtWjqHHU1H8ehiSyD+Pj
#7WZmh96FXaWBePXsCzu3Jc85dfbxk1r/J8ej0VnrlKjHT1q/QxQJVGQDCHkg+Z367d/WQsFSzu3a
#smjzRZhvxFp5ORt7rZmLWxo46zq4mFLwX+jj98xq46buTz1MhqQFYItDodsXOxl8IAsPxD78OJxM
#4z1MIY4e94WAMkmrQbQiQNuAJq+RzyRVcEA4bXnCecP+temEf69d/CVFBtlzVmhY7zlVaz6Oxavi
#BuHqVod9M319ua3Gb9yKXEu02PGkG7yZBDXBR5QobkL1VdSfVSnokwqKjr1Na4nMbvgQbr9iE9Yf
#PVHmDdeP9IiiA0UkokToEB77X1ESqpMt6npyp/v6Z0spq/iMqGIcxN4q/QLYYGV5qhpd3EOplfF4
#2plNO1whi0rgYGzbxW08ZrWiktNXN83f1OHtD6PN20iInnjxRPIJyZH6TZNkhuBwN2FCfDdM060O
#C3vwbdR9Ru1wXjaf7c1DaRpRdLI+MWNI4l2AojLwwWQE/skxhnJuSAYXe+vDtgbiDJKTLmdRcHPN
#zpUaGLs2ipFLX3IoIrzVLR5pR6SbtLoC4g9dB/QQd6eVkLr/Ws6mcX5RI6e4vbG+NkZg64aGn2vX
#F8vNbDq+wbCf/f4YBPXGuGVreFk/YFWJMTh5+U1WyUb+GTG8rbhtcvpj/7d820dx24BjFCW5yFnK
#C94NKHCRRTnwTz7N9DQtsvR4rTFE8yPiMenvd9XQbWxm9Ues9+e/VBdIxdP/MqoJ7RiSYPg5mXhx
#6Zhadt8Cg9+nzXifrQn3G3H+GlfjZbIaj28zw8dUy3T1/PJnu5aprcy0cayPGqRsr6aTOnbayGmb
#Vhod3SCO7+uHuqbpx4dRVz49+QYjznNGj+eK1a+zfcVszWmQytVyhRRR/V53WBTsLViEibhI2Ga3
#Qy8sAibf9naAwqwzqVamoMjWFIlwe3tNqn7EkF1Szlw/EOC2xxfukd/ioubszfnPH/9vwe//Y+p/
#9Dd7jx6n+R8b/a/1P/4h//7bN2sX5XztaDJdG09/o0SPe001QZRWClV4utnPqAIx+zXj4gVDmISv
#MhQwZgGLUOmp7gJZBab3xFoOOet4WEo9B9Jvtb7DjIHWHccQhG4qNCZF0vUYge97qF273Yp+2+WV
#G9zZ8YIRYzMpO0jI4ZxuJXZtegmXLWP8Lze0+cW05PeZmhH3KKf6fELnFut8i3J8+sHX2J1eiWlc
#a4dIXUW7qVBy6pIwDGxZv8bGEEbTxqhRGBdiVLH19XfZHlfRe7OvxSWoUps2CHUxguI0EAtNktuZ
#tV9/N6DAmgliV0Opj7xpsE676NCAVwz2NqOCo0RGVskjLdLEQ2NXahgWWZhq5jBMWu2g0ukwtuXx
#yFuXQdV853ICeALMF7s1TacUpWTtVElyvanhMTu/CtlPAdZ3VcqTr8cWN7pYTE5ts/qMpQBYH2Uv
#3ZCz9GE4OZUSXyE1yFS90vlHuSs0AnpvpcIVUoE4R9O9drRzT9Ui/h0XmkME/+zy7aycYHsPT0s+
#XAtbek4qa1cLyhVKL/U3fWRF3U2CTKu7ccuScnT8VyqF0QS2o0JglNcbV9tDbXLzwXvHs7MzR2/7
#oQqfm7WkSh1h20jDUEtCa9Yd/hWvGty7PV/60kzps/nGZ+7slUdGyTK8vh57GV12GWs6olc7xc+z
#XjZgbxRN/zdyk2u489q2oiFRmdeylNB2ED3vKiH6oNRbCTTqdSe7IxHp5O168tArUsJjMfsetTC+
#HVJtvHtatYWQ4GhXw8DwnXt3eyHFxvHM63c/SvBVqM/SQlm8Vub6LCkHHjaEbZhhfFkMPhXbsGCz
#6m7LnJyoBcUUzzh8cG0/f0lVQA59SRN+RKb60MsMONIvplOE2rW1kseDa268dIc+yQETAVAq8Bfj
#bvHhT2gpJBfIIX7oY+3AlhlFOB4VH/ydB9d+rprmaG2vM9hf+0hVbMw0bVHGpgnew+yv7xjO38a7
#3bpOEcUXxoG/Qued9yMtkbPEaFynFIgAsUp89RbxlguTAoPULUVbTPbh4Ikor8h4APdi/TkmzpTN
#oPDOcLF8P40kKPYnXw5LHAvolUDdl1zNVHiWAG46XtSyNMKZptXM0yJT8A+FowuBMaxcCo4V4ZUf
#edC6XX1APe+VT3gpwOcYKaV9+tyUpaK5FeFmyOhxt/0P0yCEnS4z/fuwOnE/XlItaKm5jLdHuY38
#2ZQF4/p5Q0ghsHjVNyOEDm5mAgYbeyXwd25Ovi5TaqfpEcKwd48cGrcPZQDvErJYbMwo9wOomDuS
#xUIREMTgchVcr09FdsW4Xp9gitImT7Mr+5Nxvjr9PM2m3Ls8mQVIMUquuwREh267jV6ex/OeZVQr
#apmlH5pgxuBjH1xXTNvuUVS7aaF8nEFV8fEJIt7mUqEqMDIal4cYduNKh+Vmkc6lB9e2acc1XZK/
#sIaG3mqlEX0tVq8pqkLGYiZPsDXcpFWeqZ208VTBrUAK6fxZeHvQlhvTg2sDpbTMAKAX4snqH0ec
#oXs6j+jsnI6qxFeiJCYIQycCDihwSwCmO2c4oUIhqld3QG2bp9jLDdBZHItVteBqvMCsY4yNE31O
#hOlaNE3ree2M+mIFfjrPZSbpz8kIBdC6WrJRiNKEpIVCjZzhO1nEZFn/oSaE5sE1fqz+LALm/sKf
#RYcFB1dXDwwg80D2ja6qZCdHCclqa//S+7TX62wPOx/2rx9tLh+sEXRFACj08ptXGoZaJdSonb1P
#tOyPNp0i8InC/IaOfudly1Co1m+r7j0y0qoNWcBbubBCdBHWSs8z9R4AqwF/GvZQBQM1VH3zWNMs
#KRkIO2UOtHQPruVxw5rs84A/1z6wbuHO0lfdaOpRbC0LrqAOBznh63ezFyU3JZlaTCgfZxDeZtOu
#3emVWQHoLhWk6+3raKvUkEBGjYwkrHNQLwl7qKK1f6kjFMcPAo1EUfmTkUdNkRdYs0nRRCz8tpQN
#EdBtBSdNF0Ff4HjpaGnRIUXMU5nrMK8iUcsk0A/Xq5vH8YfJlHhFYLfZICqwGZ4xQ9YeGKBLp4Q0
#Zl+3EwN64xEdGQ8c0h34jndssnZw+EtscRnc6ixRMiuipIjkSTk/vK7P89Y9VHduoxs6hSUz1Rwg
#7nens8s2Z7HBvSUOAmJRNR+FM6IkarnLh7EZ0sSYO6VK4PgUh4uUH9if8H1uYm//YbR0K/gqOH4k
#iN9pHzUEIN4CC9AiAdYwLywfuH2rHZT9oGPnrWX9PkCvMaYgEy0XoKpCrfLX05fIav5gj8H4/IpA
#/swpZnAIlykBNnXCFYbQB7AfyHIoH5RYDhtIwF05qxBBgtYYVp2nVyIG/Ql6H7oL/bm876TaE0Aa
#xAaTgmaChLI/fP339d/Xf1//ff339d/Xf1//ff339d/Xf//1/v0/MHYmLgBAAQA=
