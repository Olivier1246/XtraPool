#!/usr/bin/env bash
# Canary (CANARY) node for XtraPool: step 1, on the machine that will hold the node and,
# later, the pool wallet (a container of the local network, not the pool server).
#
# Canary is one Rust program, "canary": node, wallet and miner together. This script builds
# it from the project's source at one fixed commit, checks it (hash of the mainnet genesis
# block, the project's own three-node private test) and only then installs it.
#
# What it installs:
#   account "canary-build"          owns /opt/canary/build: Rust, the source, the build.
#                                   Nothing is compiled as root
#   /usr/local/bin/canary           the program, owned by root
#   /usr/local/bin/canaryctl        runs a canary command on this node, as the node's account
#   account "canary"                runs the node; data in /var/lib/canary (that account only)
#   canary-node.service             the node, on the main network
#   canary-node-watch.timer         restarts the node when its RPC port has closed while it runs
#
# The node calls other nodes: nothing has to be opened to the Internet. Its RPC listens on
# 127.0.0.1:18621 only (the program allows nothing else) and is opened by the cookie file
# of the data folder. It can be run again: what is there is kept, and the program is rebuilt
# only when the commit asked for changes.
#
# Usage (as root):   ./install-node.sh
#
# Tried on the lab (Ubuntu 24.04) on 2026-12-24. Starting the service through systemd, a
# Proxmox container and the main network itself could not be tried there.

set -euo pipefail
ORIGINAL_ENV="$(env)"
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

CANARY_REPO="https://github.com/CrimsonLuckyLabs/Canary-Coin"
# The main branch of the project on 2026-12-24 at 20:37 UTC (no tag yet; its Cargo.toml
# still says 0.2.2). It carries two changes of the difficulty rule, each of them a hard
# fork: the upgrade of 2026-12-24 09:00 UTC (tag v0.2.2, commit 7c81dab) and the "ASERT
# retune" of 2026-12-25 12:00 UTC. A node without the second one follows another chain
# from that time on. This is the commit that was read and tried. Another commit is not
# known to this script.
CANARY_COMMIT="453640bb175c253e3c8477edac4108e300026ae4"
REVIEWED_COMMIT="$CANARY_COMMIT"
# Printed by the project (whitepaper, LAUNCH.md, site) and by "canary genesis".
MAINNET_GENESIS="2e3eda3849a528b9496cb3d9c258523dade38bbb1ee1a3e741e959c85d3bb1db"
# The two seeds compiled into the program. They are only used by it when no other seed is
# given, so they are written again next to the seeds asked with --seed.
PUBLIC_SEEDS=(iriguchi.proxy.rlwy.net:29867 reseau.proxy.rlwy.net:32116)

BASE=/opt/canary
BUILD_HOME="$BASE/build"
SRC="$BUILD_HOME/src"
STAMP="$BUILD_HOME/.xtrapool-build"
BIN=/usr/local/bin/canary
CTL=/usr/local/bin/canaryctl
LIBEXEC=/usr/local/lib/canary
ETC=/etc/canary
SEED_FILE="$ETC/seeds.txt"
NODE_USER=canary
BUILD_USER=canary-build
NODE_HOME=/var/lib/canary
RPC_PORT=18621
SEEDS=()
SEEDS_GIVEN=0
SKIP_PACKAGES=0
SKIP_SELFTEST=0

usage() {
    cat <<'EOF'
Usage: install-node.sh [options]          (as root)

  --ref COMMIT       Canary commit to install, 40 hexadecimal characters
                     (default: the one this script was tried with: the main branch
                     of 2026-12-24 20:37 UTC, with the fork of 2026-12-25 12:00 UTC).
                     Any other commit has NOT been read: the checks still run.
  --seed ADDRESS     One more node to call at start, HOST:PORT (can be repeated). The two
                     seeds of the project are always kept. Without this option, the list
                     already in place is kept
  --no-extra-seeds   Go back to the two seeds of the project only
  --skip-packages    Do not install system packages (they must already be there)
  --skip-selftest    Do not run the project's private three-node test (a few seconds,
                     127.0.0.1 only). The genesis check is always run
  -h, --help         This help
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --ref)             CANARY_COMMIT="${2:-}"; shift 2 ;;
        --seed)            SEEDS+=("${2:-}"); SEEDS_GIVEN=1; shift 2 ;;
        --no-extra-seeds)  SEEDS=(); SEEDS_GIVEN=1; shift ;;
        --skip-packages)   SKIP_PACKAGES=1; shift ;;
        --skip-selftest)   SKIP_SELFTEST=1; shift ;;
        -h|--help)         usage; exit 0 ;;
        *)                 usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
[[ "$CANARY_COMMIT" =~ ^[0-9a-f]{40}$ ]] || die "--ref : un commit complet, 40 caractères hexadécimaux."
for seed in "${SEEDS[@]}"; do
    [[ "$seed" =~ ^[A-Za-z0-9.-]+:[0-9]{2,5}$ ]] || die "--seed : une adresse du type HÔTE:PORT ($seed)."
done
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : ce script installe les paquets sur Debian ou Ubuntu seulement (sinon --skip-packages)."
    PACKAGES=(git ca-certificates curl build-essential util-linux)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi
for tool in git curl gcc cc runuser install; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done

say "Comptes et dossiers"
for account in "$BUILD_USER:$BUILD_HOME" "$NODE_USER:$NODE_HOME"; do
    name="${account%%:*}"; home="${account#*:}"
    if id "$name" >/dev/null 2>&1; then
        info "compte $name : déjà là"
    else
        useradd --system --home-dir "$home" --shell /usr/sbin/nologin "$name"
        info "compte $name créé"
    fi
done
install -d -m 0755 -o root -g root "$BASE" "$LIBEXEC" "$ETC"
install -d -m 0750 -o "$BUILD_USER" -g "$BUILD_USER" "$BUILD_HOME"
# The data folder holds the RPC cookie and, later, the wallet: the node's account only.
install -d -m 0700 -o "$NODE_USER" -g "$NODE_USER" "$NODE_HOME"

# The build runs without root rights and without the caller's variables. Only the settings
# of a web proxy, when the caller has some, are passed on: Rust and the crates are
# downloaded during the build.
PASS_ENV=()
for name in HTTPS_PROXY https_proxy HTTP_PROXY http_proxy NO_PROXY no_proxy ALL_PROXY all_proxy \
            SSL_CERT_FILE SSL_CERT_DIR CURL_CA_BUNDLE GIT_SSL_CAINFO CARGO_HTTP_CAINFO; do
    value="$(printf '%s\n' "$ORIGINAL_ENV" | sed -n "s/^$name=//p" | head -n 1)"
    [ -z "$value" ] || PASS_ENV+=("$name=$value")
done
as_build() {
    (cd "$BUILD_HOME" && runuser -u "$BUILD_USER" -- env -i HOME="$BUILD_HOME" \
        PATH="$BUILD_HOME/cargo/bin:/usr/bin:/bin" RUSTUP_HOME="$BUILD_HOME/rustup" \
        CARGO_HOME="$BUILD_HOME/cargo" "${PASS_ENV[@]}" "$@")
}
as_node() {
    (cd "$NODE_HOME" && runuser -u "$NODE_USER" -- env -i HOME="$NODE_HOME" PATH=/usr/bin:/bin "$@")
}

say "Rust"
if [ -x "$BUILD_HOME/cargo/bin/rustup" ] && [ -x "$BUILD_HOME/cargo/bin/cargo" ]; then
    info "rustup : déjà là ($BUILD_HOME/cargo/bin)"
else
    as_build curl --proto '=https' --tlsv1.2 -sSf -o "$BUILD_HOME/rustup-init.sh" https://sh.rustup.rs \
        || die "téléchargement de rustup impossible (https://sh.rustup.rs)."
    # No default toolchain: the source names the one it wants (rust-toolchain.toml) and
    # rustup fetches exactly that one at the first build.
    as_build sh "$BUILD_HOME/rustup-init.sh" -y -q --no-modify-path --profile minimal --default-toolchain none >/dev/null \
        || die "installation de rustup refusée."
    rm -f "$BUILD_HOME/rustup-init.sh"
    info "rustup installé pour le compte $BUILD_USER seulement"
fi

say "Source de Canary"
if [ ! -d "$SRC/.git" ]; then
    [ ! -e "$SRC" ] || die "$SRC existe et n'est pas une copie git : le mettre de côté, puis relancer."
    as_build git clone --quiet "$CANARY_REPO" "$SRC"
    info "copie de $CANARY_REPO dans $SRC"
fi
src_git() { as_build git -C "$SRC" "$@"; }
src_git cat-file -e "$CANARY_COMMIT^{commit}" 2>/dev/null || src_git fetch --quiet --tags origin
src_git cat-file -e "$CANARY_COMMIT^{commit}" 2>/dev/null || die "commit $CANARY_COMMIT introuvable dans $CANARY_REPO."
# A file of the project changed by hand would not be the code that was read.
CHANGED="$(src_git status --porcelain --untracked-files=no)"
[ -z "$CHANGED" ] || die "des fichiers de $SRC ont été modifiés à la main :
$CHANGED
Les remettre (git checkout -- .) ou mettre $SRC de côté, puis relancer."
for needed in Cargo.toml Cargo.lock rust-toolchain.toml crates/canary-cli/Cargo.toml crates/canary-node/src/rpc.rs; do
    src_git cat-file -e "$CANARY_COMMIT:$needed" 2>/dev/null || die "fichier attendu absent de ce commit : $needed. Rien n'a été changé."
done
src_git -c advice.detachedHead=false checkout --quiet --detach "$CANARY_COMMIT"
[ "$(src_git rev-parse HEAD)" = "$CANARY_COMMIT" ] || die "la copie n'est pas au commit demandé."
VERSION="$(src_git show "$CANARY_COMMIT:Cargo.toml" | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n 1)"
info "commit $CANARY_COMMIT (version $VERSION du projet)"
if [ "$CANARY_COMMIT" != "$REVIEWED_COMMIT" ]; then
    info "ATTENTION : ce commit n'est pas celui que ce script a été essayé avec ($REVIEWED_COMMIT)."
    info "            Son code n'a pas été relu. Les contrôles ci-dessous sont faits quand même."
fi

say "Compilation"
BUILT="$SRC/target/release/canary"
if [ -x "$BUILT" ] && [ "$(cat "$STAMP" 2>/dev/null || true)" = "$CANARY_COMMIT" ]; then
    info "déjà compilé pour ce commit : non refait"
else
    info "compilation de canary (quelques minutes ; la première fois, Rust et les bibliothèques sont téléchargés)…"
    rm -f "$STAMP"
    BUILD_LOG="$BUILD_HOME/build.log"
    # --locked: the versions of every library are the ones the project's Cargo.lock names.
    if ! (cd "$SRC" && runuser -u "$BUILD_USER" -- env -i HOME="$BUILD_HOME" \
            PATH="$BUILD_HOME/cargo/bin:/usr/bin:/bin" RUSTUP_HOME="$BUILD_HOME/rustup" \
            CARGO_HOME="$BUILD_HOME/cargo" "${PASS_ENV[@]}" \
            cargo build --release --locked -p canary-cli) > "$BUILD_LOG" 2>&1; then
        tail -n 25 "$BUILD_LOG" | sed 's/^/   /'
        die "la compilation échoue (journal complet : $BUILD_LOG). Rien n'a été installé."
    fi
    [ -x "$BUILT" ] || die "la compilation n'a pas produit $BUILT. Rien n'a été installé."
    as_build sh -c "printf '%s\n' '$CANARY_COMMIT' > '$STAMP'"
    info "compilé : $(tail -n 1 "$BUILD_LOG" | sed 's/^ *//')"
fi

# The checks run on the program just built, before it replaces the one in service.
say "Contrôles"
GENESIS_OUT="$(as_build "$BUILT" genesis --network mainnet 2>&1)" || { printf '%s\n' "$GENESIS_OUT" | sed 's/^/   /'; die "« canary genesis » échoue : rien n'a été installé."; }
FOUND="$(printf '%s\n' "$GENESIS_OUT" | sed -n 's/^genesis: //p')"
if [ "$FOUND" = "$MAINNET_GENESIS" ]; then
    info "bloc d'origine du réseau principal : $FOUND (identique à celui du projet)"
else
    die "bloc d'origine calculé : ${FOUND:-aucun} ; attendu : $MAINNET_GENESIS. Rien n'a été installé."
fi
printf '%s\n' "$GENESIS_OUT" | grep -qx 'launchable: true' || die "le programme dit que le réseau principal ne peut pas démarrer (launchable). Rien n'a été installé."
if [ "$SKIP_SELFTEST" -eq 1 ]; then
    info "essai privé du projet : sauté (--skip-selftest)"
else
    # "canary devnet": three private nodes on 127.0.0.1, mining, one payment confirmed.
    SELFTEST="$(as_build timeout 300 "$BUILT" devnet 2>&1)" || { printf '%s\n' "$SELFTEST" | tail -n 15 | sed 's/^/   /'; die "l'essai privé du projet (canary devnet) échoue : rien n'a été installé."; }
    printf '%s\n' "$SELFTEST" | grep -q '^devnet ok' || { printf '%s\n' "$SELFTEST" | tail -n 15 | sed 's/^/   /'; die "l'essai privé du projet ne finit pas par « devnet ok » : rien n'a été installé."; }
    info "essai privé du projet (3 nœuds, minage, un paiement) : réussi"
fi

say "Installation"
PROGRAM_CHANGED=1
if [ -x "$BIN" ] && cmp -s "$BUILT" "$BIN"; then
    PROGRAM_CHANGED=0
    info "$BIN : déjà ce programme"
else
    install -m 0755 -o root -g root "$BUILT" "$BIN.new"
    mv -f "$BIN.new" "$BIN"
    info "$BIN installé"
fi
printf '%s\n' "$CANARY_COMMIT" > "$BASE/installed-commit"

# Seeds. The program forgets its own two seeds as soon as another one is given: the file
# always starts with them.
if [ "$SEEDS_GIVEN" -eq 1 ] || [ ! -f "$SEED_FILE" ]; then
    {
        printf '# Canary: nodes called at start, one per line (written by install-node.sh).\n'
        printf '%s\n' "${PUBLIC_SEEDS[@]}"
        for seed in "${SEEDS[@]}"; do printf '%s\n' "$seed"; done
    } > "$SEED_FILE.tmp"
    chmod 0644 "$SEED_FILE.tmp"; mv -f "$SEED_FILE.tmp" "$SEED_FILE"
fi
info "nœuds appelés au démarrage : $(grep -v '^#' "$SEED_FILE" | tr '\n' ' ')"

# The node prints its state once a second on one line that it rewrites in place. In a
# journal that makes one endless line. This filter keeps every other line, and one state
# line when the number of peers or the mining state changes, or after five minutes.
cat > "$LIBEXEC/status-filter" <<'EOF'
#!/bin/bash
shown=""; last=-300
while IFS= read -r -d $'\r' chunk || [ -n "$chunk" ]; do
    while IFS= read -r line; do
        [ -n "${line// /}" ] || continue
        case "$line" in
            height\ *\ peers\ *)
                # shellcheck disable=SC2086
                set -- $line
                if [ "$4:$5" != "$shown" ] || [ $((SECONDS - last)) -ge 300 ]; then
                    printf '%s\n' "$line"; shown="$4:$5"; last=$SECONDS
                fi ;;
            *)  printf '%s\n' "$line" ;;
        esac
    done <<< "$chunk"
done
EOF
# "exec": the node itself is the main process of the service, so that the stop signal of
# the unit (SIGINT, the program's clean stop) goes to it and not to the filter.
cat > "$LIBEXEC/run-node" <<EOF
#!/bin/bash
exec $BIN node --network mainnet --datadir $NODE_HOME --seed-file $SEED_FILE > >(exec $LIBEXEC/status-filter) 2>&1
EOF
# Wallet and RPC commands must run as the node's account: a wallet or a cookie written by
# root could not be read or saved by the node.
cat > "$CTL" <<EOF
#!/bin/bash
# canaryctl: one canary command on this machine's node (written by install-node.sh).
case "\${1:-}" in
    status|peers|rpc|wallet|mine-start|mine-stop) ;;
    *)  echo "Usage : canaryctl status | peers | rpc MÉTHODE [PARAMÈTRES] | wallet … | mine-start | mine-stop" >&2; exit 2 ;;
esac
[ "\$(id -u)" -eq 0 ] || { echo "canaryctl : à lancer en root." >&2; exit 1; }
cd $NODE_HOME || exit 1
exec runuser -u $NODE_USER -- env -i HOME=$NODE_HOME PATH=/usr/bin:/bin $BIN "\$@" --datadir $NODE_HOME
EOF
# The watch. Seen on Olivier's node on 2026-12-24: the program kept following the network
# while its RPC port had closed for good (its RPC server ends at the first error it gets
# when taking a connection, without a word in the journal), and the pool stayed paused for
# five hours. Once a minute: if the node runs, has answered on its RPC port since it
# started, and that port has now been closed three times in a row, the node is restarted.
# A node that is still reading its chain at start has not opened the port yet: left alone.
cat > "$LIBEXEC/watch-node" <<EOF
#!/bin/bash
STATE=/run/canary-node-watch
systemctl is-active --quiet canary-node || { rm -f "\$STATE"; exit 0; }
PID="\$(systemctl show -p MainPID --value canary-node)"
case "\$PID" in ''|0|*[!0-9]*) exit 0 ;; esac
OLD=""; SEEN=0; FAILS=0
[ ! -r "\$STATE" ] || read -r OLD SEEN FAILS < "\$STATE" || true
case "\$SEEN\$FAILS" in *[!0-9]*|'') SEEN=0; FAILS=0 ;; esac
[ "\$OLD" = "\$PID" ] || { SEEN=0; FAILS=0; }
if timeout 3 bash -c 'exec 3<>/dev/tcp/127.0.0.1/$RPC_PORT' 2>/dev/null; then
    SEEN=1; FAILS=0
elif [ "\$SEEN" -eq 1 ]; then
    FAILS=\$((FAILS + 1))
fi
printf '%s %s %s\\n' "\$PID" "\$SEEN" "\$FAILS" > "\$STATE"
if [ "\$FAILS" -ge 3 ]; then
    echo "the node (process \$PID) runs but its RPC port $RPC_PORT is closed (\$FAILS checks in a row, \$(ls /proc/\$PID/fd 2>/dev/null | wc -l) files open): restarting canary-node"
    rm -f "\$STATE"
    systemctl restart canary-node
fi
EOF
chmod 0755 "$LIBEXEC/status-filter" "$LIBEXEC/run-node" "$LIBEXEC/watch-node" "$CTL"
info "écrits : $LIBEXEC/run-node, $LIBEXEC/status-filter, $LIBEXEC/watch-node, $CTL"

say "Service"
install -d -m 0755 /etc/systemd/system
cat > /etc/systemd/system/canary-node.service <<EOF
[Unit]
Description=Canary node (canary node, mainnet)
After=network-online.target
Wants=network-online.target

[Service]
Type=exec
User=$NODE_USER
Group=$NODE_USER
WorkingDirectory=$NODE_HOME
UMask=0077
ExecStart=$LIBEXEC/run-node
# The program stops cleanly on SIGINT only (its Ctrl-C). "mixed": that signal goes to the
# node alone; the filter ends by itself when the node closes its output.
KillSignal=SIGINT
KillMode=mixed
TimeoutStopSec=60
Restart=always
RestartSec=5
NoNewPrivileges=yes
# The program dials its seed nodes again every 30 seconds even while it is connected to
# them, and keeps each of those extra connections for up to an hour: 544 sockets open for 2
# peers on Olivier's node on 2026-12-24. With the usual limit of 1024 open files, the RPC
# server can be refused a connection, which ends it for good.
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/canary-node-watch.service <<EOF
[Unit]
Description=Canary node: restart it when its RPC port has closed while it runs

[Service]
Type=oneshot
ExecStart=$LIBEXEC/watch-node
EOF
cat > /etc/systemd/system/canary-node-watch.timer <<EOF
[Unit]
Description=Canary node: check its RPC port every minute

[Timer]
OnBootSec=2min
OnUnitActiveSec=1min
AccuracySec=5s

[Install]
WantedBy=timers.target
EOF
chmod 0644 /etc/systemd/system/canary-node.service /etc/systemd/system/canary-node-watch.service /etc/systemd/system/canary-node-watch.timer
info "unités écrites : canary-node.service, canary-node-watch.service et .timer (surveillance du port RPC)"

if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet canary-node
    systemctl enable --quiet --now canary-node-watch.timer
    # Restarted at each run so that an updated program or seed list is the one that runs.
    systemctl restart canary-node
    [ "$PROGRAM_CHANGED" -eq 0 ] || info "nœud (re)démarré avec le programme installé"
    # At start the node reads its whole chain again before it opens its RPC port.
    # Measured on Olivier's node on 2026-12-24: 5 min 50 s for 25,260 blocks.
    info "attente du nœud : il relit sa chaîne avant de répondre (six minutes pour 25 000 blocs ; vingt minutes au plus ici)…"
    INFO=""
    for _ in $(seq 1 1200); do
        INFO="$(as_node "$BIN" rpc getblockchaininfo --datadir "$NODE_HOME" 2>/dev/null || true)"
        [ -z "$INFO" ] || break
        sleep 1
    done
    if [ -n "$INFO" ]; then
        if printf '%s\n' "$INFO" | grep -q "\"genesis\": \"$MAINNET_GENESIS\"" && printf '%s\n' "$INFO" | grep -q '"network": "mainnet"'; then
            info "le nœud répond : réseau principal, bloc d'origine attendu"
        else
            info "ATTENTION : le nœud répond, mais pas avec le réseau ou le bloc d'origine attendus :"
            printf '%s\n' "$INFO" | sed 's/^/      /'
        fi
        printf '%s\n' "$INFO" | grep -q '"difficulty_upgrade": {' \
            && info "règle de difficulté du 24/12/2026 : connue de ce programme" \
            || info "ATTENTION : ce programme n'annonce pas la règle de difficulté du 24/12/2026 (difficulty_upgrade)."
        printf '%s\n' "$INFO" | grep -q '"asert_retune": {' \
            && info "règle de difficulté du 25/12/2026 12:00 UTC : connue de ce programme" \
            || info "ATTENTION : ce programme n'annonce pas la règle de difficulté du 25/12/2026 12:00 UTC (asert_retune) : il quittera le réseau à cette heure-là."
        as_node "$BIN" status --datadir "$NODE_HOME" 2>&1 | sed 's/^/   /'
    else
        info "ATTENTION : le nœud ne répond pas encore sur 127.0.0.1:$RPC_PORT après vingt minutes. S'il relit toujours sa chaîne,"
        info "            « canaryctl status » répondra quand il aura fini. Dernières lignes de son journal :"
        journalctl -u canary-node -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi
else
    info "systemd inactif sur cette machine : service non démarré"
fi

say "Terminé"
info "Suivre le nœud   : journalctl -u canary-node -f"
info "État du nœud     : canaryctl status        (hauteur, pairs, synchronisation)"
info "Pairs            : canaryctl peers"
info "La hauteur doit rejoindre celle du réseau : https://canarycoin.si (explorateur du projet)."
info "La première synchronisation revérifie chaque bloc : compter plus d'une heure."
info "Étape suivante   : ./install-wallet.sh (portefeuille dans le nœud), quand le nœud suit le réseau"
