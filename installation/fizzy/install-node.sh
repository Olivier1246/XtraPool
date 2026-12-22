#!/usr/bin/env bash
# FIZZY (FZY) node for XtraPool: step 1 of 3, on the machine that will hold the node, the
# pool wallet and the pool program (a container of the local network, not the pool server).
#
# The FIZZY project only ships a Windows package. Its programs are Python scripts that look
# for two native libraries: this script builds both for Linux, from the project's own C
# source (FIZZYHASH) and from tevador's RandomX. It then checks them (official RandomX
# vector, hash of the mainnet genesis block, the project's own self-test) before anything
# is started.
#
# What it installs:
#   /opt/fizzy/app                 the FIZZY programs, at one fixed commit, owned by root
#   /opt/fizzy/src/RandomX         RandomX source and build
#   account "fizzy"                runs the node; data in /var/lib/fizzy/chain
#   fizzy-node.service             the node, listening on 127.0.0.1:8645 only
#
# The node follows the chain by asking its peers: nothing has to be opened to the Internet.
# It holds no key. It can be run again: what is there is kept, and the programs are rebuilt
# only when the commit asked for changes.
#
# Usage (as root):   ./install-node.sh
#
# Tried on the lab (Ubuntu 24.04, Python 3.13) on 2026-12-21. Starting the service through
# systemd, and a Proxmox container, could not be tried there.

set -euo pipefail
# The system's own programs only: the Python that runs the checks below is then the very
# one the services will run (/usr/bin/python3).
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

FIZZY_REPO="https://github.com/brucebogue35-web/FIZZY"
# Tag v2.2.0 (security release of 22/12/2026: new seed addresses, checkpoints at blocks 100
# and 120, reorganisations limited to 50 blocks). Its changes to the node, the pool, the wallet,
# the miner and the file check since v2.1.0 were read, and it was tried. Another commit is
# not known to this script. Tried before: v2.1.0, 7f65bb569187b7387695118c30c333b0f0fe5cdb.
FIZZY_COMMIT="41c4ea6d4f08126181fa689ac4fbceca84a893bc"
REVIEWED_COMMIT="$FIZZY_COMMIT"
RANDOMX_REPO="https://github.com/tevador/RandomX"
# Tag v1.2.1. With it the 33 first mainnet blocks give the hashes the network published.
RANDOMX_COMMIT="102f8acf90a7649ada410de5499a7ec62e49e1da"
# Printed by the project (README) and by its seed node.
MAINNET_GENESIS="e3c0171998eff48f1d529bd2d70d6e3fc7c4c27ebdb511229f83b66ab14c1b66"

APP=/opt/fizzy/app
SRC=/opt/fizzy/src
NODE_USER=fizzy
NODE_HOME=/var/lib/fizzy
NODE_HOST=127.0.0.1
NODE_PORT=8645
PEERS=()
SKIP_PACKAGES=0
SKIP_SELFTEST=0

usage() {
    cat <<'EOF'
Usage: install-node.sh [options]          (as root)

  --ref COMMIT       FIZZY commit to install, 40 hexadecimal characters
                     (default: the one this script was tried with, tag v2.2.0).
                     Any other commit has NOT been read: its self-test still runs.
  --listen ADDRESS   Address the node listens on (default 127.0.0.1: only programs of
                     this machine reach it, which is all the pool needs). The node's port
                     has no login: with another address, close it with the firewall
  --port PORT        Port of the node (default 8645)
  --peer URL         One more peer, for example http://192.168.0.20:8645 (can be repeated).
                     The project's seed node is always used
  --skip-packages    Do not install system packages (they must already be there)
  --skip-selftest    Do not run the project's self-test (about 15 seconds, local ports
                     8661 to 8664). The two hash checks are always run
  -h, --help         This help
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --ref)            FIZZY_COMMIT="${2:-}"; shift 2 ;;
        --listen)         NODE_HOST="${2:-}"; shift 2 ;;
        --port)           NODE_PORT="${2:-}"; shift 2 ;;
        --peer)           PEERS+=("${2:-}"); shift 2 ;;
        --skip-packages)  SKIP_PACKAGES=1; shift ;;
        --skip-selftest)  SKIP_SELFTEST=1; shift ;;
        -h|--help)        usage; exit 0 ;;
        *)                usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
[[ "$FIZZY_COMMIT" =~ ^[0-9a-f]{40}$ ]] || die "--ref : un commit complet, 40 caractères hexadécimaux."
[[ "$NODE_HOST" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || die "--listen : une adresse IPv4."
[[ "$NODE_PORT" =~ ^[0-9]{2,5}$ ]] && [ "$NODE_PORT" -ge 1024 ] && [ "$NODE_PORT" -le 65535 ] || die "--port : entre 1024 et 65535."
for peer in "${PEERS[@]}"; do
    [[ "$peer" =~ ^https?://[A-Za-z0-9.-]+(:[0-9]{1,5})?$ ]] || die "--peer : une adresse du type http://HÔTE:PORT ($peer)."
done
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : ce script installe les paquets sur Debian ou Ubuntu seulement (sinon --skip-packages)."
    PACKAGES=(git ca-certificates curl build-essential cmake python3 util-linux)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi
for tool in git curl gcc g++ cmake make python3 runuser; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done
# The programs use the standard library only, scrypt included (wallet encryption).
python3 - <<'PY' || die "python3 : version 3.9 au moins, avec hashlib.scrypt et ctypes."
import sys, hashlib, ctypes
assert sys.version_info >= (3, 9) and hasattr(hashlib, "scrypt")
PY
info "python3 : $(python3 -c 'import platform; print(platform.python_version())') (le projet annonce 3.12 ; ce script a été essayé avec 3.13 et 3.14)"
grep -qw aes /proc/cpuinfo 2>/dev/null || info "ATTENTION : le processeur n'annonce pas AES ; RandomX fonctionnera en logiciel, plus lentement."

say "Programmes FIZZY"
install -d -m 0755 /opt/fizzy "$SRC"
FRESH=0
if [ ! -d "$APP/.git" ]; then
    [ ! -e "$APP" ] || die "$APP existe et n'est pas une copie git : le mettre de côté, puis relancer."
    git clone --quiet "$FIZZY_REPO" "$APP"
    info "copie de $FIZZY_REPO dans $APP"
    FRESH=1
fi
git -C "$APP" cat-file -e "$FIZZY_COMMIT^{commit}" 2>/dev/null || git -C "$APP" fetch --quiet origin
git -C "$APP" cat-file -e "$FIZZY_COMMIT^{commit}" 2>/dev/null || die "commit $FIZZY_COMMIT introuvable dans $FIZZY_REPO."
# A file of the project changed by hand would not be the code that was read.
CHANGED="$(git -C "$APP" status --porcelain --untracked-files=no)"
[ -z "$CHANGED" ] || die "des fichiers de $APP ont été modifiés à la main :
$CHANGED
Les remettre (git -C $APP checkout -- .) ou mettre $APP de côté, puis relancer."
# Asked of the commit itself, before the copy is switched to it.
for needed in fizzy_node.py fizzy_pool.py fizzy_wallet.py fizzy_miner.py params.py fizzyhash.c rx_source/fizzyrx.cpp rx_selftest.py test_all.py; do
    git -C "$APP" cat-file -e "$FIZZY_COMMIT:$needed" 2>/dev/null || die "fichier attendu absent de ce commit : $needed. Rien n'a été changé."
done
git -C "$APP" show "$FIZZY_COMMIT:params.py" | grep -q "^NETWORK = 'mainnet'" || die "params.py de ce commit n'est pas réglé sur le réseau principal. Rien n'a été changé."

# From here to the end of the controls, a failure puts back the programs that were installed
# before this run: the services must never be left with code that did not pass.
PREVIOUS="$(git -C "$APP" rev-parse HEAD)"
SWITCHED=0
BUILD=""
cleanup() {
    [ -z "$BUILD" ] || rm -rf "$BUILD"
    if [ "$SWITCHED" -eq 1 ]; then
        git -C "$APP" -c advice.detachedHead=false checkout --quiet --detach "$PREVIOUS" || true
        for kept in libfizzyhash.so libfizzyrx.so .xtrapool-build; do
            [ ! -e "$APP/$kept.previous~" ] || mv -f "$APP/$kept.previous~" "$APP/$kept"
        done
        printf '\n   Les programmes installés avant ce lancement sont remis (commit %s).\n' "$PREVIOUS" >&2
    fi
}
trap cleanup EXIT
if [ "$FRESH" -eq 0 ] && [ "$PREVIOUS" != "$FIZZY_COMMIT" ] && [ -f "$APP/.xtrapool-build" ]; then
    for kept in libfizzyhash.so libfizzyrx.so .xtrapool-build; do
        [ ! -e "$APP/$kept" ] || cp -p "$APP/$kept" "$APP/$kept.previous~"
    done
    SWITCHED=1
    info "commit installé jusqu'ici : $PREVIOUS"
fi
git -C "$APP" -c advice.detachedHead=false checkout --quiet --detach "$FIZZY_COMMIT"
[ "$(git -C "$APP" rev-parse HEAD)" = "$FIZZY_COMMIT" ] || die "la copie n'est pas au commit demandé."
info "commit $FIZZY_COMMIT ($(git -C "$APP" log -1 --format=%s | cut -c1-60))"
if [ "$FIZZY_COMMIT" != "$REVIEWED_COMMIT" ]; then
    info "ATTENTION : ce commit n'est pas celui que ce script a été essayé avec ($REVIEWED_COMMIT)."
    info "            Son code n'a pas été relu. Les contrôles ci-dessous sont faits quand même."
fi

say "RandomX"
if [ ! -d "$SRC/RandomX/.git" ]; then
    rm -rf "$SRC/RandomX"
    git clone --quiet "$RANDOMX_REPO" "$SRC/RandomX"
fi
git -C "$SRC/RandomX" cat-file -e "$RANDOMX_COMMIT^{commit}" 2>/dev/null || git -C "$SRC/RandomX" fetch --quiet origin
git -C "$SRC/RandomX" -c advice.detachedHead=false checkout --quiet --detach "$RANDOMX_COMMIT"
[ "$(git -C "$SRC/RandomX" rev-parse HEAD)" = "$RANDOMX_COMMIT" ] || die "RandomX n'est pas au commit attendu."
info "commit $RANDOMX_COMMIT (v1.2.1)"

say "Bibliothèques natives"
STAMP="$APP/.xtrapool-build"
WANTED="$FIZZY_COMMIT $RANDOMX_COMMIT"
if [ -f "$APP/libfizzyhash.so" ] && [ -f "$APP/libfizzyrx.so" ] && [ "$(cat "$STAMP" 2>/dev/null || true)" = "$WANTED" ]; then
    info "déjà compilées pour ces deux commits : non refaites"
else
    BUILD="$(mktemp -d /tmp/fizzy-build.XXXXXX)"
    gcc -O3 -shared -fPIC -o "$BUILD/libfizzyhash.so" "$APP/fizzyhash.c"
    info "libfizzyhash.so compilée"
    cmake -S "$SRC/RandomX" -B "$SRC/RandomX/build-fizzy" -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON >/dev/null
    cmake --build "$SRC/RandomX/build-fizzy" --target randomx -j "$(nproc)" >/dev/null
    g++ -O3 -DNDEBUG -std=c++17 -fPIC -I"$SRC/RandomX/src" -c "$APP/rx_source/fizzyrx.cpp" -o "$BUILD/fizzyrx.o"
    g++ -shared -Wl,-z,noexecstack -o "$BUILD/libfizzyrx.so" "$BUILD/fizzyrx.o" "$SRC/RandomX/build-fizzy/librandomx.a" -lpthread
    info "libfizzyrx.so compilée"
    install -m 0755 -o root -g root "$BUILD/libfizzyhash.so" "$BUILD/libfizzyrx.so" "$APP/"
    printf '%s\n' "$WANTED" > "$STAMP"
    rm -rf "$BUILD"; BUILD=""
fi
chown -R root:root "$APP"
chmod -R go-w "$APP"

say "Compte et dossiers"
if id "$NODE_USER" >/dev/null 2>&1; then
    info "compte $NODE_USER : déjà là"
else
    useradd --system --home-dir "$NODE_HOME" --shell /usr/sbin/nologin "$NODE_USER"
    info "compte $NODE_USER créé"
fi
install -d -m 0750 -o "$NODE_USER" -g "$NODE_USER" "$NODE_HOME" "$NODE_HOME/chain"

# Everything below runs the project's code without root rights and without any variable of
# the caller: FIZZY_GENESIS_DIFF and the like are test settings that change the chain.
as_node() { (cd "$APP" && runuser -u "$NODE_USER" -- env -i PATH=/usr/bin:/bin HOME="$NODE_HOME" PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1 "$@"); }

say "Contrôles"
VECTOR="$(as_node python3 rx_selftest.py vector 2>&1)" || { printf '%s\n' "$VECTOR" | sed 's/^/   /'; die "RandomX ne redonne pas la valeur de référence officielle : rien n'est démarré."; }
printf '%s\n' "$VECTOR" | sed 's/^/   /'
FOUND="$(as_node python3 -c '
import fizzyhash, fizzyrx, fizzy_node as N, params as P
assert fizzyhash.NATIVE and fizzyrx.NATIVE, "native libraries not loaded"
assert P.NETWORK == "mainnet"
print(N.make_genesis()["hash"])')" || die "les bibliothèques ne se chargent pas : rien n'est démarré."
if [ "$FOUND" = "$MAINNET_GENESIS" ]; then
    info "bloc d'origine du réseau principal : $FOUND (identique à celui du projet)"
else
    die "bloc d'origine calculé : $FOUND ; attendu : $MAINNET_GENESIS. Rien n'est démarré."
fi
# The project's own file check: which address signed this copy. The two .dll files of the
# Windows package are part of that list; the .so files built above are not.
VERIFY="$(as_node python3 fizzy_verify.py 2>&1)" && VERIFY_OK=1 || VERIFY_OK=0
printf '%s\n' "$VERIFY" | sed 's/^/   /'
[ "$VERIFY_OK" -eq 1 ] || info "ATTENTION : le contrôle d'intégrité du projet signale un écart (lignes ci-dessus)."
if [ "$SKIP_SELFTEST" -eq 1 ]; then
    info "auto-test du projet : sauté (--skip-selftest)"
else
    info "auto-test du projet (test_all.py, chaîne privée sur 127.0.0.1, une quinzaine de secondes)…"
    # One check of test_all.py fails by chance: it flips one bit of the nonce of a block mined
    # at difficulty 20 and expects the node to refuse it for lack of work, but the changed
    # header still meets that very low target about once in 40 runs (measured: 99 of 4000
    # headers with Python 3.13, 111 of 4000 with 3.14). Then the node rightly accepts the
    # block and the check says FAILED. The test is run again only when that check is the
    # only one that failed; any other failure stops here at once.
    RANDOM_CHECK='2.1 batch stops at a block with bad work'
    SELFTEST_LOG=/tmp/fizzy-selftest.log
    SELFTEST_TRIES=3
    attempt=1
    while :; do
        if as_node python3 test_all.py > "$SELFTEST_LOG" 2>&1; then
            info "auto-test : $(grep -v '^ALL OK$' "$SELFTEST_LOG" | grep -c ' OK$') contrôles réussis, aucun échec"
            break
        fi
        FAILED_CHECKS="$(grep -E '[^ ] +FAILED$' "$SELFTEST_LOG" | sed -E 's/ +FAILED$//' || true)"
        if [ "$FAILED_CHECKS" = "$RANDOM_CHECK" ] && [ "$attempt" -lt "$SELFTEST_TRIES" ]; then
            cp -f "$SELFTEST_LOG" "$SELFTEST_LOG.essai$attempt"
            info "essai $attempt : seul le contrôle « $RANDOM_CHECK » échoue. Il échoue par hasard environ"
            info "une fois sur 40 (un bit du nonce est inversé à la difficulté 20 du test, et le bloc reste parfois valable)."
            info "Nouvel essai (journal de celui-ci : $SELFTEST_LOG.essai$attempt)…"
            attempt=$((attempt + 1))
            continue
        fi
        grep -v ' OK$' "$SELFTEST_LOG" | tail -n 20 | sed 's/^/   /'
        if [ "$FAILED_CHECKS" = "$RANDOM_CHECK" ]; then
            die "le contrôle « $RANDOM_CHECK » échoue $SELFTEST_TRIES fois de suite : ce n'est plus le hasard (journal : $SELFTEST_LOG). Rien n'est démarré."
        fi
        die "l'auto-test du projet échoue (journal complet : $SELFTEST_LOG). Rien n'est démarré."
    done
fi

# The controls passed: what was kept of the previous programs is no longer needed.
PROGRAMS_CHANGED=0
if [ "$SWITCHED" -eq 1 ]; then
    rm -f "$APP/libfizzyhash.so.previous~" "$APP/libfizzyrx.so.previous~" "$APP/.xtrapool-build.previous~"
    SWITCHED=0
    PROGRAMS_CHANGED=1
    info "programmes passés du commit $PREVIOUS au commit $FIZZY_COMMIT"
fi

say "Service"
PEER_ARGS=""
[ ${#PEERS[@]} -eq 0 ] || PEER_ARGS=" --peers ${PEERS[*]}"
install -d -m 0755 /etc/systemd/system
cat > /etc/systemd/system/fizzy-node.service <<EOF
[Unit]
Description=FIZZY node (fizzy_node.py, mainnet)
After=network-online.target
Wants=network-online.target

[Service]
Type=exec
User=$NODE_USER
Group=$NODE_USER
WorkingDirectory=$APP
Environment=PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 PYTHONUTF8=1
ExecStart=/usr/bin/python3 $APP/fizzy_node.py --host $NODE_HOST --port $NODE_PORT --datadir $NODE_HOME/chain$PEER_ARGS
Restart=always
RestartSec=5
NoNewPrivileges=yes

[Install]
WantedBy=multi-user.target
EOF
chmod 0644 /etc/systemd/system/fizzy-node.service
info "unité écrite : /etc/systemd/system/fizzy-node.service"

LOCAL="http://127.0.0.1:$NODE_PORT"
[ "$NODE_HOST" = 127.0.0.1 ] || LOCAL="http://$NODE_HOST:$NODE_PORT"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet fizzy-node
    # Restarted at each run so that updated programs are the ones that run. The pool, if it
    # is installed, waits for the node and goes on by itself.
    systemctl restart fizzy-node
    # The pool runs the same programs: once they changed, it is restarted too, if it is there.
    # Its stop signal makes it write its register first (fizzy-pool.service).
    if [ "$PROGRAMS_CHANGED" -eq 1 ] && [ -f /etc/systemd/system/fizzy-pool.service ]; then
        systemctl try-restart fizzy-pool
        info "pool redémarrée avec les nouveaux programmes (si elle tournait)"
    fi
    ANSWER=""
    for _ in $(seq 1 30); do
        ANSWER="$(curl -s -m 3 "$LOCAL/info" || true)"
        [ -z "$ANSWER" ] || break
        sleep 1
    done
    if [ -n "$ANSWER" ]; then
        XP_GENESIS="$MAINNET_GENESIS" python3 - "$ANSWER" <<'PY' | sed 's/^/   /'
import json, os, sys
info = json.loads(sys.argv[1])
same = info.get("genesis") == os.environ["XP_GENESIS"] and info.get("network") == "mainnet"
print("le nœud répond : réseau %s, hauteur %s, version %s" % (info.get("network"), info.get("height"), info.get("version")))
print("bloc d'origine : %s" % ("celui du réseau principal" if same else "ATTENTION, ce n'est pas celui du réseau principal"))
print("pairs joints   : %d%s" % (len(info.get("peers") or []), "" if info.get("peers") else " (le premier contact peut prendre quelques secondes)"))
PY
    else
        info "ATTENTION : le nœud ne répond pas sur $LOCAL. Dernières lignes de son journal :"
        journalctl -u fizzy-node -n 15 --no-pager 2>&1 | sed 's/^/      /'
    fi
else
    info "systemd inactif sur cette machine : service non démarré"
fi

say "Terminé"
info "Suivre le nœud   : journalctl -u fizzy-node -f"
info "État du nœud     : curl -s $LOCAL/info"
info "La hauteur doit rejoindre celle du réseau : curl -s http://fizzycoin-cpu.ddns.net:8645/tip"
if [ "$NODE_HOST" != 127.0.0.1 ]; then
    info "ATTENTION : le nœud écoute sur $NODE_HOST sans identifiant. Limiter le port $NODE_PORT par le pare-feu."
fi
info "Étape suivante   : ./install-wallet.sh (portefeuille de la pool)"
