#!/usr/bin/env bash
# Internet Money (IMN) node for XtraPool: step 1, on the machine that will hold the node and,
# later, the pool (a container of the local network, not the pool server).
#
# The node is "imoney-node", built here from the project's public source
# (gitlab.com/internet-money-network/imoney) at one exact commit. The same build gives
# "imoney-stratum", the project's own pool server, which install-pool.sh puts in service.
#
# What it installs:
#   account "imoney-build"          compiles; its Rust toolchain and the source live in
#                                   /opt/imoney/build (nothing of it runs as a service)
#   /opt/imoney/bin                 imoney-node and imoney-stratum, owned by root (the build
#                                   before is kept beside it as /opt/imoney/bin.previous)
#   account "imoney"                runs the node; chain in /var/lib/imoney (that account only)
#   /etc/imoney/node.env            what this script was asked, for its next run (no secret)
#   imoney-node.service             the node: other nodes on 0.0.0.0:18555, its HTTP API,
#                                   explorer and wallet page on 127.0.0.1:18556 only
#   /usr/local/bin/imnctl           state, journals, backup of the pool's key
#
# The node signs nothing and holds no wallet: wallets send it signed transactions. It does
# write a key of its own in /var/lib/imoney/miner-key.hex on its first start; that key is
# used only if the node mines by itself, which this installation never asks for.
# The API stays on 127.0.0.1: the pool is on this machine. Port 18555 is the only one
# other machines need, and the node also works when nobody can reach it (it calls others).
#
# THE MAIN NETWORK started on 2027-01-01 00:00 UTC. Its first block is fixed by the release
# 1.0.0 of 2026-12-31, which is what this script builds when no option says otherwise. A
# source without that block (an older one) is refused for the main network.
#
# ONE CORRECTION is made to the project's source before it is compiled, in the pool program
# only (imoney-stratum, crates/imoney-stratum/src/runtime.rs, one line): when a payout would
# return to the pool a change smaller than the network relays (100000 atoms), that change is
# left to the transaction's fee, as the project's wallet does. Without it, such a payout is
# refused by every node and sent again unchanged for ever, and since the pool sends one
# payout at a time, nobody is paid any more. Seen on the main network on 2027-01-01 (release
# 1.0.1), still in the release 1.0.2. --no-pool-fix builds the source as it is.
#
# It can be run again: what is there is kept, the programs are built again only when the
# commit asked for changes (or that correction), and the chain folder is never touched.
#
# Usage (as root):   ./install-node.sh
#                    ./install-node.sh --tag vX.Y.Z --commit <40 hexadecimal characters>   (a later release)
#
# Tried on the lab (Ubuntu 24.04, no systemd) on 2026-12-26 and, with the release 1.0.0, on
# 2026-12-31 and 2027-01-01, on a private network (--devnet). Starting the services through
# systemd, a Proxmox container and joining the main network could not be tried there.
# The correction of the pool program: tried on the lab on 2027-01-02 (the project's tests
# and one more that fails without it), and by hand on the main network the same day.

set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

# The source that was read and tried: the release 1.0.0 (tag v1.0.0, 2026-12-31 16:02 UTC),
# the first one of the main network.
SRC_REPO="https://gitlab.com/internet-money-network/imoney.git"
REVIEWED_COMMIT="428e666270c5080687c8df788223b08d95cc1fb2"
SEEDS_DEFAULT="seed.internetmoneynetwork.org:18555,seed1.internetmoneynetwork.org:18555,seed2.internetmoneynetwork.org:18555,seed3.internetmoneynetwork.org:18555"

BASE=/opt/imoney
BUILD_HOME="$BASE/build"
SRC="$BUILD_HOME/src"
BIN="$BASE/bin"
STAMP="$BIN/.xtrapool-build"
# The correction made to the pool program before it is compiled (see the top of this file).
POOL_FIX_NAME=dust-change
POOL_SOURCE="crates/imoney-stratum/src/runtime.rs"
POOL_FIX_OLD='if gathered > total + fee {'
POOL_FIX_NEW='if gathered - total - fee >= imoney_core::constants::MIN_OUTPUT_ATOMS {'
ETC=/etc/imoney
NODE_ENV="$ETC/node.env"
BUILD_USER=imoney-build
NODE_USER=imoney
NODE_HOME=/var/lib/imoney
UNIT=/etc/systemd/system/imoney-node.service
CTL=/usr/local/bin/imnctl
RPC=127.0.0.1:18556

TAG=""; COMMIT=""
NETWORK=""; DEVNET=""
PEERS=""; PEERS_GIVEN=0
P2P_PORT=""
JOBS=""
SKIP_PACKAGES=0
POOL_FIX=1

usage() {
    cat <<'EOF'
Usage: install-node.sh [options]          (as root)

  --tag TAG --commit HEX
                       The release to build: its tag (v1.0.0) and its full commit, 40
                       hexadecimal characters, as the project publishes them. Both are
                       needed, and the tag must point to that commit. Without them, the
                       release that was read and tried is built: 1.0.0, the first one of
                       the main network
  --commit HEX         Alone: any commit of the project's main branch. NOT read or tried
  --network NAME       mainnet (default) or testnet (the project's public test network)
  --devnet NAME        A private network of that name instead (for the lab)
  --peers LIST         Nodes to call, HOST:PORT separated by commas. Default on the main
                       network: the project's four seeds. None by default elsewhere
  --no-peers           Call nobody
  --p2p-port PORT      Port other nodes reach this one on (default 18555)
  --jobs N             Compile with N processes (default: cargo's own choice)
  --no-pool-fix        Build the pool program exactly as the project wrote it, without
                       the correction of the small change (a payout can then block
                       all the following ones). For this run only
  --skip-packages      Do not install system packages (they must already be there)
  -h, --help           This help
EOF
}

say()  { printf '\n== %s\n' "$*"; }
info() { printf '   %s\n' "$*"; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --tag)            TAG="${2:-}"; shift 2 ;;
        --commit)         COMMIT="${2:-}"; shift 2 ;;
        --network)        NETWORK="${2:-}"; shift 2 ;;
        --devnet)         NETWORK=devnet; DEVNET="${2:-}"; shift 2 ;;
        --peers)          PEERS="${2:-}"; PEERS_GIVEN=1; shift 2 ;;
        --no-peers)       PEERS=""; PEERS_GIVEN=1; shift ;;
        --p2p-port)       P2P_PORT="${2:-}"; shift 2 ;;
        --jobs)           JOBS="${2:-}"; shift 2 ;;
        --skip-packages)  SKIP_PACKAGES=1; shift ;;
        --no-pool-fix)    POOL_FIX=0; shift ;;
        -h|--help)        usage; exit 0 ;;
        *)                usage >&2; die "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || die "à lancer en root."
HAVE_SYSTEMD=0; [ -d /run/systemd/system ] && HAVE_SYSTEMD=1

# What the last run was asked: kept unless an option says otherwise. No secret in that file.
kept() { [ -r "$NODE_ENV" ] && sed -n "s/^$1=\"\\(.*\\)\"\$/\\1/p" "$NODE_ENV" | tail -n 1 || true; }
[ -n "$TAG$COMMIT" ] || { TAG="$(kept NODE_TAG)"; COMMIT="$(kept NODE_COMMIT)"; }
[ -n "$COMMIT" ] || { [ -z "$TAG" ] || die "--tag demande aussi --commit (le commit complet de cette étiquette)."; COMMIT="$REVIEWED_COMMIT"; }
[[ "$COMMIT" =~ ^[0-9a-f]{40}$ ]] || die "--commit : le commit complet, 40 caractères hexadécimaux."
[ -z "$TAG" ] || [[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.-]*$ ]] || die "--tag : une étiquette du type v1.0.0."
[ -n "$NETWORK" ] || { NETWORK="$(kept NODE_NETWORK)"; DEVNET="$(kept NODE_DEVNET)"; }
[ -n "$NETWORK" ] || NETWORK=mainnet
case "$NETWORK" in
    mainnet|testnet) DEVNET="" ;;
    devnet) [[ "$DEVNET" =~ ^[A-Za-z0-9_-]{1,32}$ ]] || die "--devnet : un nom de 1 à 32 lettres, chiffres, - ou _." ;;
    *) die "--network : mainnet ou testnet (ou --devnet NOM)." ;;
esac
if [ "$PEERS_GIVEN" -eq 0 ]; then
    PEERS="$(kept NODE_PEERS)"
    if [ -z "$PEERS" ] && [ ! -r "$NODE_ENV" ] && [ "$NETWORK" = mainnet ]; then PEERS="$SEEDS_DEFAULT"; fi
fi
[ -z "$PEERS" ] || [[ "$PEERS" =~ ^[A-Za-z0-9.-]{1,253}:[0-9]{2,5}(,[A-Za-z0-9.-]{1,253}:[0-9]{2,5})*$ ]] || die "--peers : HÔTE:PORT séparés par des virgules ($PEERS)."
[ -n "$P2P_PORT" ] || P2P_PORT="$(kept NODE_P2P_PORT)"
[ -n "$P2P_PORT" ] || P2P_PORT=18555
[[ "$P2P_PORT" =~ ^[0-9]{4,5}$ ]] && [ "$P2P_PORT" -ge 1024 ] && [ "$P2P_PORT" -le 65535 ] || die "--p2p-port : un port entre 1024 et 65535."
[ -z "$JOBS" ] || [[ "$JOBS" =~ ^[0-9]{1,2}$ ]] || die "--jobs : un nombre."

say "Paquets du système"
if [ "$SKIP_PACKAGES" -eq 1 ]; then
    info "étape sautée (--skip-packages)"
else
    command -v apt-get >/dev/null || die "apt-get introuvable : ce script installe les paquets sur Debian ou Ubuntu seulement (sinon --skip-packages)."
    PACKAGES=(ca-certificates curl git build-essential pkg-config jq python3 coreutils util-linux)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq "${PACKAGES[@]}" >/dev/null
    info "installés ou déjà présents : ${PACKAGES[*]}"
fi
for tool in curl git cc jq runuser install sha256sum; do
    command -v "$tool" >/dev/null || die "programme absent : $tool"
done

say "Système"
[ "$(uname -m)" = x86_64 ] || info "ATTENTION : processeur $(uname -m) ; seul x86_64 a été essayé."
# The project's own figures for a node that only verifies: 2 cores, 2 GB, 40 GB of disk.
MEM_MB="$(awk '/^MemTotal:/ { printf "%d", $2 / 1024 }' /proc/meminfo 2>/dev/null || true)"
if [[ "$MEM_MB" =~ ^[0-9]+$ ]]; then
    if [ "$MEM_MB" -lt 1900 ]; then
        info "ATTENTION : mémoire de cette machine : $MEM_MB Mo. Le projet demande 2 Go pour un nœud ; la compilation"
        info "            en demande autant. Non mesuré sur le réseau principal, qui n'existe pas encore."
    else
        info "mémoire : $MEM_MB Mo"
    fi
fi
DISK_GB="$(df -BG --output=avail /var/lib 2>/dev/null | tail -n 1 | tr -dc '0-9' || true)"
if [[ "$DISK_GB" =~ ^[0-9]+$ ]]; then
    if [ "$DISK_GB" -lt 40 ]; then info "ATTENTION : $DISK_GB Go libres sous /var/lib ; le projet demande 40 Go (10 à 14 Go de plus par an d'après lui)."; else info "disque libre sous /var/lib : $DISK_GB Go"; fi
fi

say "Comptes et dossiers"
for pair in "$BUILD_USER:$BUILD_HOME:Internet Money build" "$NODE_USER:$NODE_HOME:Internet Money node"; do
    name="${pair%%:*}"; rest="${pair#*:}"; home="${rest%%:*}"; comment="${rest#*:}"
    if id "$name" >/dev/null 2>&1; then
        info "compte $name : déjà là"
    else
        useradd --system --home-dir "$home" --no-create-home --shell /usr/sbin/nologin --comment "$comment" "$name"
        info "compte $name créé"
    fi
done
install -d -m 0755 -o root -g root "$BASE" "$ETC"
install -d -m 0750 -o "$BUILD_USER" -g "$BUILD_USER" "$BUILD_HOME"
install -d -m 0700 -o "$NODE_USER" -g "$NODE_USER" "$NODE_HOME"
as_build() { runuser -u "$BUILD_USER" -- env HOME="$BUILD_HOME" PATH="$BUILD_HOME/.cargo/bin:/usr/bin:/bin" "$@"; }

say "Source du projet"
BUILT=""; [ -r "$STAMP" ] && BUILT="$(sed -n '1p' "$STAMP")"
BUILT_TAG=""; [ -r "$STAMP" ] && BUILT_TAG="$(sed -n '3p' "$STAMP")"
# Fourth line: the correction the pool program in place was built with (nothing before 2027-01-02).
BUILT_FIX=""; [ -r "$STAMP" ] && BUILT_FIX="$(sed -n '4p' "$STAMP")"
WANTED_FIX="$POOL_FIX_NAME"; [ "$POOL_FIX" -eq 1 ] || WANTED_FIX="aucune"
NEW_BUILD=1
if [ "$BUILT" = "$COMMIT" ] && [ -x "$BIN/imoney-node" ] && [ -x "$BIN/imoney-stratum" ]; then NEW_BUILD=0; fi
# Same commit but not the same correction: built again. A source that already has the
# correction ("source") needs nothing more.
if [ "$NEW_BUILD" -eq 0 ] && [ "$BUILT_FIX" != "$WANTED_FIX" ] && [ "$BUILT_FIX" != source ]; then
    NEW_BUILD=1
    info "programmes en place : correction de la pool « ${BUILT_FIX:-aucune} », demandée « $WANTED_FIX » : ils sont compilés à nouveau"
fi
if [ "$NEW_BUILD" -eq 0 ] && [ "${TAG:-sans étiquette}" = "$BUILT_TAG" ]; then
    info "déjà compilé : commit $COMMIT (version $(sed -n '2p' "$STAMP"), $BUILT_TAG, correction de la pool : $BUILT_FIX)"
else
    # The repository is read again whenever the commit or the tag asked for is not the one
    # of the programs in place: a tag is never taken on trust.
    if [ -d "$SRC/.git" ]; then
        as_build git -C "$SRC" remote set-url origin "$SRC_REPO"
        as_build git -C "$SRC" fetch --quiet --tags --force origin || die "lecture du dépôt en échec ($SRC_REPO)."
    else
        as_build git clone --quiet "$SRC_REPO" "$SRC" || die "copie du dépôt en échec ($SRC_REPO)."
    fi
    as_build git -C "$SRC" cat-file -e "$COMMIT^{commit}" 2>/dev/null || die "le commit $COMMIT n'existe pas dans le dépôt du projet."
    if [ -n "$TAG" ]; then
        TAG_COMMIT="$(as_build git -C "$SRC" rev-parse --verify --quiet "refs/tags/$TAG^{commit}" || true)"
        [ -n "$TAG_COMMIT" ] || die "l'étiquette $TAG n'existe pas dans le dépôt du projet."
        [ "$TAG_COMMIT" = "$COMMIT" ] || die "l'étiquette $TAG désigne le commit $TAG_COMMIT, pas $COMMIT. Rien n'est compilé."
        info "étiquette $TAG : bien le commit demandé"
    fi
    if [ "$NEW_BUILD" -eq 1 ]; then
        as_build git -C "$SRC" checkout --quiet --force --detach "$COMMIT"
        as_build git -C "$SRC" clean -qfd
        [ "$(as_build git -C "$SRC" rev-parse HEAD)" = "$COMMIT" ] || die "la source n'est pas au commit demandé."
        info "source au commit $COMMIT"
    else
        printf '%s\n%s\n%s\n%s\n' "$COMMIT" "$(sed -n '2p' "$STAMP")" "${TAG:-sans étiquette}" "$BUILT_FIX" > "$STAMP"
        info "déjà compilé : commit $COMMIT (version $(sed -n '2p' "$STAMP"))"
    fi
fi
# A run that stopped half-way may have left the source at another commit: put it back.
[ "$(as_build git -C "$SRC" rev-parse HEAD 2>/dev/null)" = "$COMMIT" ] || as_build git -C "$SRC" checkout --quiet --force --detach "$COMMIT" || die "la source gardée dans $SRC ne revient pas au commit $COMMIT."
VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$SRC/Cargo.toml" | head -n 1)"
[ -n "$VERSION" ] || die "version illisible dans $SRC/Cargo.toml."
[ "$COMMIT" = "$REVIEWED_COMMIT" ] || info "ATTENTION : ce commit n'est pas celui qui a été lu et essayé (${REVIEWED_COMMIT:0:12})."
# The main network's first block carries a Bitcoin block of 2026-12-31. A source where that
# field is empty would make another first block: a node alone on a chain of its own.
GENESIS="$SRC/crates/imoney-node/src/genesis.rs"
grep -q 'LAUNCH_PROOF' "$GENESIS" || die "champ LAUNCH_PROOF absent de $GENESIS : le code a changé, à relire avant d'installer."
if [ "$NETWORK" = mainnet ]; then
    if grep -Eq 'pub const LAUNCH_PROOF: &str = "";' "$GENESIS"; then
        die "cette source (version $VERSION) n'a pas encore le premier bloc du réseau principal (LAUNCH_PROOF vide) : il faut la version 1.0.0 ou une suivante (sans option, ou --tag et --commit). Pour un essai : --network testnet ou --devnet NOM."
    fi
    info "premier bloc du réseau principal : $(sed -n 's/^pub const LAUNCH_PROOF: &str = "\(.*\)";$/bloc Bitcoin \1/p' "$GENESIS")"
fi

if [ "$NEW_BUILD" -eq 1 ]; then
    say "Correction du programme de pool"
    # Always from the project's own file: a correction left by an earlier run or made by hand goes.
    as_build git -C "$SRC" checkout --quiet --force "$COMMIT" -- "$POOL_SOURCE" || die "fichier $POOL_SOURCE illisible au commit $COMMIT."
    HAS_OLD="$(grep -cF "$POOL_FIX_OLD" "$SRC/$POOL_SOURCE" || true)"
    IN_SOURCE=0; [ "$HAS_OLD" -ne 0 ] || ! grep -q 'MIN_OUTPUT_ATOMS' "$SRC/$POOL_SOURCE" || IN_SOURCE=1
    if [ "$IN_SOURCE" -eq 1 ]; then
        APPLIED_FIX=source
        info "inutile : cette source tient déjà compte du minimum d'une sortie (MIN_OUTPUT_ATOMS dans $POOL_SOURCE)"
    elif [ "$POOL_FIX" -eq 0 ]; then
        APPLIED_FIX=aucune
        info "ATTENTION : --no-pool-fix, le programme de pool est compilé tel que le projet l'a écrit."
        [ "$HAS_OLD" -eq 0 ] || info "Un paiement dont la monnaie rendue est sous 100000 unités bloquera tous les suivants."
    elif [ "$HAS_OLD" -eq 1 ]; then
        grep -q '^pub const MIN_OUTPUT_ATOMS: u64' "$SRC/crates/imoney-core/src/constants.rs" \
            || die "MIN_OUTPUT_ATOMS absent de crates/imoney-core/src/constants.rs : le code a changé, la correction est à relire (ou --no-pool-fix)."
        as_build sed -i "s/$POOL_FIX_OLD/$POOL_FIX_NEW/" "$SRC/$POOL_SOURCE"
        [ "$(grep -cF "$POOL_FIX_NEW" "$SRC/$POOL_SOURCE" || true)" -eq 1 ] && [ "$(grep -cF "$POOL_FIX_OLD" "$SRC/$POOL_SOURCE" || true)" -eq 0 ] \
            || die "la correction n'a pas pris dans $POOL_SOURCE. Rien n'est compilé."
        APPLIED_FIX="$POOL_FIX_NAME"
        info "faite ($POOL_FIX_NAME) : une monnaie rendue sous 100000 unités est laissée aux frais de la transaction"
        info "$(as_build git -C "$SRC" diff --stat -- "$POOL_SOURCE" | tail -n 1 | sed 's/^ *//')"
    else
        die "la ligne à corriger est introuvable dans $POOL_SOURCE et rien n'y montre que le projet l'a corrigée : le code a changé, à relire. Pour compiler quand même la source telle quelle : --no-pool-fix."
    fi

    say "Rust"
    if [ ! -x "$BUILD_HOME/.cargo/bin/rustup" ]; then
        info "installation de rustup pour le compte $BUILD_USER (sh.rustup.rs)"
        curl -fsSL --retry 3 --max-time 300 -o "$BUILD_HOME/rustup-init.sh" https://sh.rustup.rs || die "téléchargement de rustup en échec."
        chown "$BUILD_USER:$BUILD_USER" "$BUILD_HOME/rustup-init.sh"
        as_build sh "$BUILD_HOME/rustup-init.sh" -y --quiet --profile minimal --default-toolchain none --no-modify-path >/dev/null || die "installation de rustup en échec."
        rm -f "$BUILD_HOME/rustup-init.sh"
    fi
    # The version of Rust is the one the project pins (rust-toolchain.toml); rustup fetches it.
    info "$(cd "$SRC" && as_build cargo --version 2>/dev/null | tail -n 1)"

    say "Compilation (version $VERSION ; quelques minutes)"
    BUILD_ARGS=(build --release --locked -p imoney-node -p imoney-stratum)
    [ -z "$JOBS" ] || BUILD_ARGS+=(--jobs "$JOBS")
    ( cd "$SRC" && as_build cargo "${BUILD_ARGS[@]}" ) 2>&1 | grep -E '^(error|warning: unused|\s+Finished)' || true
    for program in imoney-node imoney-stratum; do
        [ -x "$SRC/target/release/$program" ] || die "la compilation n'a pas produit $program. La relancer à la main pour lire l'erreur : cd $SRC && runuser -u $BUILD_USER -- env HOME=$BUILD_HOME PATH=$BUILD_HOME/.cargo/bin:/usr/bin:/bin cargo build --release --locked -p imoney-node -p imoney-stratum"
        SAID="$(as_build "$SRC/target/release/$program" --version 2>/dev/null || true)"
        [ "$SAID" = "$program $VERSION" ] || die "$program se dit « ${SAID:-rien} », pas « $program $VERSION ». Rien n'est installé."
    done
    info "compilés : imoney-node $VERSION, imoney-stratum $VERSION"

    # Which services are stopped while the programs are replaced, to be started again afterwards.
    RESTART=()
    if [ "$HAVE_SYSTEMD" -eq 1 ]; then
        for unit in imoney-solo imoney-pool imoney-node; do
            if systemctl is-active --quiet "$unit" 2>/dev/null; then RESTART=("$unit" "${RESTART[@]}"); systemctl stop "$unit"; info "$unit arrêté le temps de la mise à jour"; fi
        done
    elif pgrep -u "$NODE_USER" -x imoney-node >/dev/null 2>&1; then
        die "un nœud tourne sous le compte $NODE_USER et systemd est inactif : l'arrêter d'abord."
    fi
    if [ -d "$BIN" ]; then rm -rf "$BIN.previous"; mv "$BIN" "$BIN.previous"; info "programmes précédents gardés : $BIN.previous"; fi
    install -d -m 0755 -o root -g root "$BIN"
    install -m 0755 -o root -g root "$SRC/target/release/imoney-node" "$SRC/target/release/imoney-stratum" "$BIN/"
    printf '%s\n%s\n%s\n%s\n' "$COMMIT" "$VERSION" "${TAG:-sans étiquette}" "$APPLIED_FIX" > "$STAMP"; chmod 0644 "$STAMP"
    info "installés : $BIN/imoney-node, $BIN/imoney-stratum"
    info "empreintes SHA-256 : $(cd "$BIN" && sha256sum imoney-node imoney-stratum | awk '{ printf "%s %s  ", $2, substr($1, 1, 16) }')"
else
    RESTART=()
fi

say "Réglages du nœud"
NODE_ARGS=(--data-dir "$NODE_HOME" --p2p-bind "0.0.0.0:$P2P_PORT" --rpc-bind "$RPC")
case "$NETWORK" in testnet) NODE_ARGS+=(--testnet) ;; devnet) NODE_ARGS+=(--devnet "$DEVNET") ;; esac
[ -z "$PEERS" ] || NODE_ARGS+=(--peers "$PEERS")
{
    printf '# Written by install-node.sh: what it was asked, for its next run. No secret here.\n'
    printf 'NODE_VERSION="%s"\nNODE_TAG="%s"\nNODE_COMMIT="%s"\nNODE_NETWORK="%s"\nNODE_DEVNET="%s"\nNODE_PEERS="%s"\nNODE_P2P_PORT="%s"\nNODE_RPC="%s"\n' \
        "$VERSION" "$TAG" "$COMMIT" "$NETWORK" "$DEVNET" "$PEERS" "$P2P_PORT" "$RPC"
} > "$NODE_ENV.tmp"
chmod 0644 "$NODE_ENV.tmp"
CHANGED_SETTINGS=1
if [ -e "$NODE_ENV" ] && cmp -s "$NODE_ENV" "$NODE_ENV.tmp"; then CHANGED_SETTINGS=0; rm -f "$NODE_ENV.tmp"; else mv -f "$NODE_ENV.tmp" "$NODE_ENV"; fi
info "réseau : $NETWORK${DEVNET:+ « $DEVNET »} ; autres nœuds : port $P2P_PORT ; API : $RPC (cette machine seulement)"
if [ -n "$PEERS" ]; then
    info "nœuds appelés : $PEERS"
    # A local DNS that filters names has already left a node without peers (Canary).
    for peer in ${PEERS//,/ }; do
        host="${peer%%:*}"
        [[ "$host" =~ ^[0-9.]+$ ]] || getent hosts "$host" >/dev/null 2>&1 || info "ATTENTION : le nom $host n'est pas résolu par le DNS de cette machine."
    done
else
    info "ATTENTION : aucun nœud à appeler (--peers) : ce nœud restera seul."
fi

say "Commande imnctl"
cat > "$CTL.new" <<'CTL_EOF'
#!/usr/bin/env bash
# imnctl: the Internet Money node of this machine and, where it is installed, its pool.
# Written by install-node.sh. To be run as root.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
[ "$(id -u)" -eq 0 ] || { echo "imnctl : à lancer en root." >&2; exit 1; }
kept() { [ -r "$1" ] && sed -n "s/^$2=\"\\{0,1\\}\\([^\"]*\\)\"\\{0,1\\}\$/\\1/p" "$1" | tail -n 1 || true; }
unit_state() { if [ -d /run/systemd/system ]; then systemctl is-active "$1" 2>/dev/null || true; else echo "systemd inactif"; fi; }
imn() { awk -v a="$1" 'BEGIN { printf "%.8f", a / 100000000 }'; }
RPC="$(kept /etc/imoney/node.env NODE_RPC)"; RPC="${RPC:-127.0.0.1:18556}"
case "${1:-status}" in
    status)
        echo "Nœud  : imoney-node $(kept /etc/imoney/node.env NODE_VERSION), réseau demandé $(kept /etc/imoney/node.env NODE_NETWORK), service $(unit_state imoney-node)"
        INFO="$(curl -s -m 4 "http://$RPC/api/v1/info" 2>/dev/null || true)"
        if [ -n "$INFO" ] && printf '%s' "$INFO" | jq -e . >/dev/null 2>&1; then
            PEERS="$(curl -s -m 4 "http://$RPC/api/v1/peers" 2>/dev/null | jq -r '.total_connected' 2>/dev/null || echo '?')"
            printf '%s' "$INFO" | jq -r --arg peers "$PEERS" '"        réseau \(.network), hauteur \(.virtual_blue_score), \(.total_blocks) blocs, pairs : \($peers), transactions en attente : \(.mempool_size)\n        alerte réseau : \(.network_alert) ; conflit de finalité : \(.finality_conflict) ; premier bloc : \(.genesis_hash[0:16])…"'
        else
            echo "        l'API ne répond pas sur $RPC"
        fi
        if [ -r /etc/imoney/pool.env ]; then
            STATS="$(kept /etc/imoney/pool.env POOL_STATS)"
            echo "Pool  : service $(unit_state imoney-pool), mineurs sur $(kept /etc/imoney/pool.env POOL_BIND), chiffres sur $STATS"
            DOC="$(curl -s -m 4 "http://$STATS/api/stats" 2>/dev/null || true)"
            if [ -n "$DOC" ] && printf '%s' "$DOC" | jq -e . >/dev/null 2>&1; then
                printf '%s' "$DOC" | jq -r '"        \(.miners) mineur(s), \((.hashrate_hps / 1000000 * 100 | round) / 100) MH/s, frais \(.fee_percent) %\n        blocs : \(.blocks_found) trouvés, \(.blocks_rewarded) payés par le réseau, \(.blocks_maturing) en attente, \(.blocks_unpaid) sans récompense\n        adresse de la pool : \(.pool_address)"'
                echo "        dû aux mineurs : $(imn "$(printf '%s' "$DOC" | jq -r .owed_atoms)") IMN ; déjà payé : $(imn "$(printf '%s' "$DOC" | jq -r .paid_atoms)") IMN"
            else
                echo "        la pool ne répond pas sur $STATS"
            fi
            SOLO="$(kept /etc/imoney/pool.env SOLO_BIND)"
            [ -z "$SOLO" ] || echo "Solo  : service $(unit_state imoney-solo), mineurs sur $SOLO (chacun mine vers sa propre adresse, sans frais)"
        else
            echo "Pool  : non installée (install-pool.sh)"
        fi
        ;;
    log)
        case "${2:-node}" in
            node) UNIT=imoney-node ;;
            pool) UNIT=imoney-pool ;;
            solo) UNIT=imoney-solo ;;
            *) echo "imnctl log [node|pool|solo] [LIGNES]" >&2; exit 1 ;;
        esac
        if [ -n "${3:-}" ]; then
            [[ "$3" =~ ^[0-9]{1,5}$ ]] || { echo "imnctl log [node|pool|solo] [LIGNES] : un nombre de lignes." >&2; exit 1; }
            exec journalctl -u "$UNIT" -n "$3" --no-pager
        fi
        if [ ! -t 1 ]; then exec journalctl -u "$UNIT" -n 40 --no-pager; fi
        exec journalctl -u "$UNIT" -f
        ;;
    peers)
        curl -s -m 4 "http://$RPC/api/v1/peers" | jq .
        ;;
    miner)
        [ -n "${2:-}" ] || { echo "imnctl miner imn:q…" >&2; exit 1; }
        STATS="$(kept /etc/imoney/pool.env POOL_STATS)"
        [ -n "$STATS" ] || { echo "pool non installée." >&2; exit 1; }
        curl -s -m 4 "http://$STATS/api/miner/$2" | jq .
        ;;
    backup)
        # The pool's key and what it owes, copied where root can fetch them (scp, WinSCP).
        DIR="$(kept /etc/imoney/pool.env POOL_HOME)"
        [ -n "$DIR" ] && [ -r "$DIR/pool-key.hex" ] || { echo "aucune clé de pool sur cette machine." >&2; exit 1; }
        install -d -m 0700 -o root -g root /root/imoney-backup
        install -m 0600 -o root -g root "$DIR/pool-key.hex" /root/imoney-backup/pool-key.hex
        [ ! -r "$DIR/pool-state.json" ] || install -m 0600 -o root -g root "$DIR/pool-state.json" /root/imoney-backup/pool-state.json
        echo "copie : /root/imoney-backup/ ($(ls /root/imoney-backup | tr '\n' ' '))"
        echo "pool-key.hex se garde comme un portefeuille : qui l'a peut dépenser les pièces de la pool."
        ;;
    *)
        cat <<'EOF'
imnctl status                    état du nœud et de la pool
imnctl log [node|pool|solo] [N]  suivre un journal, ou ses N dernières lignes
imnctl peers                     les nœuds auxquels celui-ci est relié
imnctl miner imn:q…              ce que la pool doit et a payé à une adresse
imnctl backup                    copier la clé et l'état de la pool dans /root/imoney-backup
EOF
        ;;
esac
CTL_EOF
install -m 0755 -o root -g root "$CTL.new" "$CTL"; rm -f "$CTL.new"
info "installée : $CTL"

say "Service"
# The project's own unit (deploy/imoney-node.service), with the paths of this installation.
cat > "$UNIT.new" <<EOF
# Written by install-node.sh, after the project's deploy/imoney-node.service.
[Unit]
Description=Internet Money node
After=network-online.target
Wants=network-online.target

[Service]
User=$NODE_USER
ExecStart=$BIN/imoney-node ${NODE_ARGS[*]}
Restart=on-failure
RestartSec=10
# The node saves its peer list on SIGINT
KillSignal=SIGINT
TimeoutStopSec=30
LimitNOFILE=65536
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=$NODE_HOME
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
CHANGED_UNIT=1
if [ -e "$UNIT" ] && cmp -s "$UNIT" "$UNIT.new"; then CHANGED_UNIT=0; rm -f "$UNIT.new"; else install -m 0644 -o root -g root "$UNIT.new" "$UNIT"; rm -f "$UNIT.new"; fi
info "unité : $UNIT"

if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
    ufw allow "$P2P_PORT/tcp" comment 'Internet Money P2P' >/dev/null && info "ufw : port $P2P_PORT ouvert aux autres nœuds" || info "ATTENTION : ufw a refusé la règle du port $P2P_PORT"
fi

say "Horloge"
REMOTE=""; REFERENCE=""
for REFERENCE in gitlab.com github.com; do
    REMOTE="$(curl -sI --max-time 8 "https://$REFERENCE/" 2>/dev/null | tr -d '\r' | sed -n 's/^[Dd]ate: \(.*\)$/\1/p' | tail -n 1 || true)"
    [ -z "$REMOTE" ] || break
done
if [ -n "$REMOTE" ] && REMOTE_S="$(date -u -d "$REMOTE" +%s 2>/dev/null)"; then
    DRIFT=$(( $(date -u +%s) - REMOTE_S ))
    if [ "${DRIFT#-}" -gt 5 ]; then
        info "ATTENTION : l'horloge de cette machine s'écarte de ${DRIFT} s de celle de $REFERENCE. Dans un conteneur,"
        info "            l'horloge est celle de l'hôte : y vérifier la synchronisation (timedatectl)."
    else
        info "écart avec $REFERENCE : ${DRIFT} s"
    fi
else
    info "heure de référence non lue ; à contrôler : timedatectl"
fi

say "Démarrage"
if [ "$HAVE_SYSTEMD" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable --quiet imoney-node
    if [ "$NEW_BUILD" -eq 1 ] || [ "$CHANGED_SETTINGS" -eq 1 ] || [ "$CHANGED_UNIT" -eq 1 ] || ! systemctl is-active --quiet imoney-node; then
        systemctl restart imoney-node
        UP=""
        for _ in $(seq 1 30); do
            UP="$(curl -s -m 3 "http://$RPC/api/v1/info" 2>/dev/null | jq -r '"réseau \(.network), hauteur \(.virtual_blue_score), premier bloc \(.genesis_hash[0:16])…"' 2>/dev/null || true)"
            [ -z "$UP" ] || break
            systemctl is-active --quiet imoney-node || break
            sleep 2
        done
        if [ -n "$UP" ]; then
            info "le nœud répond : $UP"
        elif systemctl is-active --quiet imoney-node; then
            info "le nœud tourne mais son API ne répond pas encore : imnctl log"
        else
            info "ATTENTION : le service ne démarre pas. Dernières lignes de son journal :"
            journalctl -u imoney-node -n 15 --no-pager 2>&1 | sed 's/^/      /'
            info "Dans un conteneur Proxmox, une erreur « status=226/NAMESPACE » demande l'option « nesting » du conteneur."
        fi
    else
        info "rien n'a changé : le nœud n'est pas redémarré"
    fi
    for unit in "${RESTART[@]}"; do
        [ "$unit" = imoney-node ] || { systemctl start "$unit" && info "$unit relancé" || info "ATTENTION : $unit ne redémarre pas (imnctl log ${unit#imoney-})"; }
    done
else
    info "systemd inactif : service non démarré. À la main :"
    info "  runuser -u $NODE_USER -- $BIN/imoney-node ${NODE_ARGS[*]}"
fi

say "Fait"
info "État :     imnctl status"
info "Journal :  imnctl log"
if [ "$NETWORK" = mainnet ]; then
    info "À comparer avec l'annonce du projet : le « premier bloc » affiché par imnctl status"
    info "(version 1.0.0 : 3b4ef15fef27f97a…). Le nœud télécharge ensuite la chaîne : la hauteur monte."
fi
info "Suite : ./install-pool.sh (voir Installer_InternetMoney.md)."
