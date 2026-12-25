#!/usr/bin/env bash
# Canary (CANARY) pool for XtraPool: step 3, on the machine of the node (install-node.sh and
# install-wallet.sh must have been run there first).
#
# The Canary project ships no pool server. This one, xtrapool-canary, was written for
# XtraPool. Its source is carried at the end of this script (a copy of the folder "pool",
# put there by labo/pack.sh): this file is all there is to copy to the machine, and a
# folder "pool" beside it is not read. It runs beside the node, asks it for work,
# checks every share with the project's own proof-of-work code, keeps the register of what
# is owed (PPLNS and solo) and pays from the node's wallet. The key never leaves this
# machine: the pool server (VPS) only relays the miners' ports to it.
#
# What it installs:
#   /opt/canary/build/pool           the pool's source, built by the account "canary-build"
#                                    against the Canary source install-node.sh keeps there
#   /usr/local/bin/xtrapool-canary   the program, owned by root
#   account "canary-pool"            runs the pool; register in /var/lib/canary-pool
#   /etc/canary/pool.env             the settings
#   /etc/canary/pool.pass            the wallet password (mode 0600, root only): the pool
#                                    needs it to pay (Olivier's choice, as for FIZZY)
#   /usr/local/lib/canary/run-pool   the launcher: reads the node's cookie and the password
#                                    as root, then hands over to the account "canary-pool"
#   canary-pool.service              the pool: PPLNS port, solo port, read-only figures
#
# Run again, it keeps the settings in place and changes only what is asked.
#
# Usage (as root):   ./install-pool.sh
#
# Tried on the lab (Ubuntu 24.04) on 2026-12-24. Starting the service through systemd and
# the main network could not be tried there.

set -euo pipefail
ORIGINAL_ENV="$(env)"
GIVEN_PASSWORD="${CANARY_WALLET_PASSWORD:-}"
unset CANARY_WALLET_PASSWORD
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
ARCHIVE_MARK='#__XTRAPOOL_CANARY_POOL_SOURCE__'
POOL_FILES="Cargo.lock Cargo.toml rust-toolchain.toml src/ledger.rs src/main.rs src/rpc.rs src/stratum.rs src/work.rs"
BASE=/opt/canary
BUILD_HOME="$BASE/build"
SRC="$BUILD_HOME/src"
POOL_SRC="$BUILD_HOME/pool"
STAMP="$BUILD_HOME/.xtrapool-pool-build"
CANARY_BIN=/usr/local/bin/canary
POOL_BIN=/usr/local/bin/xtrapool-canary
LIBEXEC=/usr/local/lib/canary
ETC=/etc/canary
ENV_FILE="$ETC/pool.env"
PASS_FILE="$ETC/pool.pass"
NODE_USER=canary
BUILD_USER=canary-build
POOL_USER=canary-pool
NODE_HOME=/var/lib/canary
POOL_HOME=/var/lib/canary-pool
COOKIE="$NODE_HOME/rpc.cookie"

usage() {
    cat <<'EOF2'
Usage: install-pool.sh [options]          (as root)

  --listen ADDRESS      Address of this machine the pool listens on (default: its first
                        address). The miners arrive there through the gateway
  --pplns-port PORT     Port of the PPLNS miners (default 3344); 0 = no PPLNS
  --solo-port PORT      Port of the solo miners (default 3345); 0 = no solo
  --stats-port PORT     Read-only figures in JSON, for the site (default 8657)
  --fee PERCENT         Pool fee (default 1)
  --min-payout CANARY   A balance is paid from this amount (default 1)
  --confirmations N     Blocks on top of a found block before it is credited
                        (default 110; the chain allows nothing under 101)
  --gateway ADDRESS     The only machine allowed to reach these ports when ufw is active
                        (default 192.168.0.38)
  --proxy-protocol      Every miner connection starts with a PROXY line (to be set only
                        when the relay of the pool server sends one)
  --no-proxy-protocol   Back to plain connections
  --new-password        Ask the wallet password again and rewrite its file
  -h, --help            This help

An option that is not given keeps the value already in place.
The wallet password is asked on the terminal, or read from CANARY_WALLET_PASSWORD.
EOF2
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

# Settings already in place, then the defaults, then the options.
LISTEN=""; PPLNS_PORT=3344; SOLO_PORT=3345; STATS_PORT=8657; FEE=1; MIN_PAYOUT=1
CONFIRMATIONS=110; GATEWAY=192.168.0.38; PROXY_PROTOCOL=0
if [ -f "$ENV_FILE" ]; then
    while IFS='=' read -r key value; do
        case "$key" in
            LISTEN|PPLNS_PORT|SOLO_PORT|STATS_PORT|FEE|MIN_PAYOUT|CONFIRMATIONS|GATEWAY|PROXY_PROTOCOL)
                [[ "$value" =~ ^[0-9A-Za-z.]*$ ]] && printf -v "$key" '%s' "$value" ;;
        esac
    done < "$ENV_FILE"
fi
NEW_PASSWORD=0
while [ $# -gt 0 ]; do
    case "$1" in
        --listen)             LISTEN="${2:-}"; shift 2 ;;
        --pplns-port)         PPLNS_PORT="${2:-}"; shift 2 ;;
        --solo-port)          SOLO_PORT="${2:-}"; shift 2 ;;
        --stats-port)         STATS_PORT="${2:-}"; shift 2 ;;
        --fee)                FEE="${2:-}"; shift 2 ;;
        --min-payout)         MIN_PAYOUT="${2:-}"; shift 2 ;;
        --confirmations)      CONFIRMATIONS="${2:-}"; shift 2 ;;
        --gateway)            GATEWAY="${2:-}"; shift 2 ;;
        --proxy-protocol)     PROXY_PROTOCOL=1; shift ;;
        --no-proxy-protocol)  PROXY_PROTOCOL=0; shift ;;
        --new-password)       NEW_PASSWORD=1; shift ;;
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
[ "$PPLNS_PORT" != 0 ] || [ "$SOLO_PORT" != 0 ] || die "il faut au moins un des deux ports, PPLNS ou solo."
[ "$PPLNS_PORT" != "$SOLO_PORT" ] && [ "$PPLNS_PORT" != "$STATS_PORT" ] && [ "$SOLO_PORT" != "$STATS_PORT" ] || die "les trois ports doivent être différents."
[[ "$FEE" =~ ^[0-9]{1,2}(\.[0-9]{1,2})?$ ]] || die "--fee : un pourcentage, par exemple 1 ou 0.5."
[[ "$MIN_PAYOUT" =~ ^[0-9]{1,6}(\.[0-9]{1,8})?$ ]] && [[ "$MIN_PAYOUT" =~ [1-9] ]] || die "--min-payout : un montant en CANARY au-dessus de zéro."
[[ "$CONFIRMATIONS" =~ ^[0-9]{3,5}$ ]] && [ "$CONFIRMATIONS" -ge 101 ] || die "--confirmations : 101 au moins (la chaîne interdit de dépenser une récompense avant 100 blocs)."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

[ -x "$CANARY_BIN" ] && [ -d "$SRC/.git" ] && [ -x "$BUILD_HOME/cargo/bin/cargo" ] || die "nœud non installé par install-node.sh sur cette machine : le lancer d'abord."
for tool in runuser setpriv install sha256sum curl tar gzip base64 mktemp; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done

# The pool's source, carried at the end of this script: unpacked in a private folder that is
# removed when the script ends. Its fingerprint is checked first, so that a script cut short
# or altered while being copied stops here.
UNPACKED="$(mktemp -d /tmp/xtrapool-canary-src.XXXXXX)"
trap 'rm -rf "$UNPACKED"' EXIT
grep -qx "$ARCHIVE_MARK" "$SELF" || die "ce script est incomplet (le code de la pool manque à la fin) : le recopier en entier."
WANTED_SUM="$(sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -n '2s/^#sha256 //p')"
sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -e '1,2d' -e 's/^#//' | tr -d '\r' | base64 -d > "$UNPACKED/pool.tar.gz" 2>/dev/null \
    || die "ce script est abîmé (le code de la pool ne se relit pas) : le recopier en entier."
[ -n "$WANTED_SUM" ] && [ "$(sha256sum "$UNPACKED/pool.tar.gz" | cut -c1-64)" = "$WANTED_SUM" ] \
    || die "ce script est abîmé ou incomplet (l'empreinte du code de la pool ne correspond pas) : le recopier en entier."
PSRC="$UNPACKED/pool"
mkdir "$PSRC"
tar -xzf "$UNPACKED/pool.tar.gz" -C "$PSRC" --no-same-owner --no-same-permissions
[ "$(cd "$PSRC" && find . -type f | sed 's|^\./||' | sort | tr '\n' ' ')" = "$POOL_FILES " ] \
    || die "le code de la pool porté par ce script n'est pas celui attendu."

as_node() { (cd "$NODE_HOME" && runuser -u "$NODE_USER" -- env -i HOME="$NODE_HOME" PATH=/usr/bin:/bin "$@"); }
node_rpc() { as_node "$CANARY_BIN" rpc "$@" --datadir "$NODE_HOME"; }
PASS_ENV=()
for name in HTTPS_PROXY https_proxy HTTP_PROXY http_proxy NO_PROXY no_proxy ALL_PROXY all_proxy \
            SSL_CERT_FILE SSL_CERT_DIR CURL_CA_BUNDLE GIT_SSL_CAINFO CARGO_HTTP_CAINFO; do
    value="$(printf '%s\n' "$ORIGINAL_ENV" | sed -n "s/^$name=//p" | head -n 1)"
    [ -z "$value" ] || PASS_ENV+=("$name=$value")
done
in_pool_src() {
    (cd "$POOL_SRC" && runuser -u "$BUILD_USER" -- env -i HOME="$BUILD_HOME" \
        PATH="$BUILD_HOME/cargo/bin:/usr/bin:/bin" RUSTUP_HOME="$BUILD_HOME/rustup" \
        CARGO_HOME="$BUILD_HOME/cargo" "${PASS_ENV[@]}" "$@")
}

say "Nœud et portefeuille"
node_rpc getblockcount >/dev/null 2>&1 || die "le nœud ne répond pas (systemctl status canary-node)."
node_rpc walletstatus | grep -q '"has_wallet": true' || die "le nœud n'a pas de portefeuille : lancer d'abord install-wallet.sh."
POOL_ADDRESS="$(as_node "$CANARY_BIN" wallet address --datadir "$NODE_HOME" | tr -d ' \r\n')"
[[ "$POOL_ADDRESS" =~ ^canary1[0-9a-z]{40,}$ ]] || die "adresse du portefeuille inattendue : ${POOL_ADDRESS:-aucune}"
info "le nœud répond, hauteur $(node_rpc getblockcount | tr -d ' \n')"
info "adresse de la pool (portefeuille du nœud) : $POOL_ADDRESS"

say "Mot de passe du portefeuille"
install -d -m 0755 -o root -g root "$ETC" "$LIBEXEC"
opens_wallet() {   # the password on standard input; the wallet is locked again afterwards
    local ok=1
    as_node "$CANARY_BIN" wallet unlock --datadir "$NODE_HOME" >/dev/null 2>&1 && ok=0
    node_rpc lock >/dev/null 2>&1 || true
    return "$ok"
}
if [ "$NEW_PASSWORD" -eq 0 ] && [ -s "$PASS_FILE" ] && opens_wallet < "$PASS_FILE"; then
    info "le mot de passe de $PASS_FILE ouvre le portefeuille : rien à faire"
else
    [ ! -s "$PASS_FILE" ] || [ "$NEW_PASSWORD" -eq 1 ] || info "$PASS_FILE n'ouvre pas le portefeuille : le saisir de nouveau."
    if [ -n "$GIVEN_PASSWORD" ]; then
        PASSWORD="$GIVEN_PASSWORD"
    else
        [ -t 0 ] || die "pas de terminal pour saisir le mot de passe (ou donner CANARY_WALLET_PASSWORD)."
        IFS= read -r -s -p "   Mot de passe du portefeuille du nœud : " PASSWORD; printf '\n'
    fi
    case "$PASSWORD" in ''|*$'\n'*|*$'\r'*) die "mot de passe vide ou avec un retour à la ligne." ;; esac
    printf '%s\n' "$PASSWORD" | opens_wallet || die "ce mot de passe n'ouvre pas le portefeuille. Rien n'a été changé."
    ( umask 077; printf '%s\n' "$PASSWORD" > "$PASS_FILE.tmp" )
    chown root:root "$PASS_FILE.tmp"; chmod 0600 "$PASS_FILE.tmp"; mv -f "$PASS_FILE.tmp" "$PASS_FILE"
    info "mot de passe contrôlé et écrit dans $PASS_FILE (root seul, mode 0600)"
fi
node_rpc walletstatus | grep -q '"unlocked": false' || die "contrôle : le portefeuille n'est pas verrouillé."

say "Compilation de la pool"
CANARY_COMMIT="$(cat "$BASE/installed-commit" 2>/dev/null || true)"
[ -n "$CANARY_COMMIT" ] && [ "$(runuser -u "$BUILD_USER" -- git -C "$SRC" rev-parse HEAD)" = "$CANARY_COMMIT" ] \
    || die "le code de Canary dans $SRC n'est pas celui du programme installé : relancer install-node.sh."
SOURCE_SUM="$(cd "$PSRC" && find Cargo.toml Cargo.lock rust-toolchain.toml src -type f | sort | xargs sha256sum | sha256sum | cut -c1-64)"
WANTED="$CANARY_COMMIT $SOURCE_SUM"
BUILT="$POOL_SRC/target/release/xtrapool-canary"
if [ -x "$BUILT" ] && [ "$(cat "$STAMP" 2>/dev/null || true)" = "$WANTED" ]; then
    info "déjà compilée pour ce code et cette version de Canary : non refaite"
else
    rm -f "$STAMP"
    install -d -m 0750 -o "$BUILD_USER" -g "$BUILD_USER" "$POOL_SRC" "$POOL_SRC/src"
    find "$POOL_SRC/src" -maxdepth 1 -name '*.rs' -delete
    install -m 0644 -o "$BUILD_USER" -g "$BUILD_USER" "$PSRC/Cargo.toml" "$PSRC/Cargo.lock" "$PSRC/rust-toolchain.toml" "$POOL_SRC/"
    install -m 0644 -o "$BUILD_USER" -g "$BUILD_USER" "$PSRC"/src/*.rs "$POOL_SRC/src/"
    info "compilation de xtrapool-canary contre Canary $(printf '%s' "$CANARY_COMMIT" | cut -c1-7) (une à deux minutes)…"
    BUILD_LOG="$BUILD_HOME/pool-build.log"
    # --locked: the libraries are the versions the node itself was built with.
    if ! in_pool_src cargo build --release --locked > "$BUILD_LOG" 2>&1; then
        tail -n 25 "$BUILD_LOG" | sed 's/^/   /'
        die "la compilation de la pool échoue (journal : $BUILD_LOG). Rien n'a été installé."
    fi
    info "compilée : $(tail -n 1 "$BUILD_LOG" | sed 's/^ *//')"
    # The pool's own tests: targets, PPLNS split, fees, payments, the register file.
    if ! in_pool_src cargo test --release --locked > "$BUILD_LOG.tests" 2>&1; then
        grep -E 'FAILED|panicked|^test ' "$BUILD_LOG.tests" | tail -n 20 | sed 's/^/   /'
        die "les tests de la pool échouent (journal : $BUILD_LOG.tests). Rien n'a été installé."
    fi
    info "tests de la pool : $(grep -E '^test result' "$BUILD_LOG.tests" | head -n 1 | sed 's/^test result: //')"
    [ -x "$BUILT" ] || die "la compilation n'a pas produit $BUILT."
    runuser -u "$BUILD_USER" -- sh -c "printf '%s\n' '$WANTED' > '$STAMP'"
fi
if [ -x "$POOL_BIN" ] && cmp -s "$BUILT" "$POOL_BIN"; then
    info "$POOL_BIN : déjà ce programme"
else
    install -m 0755 -o root -g root "$BUILT" "$POOL_BIN.new"; mv -f "$POOL_BIN.new" "$POOL_BIN"
    info "$POOL_BIN installé"
fi

say "Compte, réglages, lanceur"
if id "$POOL_USER" >/dev/null 2>&1; then
    info "compte $POOL_USER : déjà là"
else
    useradd --system --home-dir "$POOL_HOME" --shell /usr/sbin/nologin "$POOL_USER"
    info "compte $POOL_USER créé"
fi
install -d -m 0700 -o "$POOL_USER" -g "$POOL_USER" "$POOL_HOME"
cat > "$ENV_FILE.tmp" <<EOF2
# Canary pool settings, written by install-pool.sh. Change them with its options.
LISTEN=$LISTEN
PPLNS_PORT=$PPLNS_PORT
SOLO_PORT=$SOLO_PORT
STATS_PORT=$STATS_PORT
FEE=$FEE
MIN_PAYOUT=$MIN_PAYOUT
CONFIRMATIONS=$CONFIRMATIONS
GATEWAY=$GATEWAY
PROXY_PROTOCOL=$PROXY_PROTOCOL
POOL_ADDRESS=$POOL_ADDRESS
EOF2
chmod 0644 "$ENV_FILE.tmp"; mv -f "$ENV_FILE.tmp" "$ENV_FILE"
info "réglages : frais $FEE %, paiement dès $MIN_PAYOUT CANARY, $CONFIRMATIONS confirmations"
info "ports sur $LISTEN : PPLNS $PPLNS_PORT, solo $SOLO_PORT, chiffres $STATS_PORT (0 = fermé)"

# The launcher runs as root only long enough to read the two secrets, then becomes the
# pool's account (exec: one process, no root left). The secrets go in on standard input,
# never on a command line. The cookie changes each time the node starts: the pool then
# stops by itself on the refused login, and systemd starts it again through this launcher.
cat > "$LIBEXEC/run-pool" <<EOF2
#!/bin/bash
set -u
. $ENV_FILE
[ -r $COOKIE ] || { echo "run-pool: $COOKIE absent (node not started?)" >&2; exit 1; }
ARGS=(--pool-address "\$POOL_ADDRESS" --state $POOL_HOME/state.json --rpc 127.0.0.1:18621
      --stats "\$LISTEN:\$STATS_PORT" --fee "\$FEE" --min-payout "\$MIN_PAYOUT" --confirmations "\$CONFIRMATIONS")
[ "\$PPLNS_PORT" = 0 ] || ARGS+=(--listen-pplns "\$LISTEN:\$PPLNS_PORT")
[ "\$SOLO_PORT" = 0 ] || ARGS+=(--listen-solo "\$LISTEN:\$SOLO_PORT")
[ "\$PROXY_PROTOCOL" != 1 ] || ARGS+=(--proxy-protocol)
cd $POOL_HOME || exit 1
exec setpriv --reuid $POOL_USER --regid $POOL_USER --init-groups --inh-caps=-all \\
    env -i HOME=$POOL_HOME PATH=/usr/bin:/bin $POOL_BIN "\${ARGS[@]}" \\
    < <(head -n 1 $COOKIE; head -n 1 $PASS_FILE 2>/dev/null || echo)
EOF2
chmod 0755 "$LIBEXEC/run-pool"
info "lanceur écrit : $LIBEXEC/run-pool"

say "Service"
install -d -m 0755 /etc/systemd/system
cat > /etc/systemd/system/canary-pool.service <<EOF2
[Unit]
Description=XtraPool Canary pool (xtrapool-canary)
After=canary-node.service
Wants=canary-node.service
# The node's cookie changes when the node restarts: the pool restarts with it.
PartOf=canary-node.service

[Service]
Type=exec
ExecStart=$LIBEXEC/run-pool
# SIGTERM: the pool writes its register, then stops.
TimeoutStopSec=30
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF2
chmod 0644 /etc/systemd/system/canary-pool.service
info "unité écrite : /etc/systemd/system/canary-pool.service"

say "Pare-feu"
PORTS=(); [ "$PPLNS_PORT" = 0 ] || PORTS+=("$PPLNS_PORT"); [ "$SOLO_PORT" = 0 ] || PORTS+=("$SOLO_PORT"); PORTS+=("$STATS_PORT")
if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
    for port in "${PORTS[@]}"; do
        ufw allow from "$GATEWAY" to any port "$port" proto tcp comment 'XtraPool Canary - passerelle' >/dev/null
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

if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet canary-pool
    systemctl restart canary-pool
    STATS=""
    for _ in $(seq 1 30); do
        STATS="$(curl -s -m 3 "http://$LISTEN:$STATS_PORT/pool/stats" || true)"
        [ -z "$STATS" ] || break
        sleep 1
    done
    say "Contrôles"
    if [ -n "$STATS" ]; then
        printf '%s' "$STATS" | grep -q '"network":"mainnet"' && info "la pool répond : réseau principal" || info "ATTENTION : la pool ne dit pas « réseau principal »."
        printf '%s' "$STATS" | grep -q '"payouts":true' && info "paiements : actifs" || info "ATTENTION : paiements inactifs (mot de passe absent ?)."
        if printf '%s' "$STATS" | grep -q '"paused":null'; then
            info "le nœud donne du travail : la pool sert les mineurs"
        else
            info "ATTENTION : la pool est en pause : $(printf '%s' "$STATS" | sed -n 's/.*"paused":"\([^"]*\)".*/\1/p')"
            info "            (nœud sans pair ou pas à jour ; elle reprend seule quand il suit le réseau)"
        fi
    else
        info "ATTENTION : la pool ne répond pas sur $LISTEN:$STATS_PORT. Dernières lignes de son journal :"
        journalctl -u canary-pool -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi
else
    info "systemd inactif sur cette machine : service non démarré"
fi

say "Terminé"
info "Suivre la pool    : journalctl -u canary-pool -f"
info "Chiffres          : curl -s http://$LISTEN:$STATS_PORT/pool/stats"
info "Registre          : $POOL_HOME/state.json (à sauvegarder : c'est le seul compte de ce qui est dû)"
info "Passerelle ($GATEWAY), une ligne par port dans la liste « noeuds » de /etc/nftables.conf :"
for port in "${PORTS[@]}"; do
    info "            $LISTEN . $port,"
done
info "Un mineur (une fois le relais du serveur de la pool en place) :"
[ "$PPLNS_PORT" = 0 ] || info "  canary pool-mine --pool xtrapool.net:$PPLNS_PORT --user ADRESSE.machine     (PPLNS)"
[ "$SOLO_PORT" = 0 ] || info "  canary pool-mine --pool xtrapool.net:$SOLO_PORT --user ADRESSE.machine     (solo)"

# Nothing below this line is run: it is the pool's source (see labo/pack.sh).
exit 0
#__XTRAPOOL_CANARY_POOL_SOURCE__
#sha256 484720d829e45dfe2792eea4f2b3aed3354d686c682568331b105e7936e7b288
#H4sIAAAAAAACA+RbS09jyZKuNb8CcZdT0Pl+jDTSSHc1+9m1WqXIiEhwF9i0baqa/vXzpQ1V+AX0ncNshmq17eMDzsiM+B6R6X/S
#8npxdbvgr58+7MfgJ4WwecTP3mPw1vlPNloXvQ9hcz2naD+dm0//Bz8PqzUtz88//T/9+cf5f9/MVud9dqvneKSH9eKO1jOm29vH
#8/+81rkuaa1y3h7P/7lJlbN/nP/Xetw6X+Bhvta54O2+WJ7f0fyBbs9VZuvZ/Prq7JsuV7PF/Pw/zsPZ2a+/3hN/pWv97bezOd0p
#rl6Qkly8uO3CXMUrd3G2WjwseXPHUq9nq/Xy8d9u1uv71b//8sv1bH3z0K54cffLEit3eUvz6194DHF1NVtczjCYPy/O+Eb56+rh
#bvwJsc4F67srgbuT5HqzLUurWY1TaYWFapKcarNJQ/AUerI1qo8puWYuzkTvR5BznukKf/HXs/MLXj7erxeXGMbdYn7xGVc2MzXj
#S1ou6RFXfjsRMqZw7g6C9hMH7dkna0p1qkkNN9ZC6rIxPtTOvfRaSJqR1ptqiaTsudpcxVVmk93RoButNAVeb+Jtt/RV3eYp3z90
#pfXDEneaK3dl8+byPa1W3xdLubyh1c1rM4IJ+6a8Nyf5qk48JyFTCmS6mKRAHK3quXsSY4N31G0WplZsiVoM3hbutoSuqaZeU47I
#1OPjR8Vwv94Zvv2APLYmI0kzae7Omt5N5xgksqfYipNgK/VgGnEU4wtWkQqVyJZrdkYMnxj+j0XdHX+ZPCUxxdHYnNVWoyaTS9Ry
#6KVZ7a2r016ykLM2OWe9LdwsOy2uUc+iJp0av/KN3y8oa6/s1BXlks8uFZ9z59wsppeTRCvqsSKNLGsU8dkCTNQH13zQZHKRFmPB
#HaeGP7v3dWf0/spcmalTP8baWnUu9hKMFVZKxgIHhKtKsUpGSKRyzznGLtrxwmvPNVmslx6Hg9maF7P5l1HeutqU/EqXoptnD/MZ
#L0Qv54vlHd3O/gKlbIDyt1PTsPO39lYzXFkz9Xo2psCZWguGS0Hx5xyMx1NTS+EuAbXvPDXnU8S6U28O01F88uo40HGEvNE/wQlz
#TMM3BPxNXw2439L1bqiATj85bnjQczAxs4sFaVqrOkEulySeus+IN2ZlAlFwUCBIsJxaaAUEyaadrrst/u+tlLlKU6duisaRhFi4
#UnQtVQn45x0ylXMpLZNtA7Mb4x0A4chyYKNR34v246krs2tdrV9ZnRGcP4DEqRkpla65agHwSW1eDGC9uVqz791X6V5qBSNp6oBI
#0VCTT7XUJjG5FCQdje0Hn26o+emhX1/O+vYp0nNN8/WX9exOv+gfRxh85OArUwOrcNkeetfl4eqHqZMXCMo5udqSE9/hFWq0uZOv
#odZETMwR6qZajgSWAyQPsEVZSzSesj06Q++UaptI9zM8TV6fLNqqlGyiTQZaJDj1IOToEI+POYgTAk7DEcUYWqBks/N4y3dCrD0e
#DXHRfudXFpFpTsvHLVTNVw/7gOuujsPb869txO82cbZX7hffd14uZ3ezgX9bVpg/3F222TW8wublGn5Dl8vF8u3xbT/ofYPbmInP
#Zz8k9kakbsXB5umGaE8P8rlSbgj/OXO/uH203sTNxT67XzkTXjyPT5p/vaS5LO42r8bTL7xYbglwdUP+INzzi790uZj9pW+GPmb0
#by3K63P+NJo3PvPnn3jfRz/B5Ds+gPewFJQ+tcYBLRffTMi9Nh6iK6cQ1GeYuB4EaxmGp6u5OludoVyo9hxNgS7q8ET1aIQdH3R5
#t/rGl+vF4vZJ5Nzc4rNPx7rF2t144fGm5kVFfNAtsYVIlUKJPknKqaci1RZ4vVSrBXUCPKhFcId0XDIBYBkANBcnR/8Feg2m4GgS
#TBpCN4P8PDkQYMmNxQLdUMYw6qqRC/xaBq57TcmwNz3GTF5cyMk2H10+FcJTCe+Nv05uCYbH9j2HJk6JjYeExsgkemmanMm4EmAI
#koWLNI09Es0EeATQeVAYzePl/IKqZ/c3ujxtsX97Pf4fEHbA0nZya8qSK1w0Kkssmx7Uwmhrr1gl+GeYUV9tipJd7S1g9XrAPx8D
#O2EfX8fzH+u5Nyc7EP02rm5/cXcuwuSCJUO7YaGpA3xCFsdaC6SINxyyjxYOOBA5HzUBgQBXTiDwhtrTQCOB3tltms0XD+t3Br4v
#+D5a0EDCwO/CGJsCwxRcMC0XmwTIDPWK5Q8A4U6UYDaKrxwbvEhqeB9eObd8dArGZz+N+5VQf1bJAXihYqYNM8I5x+KLamvwhw7/
#11h6ktiit0Onk1YBv1CzRo0msQZQFvGIZS/H+4q3s8b/SnzT20bwZMmxR986U7Xae48pW+qldIFTdBCoXDvMljPGwSqbMMJmT0SN
#Qv9XwttJ8z3Uupp6/WAsioMSiBGQZUGOPDo4tgCqvHDBK0PQj1AKg0WlpdH1Ue3JIJeToXdZi31VuH7ErzzcvTIH6+Ut7/WD4uQo
#VdWXmHS0fBvnSCypI0w/DKlLg1xbFJcBzyYFBxQzYOHBaepyP8VcMlvd05pvtnp7Pvtz8/gdH7/4vrpcPa5OR/3kxw+IKk8et1TI
#DdsRdm055qRg54QaTTZSSgTVwV16B2oNjWignqCkLHksPZLlhAp+4Yg/H4Xr1UNb3+pr8T9P3X5ZT07VQCKfMgRIhq0MKF5RgY22
#1VgNYycke1ODAUpptMZmApW33mpGCYgvpzqB22bW57Mftvnzz3J/047uq+z90h8JN614btJLpNgYfFQpkzUhucRCRnIawhM10RPE
#havQziU1oF51eNfCpLO9OBXH1ifu7+5MvYiuJej+zoqRc4S8aBGDrr4x+ewLKncsMoDMNI3J5eZBxArZZVmxosetzgn7+qa+eDbE
#+0FP3sMmLJgwh2qoehIbRZGZJvoAUmqYE9AtEAp5XEyCD+oMHhLKClqyxrwvaPc3o98F/IO+9dQABtQOlSnaDi3tspNcnCWhDrAm
#+D6Gl3I5Z+ulssVzIyVUZHiH9tJ6nLR+ktL5xVMAXzYf+lrYz52PD9dZvTtqbJDKGUokaYOSBm6FBEgCHSVChAAnQ+AtqMoA829c
#RqwB0I7rb7msHyD1nVaz0xHfjHHtmYept8hyB+1EGIRKMTRwUSxKqq4DqFhaSETdKOCIYo1Qn11KBzZRjM47sNXFyaHv7krsr9nU
#cQhWQuF1E5jFb9SjWmh9KmxbgapCgqJGUZzeFKhh2MXBLh4Fa0KGbXirr31iibamaJ88ptZOANoOQZ/8EEeuKlNrLQUqBgLKVuAv
#b4SEGAZ5wOAlD0B2zfgcrZj/VUt6tl7QQWfJTr0t4RvANQdII3AFJba9DNFnm2DZglXbAbMBMJNM1u5KDXGc1ylFkitBwok0/KrM
#9PVgfabeMGK4MYa0HQrew1PXxK1B76l4DuOIh5dxGiQrw4o1DJmhAmDAGSJHUvTH8eJv9F82gHIAi3VqEZCQYiUzFghuJPoUiwHB
#Aw5rGRuWUDRQcmCKaLnChkdgSzXBFe3VwpPTiVW60zu+We5tS5bJqyjElCTXZjvZzM1CiLYIt2V6kVJSbM46gIU6QPwA/XGuwYQe
#ohS88qd2JYfr2JPQ07e7Bv34jtyKaiLMLvSilZqLx3yPHdSeMqrdBOIMEh7U5WpAQkJOBg8j+baGftkEfNGQ/fymhX7R9t8nq6k1
#NJeq0BTA6w4BqhSB+MBASM3ILhoLwWls9c45OKuYfPHDP4TRhWeGBTk6C2P840zZ9ZOVGq+hNGbr1esxP//OAfhP3jVgdVKjBGhq
#H0bzksghLeGSyDmWYFOxIcIrhF5ltBfUWupdYhsT0k5G/Z4on+45xJaJgzTZSmewW6pGYSIQKSOJXfas2UFT9U41dsOohJraWG6B
#ba7JuMEAxynu+ZzUyQi3JnG/Ozn1vokpEMRtdBtTlk66Ia+aIKzhdHkc+ApqHMiuaYC9apCfAlOReoOHAhOe3m69xKWF6BsBPt/1
#Ms6ATJ18O6yj7lpjyaGDEeHpo9eWamziIBoNarEqYgdYCQOCqcMLl8GFFcrF+xMAu7inPx70UrQ9XH94s4IhD8FrJar6UnLigJF3
#guHtsO2SWzSZYfwcBLD0zBlJClcMx4sF8+WUTd89mPjRvtWHBClcQ2lUHQcPCZVAC6op+8QZyCgZSOmazRLM4JZkOqACYp+dTent
#o5h7JvaNXtOJbaEyeeDFxtqkmuyiYHlCLaWSyaXFsfkztv5yR0EROCFYECTMQrFIyx49/H3r7xdie2n5dP5shEe3b5w+vV8u+PKO
#eLlwh8LaTN5/RCpDeAJ/sM4KmQq9GTEfAR5W0qYLCzsLnW0t+1qqLwAoEGe1lKGXjjduno/azXD5lTNNfzws1noQ4+QEaTv8nDQb
#wIDZE9QcfFBqbRymjUHHQa4GjQeNXpytABorpCCPJiZXc8IevVylkwH+LIN9DplavEKngh0gdGDNE7liUh07BS327tUR1hdoWiGP
#YJ/y0Ai4FzYEht6mCpVwwgL+PExyKsIXm2D7C+mmNvHcMWwbKWbkXyUuRrppw/QKGefALCE4rhmCznFu45Qx5sFnUyJEuz114HV7
#RPRw9JOjT/CZSgvJAGpzNqyQKxAyCMNZhnUd+xkwtgLrzp1SGqc6WzYEr9RP9Ug3g38BtZuXAuf+2lHPF7/08WFbI7BNqMDajBRf
#BM6kJggcJGvoNrmgCDx5Lim0YopDYVatqjVLFVdeCft9cT7d9fGRNpgtyJY89s0tgoCVNNFEkehRgFqTYBqArTbHaFNOAa5XcDvq
#r48Do+8AmmfQ3Kz14/zcb0jhrRn4fXWkPG2cGmjBdTy+ElBGq7BAr2MZW45QFlh32EwunbJGghspEPOcFVcdZiNlbZWPg9CmwTTC
#fWoD7B7q3kv/v+5mv78yGaOZfrCjN7VVoQwNKMVWiHgZG3UpjirOuQYKBiAAzVVcAJZBzI8zF6Po2cv4bkxzxb95Bue43njrAPFm
#A+HDg8+5S4ZZ8QGGFFAdDIxaLzlngDOUVbMlWoeU976FcfRfPbxrjAYW1pccXj8b/aNj966NkO2puN220fStFwA2ocIrlxjhcAzQ
#XFkUl4FtFv4mJcAfaAgYIMVpbOSqMIwpxdGqOUVKW828O/o0/earh1sRjJhjbh6ST9WWFJ1HhTbnbXaduBVyHC0zA8tzYCBHEyW/
#2X4+PvrH+eHET94UKBmJZts4D2Ah4ys0QU2OfATgQMQirxQD76OXiiIz1UIJjT4j6BSB1fw38fadqnY/9ieInnrrUQGYDYtAuZkG
#Lx288SlUM6INkBm2QVF0QSFqZANFa+DeskW2KuX6MaH/PFi8v/hu6sQ1VSHyUFjAV1ZBjA2WFTq+mlI8clkDJ0XstSswqUR2sOgR
#aQA5Uk58f+jH+C9nd/e374hze9+HB9s12nFM2LuSpTlDsVgXh/ZFXAb8kTs4pTqBZgLCQt6nXrXD8oBQogsfICzWs/nBVyTt+LLQ
#1KIfKczkbejwKQptDJlYxlfGhinvCqOeRrqDS2BnQDxQ/ah9eCALP98hqU8g1PMO8+743fT80FKPWjLsWWLffEZd5q4YmIElg+qr
#nUKF8g3BBHZZdDQcxlfQOYhszgwfHf9uRR5o26mlHXA0x9EQ8KObTpa9C3nweIGew6ClxWbGd5R7RQU2aL1GebT01IXRan8jit3v
#5O23zN3UG3LQpAI0MF6iK6X5Blc8doSNB0QCWFvDspjxfoJoEShZHsekg8txfIP1+JHY54o4WTJ7DaCPPpLT2Yo6TqUIGNubWBEq
#loI99LlJSDcPnDC29poJ+Zdc/h/2nna5bRvb+9tPgejOdalWpvVhWTZje8dJ09ls2yQTZ7e7k8kwFAVarCmSJSl/jO132b/3OfbF
#7jkHAAlQpCw3aTudG01ry+TBAXBwvnGA7IOuBH9tL+hPuLdh3e9DyT2zfKNeAP/Zc+nTwyEYQHAqJ+PAx63H4ABURgCOwsF45M2G
#++DtjMFUTCfBYLw3xK0SbzDmw+HB4aA/bvPGqBBj9UDvN/h8J4+9NJ8nxU6a8cuQX332nLMfjLi/Px6AmoNAqQ/LOhmBGzyDcU8h
#RoYp9veAKzmsKMdDoaNJ35/tY06Te3t707Y5yTLIKIwvVjdwPvvBioP+eDgE93cSTMbDwWzf28dTZYF3ONgfYYp/4EGEMBwCM8L8
#Agz+9/f4pD/re3tg/h6YA5Zy1lJsg89ef+zxwWgyHOJZHsyMBv1ggrUjo8Es2B9MwM3fg8BvMsO88t4AAjswRn1wUSDew3L6oDm8
#NVahVYiui8xLkyTaEeeiVssR1x6OK8/UbXw+TtT89sT54caQm1IKreNVsZlplw4/+5KA++MHEFbuHdC294B73h6wkRfADzxLNYbl
#gAhgDEHpYRD4own4h+PDvf19Dn+NvWYdJwf/YHapBle/beGz79r44/7+GPzcaT/gwE57EJ31QauDkAwDPOvPB4dTPKjkj0HjH+CG
#/8TrHx6OwPUNRi15tPVOoArb2kmA+ZbfPO87PIQgGhTBdAqh9oCPZuAa+SBze1hPMpuNPDwUPxxPp9OZ5x+MRoNDiHogANrbA+7w
#B6AA/+vL58/zEZf6FMki+qPuf8L7V1bvf5oMv9z/9Ht8Sj3zGPNHVzzJELyPAXi6nEZhPocHgRflHJRf7mdhqoD+CSjfAEqHIWKG
#lag8ozujnlMfzHp++ur07b+6PfbmzQ+vzpgXz1ieREmPTXkOURcr5pzFVDcRhT7YVxrpjy/fsddv2SlMYc53hmgEtvA+K67QCkXH
#vIyzjHszFmTJglD5SXoDXzy8wQrWP4p2ELkNM7jgPM2rXvFqrCQCowOIrd0kLXYFVXanyzCa7eaZD2MGNALpAsy6QCumr7DzmUMQ
#NHv4EjOhcQFpPvcwt4wTJpTQNx6gyNkVaG7Grz2/iG4kehhREpSkYNiXFwFokdhb73V782Gr7o0AuW5Z6hW4RB3bxoFLM7C74riw
#+63Kb3m4ITo3WpPSt9mgZeUHAQJydaiRbuI6PVYm4MGKdqT9/6AakG8kILfAfZLVbmDS0KmqYxvVsRU8W4SxCIQR5db7qyS7yIGh
#QCD+X8g/eQV47Mafe2H82xiCB/Q/Fk6b+h9P2Yy+6P/fRf+Xaw9KY+7FMY9kdrFP6TlQamkS87gQAoPsEiwKkKOOH4VpetP58MXf
#+zN/UCuDfTrnmZ3lf4j/N5oM+uOa/PdHe/tf5P/3+OzuPiGPCV2Tr3ImAkieOcoxkQ6HcMtE/qSnXJQgWcazHrsiPwpAr7j668rL
#txBz6oUzm72OOfvb2etXdMsoQGRhUYAPdDVPIs6sgoOGydBdE6/JP8o4uqNdm50uoJNC+HBhTEjRgs/BqDNrwITfCKoJ1BXry/8V
#ALhmMUdPM4xZECUeXksKEw3jwt7aWoIPSR6E49x+y+FbiDlx6P9Mfb1/KoCKmeP4CXhxPvoJOcA/e5dx/qOX9tg/uP8t/2VpwIaJ
#4/wEc+TaM/SDHOcN/Hy6hd4yo2sZ2PPXL185bLm/J2bg9sX/T7fE6+9fvHnnvjn9148vXr07A7gcRiUgTZBnP7x+/r0GMCSArf9+
#L7wl66yanTHV5xGodvgF3jB43l5WwIsXv/QY/v8t1lJ2PwASopIlVsQFb5YOucBiZ76X8w6A4Hxwf4f9iG7p7RaDz5s0ivMefT1D
#R37r/g8YzzPk07MCHL5cDQt8ZOACMbDnSRyE2QK4lv58naVgAPGvR4xVDQv7zIts6RfsDCVH9oePvdkM5OmsyMqO8eksDAJa+upR
#If/+tO5p0m+5r41gzsPzeVHrDfdFVoe1gCV0aCGrZ3g+mzdMAX3lpud6T7u7u+ynuYyQKP5BcvAcVY3PYYbi7mCKtEit2CWajF95
#2WwtLorWHIiEQBlxIEcawUrj2wxVE4p7xhceDV9psjyNwqLqBJrV6BLzwhWLE+iPc2IjR+epalSnck4YxnmksXoQfGKYDPMrEup4
#6kVe7INKvUIFR08QFWpOXzFiNS7RGvoDDXNkSQrjQLsnj2cQ/BV4y6gwOeXU93GoklFwHqVE0EzwhucbDsEsjzWKyXnU1uWtWs2p
#iFYhrAKXomyEhqDW4hUvkIFwBaSZSUBbpt7NAr1NsAPeBdCpDNkJIVgo2b2xgvlnEZw3omtNbuoi0yzJYsFroKt8VVwjCVRjGCox
#jpowiCNdpC2ZhdIR8qJtZS/lK2Wi2bMX371++0LLBwD/5ReovxBznohMhIdZkHzOQMg8FiVgMrw4B2XJIAiX5jHC3Ahgh6GgyBRX
#IdL3Eyj5Eq8FfxwhccjvzBUvGe0jMODsI/uGfQSqfqxWfsanYR0zgrYuxWeSG5R+XcHLDAN0MhpqIyEHyildhCOyCycVgPCihIQr
#pa299oR0osqR7saRUgNScDVgJTYCm+TkE42081K00BtKs+QcFVaPhQHww01FU7rRHYj6mpJ3R2IlNUQSNWoxFNdkWUCESLy3jC/i
#5Cq2sa8wU2pept9QlaAOYN45qGOALUKwBCXWFCiYxGiSgEUT4GFm5Vxk/WaJv8QeKUnj4OmdkNM0/vNvdvmf/83CIORZp1vNYBlD
#v0l0iUk3JMbKFL7naaHUFFkR6LnUwHJVKnQXAK0xlHI/8oswBa6orHlW3DhsCuiIzbBUaYVPghhm580scgbZNnqDXbZzArozBx47
#IvCelIoT2Q4/C7wbRviRAbifmMokHF0NhhyYC2t6U/C8y45Paq/wE4EqXywLsmTckaM7ZlUaDdCD7Lk5plitbYHKXnipy7PMuuN3
#aKlhLE+szu29w275fadHCT4b76+JvBur2+3+5elKv4aa05ivMoQiK1wkaYqLhta8ga9W8ALr4pTOAM4SbNvF6eC0bPG3jTbE6jbQ
#Aj8CsmIXO13mc4Xp6ZomtNjQFWgDvgp3v/IE1oUadrfa4V4AiXkX58TtC3BYYNTHx1U88QIL4L6H547zKim+Q+8GFxkwSyarlNCg
#x2ybnjrOTKgvQHbf7TX1Bzjw2wYLWzUXAwcm1/g690ClbhN38SgQrRtY3Oo28TeuYrFIgaLUKWa+XX4Ny4ATsjrImja872iLgk2I
#QWsMXCTuJfctHITJutyGVzl1bRlcqqSC/gWM40rKvoO/Ie4DYStgZtD9g6IAMC2SgLhtNOMUr5SihQeWMNq17tw7AZPfxD6BdD+h
#N01RYIhEgxcr8inSjCQtOZ92eap3wIYArbOFdIpB+cvUAVlD8ipnWZIKJx03VsAfAXuLOy43Cbz8KFIMH5nlMdyQBr8QffHQB+4J
#kWY604GJcQmvznnCtdiGpe5pMZbyQGQKg3x7XS/Q7ITFJjXgTj0fZEtEchIn/tS5SOAH1CBcq/xUJIUXQaeD4QHxaIUf2CCzaCms
#u/yOIITmtXIbMcLaw9QtDefVHJlTxxEB13TZCRvUdBv2Lsl6bGCu2r7vfxDdmKoLNI9l0aDZjkTRBX9SEOpI0q1Bk05BQi6ertFs
#EuexRGqCGnRPUhcGGxf61O+bGbBSvRrDgf+UZMRzIrIqPWNwpcCKU3YKd9XKMBDZC62NiDRtaeBB/pIrS6S3UaMk7gJcJNfLzskR
#yTWzL5mQutOZUIuiy+hZsKSKmcVfemAuA3LxQo990YF1p6kMcmrxqWRsUrLbtdBfMQS0B5JZGjsI9F32tc4jspsu22UDSkPR+gNy
#k7lRAoh4x3KUwC/QdFUC1oSw0BYeOk7Mr/TFFo7OosoiqQ9S0nEwkYQWSyIW9toS9DUFU42xW7N6Ag/lptb7SFe0MLrvLdYFyYWj
#V49XplCqfIi3hM4Dj2dbY/MWZ+Rr2aMNHJbdWARrk8bxcpwYWoQkcyuD/o0p3wTfINbNHolYR11Bqe4vvWjJc2tFBWlqQgg0eCf9
#lrk8Zn0aRss4GJcW1EhWC8nSkyPuIn3l4FvaqAmnXlbU5KAcB0iCQALMT/Nb5f0GShDGk1Y6NNNj1Ywgmm63vaf7rc2e3rdo4XtD
#NFVeSuWd1eh0s2S5PXbZvWNfX64wArGyDJJoQg1KBz9CtZniJzQc/jQIYMAsytRj5T0JBdrASAacUq3idztcbVBCidW6xJRBqd0U
#xUwYpYfNpw1pQlA4eta5xhWaX919+pCxqy9A5OWgCyCGucpg2VY8sHd6knHGecp4nCzP56K+BkJwin2puAR3gEXoJccFHhlFYCpt
#aXheMlxeNXxUUCg3Iro1MyRGcsxKcDmL99ToQzVDkCyRChbEZE+OG8lZY7iMF8ssbvIcDGQ1XGXGs0ZgDPtRx4q2hn3TdBBpS1JB
#Ak7Jko9JpJXAkxCrtI5U9IjH1Oy2pDj2TvhbnSHgbrkEufUw77TxRZwwGO05ZshbeQHtGPrtqZ6iBj5IaMtkczaAlV1d+HJlNlrm
#Ne3N5mo7p8HhbCHcA4JnxL0weR1LOfc604vnRRHxmQoDpOxKfQtxH365m96x6QMM37WJdfQhE0EF9hN9L7CdaDbICawvdXjbZN4f
#GgXb3t6oz6pvAQsRwKDZxomawUf5AbgyD9m/bsvS0UaHZGwIAD6iCH4sZTiXaXOZtKwSgze8MHg/FeRwk8Daroee5I6jeb1tUtvG
#MCUfmM+amKJFPOotI69wyYZTW9O4t/RieT3mgrX3sA9SSCZc3SUw35J/0JASCnMhHHzWQh9MltYJpGXjpHxA6GXdhXcsJG/YHKGZ
#bJDpZrGRAYt31WMRBG0YCyuVCkuZ11bRu/GmEVdDXISxC4+SpRZWNYQvqzIehXnREukgZpNkygZszgjS3siGuFbiW2ksTo61saOI
#rgCAmwqPnxCZtbUhajYueL1L4blK09ard1DHISsmdGWFNLLzJCvcKawpMB2x6MD2F6m17dmDbg22gamm/FzMEiPxtrRPtQdU7f2U
#cXKN4US6F1aJ0shq4wp8xPakj9h1wk7YN2LbGb9TX5v4cDU7TAmKc++Sg/jhDUC554udDm0LTLhvU/RBDeYFjzjM503kEJuNghyr
#M29Km1fEUFlzoX6lX8XuzQBfrr5qWfNqJCKdYUwnp0JW59Pj+hM7x4JdKt5x8+VU4SZ6NOChXSZwnSQYLs0qEO05V0CGe0fzUftp
#IsQpd4YrvtBm2Ct3gLU+JetVHag1wZ86Qxkso/yjsnuV5zMqgRpyfhyr9tVi1FrvmK0b/J2ywSxD16Bv24TvV6bhSq7OeLDMcUuN
#g8vMSUrQfwCNXszhi4MGFr+0sbc3RV2xwt1NDqXBuajecmTvRgd8A+dOzULulF/RtiTq95pMUpAAL0Pap8egCgFUgQs8ylFS8CiB
#Ma98maPz8ODMNhPThilutKe1ATFkkUJnMLTHHTSFqrLOZqdg9rCY4ABWzg8X4MH1MJLIw/OYvvBrUTZsb5WGNsu5Kyr/rQL4S/ME
#5GYzaCllWilBBUA4NPhFHrvSGvjOouJBELLM87sKiFI5bgKLY31lf6XCYjfJLOqwxzodZWKAuoQBWYUv0uIGCHl3R+hKmTvAJ08E
#GO3YoDcSRdKzgoZe7oehOwvPQ9Bo1P4JIdgEuFo1qV9fAbmUKKlZUt8qTyMGQmQE3MmFpXZnKMUL/SrAal+HnvaPDu473aaGAiMd
#ReEzd7GMLKxH7P6lfAScbBGFkROUzVkUahUVN1SuknB95OS0/SX71ukf3MvTF1S7uUu1j9qD/6EHXVGj4QfnsGQ51l0sEpAq+Kqy
#e1RSuUx55jhfPxXiKioh37746fTtt4oIB5OxO1bVlDKxj2g+qOhN6OzcECAPHEjQOPyXJ5bBrp1BBzcuURRpkLrZaWtyYE/G47KZ
#GNxGDfu2OhZRth48rqFoiQy1SbOdR0EP+Ogx4OthNV6SBAIZJcLRNDob9LCt4RgMR+7eeN+dHBy6/cGwW5Kv/twwWTW+wGNnMqHR
#GMujq1jbXNd8B7vak+wkBf1TdWzc7+GmPFbt2v36HjbqdLvaQ6o2Onri38UhDJ0sPO8gBvg6hy+CWISyx4aTw4ENv8dd5Wo1Um0q
#nJADF6hLmzstUCotyS65/+S9pQZh+sBiAOBZVOg+rOkW/OQSMW4/DhSGtSuR4jaNyM+7uFUutiB/xapg2ajYvoRwH2gm7DjFgnKP
#Bp53kmjWwVRERNUnDM0IVZXHHH2AZRyWVeh2y3oDgh7bK1fbWGwD0gO4ES7dA3BTCTdahdNInBubwgC9rlsc3t5m6PQNges7dl3f
#jpIRnuMcYdjrnpxg58Q11BONHr592IjlRb04Ey0luw+a2H3cR2Y/bGD2aquz5Erzpdq2LLnX8PvXSoFXEwCB6ms26dNuaR8e4XI1
#A40UUJ0U9a2Yer5G0N6/Yz4Ex/WNGG28ZakxyhmJuSFeFbSSx5NjotT2toAXpGBHbGhKDfrAcuOfEsUQZ4CvFIoqX0+v134ESxpg
#WhINaNxEWJ2XzW2H/sZIWyFV2Ioc+0EFnGsHYTRH/78nSPhrxvm43puVJG7a490YpCFFOv5T7ZYnTU2DFttQfhHBsCa8iJBEd7iR
#nXrIPjWZETETY0/iU3hEXyItTnjUSq/H0WL3ZDT+69ax7Az/waeCNBeEfwlKYVnvX5VWj4HPhCNu2/K1WTW4Fvd0LW7ECxw83AC3
#uTQyJUuudqsGViM3lGpumwlCYkcFCVoOfbCe/Dkx2tVSaZ3iGo+eHzxSdDcUdcxRrYxrs6aYueqthTezPwDbyJQyhwAsGYv0nKH4
#36rMzU1ZRFVlaxbJpdoOrvHFOS8gjCTGqDaltczeUM54zYKh0zBsXrBDkxmN5NDDxJvq66R62IgFmwiJOw4iOSQSQ2qOwiKoDFAt
#/fPYCQ9M61dPG32uOa9OuFHZGX1oGaYadVqiKu+Su1j8TnYKmS/LlliSV82mpuxmYabKcXl86Th4TNSFh8BQPydhXJUsX6fyppId
#7HHnFtMM4sxllviwCo4TzrCWtaFAVlT3IlZRlwtfKr41rZ68yAIgRPcdUQpON3M1VH9qappK/rdF+e0qboOqsobbZLVH6/TRo3T6
#RnZ/M3+dTP6Kw66s/gNaelTJwFj4+f16KCOKzNsoSbsSdLrk8aSndm1KfbRWWYimqh6nTeVqoKZn3KSdBdwaDb2Cs10cV/FuIOpa
#BTkq+7UCglniL9co/Knvf8ATsr/d7Q8P3f8w2Rv29+v3P/RHX+5/+d3uf6jd+OVAaP/gPV3ZMq7fzWXj7Qx0Q8NLdHsu8qoAH1HI
#mnzQNhHdymWBt0jP1KNujw7BUrOFOu1Kx36xTocQfxQjpOHt4KuPPXmVFsOTrDcynVdW+YML8DP3i6/wcgo6eJYEO/AfnTv2qdAU
#sebL6QKze+WZbBiceEZ/wbjErWDG6dskMC6+YJZ5c1mXMONfoG/z6lArkgOGc4W3ghXMWsbYg6ggKBLpN/YYdVvR84yDp1JoF5kl
#MRaaxjOsTw3jdFmomy5UCV+yWGDfEZDIIRSMvrOBw96+eQ74wf6CtQYnP3PUv4fWUUBDR41PvWIWGQmMAZgoMcm7W7Q1I+6OeUrf
#s9QXXyBK84rlQvyBxH4q7tsQwI5zWyXte8bGYM84Xi8PUJAxVxdsaGe9bvFXj/0DayTb7+r4q5fP6aoO/HLGi/Y7O26fLYO3QF3w
#X+gn3eGhA8UcHKnbM6ybKU5p4/+dn/6A7AA8et942weg1J7j8S7H8YpkEcLv21P68gzPjDLx/e9YqfI6wyPK8fn9Ssvb08zH6zHi
#2aUHvf+4LPg1jPbqBxiSDl2EC7rWhMomkEYv8R46vJTg7AZGu3gH73vs769e/tN98eb187/KtrhSjvO3ZCrvKJHHnalE9lw7x4rS
#50peXT0OD1wADysilS8iopRLaf3ygHEFeLICiXK0HhCd8PxhEO6K84hyRYyj4dXJmuoODLMITHvhXTe/kGkgTzCd+U5sY2jnzoyx
#Zeowz8oIGh6TdnNpdU1EYlAirrqkUx3G6FBDusUcVUcuq3LNScH44+Y3Kc/cMF15Bar0+saFn0Xi472O5cFn/T6Fqr6PRhGcO5KX
#tMs2KLOALOO8Mu4cicXtEKvsJU8vE++LI9PaYv+cTB0pD0eSKUBkjoClT05qp+GxdB7h6drFoidqOcRVJLg3dE53BIqDd7iPx0UG
#PNYqORCD+4geAbS8T8lfZhnd+iAPgFW3LXnxjQRakL6nazBsfYa5mn15s0C9R8mScQkpleARVcIhtNTQVP8eG+2AfULa+c+M1qA5
#5fUDRidke2GR+MJL50nGqxnjpU/C5JMpzekORrqPAvm3mpAwtAXVA4nurO6JzgfXBbGno6lI7YqYAMg2V+9Ilf5fe1+63caRrPlf
#T1FCnyYL6mIJABfL4OKRJdmW2y15JPXiK3OgIlgUYYMAjUUUL8Vz5mnug90nmfwiItfKAkFJdt85Bzi2CNSSa2RmrF84lDI+j9/h
#062nTze7gXAHgwVaVjFo4F5K2yWoQpA7xjiFJaSd+QKa6GJaujAoUKvpjvq1uvsfKEvW9Gjskru0z19oZvS148WkNK/QupWiLxQp
#dc3xEa5WQGHO9taLg3RtvbBlKjFP0AzCWgAfcpGOjJs//D/K4Ymjx3FecRvFQXOjXO0vcG3I/IZJSJ1xQnIdwvq/zQcTcdalCnWr
#ezGfXFSpfabwPWerfkQVwOv8Hr9QDWxzC0Jb1T+DWYqrscKsrxwX6Du+c4s5Qt26WdEIP56Mz2kLqvRK9R3hF3FPsXvUrla0i3By
#bAe+jS3ugyKswcllz7HEXDtuPiOytHte7JZ3UFOE2/mxMBi96QBOV5ahEMvl8YfkmAzGZX8Ki7F1yGq5LkWKG03PFC9RvC21U5j1
#AkOPYY93wBDUF3VF1c+dtV5QPbhJgWsbju6mtB4bV1LwdSN4Tt3OT4bwjlM3VFvYiejvLx9++4QbAVixn+/8nVsViEjJxgb90ore
#h48fv3jy8qW6TMdT8s3TH54kr8e0vqeHqlY138zCVzj3JvSlNcUlRpPs4P5a6YH2GYHRcqQXCVybUrlOe7z4CVeUSQHO1yTEqgJW
#ZNrEiiPAPlEZ6nhOvnv+8lX3x+cvXvllSIMgU6SiYkzanS8UjbXydrf9YKfTblIZzNJtEDOUPP1RF3U+nsx8jEEW+Nx3wAY6r3jv
#0D3nFWII3Ye1j11xvDEeDS/NyT4YMSRheh8jf5/eyxL+QeXdl0ng5sM8/uOTF4+ePHvlDiOJybhnO8/PqyI2xBdfIApZE+d6j5Kn
#sgiGcB8lh7RqScX7aEnif0mvns37p8DQcR3IbUFbrRYX5XGpyTMvPI4oUx2YxIIwsqNQk3jvso+r8TSwzWxL6TS1G+Iu8C8zRD5y
#pBr2M0A5nA8ttqSwehbo4dKW3mnqaZ3MNvCAbTa2M5L2nfeo8er4YJKwxWx27LRUSlF7gpLgjS9QrBlb0gw8sAH+JXn55NHzZ49f
#0utqC5V3MQdcdXGEGSOlRJ7nTof0aNGUbmiOHeXRmkLZR2pASvARF1raZjy7qS1mx8wpOLAN4e1tt07mw6G0SfQjUNgIdN4USO9U
#ky6vq7UlMJiMJ1NLesRG+sPFHcQNkbINMTq91O0j8i0nG4NzrxD3bQya3uekpEwdwfsUmQiEcFuuHjxIHxta+jCFsgrIFs3sm0Cp
#F8mPL57/6yfWcKSTclhoPttVdjXvNBS/Y9yVi8nbaeoC2Ij8EoDYGMSDk7eq2Z68rHeJUF4WLsdG/5LY3Aj2zoZx29UHeuZFyFhx
#Gk6WlXssQPu3RGSuXgyE5EoDjawMq84dhxiMSKzVO2R8ckAdrNCstqLkXs1zgQyt9hV7z5ehO3nLa7qRoTX8mm4YX91yHnYE6E7L
#LaYiQe+4vQwkaFay0K9ut3hXDIawqKheTnAwq8E/075bow/JCGZxn/tpN/3hEVkNqyYYN5G+3YYGkjcFT/Lt612PGkG8ngmVqTkH
#dFmq7UPM+ZpIg5Nh8Rb+9Hg0h+yVBjEJeAAsciNchY2AZ1ZrIffbGkXMUl1Xsl88yNmr7rRBDvq2+tNyeB5Weq6WFnmcEx933QhD
#HjyzcPle8eGtKOOO8aDYa38o8vGvavp6CIxKP7gASmjWdVdeIWF39LZRgZk6KhADHHsRd/jl9Ir+XjdDqzJHP+JteoA3hm7XVXql
#Dr5T7wMK9ax6jK6CGo0TZzB8DZ8PbRDYCubR2cASiUo3gYBhCbSXmFftzqJeNFsLgW+scfR8pQC1E5rXwXpyxGfa/KrypMtUmlfc
#fVHH9UkBzboSsFGGBRBredP7tJt6nb25TrWRNurRZ9SS7xMC4wm5hDqTHZ3er6IQLXdTHCL5Ppxl4ag7Qsj3NF2TwusQ8SQUBYhw
#IfHUo46g43I2AF1FqlDbPDsR5MS6pHE8letwbCzfbAbVCWvd96OIhIBMkOw7RCcj0NVbqKonEdKxbLWtyBxUn7Mi71gzdfms+BLT
#XCnXZbftQnXOSb9UtVMogjqQAKBqT/Jl+mLZcJfk5fit1Devr29fSTdLzJFw6x4p/D5VWc7e9szwCrcZSVXdUkMZ8P92Bn0+5JY9
#XYogXYnBEqTL4VRrJS3ip02mFia89cbixdLVpW21qe3Aa8DZ1d41l13vJIf4650YrNsvwB4KcbZLc6ILWmnCup9uwid8I4afKXt1
#eMC6IYmVKEHUFZzSEMsnJSlGj7VfWHO3Woc9iXH8j4UDWKY21iEtWY17/FrnJYQaBGerczNe8dvBuzLQHGW+VigDqvXReHYabVBl
#e/IvkPrZ3VVsaGhwGuyF51DdQDm6GsDZl0O1C3tnWqyZz39FK0gfquRO+OKkrv6TZUrm3Tyh9MqF30QJQteW0CzGq3/cl8QmQ0fa
#qLh+XJXXP49+Hi3PQHeqMCtmHNF+3QgoILiZtjE3NKQRuqT5NbddtbUaOqlAGxkX485SPNDsmLwFXcUyRt8Xo6AwEDlqMNL6dbro
#PkkeFeopuqHFBQPwys3odse/OmJgiIbgOVx8UklkK6D3Yy3EX4ZAgjcxUZbqy+v1nyfrWbL+82j90K6Eu/y02WvXu+t1yzV0SNH+
#JtCwGJ8TrIvy/XnZhw4RHKHngBJbHmg6+RDtWzMx6yZEPsi45Oaujt23AARnc2C/iAE3g4azSHh7Fp1jRh46uFTJT5Gb2gejkzFp
#o46V0AM3yIb2XCKkLNxuZAmcUe6mrw/rkHsr7wiJu1HcWhO6T3WS3qAh1xoODZDHixLnaQt39QoN9ZQTJGFm0ZSrBGdsMOp3Q+/I
#Pie6p3iIdu3+FqhoihlSB6ghxjvieYTiTX1poUH01KpG+NgRgFchHYhSGfGVrH5u1k4+cSb++JONWp1JWk41ox+epbWzEZQQzAWO
#ANTKMzCY0tPxGYDjQxNQWSTzQb9Rsz5M1dXTGyNTsOE9NPhcyVBeJ4YOKgM0FSB3z+nZP/FdIguM3yC2E7PveOwAKQkNDhf3UD/Y
#xDbPZY7fpmu6d6bn4YaeXF2DREx/umQ2URf/nGkdN5lC1BU2c2T46hFcZi1WcPK3p8jonRrWRw9ffPu89+Nfv+3948mLl0+fP2s4
#LJcrozKmMYfWuRpAJ5DcP+6Dcvw2ebccFsuAaNMDetK8sWp46XAobiGkX/c9QFb4U+finCAxAvnldRNYtUL/PfBSo2bDTqbz+Dff
#JCncGepecU6DCmR+lHv0e/nPhy+ePX32bRfzqT3+p01Ryo8SwzBrxP+RZ5yk86M+nQQnkhC8Cgr8CBpI7vBBvB11c0wKyYcTQSH+
#0Qcjqzi22CPHk5R82rA/Rh6KqT5tfH275w3BCQLsE45fET9AKAqOhj9wPoo+5DgL8X3tMSTK/aanfR/5z4rPUPXRqoeQfeElXCTD
#FyouPvyI90zMz4cfc5XlEX8ffoi04G6Vge9P/KlgPQVGBTjqkJ+DayVw/Hfq56XqusPPeqYfeelaMy4OrCgwcAlV9HUKOs1DuSpz
#gawReh4+xcKRBZNoHtYgCxH6m2hYI7BSQ3FuVU84rq7d7hEyVDB0afR4leOeX6d9Hw9fB8dsfL+4IvD0r67FrN+VdxuhNtJZxdz9
#MKjYiA3aUjM9Ly5GKSJaoEY3LnBk+aMhzEyHZQ4iEJJ1I2imgJXAvjfS7z+O/hiKl0M3OZ3Nzrv37/NrjquDN5o3juSiUcTg9ajM
#YAh9RuVq+doodTOmZdaDa92wnJja6AWsbfwzYX7LOkx3uy/KYfG+PG4ukfvj1s1aMAgSOIZ48uFYiV4oIHLm6CNun1wH+dE1etbK
#Li9p41LHMbwYWEQxXI8kAhN3wiWHwhdmNa8ob+OwjDrF6ZRDeEDC7lz6Fq7S10EA1mr/gCixEbY54/Q+ZBaLKSh88n3x5NunL189
#eZE8e/4q+eeLp69ePXkGaYN3dab9zJlFGViNV/bNGBkcpk7oMjuFwNvX5ByaDc6BdDx6i3hq9ngShxfAvUlqU0iH5FVA5W5tK3JX
#ZxQcMegccv1tBP9tgKyl0EbYKcbIIRcOSQo36SQodQhpJL3Dwp9F1ZFeASuF+PWLP57/EJEkGCjGFmn5dwdqXdWXwVbhu5bGSKio
#ElclSRW9YSQ10p7DVY+k33LKEjDw312BmQKdI6msKANJrZ3siHOc4I8xZ94kCodl8PwfSzGQ4tTQxx8VzkMvHfmZTy/UmmETfO3a
#C4sajcG46ZLU15wyejkR80YzGjXu6VarjUe3Sn2VUtU3po5cteFcMSuAsttPdCiITvEFh8yt7To7YGwurQZDx2vZOTR7QyB7L8iL
#oCbYxH1hkrlK+OIfox/pmr6bMV68UHPzhlQLqlj1dg3ZxCaDZ8KIAXh5d6kX+8OygDrt5mqClTt1Zn5a75K8bP1UCmUrMnQD+v/w
#iyKE/HxSvgNZg8jwfcnyQWRU/HKd06JGjpcmy3bi+s7S5dqMTOiIBpRdrhreynisDbDjLfsVzUz06X2jMb7xyeubq7xndhLyfnb9
#v0Uxdbtx4/K0iPmZCoWWCcWyDBUS/k3QrbVLAdyGiTN9S57QpHukYPeuVeuqLWl+Vk4bS7T05tkzssPRRB2MfWThYOZ3TY1JxhO7
#REV80B9VsmLVEGL9ef1xPbHsF82J7oJhw/QWTOqWOWAAFS8wPvY5sGi19bdQJ+nxX5z3Kalht/twDlbSt6faKWUQ4WlgRkjVdLKM
#/lWza3hLJBYiHTPfEjgI0jRRNgsJuuqPx78OSqNwrm9sFcyY4OXJMElERnzjYEaJSxEaWyIEd8LGv1Nka0Qa3uOxNJ/I/87HzoaO
#OPJCiRfPxfIpgv6/mJqbRigcCs+TUBjem9mizQozalY7UmdMAHKEwlKR3Lw9biFXHQBpe/LksCzP06A5Z4OhEqbT7VarYjFGLgeR
#dp6NWVkI9GVOODaV3NmsHK3dHClTrw6wZ8/3qThPl8dU9Jjx6CSTtCrokuaTygAS1Hjk5NpTT1BKaZNORs02dvpdflGSCfV/pZIZ
#WOpsWg7RJkhOCKky8ZfQBhLTwq7YerJFioJIXCAE3AsWWngIWnTlWtbL5140w8anlWbZ4meX0Y/L7ZhjA7FsrGMFWmYkBtMoHvBU
#pXEmLxsduJAWIgkWMHx4HapD9qy5Cp1tRyhgWqb1mi3phJKp1IZfnqTWusWjXq/p//Hh318+eay2JH7QV9ndMyPplOUpZnxrvhUF
#9DGkppvsbpkVbUk00ODTIld/jxO4Kljr7FOnUMYel0B/MCWznY+eWGBnJR8j2oflya+WUDOh6lO1xEn3xwH2/JPyxjC+hC6Zm4jD
#ltt33HBL4a1nYQ+G45kalsseP7pUV8JXlu0Tsp/xO93k9fzBbrLZOYSDN13KZ6pE3sI9V6qggdr2udnhXL6mu/dkgp3oRbXnqYl1
#tdjqcLU7f/c9zGf6PecM0AHW/kDx1fgAgZycAdKPfuW64JfvwhJxbTCeT62G4yMM9q6hg/N/+pX0x4PRUTEte7QbLNX88JWvPKuU
#REgwXeK7okqZnHTNTnHTf4kvumMMgs78fGuOMaUsR0saiiRt+yK7zbU5+CR12xQcl00q7ISuTcm0PGU1Hh0KAYaLZt9Eo0KnTUyX
#26WYeRw9B2FoqmPvqZz6yUaUwbDaEt/XMzh5ZgOyQHrau4/Qy93MZlCjPIh5qjoIHUbiT7r856TdigVJc54vkxAt4I48XswZtJv5
#sdrhCu1VC2bC59LUQ4vbpzu6HevnbVXpbqoSJ338VV0+e+Mwdwvte701LaZK10LD7i0ziOqj2Z9pT71tF4cA7EpOLIYP4UxMfDZT
#aiyfP7rNiPJtP5VeOVIS/qQg3s8kzuplyVFziTRqkvRqwI/T31xymOIbcpZqXYfDewUOj9LpRU61ofeOOthOJZPt/kL1OTmPYWuq
#6M656e8+JO9yPgBSP9S+GWbS81qya63PlE8x482zpzuPrpMx+rySj1H1mJ9K9ryXkr9Yc6jvX3a1dPDXzfaEqi3BbUOtXWE86pEP
#XnNxBujbLm9viQtd4hilMfVVs5QSBi0HZ83DW5NIuTI+9ZK9qlv3zIZ37Qu3TeRrkPvrEjVS031Ea2797hIbDTOvV+4UXNvsiV3r
#2GViyJEOxvpc8cbG93qUgjldo2shPa7RiDVvnTqau+ehg39i72qTpyYpV9O0oMmm07fZdhfZSKMtooyV7AxV1QwFm3h1vMUrae0l
#D3tNcvoAFSS2ESNniCZz3hD29/VOQTkHiPj3hfjzunSVkfQHVQwRwiqZBfoBN79UlV/Tqzr01amV6+/RW3c5zVQg/uKSK+ZKBZy1
#KjRAmpRaQEdyQ/tZF6P9ZuEaOT5JyoJ8/jn3nNHqGP0faW7WpxpSQnQll3UHcuC+KWMQuhQ6Yn80/5/2Zlm4MxqMWXMKON6UNjoA
#6SCXPClD3ii0TTKOomORlP74RkhDKK7WUBwhWe5WWzTbDMQbknS3uDNWp1+SXlFgrjPd1ZY6blw6MyYOT+6sEol7Qttk79huBeHV
#t+HsSdRSfP2vdRHMoHfKqwcjgxCJmghnVkyMS5AtR9R9rDe8GM+Hx9jYlNQHLS5lviR9H3BHWLo6HV9wslX2rXBgSAYOVLwBZiI4
#JauT0+PWw0i18nwz6GXcHk0id3mB5tiJd04UzhAZN0MrPkBeX2ArJrURFBMgOH5aNEWsragVv909Kn66IM8ylXyQfElJyhaYu/QU
#pvN254HETnPfknvJA377fuLcpJKb8Yjb5diLetsRT503GnCs1mnc6gclXklAv/V118UyLbG0QbNXfDaqdp8XE304Zo4P4Ol4MkvX
#OBnup7T1umYtMrpCSZsXxlA2VyrTNfEC84AT9PC0L88wkwSFpalfDfIbfR4pVo57Pw0vb3cm7WnGbrNV+fdTxVt+pTbzQ5x10/s7
#WaIw9VHvMtraM8OuwQcM+FdRdi1CCNe3lmA8xF+7f/FQunyxeq4JYWazFZNmkE52gSSD2+BGkHTWeEmBrVLful3Dn7ixZBrdIkxU
#W+PN9LGyEj8WZjBGpXHy+UM1JElxAv1gobmvZTUmMepTE2BlH96KUpfRuwLduSfmFQbhulGlgpr9KvNzcpbRDezeUhxv3O1wgWCS
#/K8ktBlL7pi010w+JMG9R2xejN4jW/PvIJQvu2kILuBNNFV9k6ItOX6jenO5c2lqaOwWZ9LCbeimM/PTR3RBOprfeUxDqyPltU5e
#PU8efffk0V+7wXKzHvMQsgC050fe0QpldwRrMDcmAmDejScTDlg9uiSw18jS/MhjYjnhxhdtfIa2JtbKEWEuCu4nStGOF/5+JlJp
#sqE+EajEjU//iNrYDxVwrCo2aqDrBkg0bSZhLIuyONOiFO4qcao/PuMk6r+fEKXOWF4nqJ4PHWqIMHCaI3N5OEv2eDJHIANG1Zz9
#xAvGTB3bzTAsIyiGjFgfUw66cDQ/OSEz9OsWDLad1taDQ/8pyi1gKiSv5DX7Zp1cw2/+NmeHbH1+UGvms5MHveF4Or1M17iQ1zmV
#exhp3zmB9e3rsiSd98Up7HbnRb+S6zM9K2en4+Ms4bMe2EMoQYfMe1bWLKm/FxY7lewDR+PjyyaHx3JN0AA1vn3yKkQdSxtbre3k
#b/zMM7XUHiL+oLRS6VWjxBnX6NLrCVZX47rZvBPoLcn5YkaKsYYbq1OprqMkvud/lXBHbWuLFVeNUkJsKji6856ShU4G79OGi3na
#CJcGgj4p7aujp1lboy1U3Gn39oFbZy4uyH2OMZkAD5tzrS/Oih7pLDWx53SZE605HV+oA8YsbdH0fAONW2xysE2S/dibnWDjjpX/
#0WUHuwZIDsoa9SceveChHN9NeaVmSeO7V69+vN/O28kVU+/1z5OfR4rbQgqpjVeX54iBOVfrqU97xX20jp4o+qflBp6bYD8ejTco
#mMh9+Ydy9BawkFe6SAHX7CbkSISL+P8KbQb7Qm3nqFvfoQcBdb1RoYiRAvwoOpF0yWvraPOgj31HxpVFJzznDLQT8wiepsGwb1lw
#/yXBtqnbhOmWVXTe00o8DukpHEXpjMAGKvE0gArilms0feiXsyQN4PEzyZWAKHMycvqBtNbcpj21lvD6ioCbAxeP/LkA5zCpZ9oq
#W0Cf8ziLMfOmc2zC7GE/J7vqLChYEcgEBKvHJqcLqZ1qaiGHUuZVnBKO3ldv5C2d245aGd5tB74IfLWDq2hWaFKl6kHiwEtEM9gU
#kBFydCxbyIdgfFN2iszIMYa+TDhOxXYUmi8ULUaK8kOSlqoXkn2tRG7aMu949oq0RVlwAbXm9FBvFGib2ifwh4s8/5Cc5/gJF5mk
#wU1ST+i2NaRxja5tZgMGFbRVXcSf62YIDOpEHhn//jD8yAt9vI1hnp0cgWKtBp43oq5rbf9QYy1iU/2Rb6Xnb7C1z0ceRg6OVu0X
#I8KdTpBovCRpBIsPSaHT+HnpsxnnYHCLUvB0tQjt4uCWslTf4h4IJ8Ni1qszhtUnAzfejeJbSvvZQU2DJuU7x/hgTG9ChRa+Q9ze
#uo4XBBEXX1FfQJJqIYAgzWo/4qWubsECWE7oYf5q6JWu8Vd1jRD3cMVxJ2uw85u67EhZoFJcReE8jvSa5tUanptBb1SWcJ/s1rgh
#aE+yihMtEwbnz40Opkmuu2A4zyPDKf08zzGOWumH36zvazD4u99ldZOu0niWZXgTmh6M4PvBMZcM1VldxyoNwsCALQlgWpDNU7KQ
#qrv1yCoJ+SKiAJa08Z5GqJFRr4Be6EHAEMzP9Y98qmYQIszobW86P0r1HoMoAcd4TVYGwRZ15/UmVJeGtTwGAxgxTTqv+bCdiwmJ
#B5TVzPrRWqgW7xUoytQb9xY4l2d+XubCJGV2UMvXkc9AjZmqUgnQiKdgfHPCvxJzXenin5fvi/5seOkWbQKjqVzG6EJSACd3ccPH
#c3ZHxb/j9FEfSL35aIAZaMC3rpxN77ucG+0kGLorYeq69gxPNZ+XRKEwaD8Ap+e9wrxfEoPFaDrBSZpke2a3w3FYTHtkAOfVTHGU
#fD8k1bbrXWHKsvkD6svTrrfu++zJYfa+6JsO/f6iN8RKGdOeHEyqFD48o8dNZh43XjrxFx7p284r7N9S98Zzues2jQRibwXiCoq0
#rXWXp20lzt7gJk5jdQc5u/w7vEvjur/QeNfuKZmK3GMa3RqkoMpY4pQRX2JTDAhfvro+yZBxHBHVc0jBNu+4zywpcghfF5xE6kcU
#FYCceOArnLf+aCEDAcMsVkTCRljwuJ0hs17s4F56nD95RvNQUahwGp52NJ+G/ehb9qPCwVh5pcpMqyve2u7n+BkgzSomskRec7qv
#fyBFdvkL6ZDpuv6BvQuZk+gifVNXiC2nSC66bH86nlz1IHDLsOjC6FYZXwg1jEZjooxuQKu8NaukGWKSbhjTntGHbs9F/dEsk2Xb
#hGlz6IOoMlt83MUkNme7YTnFb7LMjBFi6nZLGXG+hcgiVox5W2C4ieqy9WaqBmcafwJ3IttpdTdVTM4Rmxm4AZEtOL53rvJw/zvz
#f0/O+79n+u8b8n+3Wzth/u/WFzs726v8339U/u9HwwE8TP0cc8iOtkF53aBbhnuzyU2UUcYrbfI595JBNfM7SydqVltNmIL5NpmX
#X5Lyu5r3WFvEdu/c+dNrmP7elenj8mj+NlM9BVrfISUeRLRIot0PhD2570b898nvUWBrJ3DGhflUHZ/DYddzFCqmMKyq4RvMWFjS
#bg4S6ZJVyy5G0wvFJh0bGEyyE3TF9swDi6It6gK5WXLE/THXoh0torVwID1C4wygp9i7nTlOnVB+EbkzzuQ1PlHyUpPrgWOGX7hu
#4bA8UScxCuH+JMcDHjAT7K3EyvFQXGoNwudUg35y+a/g+0KKTtMTnRFTUYiaT4ZSJXY2mC/FcqtHOB9olpxIQDC99Q3ZxBWvgTSa
#xHTTZQ4SruBWTf3EpTS8Fa8V9qUQ08sJNB4YOogQijbg7yxm9aymHD1hlXJkWrVk7wA71BWFOQkKsQgMkeLqS7KjH+keJvJccXpm
#gmPgE9EIAyez7DNrxmExKEwOXsxhYNKJnvXcO6+B7t5Q396AesK09amGDWCiV1xXr8dfe73uXp8NWVifOOj4xkGjmbuZZSFOVRrH
#w+mIbUF6W26hcIPcCYTa7myljJoOeGg2h9pstm6l5N0htMsWZmOoKCbFGdhqyjvjBLdLALyePtezh3K7ej6G1j6O0rJkp9WsaYV5
#5ebWZBoDrxsG3i9om2Pb1PYO/EWmJzVbnbwF7pgY1DakMqodcpl0oMEtIN4RX66b9dZR66zBYJt8SnS7ckT5PRX1a40PhbdivLD4
#yN7guUqGmb8+yhtExvkz+YS0W5WCrNNGBb6bePYfn798ldxPtG0ZZt7v1OHQtZzAclZmbFbjyeA/uU3J18V00Lf25FtZmV3cb0P0
#hTmgjEePMUJXr5sLXjQpDScPJVal9kFxlnANATj750ISAF1OiouI/sZpABPGGIkZ2PNGvfGpFVPM0gK/HFQReMCcEhem5DT4TzV1
#NBP74wATJm3oCWmEOfFi7WuQJ6McIQbbJ2ynto4RnEDE+ScfzU7TduC746mgrH2tsdVqh24zDoRR4HS6MAOgbHuU/tuytLyuZpNU
#D9KNk2R89OQkFW6MkxBLXJE7JK73jiq3aXIUUcwFu5VYdYqq9C7J36O5ot6KJw0RICfCVuWol7kUubQAqmI5V3EUWO8pHh14zQtJ
#E5p1ofgyp/C86rRaS81pZMxJhJGitIdMoxmv9PmvqTPQEzrbGjGNmB6rZ2rIm00fvIbZAMqEok7R1/MHh8xA0AhJJzjj+KuHX//w
#hJ/ZTXa2AKJy1Hj49aPHT7759run3//1h789e/7j/37x8tXf//HPf/30H8VR/7g8eXs6+OXX4dlofP6bkg7m7y7eX/5nq93Z3Nre
#+eLBl3+539iN5E/XOwBEjl6/UKtqMLvkNvJemR8P3vX65WCYbiK0aMv1VTlVLDv0yPw4/ZziseCMh3ch3XzdOgQeC77SQHoLd63V
#9G52gpuBW+KIgp82Ozq8SZXdTPb2kvYO3Mi9O22+8wA33Osd1+EQsBOkJ6axf52OkoODpP2AA6bgu5OsJTubh/iJqLcb3+zc5k0C
#cEXHNRplW7GQbnE7daXZ5A3r++smLcPiwjum8NGtSjW4yiDoPyGvSjoDHu/hnTMliuKrjuX/02v8OtTiGFN+j8S7XsSyoJj2cjLr
#lb/dTafzc8JA57VyRF6a3pa+4NkTevg/3u7vL/vCmN84e7D8G+OjYiJvffnup7NvLpd8U1JYKbZrAkglVcBPnW/mP/3r++3no2fD
#nza/Hx4/tA2//rfqP6H/k4iD300HuFj/t91qfdHy9X/t1vYXX6z0f3+U/s/CAK4n08GxqGvIUcDkblbS8xvJ5EPuInj+TZK+ePLw
#8d+emETqkzEMW9kdlNqglCpnSHYF0HfSGTIOUaAyzPE4vZLgjLwiQbCdGTGwwWXk0/nRtD8ZHJWNzAiErxuKeRjNGofXUsDehi1A
#zm710N5UsRmqqgP16l4Jn5cR+NhusgU0tYT8j6cHjcNM++uCjboO29SptqkQ0cZv056Yig5e53tnRf9UjdXBoXrifaSdqCnSVwOz
#5Re8EzR4yeIUpzk4ufSL+mV8RMMh6HSqWPVzjz0dDrI9wrA9OKwMwmZ0Ys4GQUOhoqHidTUy4O0dqanxrp2962R5nqMXpMPtTziB
#laSHhz/vrnuDYcquWEXx/fjo2rt7NRy/pdDBLAHlab3wEnpoMfxRUrOuTpETaqa/np+wclq+wH68WFt9Op8dq1MwcyNaahTX08uR
#kgkLgj2D+wQHrFQeuHo46WeMpFZVe19pqT/T4FfI0MVM5t8e/qv3w9NnT7Sr4oP2l51duff08Q9Pei+fPHr+7PFLff/LVmuXcCoe
#GrR5gexjPfjUAlAkRXI2JoQK4NRNugxCKhkUONpoOpPdgSHyBFq0JMzR6WwwHGpkC1LjKcEIkCq5NO/bFw8fqXbrziVxkLAOAlL4
#hRcPXz3p/fPps8fP/6m7s4PuuCpJKBiEKcFV8QTNzAXroW6vAdzXain1VXczmbd3+AbpESaCebdnZvzAvkb+FPoBtIYwVw6yQHVq
#7jiNZTWldmIWn3Nzlw3L1XYy0J/tpJqLXnBNZrpXKJFFKEi6Q/mke2QhqLlFc94Fy20tBSnoMkusz0RTnxPaL0LTilwm6BQkulGE
#pQZGgCMmJedD1wtzLyVAGigfnX7rIoOJ1J4WzuXBiBJYOY2lAR/wFLovW9cLuaFV0w75UFwbtDW8K4nKYM0qbo/8xGJuVlEj0seV
#meoJ5uqRkzOi5WQqI8XE8IR1VwtcdOS+VXFR+a5+azDtId9yTEVMkLHUxVDi6y2uP5/KLpjq7bDb/XpsdC5SjQxiD8SrR5Iwjde+
#N3DqXRrJjAxmBnn0SMdwBKOMXHn2uYgyRDICU8ujvk3k21MBMLhLL/CEa0U2qa3p2HU017Fz3FFjvyYM13JEGK58rAmytNoDU/IM
#bB5eRwOiROVBkJg3YxDctr2aUXDbCk9EROW7bQbOfc6cQ5PmyniJ02QdXrsKEbNm3K2MbInsHEP8IGu7M2thutUmIYRK3mKkOGUi
#mlkjxYlBrLJAmjQ6vL/kkt9BO+r2CkBYpYXqUa/5IblXANTOOVqSvWRWwQl3ioumjAjAOuZnJnTAedPFvgJ64TGq94MPTAnnlAKk
#4pjKsz6gsIf+sDg7Tzdbmdt6V/M8P7PO01Qg/3LXJ+bqH8VkABuns593k2JwNoVJHKc5g49TtqTkDf0go8QbbS/KFbsE0pW8TOWF
#KdqWaBBZkVlrCgNmkfw2h2GacPXPxpPSzHfa56AcTHupMWvt1NsWdNEdCh+0Jx6RhJyh6mdoqxJQUrO3OQegBSwlQA3FfPROgLjo
#a6Ldt5h895IHCJLUJe85DYSuLW/FVZs+SJJPQAhG4lHfr6mU4UtNpfeSjqrHKHz05fsYIFGVVQtpuiFhlKGsPKfVWKhNqD8Dz3Yx
#BhHAccCixRfJcN7/9RLTNh/x18l8JO+VF3pVA2DLLZ09FCaSkNmhjOJoPJ/tqnP6/axUNGLc1aUc8ixghDkMKfI0jFX7pjO38LQQ
#kCrmXIFOpXafk8GE3OTZ2pYxK8Dga6Dr/hjKLpseOjlRe6fkB/amY34uuXTNtNxLHqjx9qb6SklA7hzQhFRC7gZIOJ06r923pVLe
#+lbearWbenW38m3FEJ0Hu8OF4tKIhlOeVTrzZKnf41qaOaHPpRorqkmF65Xi7hLhMlgAsRujQw1gbEP03nHTpJHSrI0kbKlaZUfQ
#IN6v3PEWHJe3l7TyzvbtFhIVa9hhveL9099WvS+jGtyzrPOCcSFTDr/e9NEAX5bIKUceDJIHA2F6s7HspkbJcMyEm9+R487PPmOc
#zeOsk4sFGGQi+CwJCBYlH4BeutaNPNcB5pL4R+2Sd+lpyxParDoZcz7NW2U2kGH+AQHo03BjEb5C8mDQ3sUhM9hA7EZFvlKq58Ej
#VPBZMbokaZbzVR6b3Wkw0a8XE/ihNc3UVVOJRCAb/+hp8nPiLQYMWyYswMPE1bNcSY2xGI7uOgI/Zs57CyZjtkon6sfsY7Fwe9e+
#Sg+hT9L3KgaCocd/G98fp/BamG4hM5vb9ma0lSxxA/P/RyCv3BZ1ZWECV+GYL0bM2Lm4+F8j2Qh0juSWgfiJ/q892MrSzvaOOizb
#rY46ifykr9XlAVmYdwBBfNLwDBRQ4nQzYBa5TQSxMZlUlgZlOJNEwHz0FlqPjtnh1KbM0FideiO+CyqKcBrokQS3tWv1kz453JS3
#NHBKgnvgsLikrLROwMhH+UG5Ckpjs/8ER6htrxCGdmA9CpeFX5TE0osAH1CSOsfJYXFoDDnv6LwvRmWsc71TPUiSIkS6KOeKTg6s
#l1c13NIhGGS/JXaW9EuqE9YNlENCtaXGBo+qTYsjQ189+nEr2SNKOkj26HH1F44U+k8jr9Nj1aDGiRMT6wk4wEctqCb7OeFVfgDf
#lsg7EwMLIi3WIqQgAtWx0D8mKo07XQG8cROdjcZOzKzxW6rLaQHHKSq5d1KcDYaXWCb4OR3PJ0oQrwAU+ZBEEeAdfjFXT03LbnfP
#mhaenhNqRWpUdpHjQpM0l1GbCbd6duhE1M8pTFgrtwOTHVsIkQqsvZMcQYgCXDUxq/w4kdlgqvlV41kGPZIttVlJAcGpXsGVLOJy
#dkPG0uT2dPKwA9w4lgTLS2WneDxi3mzXpjdNtI+erLaKwXlykBACEjfFsGDaOYswG3hC9mliDKhFpcFS3u1azDqzMS94ClFb1AUM
#88BkNAP10TDlJ+Wsf4p9L20vzmWs58mhjn3MbPLnZGd7e3ObhUlFGH9xMVtY4xaMkOqIDI9b2L5HIv5YeJU6P6Ruv87rSvo1N9ev
#o8W3SaV8f9EzYwFy11WX/tUMRlbTPv+6ZxJyj4HgfdcwZJvpKk7dD9uCINpWE0D6liDZmquPsUrMRWWccGx69VHHaLTU8xGDkgjF
#kdbGbEw3Pi1mp1YWUZP7VqPa/lvDUbQUbT6K3DSGpMg9MSfVNN81LAUvX7vhFM6i44UjIEnYRXHBPWmDnTXE/RHiXyA5kv4UKDeB
#p6PL1bBHBSlJyJ9C47CtoUjJ1D0R47jTGCfzYrzuSQmumqrfvROXdrhqk4GIq/fUHnhH/XhETeFWSECQ4b9cW2xour2Bxx2Pz+vN
#eDXsj4OpyO3Jjy4F0YF4IW2W/xSGSJ1IXAVUvUosua0IJocL5xStOfLuEpcFJVUPZjU2SC44pGhUcFLBkH/jYQSETfECrvGyVtwP
#B5ez0VKNAlKBxID4fPaN3atjDditHofSBnb7VcL9jS6/gehJMn5Yjkj+tyxLXPY/DLrssflBSueEQh+RWHA3CHfz2ijKiyWLDQa8
#6pwVxxuuU6AMGByBHbWS12FGR9YyIT7dyfJr121rSz3VPFRFaJxFctxqLgSurvpuock8MOaaxmzGVFAKrWgOCUn0wUdtc0F6gvrs
#Dh+rV4tAXBOagoO5cdML3GzJS1pObpMGYrnphPR/09y44+CA092ISxd+eP5+8XKEhh+dtX7BRFU6KE4JpIHm/jg6jdvlXAefdnPN
#jnvCAp151T1h2Sn6nVSWtx2Q6yWTfuikw7XjthwpktXAoUVJUVzXbvccKdzwNR1cGzlUahKCZHX7JXwm68HZdbS0OhHpUdmQhNGi
#band1N865tvmojwNvw4oBXLEd8SuoDVdcXy0mU9YTMWff3OIk9BS5PF591gtEASApOFHBlpQUVhOgKzfadW/sxDy/ncl9uvl0gtS
#p5bJqMHK6KtrL6F8NzGqCz0gLL7pU54UI0ssx7pill6Q3q/ep7ArspUajGeBNZC45cYCPiSwTBpsIbhL6B+5uI43ODmck7ZAUvy5
#Af7wr5cccD4PY8QjCpq3sexa0hFHUZ2VNabb97kcRdcoyg0HXc/XPaBb3KdYHpvsLQQRV5KKAyJ+QBji6trdzwoi7pIN2sSAiEdq
#LJNHHMsgg6pGj3yBVIXAmWD4dgyvnQOPuizulq9lMbwUPAImFR2gaWsxBEAestUO+twR2nzL6d20nyXrvfXkQ7K+Qf+qoRVpcbNT
#MeZCNiN2iVYCGS2qwjWMZfDCrgCxERYYR6NWk05QiWozimYoOgzCoW1wqxBpJBGlL7NyvSJsTamyuATCrgtaa0+8V8T0dnEKbAG3
#UB0hu4RQg8YWCW8murv1MayVvgpHoPqpWuFnCarm4+NaZLgXzJo3WPScDRhsxTLG8TPwkZjEXQ75AQdmOxKyy09rwcZLTW+EHK2C
#sVxJXAOjOObewGBIkLzWAy8pF96V8B3ruZk6b7IxevsQO5ZnVimZqQOh93ZSxMwKtzn4K4DpjvuCD5q+UPNgnXYW6x+kU65EZjTL
#JmE4eicYb7a7kq/XKFmdVOp7HDaxCP1bfa1uFV7+VkIqHZBmiefS0WJQ0H8KJOZhibsNvbwVtZqpFopVa7e9U7Mrs/Jeb8scHCTR
#TbVbrtb+z7XTIoi0NymOB+9TU3eG6GC7R/U+JAvrcprPZSASd+uBMWXcFdpxLA6LOgQk4MFxyTYwa6lZnzpKx9r+8cpgt58BfFP3
#3cXC5266nq27eb9ZJWZshXgttZCG6oosrF6W9A4O0mBkjopjqcIMBEVzk+byA3OPet1e6KzAm50PlZB2wzrFhVbNsSnmmYtxE6mi
#EnfH0bSrDZLtPHl0WhbnfK54kUXsbSnO/qkba8RRh+Ox2o4w7zqtGy+aZu6Z63WKZiRQNNK1vskZixMWgFXp1AjXDV62OCWH8Uiq
#LzXSsqE0ysptPaLW1swOhu/WJ3GP9QHOENuWmqfsUH6Wpppyq/RpMoo3E87gHE8vT+tBkZA6KI/gMhNOVAZeV45eaoYxGvPyUCvY
#1G25HfRiWpajCG3RwVYxGoaNOZ4zQI00xqvG0FonT74xXr5s7J6qg1WJx6p5cGMm6suwO9g0uQhkOx7nyXMkz5qKkEKe0PBJsbRG
#/sPhCQXL79nApFWmiqd50f9tPph4Oi+ZKYqciExqMxgwquzuvjtpnrcII9Jhz1LbIOCtBJeEAMTm52LoV1yXzJ03RziCLqdiQkNw
#gPUPqZ0nbepxLUOxeUK9QhcOcB0HEZvZ4JfAnG5XJ3GT5SZutyDcLkJcjnk+fozmwIDqcviKrykQaF5jAET4RnjX952Ova+DTObT
#0x5g9tIUkTeyKzQrbdH7bqCRqOKZV+v5CEdLS3wGTRk8hJu+xw7wgiTiijHiMdAJZnUHM6QQsL5QKLHHY5bcI8Iz8OqRFOK0EEbl
#Ra/e6fMP0ZyaJjjaU0u7W3nykIHHvyJPHOK2yeZpdxTOvI0VQQ+Si86pnM60Os3WpNa9LpgjbQt5xfEGYxzHMbI4exFXqjoulMN1
#5Y7a4nL3GFNnlB74SswdbW+k+pbZJskBVLdQ6KEdRKDZP48lkxWcPBNqAxny9kkjoXfPoEh24FKPlpxkN56InDt05Kdp9KLlpIja
#XOQsuN6QitwY310x1+ATfYJNMKyIMxEIG+FWRglgPltVZLnmLu0nDcXaqhWnpCVoQ5zrk3I8edtYoNyVQwzyjDmdHIodk4sj++JT
#hLr1yKfzyz20lrfauWcD1bxAqlpspoEPL6+6wYiKEiHshsoJngev6TVCidtSVqov8t66nclKjvJpVbGwfBn3jEGPnKD8dMN+WM7n
#zFJbMY4yNrmF+FdsL58ra1qj4MaxrtlVwDc43UZWST2TeUeO2kYXtOUzJbD+iETW1Jv6NNY3z6Jf19c/PH/0V6j4Gebh6FJ9R2Lr
#q+5XSGdNewfAGr0h9ZNWH4/Vd1EqZYkzK3bgaw0WdTke443ls66vti3SaCb2SJP0y8gXEoDv8g7k9+B21imaz0l5oko6vfXqjNtC
#GaH3lp2T41YrYv0OZYtsldpeTREIYT0eOjafbzEoYGszdKNSiBCCnCieIkFbDKx5wJlt6wpy/d//97+IzIioXud5u3OofzjvbyQ7
#eX4o3GlIO6Gm04uWAJFqFX9tS0Vr51g3bOmeZ1i8AaY7+RWXpJaobcRC8DWCgGH0sXu7FksBG0hq0T0SF56jCt8bczBlj6ZpNZxR
#jeUirFpLyXVuqxplGS74hdGBBc6yN7uuVj1OHe/U6k3XFRX9CurznE/r78sw8t/szq39TWt9TWv9TOt8TMW/NLha41fqufYHeH3v
#JKzfSVuVhioCPxCykNjIodpUhmXCEfYaDp/i9vMoSB4RJQhwM0varaaVLTtI2JZsqUMAG07TCzZ/QjuZ1KwYpAetZCphTxcDdcYo
#hk9tDWpOZheDfmmCvnG6zFWvjhc0pd1StT5Q/8XbQhTaaXm5OiMN6qDyk2LiVK1D1DkOndAR+uUNY6La0alvxna7EzTj1cXYaUR7
#h8ZAncUTJ/p9OgQW1mkB9tCR2KJt2MJgdKA0v9VoPJNWmLQIXJuSphAMwtkL6FQ9GY7HkwX171BqVFRQW/tWswZ9kTuwsIAqYT0E
#nEAyYWkZeQxU+71kd5UaOkIv7e1l63jlKqKdiGMloBDHoWHr9cIawuHtErAELK5cFJfVgKupZhtdAnb0NtWmRUctnXqmJG1jCqAf
#soRrob63mv8jECtXn8+N/4nj9vdMAHRT/p/OZgX/s7W9tcL//KPwP7+HAgPHuqjK2fYg29d4fLKh/gONJFBmYfdysD7Xpwk8nlLG
#Bt0ABF85ms6njAEqV8/HF81d1sycIAoMhxHlnVCnlySQUXtdUOxwcMSv99TGSTgxklpIrpqqAM7IOrzvxBLyUokjD5XIo7hxjRHJ
#75xPBkoWGigepdtFWvY6EEhJ6V6L0PiQ/n6tJLzKIxS5tctuXc+NbhZtgfaJwq9xHFO+Rgd4Indh/743XswanTCE89N6Xg+vDhu6
#/6hO2ENZeHydr6QA0g3L1GHNUpwF1BKdAezQ8wcHtsSns2kiqKGUvohtQSAgMdiQsgjc7AXUxw66BrhkNfq50w8O0/HqwA2rSe4m
#BI2+qSQ77y6z+id6ABijCkj90kGG9UGaYgAzY8QJjN00idF8jA8PNcxBE2N1jzPC94nfUT21J7Wx8RjkSsjWFlNQcYEa41EoisCm
#nKF86E6KVVxSVimp5K1q10gTC6nznQTATmWkBuwmljQz7V3Iy4IgfKm2N4unzWCU8OQgnaBQggWyF+gsmTbXSUeCsxk9i9Zlt3tc
#khqcSoHvSKq9DPhBsWDm2rGjFbvJbfT1kMQXUh3JlSEl7zW1ubxnBBURyJLrnJXyPX5AFBMYJse7oJu84foo39BgJMhzs9mAY5vf
#UFPfiEorKUfj+dtTtsdguqZa4UblkjLsqFTcePKGSfpNrtYQbWmkQFF7HtnHhTCt1bPe4mnmyNj3dfdpjsScIeK/dihZez3Y2VL3
#9Lpa0wvLnVJ9LZxTXf53BtTAnVs9mgIJ6M4x/Nd47ow7EAU1CeCYTO+xEltGsG9FbPdWR8ySbEAu9HfXvROjFXIDK4kq5SmZzx6u
#6qe8AozjDdRD6ptblFhH5Hn80nf1UTO+6HaVEDQ4ueyR9o8wQhVhtrIk7LO5ctI7GwyHg6mesyxZYwX0GvaP9B7PXNMbX2PZz1uG
#lF3nhclcIPc0/QolYc8SOmZ3BvacAdyZOp2BTdCUnHMGtY/K5g2L+j9ACrgC0FXjzGAeTYhF0E4dhlDFY6GWTH9XGmS7nQxywZxB
#1VXEYRvUOT5Qx8L+QRBc7T3C8JXJB//qS9qI8SrPjEshaooy3/MbpzOPKO/2BLhj7Ym5BfIpht42XDd2n7oli4nT23v/2BGTusV2
#2gxH7KXr7EVwgi4iZdr5P4Ds2UjawIzDnTx5bEXvtpzZU0GrYKq0ROr7atnB1RTpjCoGc97uPJB9jKoCel47RJfh7CuvW1JEiBED
#EFBVjD33QALwgMe5g8wesAf21LOVDN39OdZAqoowOU9a711PsHtUjHoET6rRYHfGB67TDbKk4e6fk+NI5g8XpHWkNi9SJCWFGjpk
#EmI9XOR46yY8C/dlQM34YpAUPyGcXRo/iCxSq/HXIF6OElFxeeKnej6eDkD0FCRw7whHS6tZ441GEJdPn33z9NnTVz/tho6xmIqz
#YjRTJFxoUFZnOgaYi1aeP/ASR/LjGF/z3eSeMYCasmeTAZ1Z0r8kgyDfjeen0lEtVT27GKSqFX9JHiT3hJVVczfY7ICsTXUC1foR
#ZoJADcyNrE3V4qwLBJ29JjKjCQsCly/GZpLo6U5c+6SeowRBrfdfnFSe4NvtPD/U86zjQNQUI8z9vfVKdN253EZiIjqteOVrs9d5
#vgk70esWaQ1b71snh5FmpAG5rs0w+O1ea+tBb/sLwHiqbUZt6QJRuZe0y40vlyrHGaAvvlQbhioWXz6+RGdGliyiWgK/DjPWYHQy
#GJGpPlCaqsUO46WHyzq8gA+gZnspPscs+8rE2o5vbqJx7oXOSr+4+qw+q8/qs/qsPqvP6rP6rD6rz+qz+qw+q8/qs/qsPqvP6rP6
#rD6rz+qz+qw+q8/qs/qsPqvP6rP6rD6rz+qz+qw+q8/qs/qsPos//w8zmkbPALgBAA==
