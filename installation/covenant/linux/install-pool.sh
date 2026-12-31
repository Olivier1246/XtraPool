#!/usr/bin/env bash
# install-pool.sh - Pool Covenant Standard (CVN) de XtraPool, sur le reseau d'essai public
# (cvn_testnet) : etape 2, sur la machine du noeud (install-node.sh). A lancer en root.
# Les pieces de ce reseau n'ont aucune valeur.
#
#   bash install-pool.sh --allow 192.168.0.38
#       installe la pool et ouvre ses ports a la passerelle 192.168.0.38 (si ufw est actif)
#   bash install-pool.sh                  relance : garde les reglages en place
#   bash install-pool.sh --fee 1.5        change les frais de la pool (0 a 5 %)
#   bash install-pool.sh --min-payout 2   change le paiement minimum, en CVN
#   bash install-pool.sh --pay-minutes 30 change le rythme du payeur (10 a 1440 minutes)
#   bash install-pool.sh --tag v5.0.0-rc26  met a jour le noeud ET la pool (recompilee)
#   bash install-pool.sh --no-pool        refait du noeud un noeud seul (pool arretee)
#   Autres options : --pplns-port 3347  --solo-port 3348 (0 : pas de solo)
#                    --stats-port 8661  --confirmations 100  --allow IP,IP
#
# La pool est un programme de XtraPool, xtrapool-covenant (Rust), dont le code est porte a
# la fin de ce script. Il remplace la pool du programme CVN (cvn_miner --pool), qui n'a pas
# de frais et paie les mineurs dans les blocs. Avec xtrapool-covenant :
#   - les blocs trouves paient l'adresse de la pool ; la pool tient les comptes ;
#   - deux modes : PPLNS (port 3347, blocs partages) et solo (port 3348, le bloc au mineur
#     qui l'a trouve) ; frais de la pool : 1 %, reglable (--fee) ;
#   - un bloc est credite 100 blocs apres avoir ete trouve ;
#   - le payeur passe toutes les heures et paie tout solde d'au moins 1 CVN ; les frais du
#     reseau de chaque transfert (0,001 CVN) sont partages entre les mineurs payes, au
#     prorata, et retenus sur les montants.
#
# Ce que fait le script, dans l'ordre :
#   1. paquets git, curl et le compilateur C ; Rust, pour un compte a part (cvn-build) ;
#   2. la cle de la pool : creee ici par cvn_sign, une fois, dans /etc/xtrapool-covenant/pool.key
#      (lisible par le compte de la pool seulement). Elle ne quitte jamais cette machine :
#      le VPS n'en a aucune. L'adresse de la pool est celle de cette cle ;
#   3. le noeud : relance avec son port de travail ouvert a cette machine seulement. A
#      partir de v5.0.0-rc26 il l'ouvre sans miner (--work-server) ; avant, il fallait le
#      lancer en minage pour l'adresse de la pool ;
#   4. les sources de Covenant Standard a la version du noeud (git), puis la compilation de
#      xtrapool-covenant avec elles, ses tests, et un controle de son calcul (--selftest) ;
#   5. le service cvn-pool (compte cvn-pool), registre dans /var/lib/cvn-pool ;
#   6. l'ancienne pool, s'il y en a une : front et payeur arretes et retires (cles gardees) ;
#   7. les regles ufw des ports, si ufw est actif ; un controle final.
#
# Le serveur de XtraPool (le VPS) ne fait que relayer les ports des mineurs et lire les
# chiffres : installation/install.sh --covenant-upstream <adresse de cette machine>.
#
# Sources : depot kalashnikovski/cvn_rust (MINING_SOFTWARE.md, EXCHANGE_GUIDE.md), versions
# v5.0.0-rc25 et v5.0.0-rc26.

set -euo pipefail

SELF="$(readlink -f "${BASH_SOURCE[0]}")"
HERE="$(dirname "$SELF")"
ORIGINAL_ENV="$(env)"
NETWORK_NAME="${CVN_LAB_NETWORK:-cvn_testnet}"
case "$NETWORK_NAME" in
  cvn_testnet) PORT_BASE=18080 ;;
  devnet)      PORT_BASE=28080 ;;
  *) echo "ERREUR : reseau inattendu : $NETWORK_NAME" >&2; exit 1 ;;
esac
HTTP_PORT=$((PORT_BASE + 1))
WORK_PORT=$((PORT_BASE + 3))
REPO_URL="${CVN_REPO_URL:-https://github.com/kalashnikovski/cvn_rust}"
SERVICE_NAME="cvn-node"
POOL_SERVICE="cvn-pool"
POOL_USER="cvn-pool"
BUILD_USER="cvn-build"
INSTALL_ROOT="/opt/cvn"
BUILD_HOME="${INSTALL_ROOT}/pool-build"
CVN_SRC="${BUILD_HOME}/src"
POOL_SRC="${BUILD_HOME}/pool"
STAMP="${BUILD_HOME}/built-for"
POOL_BIN="${INSTALL_ROOT}/pool/xtrapool-covenant"
CVN_SIGN="${INSTALL_ROOT}/current/cvn_sign"
STATE_DIR="/var/lib/cvn-pool"
ETC="/etc/xtrapool-covenant"
KEY_FILE="${ETC}/pool.key"
CONF_FILE="/etc/cvn-node.conf"
UNIT_DIR="/etc/systemd/system"
OLD_FRONT="cvn-front"
OLD_PAYER="cvn-pool-pay"
# The commit of each tag of the project this script was checked against: a copy of the
# sources that is not that commit is refused. Another tag is taken as GitHub gives it.
KNOWN_TAG="v5.0.0-rc26"
known_commit() {
  case "$1" in
    v5.0.0-rc25) echo "b1700f3c08d6cff2621bc5e9123f4e1462dad6bfe34dc49e36b7365629a4c549" ;;
    v5.0.0-rc26) echo "a0284f1d470f7348e4f939c3147f3c257c1b9c9a3a7de34492fe5b66dbc749ee" ;;
    *) echo "" ;;
  esac
}
ARCHIVE_MARK='#__XTRAPOOL_COVENANT_POOL_SOURCE__'
POOL_FILES="Cargo.lock Cargo.toml rust-toolchain.toml src/engine.rs src/ledger.rs src/main.rs src/node.rs src/pay.rs src/stratum.rs"

PPLNS_PORT=""; SOLO_PORT=""; STATS_PORT=""; ALLOW=""; ALLOW_GIVEN=0
FEE=""; MIN_PAYOUT=""; PAY_MINUTES=""; CONFIRMATIONS=""; TAG=""; NO_POOL=0

say()  { printf '\n==> %s\n' "$*"; }
ok()   { printf '    OK  %s\n' "$*"; }
note() { printf '    --  %s\n' "$*"; }
warn() { printf '    ATTENTION  %s\n' "$*" >&2; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
usage() { sed -n '2,15p' "$SELF" | sed 's/^# \{0,1\}//'; }
need_value() { [ $# -ge 2 ] && [ -n "$2" ] || die "l'option $1 demande une valeur."; }

while [ $# -gt 0 ]; do
  case "$1" in
    --pplns-port) need_value "$@"; PPLNS_PORT="$2"; shift ;;
    --solo-port) need_value "$@"; SOLO_PORT="$2"; shift ;;
    --stats-port) need_value "$@"; STATS_PORT="$2"; shift ;;
    --allow) need_value "$@"; ALLOW="$2"; ALLOW_GIVEN=1; shift ;;
    --fee) need_value "$@"; FEE="$2"; shift ;;
    --min-payout) need_value "$@"; MIN_PAYOUT="$2"; shift ;;
    --pay-minutes) need_value "$@"; PAY_MINUTES="$2"; shift ;;
    --confirmations) need_value "$@"; CONFIRMATIONS="$2"; shift ;;
    --tag) need_value "$@"; TAG="$2"; shift ;;
    --no-pool) NO_POOL=1 ;;
    --pool-address|--miners-port|--pay-hours|--no-payer)
      die "l'option $1 etait celle de l'ancienne pool (celle du programme CVN). Voir --help : l'adresse de la pool est maintenant celle de la cle que ce script cree." ;;
    -h|--help) usage; exit 0 ;;
    *) die "option inconnue : $1 (voir --help)" ;;
  esac
  shift
done

conf_get() { [ -f "$CONF_FILE" ] && sed -n "s/^$1=//p" "$CONF_FILE" | head -n 1 || true; }
# Pose ou remplace une ligne CLE=valeur du fichier de reglages.
conf_set() {
  local tmp; tmp="$(mktemp)"
  grep -v "^$1=" "$CONF_FILE" > "$tmp" || true
  printf '%s=%s\n' "$1" "$2" >> "$tmp"
  install -m 644 "$tmp" "$CONF_FILE"; rm -f "$tmp"
}
tcp_open() { timeout "${3:-3}" bash -c "exec 3<>/dev/tcp/$1/$2" 2>/dev/null; }
json_number() { sed -n 's/.*"'"$1"'":\([0-9][0-9]*\).*/\1/p' | head -n 1; }
json_text()   { sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p' | head -n 1; }

# ---------------------------------------------------------------- 0. controles
[ "$(id -u)" -eq 0 ] || die "lance ce script en root."
command -v systemctl >/dev/null 2>&1 || die "systemctl introuvable."
[ -f "$CONF_FILE" ] && [ -x "${INSTALL_ROOT}/current/cvn_miner" ] \
  || die "le noeud n'est pas installe sur cette machine : lance d'abord install-node.sh."
[ -x "$CVN_SIGN" ] || die "${CVN_SIGN} est absent : le paquet du noeud est incomplet. Relance install-node.sh."
[ -f "${HERE}/install-node.sh" ] || die "install-node.sh doit etre dans le meme dossier que ce script."
grep -q 'has_work_server' "${HERE}/install-node.sh" \
  || die "le install-node.sh de ce dossier est celui d'avant : copie aussi le nouveau install-node.sh a cote de ce script."
[ "$(uname -m)" = "x86_64" ] || die "machine $(uname -m) : ce script est fait pour x86_64 (le paquet du noeud aussi)."
OLD_MODE="$(conf_get MODE)"

# ---------------------------------------------------------------- retour au noeud seul
if [ "$NO_POOL" -eq 1 ]; then
  say "Retour au noeud seul"
  for unit in "${POOL_SERVICE}.service" "${OLD_FRONT}.service" "${OLD_PAYER}.timer"; do
    systemctl disable --now "$unit" >/dev/null 2>&1 || true
  done
  rm -f "${UNIT_DIR}/${POOL_SERVICE}.service" "${UNIT_DIR}/${OLD_FRONT}.service" "${UNIT_DIR}/${OLD_PAYER}.timer" "${UNIT_DIR}/${OLD_PAYER}.service"
  systemctl daemon-reload
  ok "pool arretee et retiree"
  note "gardes : la cle de la pool (${KEY_FILE}), son registre (${STATE_DIR}) et le dossier de compilation (${BUILD_HOME})"
  note "ce que la pool doit aux mineurs reste note dans le registre, et n'est plus paye tant qu'elle est arretee"
  note "les regles ufw des ports de la pool, s'il y en a, restent a retirer : ufw status numbered"
  CVN_FROM_INSTALL_POOL=1 exec bash "${HERE}/install-node.sh" --node-only
fi

# Reglages : ceux donnes, sinon ceux gardes, sinon ceux par defaut.
kept_or() { local v; v="$(conf_get "$1")"; printf '%s' "${v:-$2}"; }
[ -n "$PPLNS_PORT" ] || PPLNS_PORT="$(kept_or PPLNS_PORT "$(kept_or MINERS_PORT 3347)")"
[ -n "$SOLO_PORT" ] || SOLO_PORT="$(kept_or SOLO_PORT 3348)"
[ -n "$STATS_PORT" ] || STATS_PORT="$(kept_or STATS_PORT 8661)"
[ -n "$FEE" ] || FEE="$(kept_or POOL_FEE 1)"
[ -n "$MIN_PAYOUT" ] || MIN_PAYOUT="$(kept_or MIN_PAYOUT 1)"
[ -n "$PAY_MINUTES" ] || PAY_MINUTES="$(kept_or PAY_MINUTES 60)"
[ -n "$CONFIRMATIONS" ] || CONFIRMATIONS="$(kept_or CONFIRMATIONS 100)"
[ "$ALLOW_GIVEN" -eq 1 ] || ALLOW="$(conf_get ALLOW)"
ALLOW="${ALLOW//,/ }"
OLD_TAG="$(conf_get TAG)"
[ -n "$TAG" ] || TAG="$OLD_TAG"
[[ "$TAG" =~ ^v[0-9A-Za-z._-]+$ ]] || die "version du noeud inattendue : '${TAG}' (exemple : ${KNOWN_TAG})."

is_port() { [[ "$1" =~ ^[0-9]{4,5}$ ]] && [ "$1" -ge 1024 ] && [ "$1" -le 65535 ]; }
is_port "$PPLNS_PORT" || die "--pplns-port : de 1024 a 65535."
[ "$SOLO_PORT" = 0 ] || is_port "$SOLO_PORT" || die "--solo-port : de 1024 a 65535, ou 0 pour ne pas ouvrir le mode solo."
is_port "$STATS_PORT" || die "--stats-port : de 1024 a 65535."
[ "$PPLNS_PORT" != "$SOLO_PORT" ] && [ "$PPLNS_PORT" != "$STATS_PORT" ] && [ "$SOLO_PORT" != "$STATS_PORT" ] || die "les trois ports doivent etre differents."
for port in "$PPLNS_PORT" "$SOLO_PORT" "$STATS_PORT"; do
  [ "$port" -lt "$PORT_BASE" ] || [ "$port" -gt $((PORT_BASE + 4)) ] || die "le port ${port} est un port du noeud lui-meme."
done
[[ "$FEE" =~ ^[0-9](\.[0-9]{1,2})?$ ]] && [ "$(printf '%s' "$FEE" | awk '{print ($1 <= 5) ? 1 : 0}')" = 1 ] \
  || die "--fee : un pourcentage de 0 a 5, par exemple 1 ou 0.5 (le serveur de XtraPool refuse d'afficher plus de 5 %)."
[[ "$MIN_PAYOUT" =~ ^[0-9]{1,6}(\.[0-9]{1,8})?$ ]] && [ "$(printf '%s' "$MIN_PAYOUT" | awk '{print ($1 >= 0.01) ? 1 : 0}')" = 1 ] \
  || die "--min-payout : un montant en CVN, 0.01 au moins."
[[ "$PAY_MINUTES" =~ ^[0-9]{1,4}$ ]] && [ "$PAY_MINUTES" -ge 10 ] && [ "$PAY_MINUTES" -le 1440 ] \
  || { [ "$NETWORK_NAME" = devnet ] && [[ "$PAY_MINUTES" =~ ^[0-9]{1,4}$ ]] && [ "$PAY_MINUTES" -ge 1 ]; } \
  || die "--pay-minutes : de 10 a 1440."
# A node never replaces more than 100 of its own blocks (the project's guide): a block
# credited sooner could still go.
[[ "$CONFIRMATIONS" =~ ^[0-9]{1,5}$ ]] && { [ "$CONFIRMATIONS" -ge 100 ] || { [ "$NETWORK_NAME" = devnet ] && [ "$CONFIRMATIONS" -ge 1 ]; }; } \
  || die "--confirmations : 100 au moins."
for ip in $ALLOW; do
  [[ "$ip" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}(/[0-9]{1,2})?$ ]] || die "adresse IP inattendue dans --allow : ${ip}."
done
for tool in runuser install sha256sum tar gzip base64 mktemp awk; do
  command -v "$tool" >/dev/null || die "programme absent : $tool"
done

# Le code de la pool, porte a la fin de ce script : deplie dans un dossier prive, retire a
# la fin. Son empreinte est controlee d'abord : un script coupe ou abime pendant la copie
# s'arrete ici.
UNPACKED="$(mktemp -d /tmp/xtrapool-covenant-src.XXXXXX)"
trap 'rm -rf "$UNPACKED"' EXIT
grep -qx "$ARCHIVE_MARK" "$SELF" || die "ce script est incomplet (le code de la pool manque a la fin) : recopie-le en entier."
WANTED_SUM="$(sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -n '2s/^#sha256 //p' | tr -d '\r')"
sed -n "/^$ARCHIVE_MARK\$/,\$p" "$SELF" | sed -e '1,2d' -e 's/^#//' | tr -d '\r' | base64 -d > "$UNPACKED/pool.tar.gz" 2>/dev/null \
  || die "ce script est abime (le code de la pool ne se relit pas) : recopie-le en entier."
[ -n "$WANTED_SUM" ] && [ "$(sha256sum "$UNPACKED/pool.tar.gz" | cut -c1-64)" = "$WANTED_SUM" ] \
  || die "ce script est abime ou incomplet (l'empreinte du code de la pool ne correspond pas) : recopie-le en entier."
PSRC="$UNPACKED/pool"
mkdir "$PSRC"
tar -xzf "$UNPACKED/pool.tar.gz" -C "$PSRC" --no-same-owner --no-same-permissions
[ "$(cd "$PSRC" && find . -type f | sed 's|^\./||' | LC_ALL=C sort | tr '\n' ' ')" = "$POOL_FILES " ] \
  || die "le code de la pool porte par ce script n'est pas celui attendu."
POOL_VERSION="$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' "$PSRC/Cargo.toml" | head -n 1)"

# ---------------------------------------------------------------- 1. paquets, Rust
say "Paquets"
export DEBIAN_FRONTEND=noninteractive
missing=""
for pkg in git curl ca-certificates build-essential; do
  dpkg -s "$pkg" >/dev/null 2>&1 || missing="$missing $pkg"
done
if [ -n "$missing" ]; then
  apt-get update -qq
  # shellcheck disable=SC2086
  apt-get install -y -qq $missing
  ok "installes :${missing}"
else
  ok "git, curl et le compilateur C sont la"
fi
MEM_MB="$(awk '/^MemTotal:/ {print int($2 / 1024)}' /proc/meminfo)"
FREE_MB="$(df -Pm "$INSTALL_ROOT" | awk 'NR == 2 {print $4}')"
[ "$FREE_MB" -ge 1500 ] || [ -x "${POOL_SRC}/target/release/xtrapool-covenant" ] \
  || die "${FREE_MB} Mo libres sous ${INSTALL_ROOT} : la compilation en demande environ 1 500 (Rust et les fichiers de compilation)."

say "Compte de compilation et Rust"
if ! id "$BUILD_USER" >/dev/null 2>&1; then
  useradd --system --home-dir "$BUILD_HOME" --shell /usr/sbin/nologin "$BUILD_USER"
  ok "compte ${BUILD_USER} cree"
fi
install -d -m 0755 -o root -g root "$INSTALL_ROOT"
install -d -m 0750 -o "$BUILD_USER" -g "$BUILD_USER" "$BUILD_HOME"
PASS_ENV=()
for name in HTTPS_PROXY https_proxy HTTP_PROXY http_proxy NO_PROXY no_proxy ALL_PROXY all_proxy \
            SSL_CERT_FILE SSL_CERT_DIR CURL_CA_BUNDLE GIT_SSL_CAINFO CARGO_HTTP_CAINFO; do
  value="$(printf '%s\n' "$ORIGINAL_ENV" | sed -n "s/^$name=//p" | head -n 1)"
  [ -z "$value" ] || PASS_ENV+=("$name=$value")
done
as_build() {   # $1 : dossier ; le reste : la commande
  local dir="$1"; shift
  (cd "$dir" && runuser -u "$BUILD_USER" -- env -i HOME="$BUILD_HOME" \
      PATH="$BUILD_HOME/cargo/bin:/usr/bin:/bin" RUSTUP_HOME="$BUILD_HOME/rustup" \
      CARGO_HOME="$BUILD_HOME/cargo" ${PASS_ENV[@]+"${PASS_ENV[@]}"} "$@")
}
if [ -x "$BUILD_HOME/cargo/bin/rustup" ] && [ -x "$BUILD_HOME/cargo/bin/cargo" ]; then
  ok "rustup deja la (${BUILD_HOME}/cargo/bin)"
else
  as_build "$BUILD_HOME" curl --proto '=https' --tlsv1.2 -sSf -o "$BUILD_HOME/rustup-init.sh" https://sh.rustup.rs \
    || die "telechargement de rustup impossible (https://sh.rustup.rs)."
  # No default toolchain: the pool's rust-toolchain.toml names the one it is built with,
  # and rustup fetches exactly that one at the first build.
  as_build "$BUILD_HOME" sh "$BUILD_HOME/rustup-init.sh" -y -q --no-modify-path --profile minimal --default-toolchain none >/dev/null \
    || die "installation de rustup refusee."
  rm -f "$BUILD_HOME/rustup-init.sh"
  ok "rustup installe pour le compte ${BUILD_USER} seulement (rien d'autre sur la machine n'en depend)"
fi

# ---------------------------------------------------------------- 2. la cle de la pool
say "Cle de la pool"
if ! id "$POOL_USER" >/dev/null 2>&1; then
  useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$POOL_USER"
  ok "compte ${POOL_USER} cree"
fi
install -d -m 0750 -o root -g "$POOL_USER" "$ETC"
install -d -m 0750 -o "$POOL_USER" -g "$POOL_USER" "$STATE_DIR"
KEY_NEW=0
if [ -s "$KEY_FILE" ]; then
  ok "cle deja la, gardee : ${KEY_FILE}"
else
  [ ! -e "$KEY_FILE" ] || die "${KEY_FILE} existe mais il est vide : retire-le toi-meme si aucune pool n'a jamais tourne avec, puis relance."
  [ ! -s "${STATE_DIR}/state.json" ] || die "le registre ${STATE_DIR}/state.json existe, mais la cle ${KEY_FILE} manque : remets la cle de cette pool (une ligne de 64 caracteres), ou mets le registre de cote si cette pool est abandonnee."
  rm -f "$KEY_FILE.new"     # left by a run that stopped here: never used
  ( umask 077; "$CVN_SIGN" new-key "$KEY_FILE.new" >/dev/null ) || die "cvn_sign new-key a echoue."
  [ "$(tr -d '\r\n' < "$KEY_FILE.new" | wc -c)" -eq 64 ] || { rm -f "$KEY_FILE.new"; die "cvn_sign new-key n'a pas ecrit une cle de 64 caracteres."; }
  mv -f "$KEY_FILE.new" "$KEY_FILE"
  KEY_NEW=1
  ok "cle creee : ${KEY_FILE}"
fi
chown "$POOL_USER:$POOL_USER" "$KEY_FILE"; chmod 0400 "$KEY_FILE"
POOL_ADDRESS="$("$CVN_SIGN" address "$KEY_FILE" 2>/dev/null | tr -d ' \r\n')"
[[ "$POOL_ADDRESS" =~ ^CVN_[0-9a-f]{48}$ ]] || die "cvn_sign address ${KEY_FILE} ne donne pas une adresse CVN : '${POOL_ADDRESS}'."
"$CVN_SIGN" check "$POOL_ADDRESS" >/dev/null 2>&1 || die "cvn_sign check refuse l'adresse de la pool ${POOL_ADDRESS}."
ok "adresse de la pool : ${POOL_ADDRESS}"
OLD_POOL_ADDRESS="$(conf_get POOL_ADDRESS)"
if [ -n "$OLD_POOL_ADDRESS" ] && [ "$OLD_POOL_ADDRESS" != "$POOL_ADDRESS" ]; then
  note "l'adresse d'avant (${OLD_POOL_ADDRESS}) n'est plus celle de la pool : ce qu'elle detient y reste, sa cle n'est pas touchee"
fi

# ---------------------------------------------------------------- 3. l'ancienne pool s'arrete, le noeud change de reglage
OLD_POOL=0
if [ -e "${UNIT_DIR}/${OLD_FRONT}.service" ] || [ -e "${UNIT_DIR}/${OLD_PAYER}.timer" ] || [ -e "${UNIT_DIR}/${OLD_PAYER}.service" ]; then OLD_POOL=1; fi
if [ "$OLD_POOL" -eq 1 ]; then
  say "Ancienne pool (celle du programme CVN)"
  old_stats="$(curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:$(kept_or STATS_PORT 8661)/pool/stats" 2>/dev/null || true)"
  old_owed="$(printf '%s' "$old_stats" | json_text owed)"
  if [ -n "$old_owed" ]; then
    note "elle devait encore aux mineurs : ${old_owed} CVN (petites parts)"
    if [ "$(printf '%s' "$old_owed" | awk '{print ($1 > 0) ? 1 : 0}')" = 1 ]; then
      warn "ce reste n'est pas repris par la nouvelle pool : il est dans le registre de l'ancienne. Pour le payer, avant de continuer :"
      warn "  /opt/cvn/current/cvn_miner --network ${NETWORK_NAME} --pool-pay --password-file /root/cvn_pool_keys/${NETWORK_NAME}/password --pay-key-file /var/lib/cvn/pay_port.key"
      warn "(a lancer tant que l'ancienne pool tourne : relance alors ce script apres ; sinon ce reste attend dans son registre)"
    fi
  else
    note "ses chiffres n'ont pas ete lus (front arrete ?) : ce qu'elle devait encore n'est pas connu d'ici"
  fi
  systemctl disable --now "${OLD_PAYER}.timer" >/dev/null 2>&1 || true
  systemctl disable --now "${OLD_FRONT}.service" >/dev/null 2>&1 || true
  rm -f "${UNIT_DIR}/${OLD_FRONT}.service" "${UNIT_DIR}/${OLD_PAYER}.timer" "${UNIT_DIR}/${OLD_PAYER}.service"
  systemctl daemon-reload
  ok "front et payeur de l'ancienne pool arretes et retires"
  note "gardes tels quels : /root/cvn_pool_keys (cle et mot de passe de l'ancienne adresse), le registre de l'ancienne pool dans /var/lib/cvn, /opt/cvn/front"
fi

say "Reglages"
if systemctl is-active --quiet "$POOL_SERVICE" 2>/dev/null && { [ "$TAG" != "$OLD_TAG" ] || [ "$OLD_POOL_ADDRESS" != "$POOL_ADDRESS" ]; }; then
  systemctl stop "$POOL_SERVICE" || true
  note "pool arretee le temps du changement"
fi
conf_set MODE pool
conf_set POOL_ADDRESS "$POOL_ADDRESS"
conf_set PPLNS_PORT "$PPLNS_PORT"
conf_set SOLO_PORT "$SOLO_PORT"
conf_set STATS_PORT "$STATS_PORT"
conf_set POOL_FEE "$FEE"
conf_set MIN_PAYOUT "$MIN_PAYOUT"
conf_set PAY_MINUTES "$PAY_MINUTES"
conf_set CONFIRMATIONS "$CONFIRMATIONS"
conf_set ALLOW "$ALLOW"
conf_set MINER_ADDRESS ""
conf_set WORK_FOR ""
# Reglages de l'ancienne pool : plus lus par rien.
for old_key in MINERS_PORT PAY_HOURS; do
  if grep -q "^${old_key}=" "$CONF_FILE"; then tmp="$(mktemp)"; grep -v "^${old_key}=" "$CONF_FILE" > "$tmp" || true; install -m 644 "$tmp" "$CONF_FILE"; rm -f "$tmp"; fi
done
ok "PPLNS ${PPLNS_PORT}, solo ${SOLO_PORT} (0 = ferme), chiffres ${STATS_PORT}"
ok "frais ${FEE} %, paiement des ${MIN_PAYOUT} CVN, toutes les ${PAY_MINUTES} minutes, ${CONFIRMATIONS} confirmations"

NODE_ARGS=()
[ "$TAG" = "$OLD_TAG" ] || NODE_ARGS+=(--tag "$TAG")
CVN_FROM_INSTALL_POOL=1 bash "${HERE}/install-node.sh" ${NODE_ARGS[@]+"${NODE_ARGS[@]}"} \
  || die "install-node.sh a echoue : la pool n'est pas en place (voir ses messages ci-dessus)."

# ---------------------------------------------------------------- 4. sources de CVN et compilation
say "Sources de Covenant Standard ${TAG}"
have_commit=""
if [ -d "$CVN_SRC/.git" ]; then have_commit="$(as_build "$CVN_SRC" git rev-parse HEAD 2>/dev/null || true)"; fi
have_tag="$(cat "$BUILD_HOME/src-tag" 2>/dev/null || true)"
if [ -n "$have_commit" ] && [ "$have_tag" = "$TAG" ] && [ -z "$(as_build "$CVN_SRC" git status --porcelain 2>/dev/null)" ]; then
  ok "deja la : $(printf '%s' "$have_commit" | cut -c1-12)"
else
  rm -rf "$CVN_SRC" "$BUILD_HOME/src-tag"
  as_build "$BUILD_HOME" git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$TAG" "$REPO_URL" "$CVN_SRC" \
    || die "git clone de ${REPO_URL} (${TAG}) a echoue : GitHub joignable d'ici ? l'etiquette existe-t-elle ?"
  have_commit="$(as_build "$CVN_SRC" git rev-parse HEAD)"
  as_build "$BUILD_HOME" sh -c "printf '%s\n' '$TAG' > '$BUILD_HOME/src-tag'"
  ok "prises sur GitHub : $(printf '%s' "$have_commit" | cut -c1-12)"
fi
WANTED_COMMIT="$(known_commit "$TAG")"
if [ -n "$WANTED_COMMIT" ] && [ -z "${CVN_REPO_URL:-}" ]; then
  [ "$have_commit" = "$WANTED_COMMIT" ] || die "les sources de ${TAG} ne sont pas celles attendues (lu ${have_commit}, attendu ${WANTED_COMMIT}). Rien n'est compile."
  ok "ce sont bien les sources de ${TAG} (empreinte git controlee)"
elif [ -z "$WANTED_COMMIT" ]; then
  note "version ${TAG} : ce script a ete ecrit et essaye avec v5.0.0-rc25 et ${KNOWN_TAG}. Les sources sont prises telles que GitHub les donne ;"
  note "la compilation, les tests et le controle du calcul ci-dessous disent si la pool va avec cette version."
fi
[ -f "$CVN_SRC/crates/cvn-randomx/Cargo.toml" ] && [ -f "$CVN_SRC/crates/cvn-core/Cargo.toml" ] \
  || die "les sources de ${TAG} n'ont plus crates/cvn-randomx ou crates/cvn-core : la pool ne peut pas etre compilee avec cette version."

say "Compilation de xtrapool-covenant ${POOL_VERSION}"
SOURCE_SUM="$(cd "$PSRC" && find Cargo.toml Cargo.lock rust-toolchain.toml src -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -c1-64)"
WANTED="$have_commit $SOURCE_SUM"
BUILT="$POOL_SRC/target/release/xtrapool-covenant"
BUILD_LOG="$BUILD_HOME/pool-build.log"
if [ -x "$BUILT" ] && [ "$(cat "$STAMP" 2>/dev/null || true)" = "$WANTED" ]; then
  ok "deja compilee pour ce code et cette version de CVN : non refaite"
else
  rm -f "$STAMP"
  install -d -m 0750 -o "$BUILD_USER" -g "$BUILD_USER" "$POOL_SRC" "$POOL_SRC/src"
  find "$POOL_SRC/src" -maxdepth 1 -name '*.rs' -delete
  install -m 0644 -o "$BUILD_USER" -g "$BUILD_USER" "$PSRC/Cargo.toml" "$PSRC/Cargo.lock" "$PSRC/rust-toolchain.toml" "$POOL_SRC/"
  install -m 0644 -o "$BUILD_USER" -g "$BUILD_USER" "$PSRC"/src/*.rs "$POOL_SRC/src/"
  note "compilation en cours (Rust est telecharge la premiere fois ; quelques minutes)..."
  # --locked: the libraries are the versions the pool was tested with.
  if ! as_build "$POOL_SRC" cargo build --release --locked > "$BUILD_LOG" 2>&1; then
    tail -n 25 "$BUILD_LOG" | sed 's/^/      /'
    die "la compilation de la pool echoue (journal : ${BUILD_LOG}). Rien n'a ete installe ni change dans le service de la pool."
  fi
  ok "compilee : $(tail -n 1 "$BUILD_LOG" | sed 's/^ *//')"
  # The pool's own tests: targets, PPLNS split, fees, payments, the register file.
  if ! as_build "$POOL_SRC" cargo test --release --locked > "$BUILD_LOG.tests" 2>&1; then
    grep -E 'FAILED|panicked|^test ' "$BUILD_LOG.tests" | tail -n 20 | sed 's/^/      /'
    die "les tests de la pool echouent (journal : ${BUILD_LOG}.tests). Rien n'a ete installe."
  fi
  ok "tests de la pool : $(grep -E '^test result' "$BUILD_LOG.tests" | head -n 1 | sed 's/^test result: //')"
  [ -x "$BUILT" ] || die "la compilation n'a pas produit ${BUILT}."
  as_build "$BUILD_HOME" sh -c "printf '%s\n' '$WANTED' > '$STAMP'"
fi
# The two hashes the project publishes for its work server (MINING_SOFTWARE.md), worked out
# by this very program: a pool that judges shares otherwise must not start.
if ! selftest="$(as_build "$BUILD_HOME" "$BUILT" --selftest 2>&1)"; then
  printf '%s\n' "$selftest" | sed 's/^/      /'
  die "le controle du calcul (--selftest) echoue : la pool ne jugerait pas les parts comme le noeud. Rien n'a ete installe."
fi
ok "calcul conforme aux deux valeurs publiees par le projet"
printf '%s\n' "$selftest" | grep -E 'own code|shares checked' | sed 's/^/    --  /'
install -d -m 0755 -o root -g root "$(dirname "$POOL_BIN")"
pool_changed=0
if [ -x "$POOL_BIN" ] && cmp -s "$BUILT" "$POOL_BIN"; then
  ok "${POOL_BIN} : deja ce programme"
else
  install -m 0755 -o root -g root "$BUILT" "$POOL_BIN.new"; mv -f "$POOL_BIN.new" "$POOL_BIN"
  pool_changed=1
  ok "${POOL_BIN} installe"
fi

# ---------------------------------------------------------------- 5. le service de la pool
say "Service ${POOL_SERVICE}"
POOL_ARGS="--pool-address ${POOL_ADDRESS} --work 127.0.0.1:${WORK_PORT} --http 127.0.0.1:${HTTP_PORT}"
POOL_ARGS="${POOL_ARGS} --cvn-sign ${CVN_SIGN} --key ${KEY_FILE} --state ${STATE_DIR}/state.json"
POOL_ARGS="${POOL_ARGS} --listen-pplns 0.0.0.0:${PPLNS_PORT}"
[ "$SOLO_PORT" = 0 ] || POOL_ARGS="${POOL_ARGS} --listen-solo 0.0.0.0:${SOLO_PORT}"
POOL_ARGS="${POOL_ARGS} --stats 0.0.0.0:${STATS_PORT} --fee ${FEE} --min-payout ${MIN_PAYOUT}"
POOL_ARGS="${POOL_ARGS} --payout-interval $((PAY_MINUTES * 60)) --confirmations ${CONFIRMATIONS}"
[ -z "${CVN_LAB_POOL_ARGS:-}" ] || POOL_ARGS="${POOL_ARGS} ${CVN_LAB_POOL_ARGS}"
unit_new="$(mktemp)"
cat > "$unit_new" <<EOF
[Unit]
Description=XtraPool: Covenant Standard pool (${NETWORK_NAME}), xtrapool-covenant
After=network-online.target ${SERVICE_NAME}.service
Wants=network-online.target

[Service]
User=${POOL_USER}
Group=${POOL_USER}
WorkingDirectory=${STATE_DIR}
ExecStart=${POOL_BIN} ${POOL_ARGS}
Restart=always
RestartSec=5
TimeoutStopSec=30
LimitNOFILE=8192
MemoryMax=1500M
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=${STATE_DIR}
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
CapabilityBoundingSet=
AmbientCapabilities=

[Install]
WantedBy=multi-user.target
EOF
unit_changed=0
if ! cmp -s "$unit_new" "${UNIT_DIR}/${POOL_SERVICE}.service" 2>/dev/null; then
  install -m 644 "$unit_new" "${UNIT_DIR}/${POOL_SERVICE}.service"
  unit_changed=1
fi
rm -f "$unit_new"
for _ in $(seq 1 30); do tcp_open 127.0.0.1 "$WORK_PORT" 2 && break; sleep 2; done
tcp_open 127.0.0.1 "$WORK_PORT" 2 || warn "le port de travail du noeud (${WORK_PORT}) ne repond pas encore : la pool attend et s'y connecte seule (journalctl -u ${SERVICE_NAME} -n 30)."
if ! systemctl is-active --quiet "$POOL_SERVICE"; then
  for port in "$PPLNS_PORT" "$SOLO_PORT" "$STATS_PORT"; do
    [ "$port" = 0 ] || ! tcp_open 127.0.0.1 "$port" 2 || die "le port ${port} est deja pris sur cette machine par un autre programme (ss -ltnp)."
  done
fi
systemctl daemon-reload
systemctl enable "$POOL_SERVICE" >/dev/null 2>&1 || die "systemctl enable ${POOL_SERVICE} a echoue."
if systemctl is-active --quiet "$POOL_SERVICE" && [ "$unit_changed" -eq 0 ] && [ "$pool_changed" -eq 0 ]; then
  ok "service ${POOL_SERVICE} deja en marche, laisse tel quel"
else
  systemctl restart "$POOL_SERVICE"
  ok "service ${POOL_SERVICE} (re)demarre : les mineurs connectes se reconnectent seuls ; les soldes sont dans le registre"
fi

# ---------------------------------------------------------------- 6. pare-feu
say "Pare-feu"
ufw_state=""
if command -v ufw >/dev/null 2>&1; then ufw_state="$(ufw status 2>/dev/null || true)"; fi
if [[ "$ufw_state" == "Status: active"* ]]; then
  if [ -z "${ALLOW// /}" ]; then
    warn "ufw est actif et --allow n'a jamais ete donne : la passerelle ne joindra pas la pool."
    warn "Relance avec : bash install-pool.sh --allow ADRESSE_DE_LA_PASSERELLE"
  fi
  for ip in $ALLOW; do
    for port in "$PPLNS_PORT" "$SOLO_PORT"; do
      [ "$port" = 0 ] || ufw allow from "$ip" to any port "$port" proto tcp comment 'CVN pool - mineurs' >/dev/null
    done
    ufw allow from "$ip" to any port "$STATS_PORT" proto tcp comment 'CVN pool - chiffres' >/dev/null
    ok "ufw : ports ${PPLNS_PORT}, ${SOLO_PORT} et ${STATS_PORT} ouverts a ${ip}"
  done
else
  note "ufw absent ou inactif : le script n'active pas de pare-feu."
  note "Les ports ${PPLNS_PORT}, ${SOLO_PORT}, ${STATS_PORT} et ceux du noeud (${PORT_BASE} a $((PORT_BASE + 2))) sont joignables de tout le reseau local."
  note "Ne redirige aucun de ces ports depuis la box : les mineurs d'Internet passent par le VPS."
fi

# ---------------------------------------------------------------- 7. controle
say "Controle de la pool"
answer=""
for _ in $(seq 1 30); do
  answer="$(curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${STATS_PORT}/pool/stats" 2>/dev/null || true)"
  [ -z "$answer" ] || break
  systemctl is-active --quiet "$POOL_SERVICE" || break
  sleep 2
done
if [ -z "$answer" ]; then
  journalctl -u "$POOL_SERVICE" -n 15 --no-pager 2>/dev/null | sed 's/^/      /' || true
  die "la pool ne donne pas ses chiffres sur http://127.0.0.1:${STATS_PORT}/pool/stats. Les dernieres lignes de son journal sont ci-dessus."
fi
[ "$(printf '%s' "$answer" | json_text pool)" = "xtrapool-covenant" ] || die "reponse inattendue sur le port ${STATS_PORT} : ${answer:0:200}"
[ "$(printf '%s' "$answer" | json_text version)" = "$POOL_VERSION" ] || die "le programme qui repond n'est pas xtrapool-covenant ${POOL_VERSION} : ${answer:0:200}"
[ "$(printf '%s' "$answer" | json_text pool_address)" = "$POOL_ADDRESS" ] || die "la pool annonce une autre adresse que ${POOL_ADDRESS}."
[ "$(printf '%s' "$answer" | json_text network)" = "$NETWORK_NAME" ] || die "la pool est sur le reseau '$(printf '%s' "$answer" | json_text network)', pas sur ${NETWORK_NAME}."
ok "xtrapool-covenant ${POOL_VERSION}, reseau ${NETWORK_NAME}, hauteur $(printf '%s' "$answer" | json_number network_height), frais $(printf '%s' "$answer" | sed -n 's/.*"fee_percent":\([0-9.]*\).*/\1/p') %"
if printf '%s' "$answer" | grep -q '"payouts":true'; then ok "paiements en route"; else warn "paiements PAS en route : journalctl -u ${POOL_SERVICE} -n 30"; fi
paused="$(printf '%s' "$answer" | json_text paused)"
for _ in $(seq 1 20); do   # just started: the pool takes its first work from the node
  [ -n "$paused" ] || break
  sleep 3
  paused="$(curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${STATS_PORT}/pool/stats" 2>/dev/null | json_text paused)"
done
[ -z "$paused" ] || warn "pool en pause pour l'instant : ${paused} (normal tant que le noeud rattrape le reseau ; elle reprend seule)"
for port in "$PPLNS_PORT" "$SOLO_PORT"; do
  [ "$port" != 0 ] || continue
  if tcp_open 127.0.0.1 "$port" 3; then ok "port des mineurs ${port} ouvert"; else warn "le port des mineurs ${port} ne repond pas"; fi
done

MY_IP="$(hostname -I 2>/dev/null | awk '{print $1}')"; MY_IP="${MY_IP:-ADRESSE_DE_CETTE_MACHINE}"
cat <<EOF

Pool en place.

  Adresse de la pool : ${POOL_ADDRESS}
  Mineur PPLNS       : xmrig -o ${MY_IP}:${PPLNS_PORT} -u TON_ADRESSE.NOM -a rx/0 --keepalive
EOF
[ "$SOLO_PORT" = 0 ] || echo "  Mineur solo        : xmrig -o ${MY_IP}:${SOLO_PORT} -u TON_ADRESSE.NOM -a rx/0 --keepalive"
cat <<EOF
  Chiffres           : curl -s http://127.0.0.1:${STATS_PORT}/pool/stats
  Un mineur          : curl -s http://127.0.0.1:${STATS_PORT}/pool/miner/CVN_...
  Etat               : bash check-node.sh
  Journaux           : journalctl -u ${POOL_SERVICE} -f     journalctl -u ${SERVICE_NAME} -f
  Registre           : ${STATE_DIR}/state.json (soldes, blocs, paiements)

  Passerelle : couples  ${MY_IP} . ${PPLNS_PORT}$([ "$SOLO_PORT" = 0 ] || printf ' ,  %s . %s' "$MY_IP" "$SOLO_PORT")  et  ${MY_IP} . ${STATS_PORT}
  VPS        : bash installation/install.sh --covenant-upstream ${MY_IP}
EOF
if [ "$KEY_NEW" -eq 1 ]; then
  cat <<EOF

CLE DE LA POOL : creee a l'instant, en un seul exemplaire, dans ${KEY_FILE}.
  Qui a cette cle peut prendre ce que l'adresse de la pool detient ; qui la perd perd ces pieces.
  Garde-en une copie hors de cette machine (une ligne de 64 caracteres). Pour l'afficher :
      cat ${KEY_FILE}
  Ne la mets ni sur le VPS, ni dans un message, ni dans le depot.
EOF
fi
exit 0
#__XTRAPOOL_COVENANT_POOL_SOURCE__
#sha256 c0742266619be00bd52389eeab270a6807cc2e9aaad19a2cae036d7c960984cd
#H4sIAAAAAAACA+RbS2+jyW7ttX+F4btM21PvR4AAAe4q++wGgwsWi7Q1LUuOJPe059fnlGR323q4NYPP2URefHp8totF8vAcFvVP
#Wt0ub+ZL/vLpwx4GjxTC9orH3jWY5NInG62L3oewfT+nmD5dmk//B4/H9YZWl5ef/p8+/nH533ez9aXO5nKJKz1ulve0mTHN50+X
#/3krC1nRRvple7r85zZULv5x+V+bcetiictiI4uOj3W5urynxSPNL6XPNrPF7c3FV1mtZ8vF5X9chouLX399IP5Ct/LbbxcLuhe8
#e0VC/erVbVfmJt3Yq4v18nHF2ztWcjtbb1ZP/3a32Tys//2XX25nm7vHdsPL+19W8Nz1nBa3v/BY4vpmtryeYTHfri74TvjL+vF+
#/Albs2dtbMl10soao5EcxKophV2RrLkXtmKDLdoS187RltCylMC1Xl10eRhGLngma/zFXy8ur3j19LBZXmMZ98vF1We8M1ssHzd4
#9tspU9d7ltabMLGlykbZp56RRN3Y2EIMqTQyhZyVYsTEJK3ho8DJWk6ultZyNF5MaN0et3T2cCerrYn88Nhmm/XLcxXaPK5k9/pP
#WS1nf8q7G3B9y/d7m2Dt5P7O6loB3pDh4jW6llyjEKjmFkvTnFScZkPeVYmlaMpaaqq2V99DLXp0F7aR+vli58fPe9uyebk+bmbz
#3ce3d7S+O3NjkHGst282xt7EGzd1Hpjcc8qEeHfWqCJWYuiRPcVWXA+2kgbTiGM3vjAbKlQiW67ZIZz46vjyG63FJt7srd/cmKmj
#u3uTQzU9uRBgByXNoRkhhHBO3nerORbKzUW1rrE005wTUzoMSJpOrX+20Tndvs1Od2P95OnJ2OTsiq0IstCdYOeTJ1aTctcagU1G
#hmneGge7PNAIZngELgxwrKcMmNMXcYd5NfX+xxZ76KXU4oNIER5wU4JLBMcoaebODYGVg6UiQCHnQq/Ruxhy1XQ8r/rsVtbvwGYb
#xOS6Paoi2fZMdDd+YhODl4x46rlx6GQLENKq1pab55RNVZ89Pio1JIR8Z58pw6mswNEopRw18e6prWb9mlYrejoPEbZGu4PCODUg
#cJdWe8km2mRQE4ITnwJHh3T3MSNEO5XOoGIxhhYo2ew8PvJKsYjGo9Yu2+/sTpsGoLue6QFWxKkdKTmFYvMogVQplIiymAD9CWhg
#i8sm1Yo0IxhILYaaOtKwGtR7G7AZVydX/y+az4B4+8XcTe4dNblK8eRKyQUB2S08gDIETiISuWRKmSN5SckwEjDGTL67kJNtPrp8
#yoRd3Xq7+jh9JmHnwZ1cdb4VqS21huLCjQEXSaK3bDJbVzroiQIKq4463HsDkBQk09HYegMGn/8OC+P75dcD26fGecNVyBC7APSu
#mQAetUS4EtdGOSB9UjOIyhBqa4KsarVZ2G6Qhy7TKc8tF/j3y9k+Y7Zmcu81qcB6KiX4OLgjoWalUr3zDNJUHdYfCGFmozintqD2
#AiKAG8F21KuTFjzzx731T8/4QWgimL6v1mcU0FItVl9i9dU12wbLsw4/HVwC9IZJjekhCciQgDfK6eV/p7xvTfCTZ3+uruSo0Tdl
#qlZUNaZsR3Jo5yAOKI2kcbga4xS4HJBUCcYSge0eL7bzWeN3cmOXTG12C1G3Z2BGtZ2cDZkOwoCSMrK+u2Rj5R5MhhYxncH2msng
#E4g+AxoRQEZBl/BuB4vqvR8XK68Vyis6flCDF4/315sVvdy7okX/Fy9Xsn21fmybuZxXq99C0EcXBZYkwNVkO+gHlCqV1Btkqy85
#ODCQ1gXBHIE4BYI3WAsexhQYYaIWEXIeQXm9G6fM3qwOYWjqPG5ETJZDcx7ky8WK+g3Fkq3UDp0uwZqKXNAK48XlWI1a3BgrSLSF
#yHlfz562bM5vbPMfUCOq+AIxDrqB0p4jwZuarfGpQJ2mUcDBtl2G50wKrjuoMS+SHBQC5KotJ8j0+oE2fOd2IT77tr3+gX+//GN9
#vX5av2f1Llne+jTc1Kl5wSj+poATKKC2QJxbKCDUwupckhSIulKPrit8nMTZmEA/DaQcoE3s8QDeVvU3iXvKyq+L621c71cgc0L0
#71oWL4DxDI3j5QNq4O5J+9J1t+HrO9o92dzN1rJaLVdnQghWNVJuef/tzIU9S779/3Xi7/cDvlcmZwyJwBDIGoRvKy2AxSSxTlkT
#KZwKyWggoypEIdvofe4ZMhHRbr0VMSYc9+t3xnPWPj5ryQMhPLWtCq4G2G2xBFt9rqhZyMiUlEBowZVUc0Od0iEzICeCKdC/tVbQ
#Dg+K4c7ktm+MP2S6r8vbGVvzggz7xGVy7iUGKjILFBjUYwA96YISxLYaKxDVNWVvsGWpW4nW2IyspqYNPLlj144D2/cezeeL7+r4
#8w9C81PVKdzXtB8Yefp6BQYGwhyiQO8UMHvmZINmnwbOQZFajWMrcpYC3WkjA/pHL4GLd/1Ede7P8fC9UwJz5vPZw2bG1/y4+rrj
#KSvlVHPd4dDsdrGlqefFxt5f29ulMHn6VGPUZ8liS8+BnA/Zl0o6GA3KInmDJIGEgj2QjMCGkkB9K1GOUjnz8Qh56UK+SpZXcH2Y
#Pq+2U3XXsl0tHx+Os8U9eihs/zJPVD3c2ak7dICeVBK16qjq6IxCmhXsa+KSWwH+mDa6phCafRwNBAgFaImsgDAXSj0uGk5Q4xNm
#7vre+52rqQ11IqzImA5BnVLLHgo6Z5MJasFUk6CmvYnOS8vZA6MJ18yGS2heSj/eXXhYzp++0vw8d+6C5cM9mrWjoHAm4Gji2DJ5
#jdBDmbl71RI7jNJove/JwfpUjIuxjawhjXq8rD7H+19z7J18OyCHfvqTG6gY0IVKMbTIJRYhEaexwd4WEkHcCPCAYo1Q69qLltQo
#wtWO8qmu3d098b6r/OSuSt74xhWxSBAmzQRuo21aQqAM/IcWi5RsU5AhK4hCBKipUPbSIpLW/732+Buk2nePTVPXt75tljYH/k6O
#HURmhMVwB3kH0ak2pWoNw18GSk0NBQvM9hBl2VE5fpL6CkQ3T/j08f68DNx1+vYF99Qme4rFsPVqVNn7KAo1htQDxMC4ll0y0XJE
#7YmpV/JbfO3Q37Fra1rPEdynDNws6aBRbqcWZL51G3MQ8BOkXWKrZehL2/o4/rYCHY2Uczknk0UdqkjMKaKuAHBK6OFEzm2Z2b5z
#bJ26H1KYuUk00YNTmSog5j4wm2wbcMIN4u0QqUlKNJ6yTdV38qE3qi5Ah55Y/b3c891q70SwTN4ECBC3PddmoRwyNwuQb1EY/Kj0
#AtbTRpMSUnk0N2ic3BNHEzTEXvDKnzrRHMJ/j+a76SsTKquR7pHlVkOthpsTSlmFM5KepTEEUUNI+ZpYCzIiOpiK+jWCi3/O85+P
#ip6ffj93+fzTRuYrqb7f6p+a8VcvucBr47DcoP76IgmR5sA6klbYSyC5sYkBaqYwTq8BEYm8r4rf5OPqfqx/zNXcPjP/N73Kd2x+
#+Z39HkLIU/uexfVxQtB8RjKxj0QOYQklR85xDxbCPkTQ0KC1V2fwiSVV7EQRa9pJq8+x8vmeQ2yZ+hQn2648RtOqETBnWMpjoCB7
#FlSzjoJANarhDEtTYxe3XeuawMKAjMebjy+zHict3AnZff489fGoKWUcPfWQx+gByRbUayoxQY2DJSvku3HIU6AoZchzkG0jJmnL
#taBCnD75vcZbyy4/MfDlrtd2hpvpRxZQsCK1xtCZ2lCqYSc0QaqxdQfmaDqEp8B2xTZAljMpKE3hxqWCWHt/AmC3zb8P5/7dcXW+
#NtexHjPaI01sQFVmzYBahB2WSIaoSXKMzMpRNQg7h6KNCD3qpF0n5EQT4WE1uxedybz/eLlcvTQgntubJ/z63Af9cJptrevFobwU
#yCGNY8SENAwmIqFmwxUoQ4bZRmBvoDHUBe0wDtF9QzLX92n2s1g4beWzRtw/HZu8xWiUvAWZAf1qcK6DIAodvvbOMngZuBpyN/Rs
#LJNrwgx9YX1p2xk2PuNwbG9873ExGybR/Pr8wbVX4fLhyQD2APkEWGoZnraxKDcgFBcf2beSxuFz6p0d6FTk1JxxopVK6w116IQQ
#PqdP9L5YPneXdln04bsENQZ9UnPhXMgY8T0VTRVlzEvMo9XWpZGk2ikYB3mmbUxAcuduMtLjOGT8FCj+WJC+twFLvkZWrZbuUM7Y
#qTMH5DkiLqpIaNUUNUVaTa5zGZhuvW1BremSBFA4Bmx4DP2SCBSDuhP4gOwY9ep6hrffUeP/87jcyIGNk9Mvq00hYWwAv8qeoBUM
#uzFgY0uIQXoYY66lu8TF2YoyZjsJqEmDk6sxx5nJay+dNPBHFnz42W9CVtucLCLXVnIpeIR1TJHBqBsEX6iKD6FDLYfgYzVh6NTO
#tRbynOqJ0v3SJ//oDmULFMY8QydtXiWnBijvRa01xZgM4cfBeEgn0BGsOrcY0hjOzh4WZdfOxKv3q9W2Ub1/8je1o3pMPfjMTiHv
#Dchx1GzBQaLJBZEnNanvrofuIdRRqgOZBqlUe4FkgsfOaOe/Oul6ISMHLfq/AslrWfXDPHV+6iAo2BeUoJCMFckgJwK1AB1RTEcZ
#z8mME30t2lMgVkqgcYFaNlRBwVHij/fLxuJfH0aMl9iW2defWXyYuR9jNuDVtjHiXJvpxZdue60J+qJGAfgmFwSGJ88o262Y4oBc
#VYDYNfcKqvaO2efZ+XzXx1uKQIaKBxWnMX1uRyfHAJt6j2PUD6GPjA9IbZtjtGkcAIKv4vYxzd1KlDOQ+KWqbH39tPiZ6b+v96aQ
#tlU2lqm7hi7l3GTMswfWSGMWHPTMxZHktXWtPgzt0n0UMxCBU0YIdGivpr4e1ybbhuew87n99j28XwX697j/8372+zubMbTKhw8C
#FGdMAeH2hsE5EMxafIDdyrUMFYkKBU3dkyKqHeUEBhvEa2IVH4EAx0H+Vdtrj6T/7DTgx8Hv2/Gl6b+L4QpgH5q5jdFJCI5WCBTE
#FBgJVgUdClmNYBdbat2KbAnGVFuQK9HnE6Pjr1TYGRNoz4D/tkf7Ad8e8+xa71BYMTcPnQmmWFJ0HhKkOY9arcTb45BoGbLT9Bwg
#PvOYxPNuNLyPr/5pceAkO3V/Wcb4ZO8O/MjWPg7MAMGMyjuIEljwoCEQCIwkTfhM+vjGRrAtjcDls4jia3g6kyX/mFh66zsA9NQw
#BTMj5wDJWMbocmCD8ltLdWH0aXOtQwiphxhog5FECOqaOarXjF+V49zk+/qvZ/cP8zPs3N334ca6AnxBnYEizo7BKiALcoIGgiGt
#kuj46hsupvnOEF6iMo6toBSjITL9bxWj873+fLb3tja5DxgaTRqlZNMksW8+25azogiJAVih6FalUIHVIZjALnexACiAmOcAtu5O
#HSK/NfOAWkyt8YAnGeEIE3yukSx7h1oL5lBAorHo3iL0ugXUIpxN6w1QnEdDU9wQEv60Fa/bPB/91VsNtQAJ2TrAvi8OPhBQXKg4
#qANfVInaUGxtKCWrNTptyD7wRhMK1XTmV29/CIQTwfcyAjufLb4cnhxM3rsrJrqhgLJmlPmeKI1vVilVC1XLpVriDg6oNUMf6aC9
#4AXZ9NGQkXj1vg1jjHfPb3byOfMxapudqwirMWmuRjOY+mhJ6hhkSzbAgbl3ODjYRNmVZhw3X8f35cB/jjrujRdO+2o0kw46ZZN/
#SbjuOglekUlQYQ155GytDqI12I7ymKVp7t6B1Iqz48AndgCHIOXgyvcGa94ZJHvTODuxAd82K3pYLueI8K+yoMXhkMPxY8Pd4Po2
#H17GnF9evEwXb9ck397OTu5T7K2EOLm6F3H9FgHr/7b3rsttG1uj4PdbTwFz18igQ8Gk7qYsZxRHyfaXxHJZzmWP44FBEpQYkwQ3
#QVrWSKw6jzK/TtU8x3mT8ySzbn0DGiRlJ/lq5ki1dywBjb6sXr163defjoGHe91uv3+YgLC8l3SSVpoku3Bqkj785wmcqz3APpCi
#9vpwZaNrBgZxoy/lPtxz3b2kKgSJxIayYPhnX8Ug6+zDce50+kmvlcJ9iwwXnJrdg51mr7eT7CSd7e29TqfTS7qHO+iitrvXacGd
#BIvutjq1jb8v/wMndZhlo+F/Vf6PZuuguVfK/3Gwe5//4+/40YfkbgSIknwIN9vEUJvJvDMc5JfwoJ8M8xQoVN6douGAG/0Gnb6C
#TtsBdh0AqYE+KWvIcxklOJ8BmUqmvSB8/svLeiN49erHl+cBPAvybJg1gk6aA/cVzC7TYEzW4+Ggm45zmvNPL94EZ6+DE1jMZbpF
#M9zAzCZpABxs1t+C/11l0w9BOr4YjCnRCXZTHhpa/5F2Zw/zILsaByF0CxOZpkkv6E+zEX3UzSbX0HfWDwazPGC6gd0lmA0FcGk4
#3MIlRgCLD2k6yc28Mc1KNuzBusPH2WT2GEjzYwJ0Zz4Y9h7n0269AT1DRzjOLLnAQdRy6ReC3XQ+Vp22zVP4ZRz8Me+BDB0kQX6Z
#TNMg/ZR0Z8PrIMmhW5oh9aRbkSt9FIQCJ1n5NJ1k+WCWTa9lAbjOrINv82A+xvmf//Nka3tvH2d7dTnoXgZdpCLw3zEmhemnM3jU
#ucYP02G/HcDUgLYmBDpY1weY6RUQ1QAoa4M2OAkmCfx9mU7TqL7x1r7d3m1YNxhs9Q03hT2PIgSZUOLH9j0XLDbUHbjiC7omoTne
#hoLdcBfgPUgf2hdFrREobQzeuDXRMr6Dr83FyS034JIVL0y4GPBeLva2U+xtlk5Hg3GCx4W63HgLG4JJeaJpOkyTHM4noMzWMP2Y
#DuGDHWiACJ0DwsOrLzj/dKXNAIO6l8lg/NdcBCvof3Nne9ul/63WfvM+/9Pflv8JidpoAsg2VRSnkjIGIVIDD9LU23jcgSBUEVwk
#cjM64nz4Z/awg5lpot4CLdh4qwcBOnAJ5IWwH7i2VpNUB3JIyGlzMB6M0DfjP+5/7vCDBJE3KZrm/yX8H2zl3m7h/Dd3dnfuz//f
#8fP48YNKPqm9Fpf0mm7d34LwvXUHvwdWBrvWR/1Deg3t4cuLaTLKg1EiLM1Vcs08TjqjkUfAHhB3NkJGKAV+DmjG4OJyRt3xGHhr
#wwDEOgA3BPwN80HTDFixPJvKxFBhB/wJUhx8nV/nM+j1Am5tGD8dIYMDDCj1i8xRRHBIxvkV3NNBor5CrjgdID3CuR7xw7Sbwdg0
#d5rvEMbFTsbBZTJkEjoDUT/a2JgDgwpzJmtGuy2rbLdf8i9H+r3Ard2++Ql6nDaC1/PxOOkM00Zwns4woV7eCH4BnqM/SKcL/i6f
#9drt/HrcbbdPpt2jDWTC4eF0DnT6lAnvzUYAPx/lu7buoUHP1XQCmU5jAzgPVFe7nz9+/JhgI8Qc7ohEfdpAPo/2D+GkmVUG8gBg
#eqJ3lhhgYgH5ktFdG3RS3HQvSzm/4IdxdoU3wzTtw4J7dMfAlg9T3iDVZCw7FFGfCIX+GPc2lrFDnF072ATY1IOtZ8HrNJ8PZ095
#kQDg2RTg+0xWiz/DdKbnfaygA9sH3fSos3o0SiZxOp2Gt/EtDjVKZg/Cmo3JD2+w4eKhypXIE51lFYfKSBLQnlj6q8S+EttKvDA8
#f3IBFyMJUQrwAEPhMmv1+tdHej1nH0K1ox5kQLy8ChWatduAj2G9HuGo8VTQMOYTEwKicfPCizqcR7XyRZ0GBlzCf2Ar8FBPw02U
#BhpynNvBfH+XNoPw3YL9oB9gw0h6i+RkxIM8FiEz7cXJLBzs77bbs+l1jKJZyL3Wo/n4CsTXOJvy+59OfqvXrc7xhwZst1+pzvTL
#RZCC6OpvfZJ/n5mG9vrU6UCVuhKqkHa95ym9x/0nkQuTaDZouxCLkV8ZX2DzjkhV+BTIpIPE2KkHcA1sCAj9dn74rkF9yB8E0TMS
#u5/C30fBzva7ImLTbgBaE5R5awR6BmHoncKUCGcR/3s+6H6IkzwcMYGCGfDQ9QhOGkIuvL31fej7pF6E4E+K7ivSTFQGPgiSS5S/
#hTHtD6b5TMRbBTUHYDhSjBL79Qqw1V2Ue1CYOAjqeQiti8jjNjOj4SrLAKUBLbCWEOfXy5SuFvuCSj5qIAC1wAtObje+Opfcdg4k
#UE8Qw5sY36wEBqBNB2nKzUb1SnPqKgYMJshYZ410PvVgc3Mp4lTApwFzaCKu7u68q0dwzPNslIYKQwBYhB8CENKz5MHVdDCbpeMG
#6z1QNMDzlaFSCWDWSXH1bSBI+KCTAQ8Cn2XjLkBI7sfn/MnZR017EgDLo9F8FswP+XbsXM/SHECVD/6vtMHzCM5Pvjt986+2jaid
#dJgB2WTKDlP7mAznwEfAw5Q4lAu8zJgNATEH/4o2YGuSPvyNV+15Oub8uc6UFm4buOR9bewpJf0ZPHyPmPse6QawLoNecJ0C3/Ae
#eVymRDjxTgpXAVEfOFUK02yUglN0jV0DEAFloENsq7RJ1AOChm55aMAqILjiLrEZ7kxK0KDrqS2y3TgLEEwp8lvUhnkbBFA2hl5l
#3sz+wSc5afz6GUONO3XhphikMlzUtYNdhpu4pYz8iL1LEB6oAB2iYQrXX/CMUZlX6tKAaTqbT8es6CyebT7YelPeJwz299TPewfg
#GlfwoidYKmZKKAHpPmcDuPKJHEV6AAGDOyuYPqqx2u0R7OMMGCo+b8DYdpN8FsJZMwtqSNNXr8/exK9PT74Nbu0nv75+8ea0Hjw4
#DpqFQaqX74KACAiyp5MZXJ7I9cXjbIznc5hMJoAnIYE6gTt9NtVzS2YNawvqbud/1uJOfzt9Xg+OYW1+sgyIQ8eFSSYhyiPKxgKE
#oUgek5mhUoSU306zSTVC9uCtQUj7avGTlkFuocnDnI+LOmikBwb+b8CUjb5jfGIasxRZBJjzMbCxS0DpubpgpXy5OGyhTSttHuSb
#7NPT3vVYH9ZnihkBbOWjhRsRAOPwoNu/eBAC4C/SWZxMu6Sx/XS4H+/v1mxICfa9BPJ6tGEmVgCgnCDMaJ5/kPzkwLVazAVptfHe
#vMyyHODZEEKOoAXiBfSK1K8bimuCC+RYw1LBj6Cn0Xw8Hw5j2F2E4drHTLX56eRV/Or1i19O3pzqVvjs5OXZy3/9dPbzeSPYajWC
#Zj1YHCkI4pyOrbbfnbz48fTb1cA6xwsWtoY5eQdV6Rq0cIE3aQEM2+Jes/b/U/3fMAXpZPpfpf/b29nZbpX1f/f2379X/we8EBn/
#0PsBlQMkY+VK7mJjLLvwNFjGRWsmiGDI/zFPnl2l6i/gaEivNgEWNArOgBP+z/Ozl0RRG4p3h5YZcG8h0OlJNk1QG0eviaOfpqxl
#CU5GMMiM1T2DMXU6HyPtDlvB819eAk1uNZtBU/5Pr0gTgcQMlSPDLEGtBqxvMCZ11CS5HqVjnjDMazZNxnmfxAbqPMcvk2GQ9Hqw
#/BwgEM4neCHsPqkrXlYtgHh6YVK16ktdOdHGxj8evE2Gw+wq7A4Hk8k13BdUISMmX5G0F2cTuCHUO7ggU+S+ARAgAE1ncee6/o71
#h2RfbLdvvk3ht0EyRHkExAb51VYGdrPhEJgjuHlzaP/Nm2ma/pRMUHHY/Tb999xpO8ja7V+Rr7aeoaUULif4r2gTmfF5fvbiJcmM
#DO64yf8/2uDXP5y+ehO/OvnXT6cv35wLE8At3Sbf/Hj2/AerwTY12PjHW7alhudmdc5Sn6MsBf8AF9kIXgFrBi9O/90I8P/fpp35
#BQDqH28JSiEjTox6MsxDAjg5hassrUETXA86oQY/4T7xJflqMhznDbkUhxmJeX/7fL7B43Q+S2ZzJWm8ApkQeRL643k27g+mIzhc
#9OfZdAIXNv51h7mqaVka4nNSotxolQFifFt0oQ39tDfo91ldoB+J+uALh6dFv0671gxs5YR5mOSX5WmNSJTDjTTP+uiK5VkCahF9
#z+2RWBcjrhesXGUCAJSom8IKe6JnRTMluU3obqbpVTLtLe2L/ChYed1PARyT4Zwl8SlSUGLm01FC01cEN58MHc1WmhbgMgY2mTen
#bz/OCY3aNk6ZWZ3Imsjngggr0J8p+vLA+kQz3UmGybjLKgvWPLFGk5T3gohmXvx1jrrk7tNQIEyq3Wd3RxD8p5/MhzMXU066XZyq
#ZYzQJ0IJRMF1ijLV2IKYrKOwL6/VboqkPRqMbbMB3leFL0T5jzsgt2EG1FJuEaDf7M+i3YOoQ7hIZXhnB/M/5eC8kgvsxovI1SeZ
#N7zQtIxXs08IAvtjpeAmOzwsjY+pwQ99haIeA0hTzyDT2FFK4gbFpUOuumc0K3WYpzDMYHwEfY3RnEeFqpDDoNMEZxIeRyUSIuIn
#DPLMjHJOuhTgCkC449FQ4BPFGfWZ0xzb6JCUTtGfZwTsIbTK5Lwrqt7TeKoBOUwuLtBChUqlhtJaIuejCAkptNXS2sI1zRR94UOJ
#a5rAhaI9vwzyRXc9S87F5KLQj8a258cX2hMXsfV5eg8g6r0Pvgrew6zeG9D30s6giF7YtBLjBEYnZr89yCPFxhTLJa8Umxp8c/rd
#2evTMvfVoK7zjBXGCdAptM4AtiSwm7ClbOZFjzXhFYdoZIDe4WCTBuBq0L0ryF0Yv8DSaMtO6RA2QQgn7sczCyBDbWY1R4HITjaf
#dUF2x2XOx2RQ/KI5/jwGzMyGSA/vSk0+Z7f/jMsArzQbd8XcCYPsbFszIeGlrfnep8TsPDMNWIJh6CtOxHqd8JWD96jw0E/V3Sa3
#kdVY3QXcm5DnZy5x01LHmA05QBAapMEZW/Y+qqZniBdjkNWRdJ1XIwOONZhawouykuPFJvZimPwA2BtjfmdKhxYDJHSACyHQXDpS
#vaw7xxHJL7Ed1KCXlJbxP/7v4OP/+H/YyFOrmxXMNUIxMAyCWcv4hqVHFquIo1I3CspT7G0rNm2F/uJgi0TfpfnVBBkgHudwvgs3
#zQ/pZKYuf+LNsrHhawQtzHo+QGurAzVa/mEwsYbqDaaza4vys8mmgKj9MYA36YUkYgWbKGPZvgjU3OeKMMLE3Syd9UGoQ/BQH0XD
#5NkHVsLWg+NnHqU9GX5R8YzjtGV2x4FxXYXugdTHOXpVh5vclXFySC0nh5tFO7hJF7UGOdZGmFx8mFyHdcfjwFJsn/iw37AP7BA+
#yyYT5eDho3LFftFLANcQ8aExZkPP2tkYgY3zeY6uxbFMKKyXJ7woPQHI0tf1JbaOUwBSWsdZpdEHYORDsjBoOfsUA0F/gOft9sts
#9h1y/bhN0LOgiaFjrUYQRfS03Rashs4W9YZvPOgDf1tjaxp+Y4dgZp4AVbYsZRVIigphv7PMbDQBbKJByW0k/QS7ggsKa4hcEbyv
#WcDGT0T976DgLIs/pl0ySLjIl0bwKqehQwfPFF6LG6g+J9/B3+02iCcAyHAThl+JzNCmApfJEEAmSJTj9eHAIHVUVrELELZBXyxq
#Uv+C0ayjjqoDmjzvyJecR7LpEKFSIRqOd1BY9sgAYRGDBFjzxx4XyKKiDYuFV4xlyNH4lGI8wjV6xL1nDeH7IEwCDIYCHgZl1EEX
#sGeAMLORDm6pmPq1MY+5DfTUali6B8WUiAaSZN560RjHl340meeXcSfpwtliDYf0if+1sYj7h67hcJXxaZbNkiEM2to+VK4y0j+g
#wTSkrQhv81tqwbQzzCPsEfYelm6TFhZa7D6UiblVNMvB6ALWY6dn8+3b5jse5qho/Q1DmnSwJV3U0VWEAPVU4OahjR04IR+WWXGl
#z2Pp9KjsDaPgnk3QFculqgs/AgIvpw1StmyeTXs6MMUw9cCNwT1MymXlTkrqEWXGYw2MYghclessy+IRcFlxMr0gXia3hTZGQhrO
#RkJLu6S1SoySSpfEfzneNKyo4he2Tgh54LgzEeG/oLcJLEe4zYJKTCEEfA8gCy104O7rwSMbR2SYevA4aJF6lvYfOneRG08AAe9Y
#Zgn4Ap+WT8AS1Q58Cw/ZemhtNrMqI6Nd1T50CM82KljxxpKO6aCGIcPXPZhqjvXCrcf9kM52OZdzRRtjs++8LwgunL16XFqCJvnA
#ZDLNA55l00LzCvbikYwYAYZNr0NqGxHFSXJcGN4I2TQ2F/pX7vmm9p5j7edIeB9tAqWGJweAPCyRIItM8IE+9vt24M9d9sczW58T
#pQ3WEMHSkBnXEb4y+Ypv1IJJL+KeAz0POAncCSA/ra+M+x5IUI/PKuHgh0f5GsFufJCo3j//00UFFV44R1Ppa5U9Rs3OvpbCuBF8
#rN8Gjz6WEIF9O1jMoQV5iA7+MGlzjx9TOPyvAwCnzUir5A33xATUg0hOO0Va+d/qdoVJMRErDIlaB03dFMTcNooONzaKYkJBfQ4E
#x7bGFLDC4qvrR6suu+IGDMnJQvwow7rPq1gr33tpOgnScTa/uLQcwzKWoUg1y8KTzAs4MpKhlDrf4bxE4C1ffBTMrt143GuIZ3Ic
#6Oayirf00bsj24+OTSQMTHQj84HT61Tn4xyczgp9aUtAAcAouCON5W+d+82iQUQtiQRxO3WWuqiHCr2uv0ozJIQe+3EpeyQQx9Gp
#/0pmCLBbtiAPV+NOFV5ox8oluID3GPLtE9t0A3iQkSlxfTRQrvnOxuudWWubl3zvfq7MnB6GswJwKw5e0cnP7sXrk6dVJulsNkx7
#SgyQsyv0FuQ+/OW2cxt0ViB8PSLUsadMAOXen9k28mqgRXBOYH9pwBvf9b5qFuykvXpMMza3BQmg5b/jOOD/TnwA7syq+2+Z2/xz
#QWwQAN7jEXyvz7BoCpXe06j2rlM3UGDC4IizvvKNN6InseN4vd74yLYzTcED95kPKSqOR/HLYTKL6Q6nb93LvWKUMGkEMdz2CY5B
#BMltV2QJ3LfEH3hUQoOcD0faq4CPL1zA6H/V+QDRK7wd3AYD4obdGbrKBtFYsw0GNu+qEQzRGxRkYUVSKfrD3cXkGt1K1RRHgzHq
#9rK5JVZ5xJfyGR8O8lmFpIM9uyBTd8D6iCD3jXyIe8W/6cvi2bE1dzyipQbApsJjDlOx9oag6d3w4pDMucrV1igOUOxDPIlsYoUw
#isQ1KbwFpCMUbUXd0STcTKJWvdDWg1QUeaC1r9aNUzKGacG4gGGs7oVtIR9WZWQDppC7WIcLK9ykpGIgB3vH5NB2vSHoCkWbV+EK
#Ba52kF/6lsSGdJY7lY6gaAEvXje0KF5iXd03ouBGPwNgSZioKsfehcvWkN0QXcL5E4ZIWcMkW68GKLA0+FVk44rL37h3QBFNj4tP
#ohyzXJAPXpzPO9w7AbKiJ7JUfXVMa4nQouhvRu4YqpnD3+mdV3Y5lnO02wTiCpMyvdKGdo7QozZYiFDdq+3E/7rSn7WlRiH0kuyY
#2ieAbkjPjSYGkjdGmWpxasqLkbwU8U5jjt84PiS2J1JBz6jXrjSNjo+eDtRSzVCpyHOvNKS43U7TUfYxDZufqep7Y3t5vEegUpTM
#wHY4skIonRPHDMmqE1eMMmWfQx/hH5MVoumeJMti5S4cqTz7+GviPrkNJhb0xiw7AIgnEc4I7zz8twhQ6VK+VBStFIlpNxWEKmvw
#meSO+Ui0fHtC0UHYoKzvWMkz695924gujflMmXDRSEvhYJbrwjLk1T43zhZjMyIYg3E3teJwLK+e4r3gbNCqzRE1Cb2zzi88Bs66
#LIZXGKHVEmiWwYi9gJNx8J7ZxPfayWCUTNElhaMBMc5Ld41mCo7eoUwHyl8FD8EfGRD4ZBjkyTUGxruXDuBBPCTLloX9g4ncMmpc
#mwPym+3oBJBB2G7j1+7+acfiwUQjMvwF0wacdPYh+EqWUHVkzDlw0VXF8uKSgIMZo6QEwp36zHcKCRLYnC4Ju6W+/o5W6uX0mLDO
#dDSZXfup58ozBl14mCZ8rMhdbp2GKpKGHnO8oUgKP3s7i1spQK+Xww4f4IgV8Db6bw/g6TsCvLtHqyFOX9LdVsnSSc4I5aCfi/gL
#AgnFz7V1IB0p18qcXdJBVrd0zfj0IQ6LtvwGXUM3oVYhPmpX5JiD4kmJISUtF8eDXwfKQIutjANQjvwe5opz79CCH0TV6tbjSd1l
#rsmI+mRGQgXbKQ0ZZzWWh2sTJzTDUzbEB62KjXN4ME/E6uodEh+9czYGFXw0UR/hBJUAW4nOhM6ODNCUcY3uX+QNMwEsw6xwFH/y
#mN1C6TLANCDACzfYSRygwQ5TCQW5SOa/ZIravZ56Rx6Z7OXYT68kUAYvJnaHVNihp0duLbkd2T2Yot0+Ck7G2m/1Shyep3D1ZfNh
#D10lP5IPLma9oY752sM8dRztPEz7M/Ti4WxhSjYwlz9OqR5tKPqG2EFZBUSaxxhtRwx/1zCOhAEN415uJDIKfmnzJU57XCHTy0CR
#+JsIUgyzbFL0a3GsbNyn19RiWaUefSy7ACyzu4ks5yPSrumnKCTrGa1WRNgqAZa+bivMpx4zG8C+YGt+xH3U4bB8jLvpYBiusLqx
#x7HtiaEVEXKIHzkHmP4oyo5kaBNUwN+JXZOplLSHq9UZaNPgu0HvLN0opgk/DVjKLN2Kw9tgSEQGtTeElYIT8CIcRu4qh5ECmWcq
#mHnAmgAiiczMiyk0m0rSVGttR3s1YhDw/MNZhgOBPs+HANUu5sgD2jPOAiwXQr+knyYwSWTBtVJtmqcxZgGapZ9mlsqvzH/TGYFG
#SC/hH1LN6+ME70IK8oM9mybdumpENtsY2d7wYfTQziNCAzaCWk1xXQAZ6sHmrG5vqTst2h5S+Dg3I9csVDsOh6JChQ+TvDsYxL3B
#xWCGfAi2pg7WabwylhpXSWMrgyxPhGAIfWcfQuWGRb4cMK5qaBy46Gnz6eGiVvd9yD2qqMHRfBhiQF79a/0IUC0kCCMOKBlhNKMt
#xDSjlyC8GIrJxFBlJTBeZNFNu3m4kMyk+EnwmCL/rAf/Gz2oszN3t38B+5Wj0+0og5sFflWXPAUUzieYOOnREXM1HAf4+vTXk9ff
#KggcHuzFeyqW0DSK2wEeAiAmeTqFueGYeCas0MO69PqPtzjsO2XTYTVO7vAk3Euc/vtBaBC71qqhLyOyNrQi6zD62x9GB3t7+hte
#xuqvmpHKca0/bd3hK/4MMW7lN1vrN22lO2u3Xd5Q4ZiAAw4ugYmmXlvV96b6urW9E+/u7ccHh0/iZmu7riFVfO6okQo7jzmixZDp
#teGhfqXgVGspiiPji1jLENXhFOw1G+iMi1GsUbN4byAjHBnfMePgBDBgRwfooTYdXNSwB/j1En5hMFGXjWD74Ekrgn/36uqS8MKr
#w9rHwxjgKojvbaXcEQLgZx68DdUkXF0lTyDYsrp7t2RYlMNVx6ghbKkelu7EBN2z2C8nRhdZdj38jF3BMEp2WwS2GmDWLmUAg+e1
#bNiroTpsSH7jrEzBkHDgpIDDZRaY/biiiv3GagzBrt5tZ7Odlgm028GtW9GuI+12yu0sEOeOMyi0XjYsTm93ve5s7vTTbfCp6IYm
#/Ee7/RQZyfjZMxycsIZGotnDb+/WQnmOnw74S0H3lg/d95qI7E88yG5cHDVWui+Vu6LGXkfdv/QUJIUDwF09Cg6a5CXZhEe4Xf5G
#O6pRERRFF6yinZZh370NulGrJAlY89Wht3jO6Jg7x8u0VucR+Ez8Z3OT2zMogqfBtntqUHkgDr+SexJZpwFHvZasBmuipNPMMp4D
#jH2AtXHZdTdqrt1pZUtlsUKMfacsTUsn4XyOapMGg/Bz5nm30f1EEp11sZYKUUh2w/nSeyuRq8ZDxdY8v9jBduHwYod0dLfXuqdW
#3U++a4RX4vgifQmO2FtkiQ132unlfVTce0pD+1n7qAcb4/hEuQbjWYanUMe/mxjcPcAzZs2jSF670UJL++4s7Zu47cd4ya3s290a
#ccUgfrqSAquZl4gqqQyPg1snAMQEmWoF0K1Hl6BWU1YhMImkr21jeR65ngg0WZwBHyMD3hbxSI3gwIFowehfm33C8hCHjWVEp4Jq
#rNmeNYFqXrCqVnPdodBS3lja3jUWQ1vveTCBduOiXQQ5NTbZ2YYxSeUjAfwmZrM0vmvu0+w/TNg7EWP92kXOAv5T959zZxDz1V6z
#xV8ptge3z8bSdyuG3b/DsK7xxgtcdfW6dm1Bqr3mdvVH1t4ZCz7gf3nUEpCR8yEw8wBNEfPuOrmdAgmmMB6xu1zrCB5ja0GvgTzy
#ESdM+4cGRKBOxiPa8ivZFtxf6xAjD7tdOsRPXLLo2HdWn6WOfWxV52sRQ9+5Qp83tu+wbUctlHkTpXsvWG8+a9UtlxlbEgL7RQsv
#r3r14bBMPwUQ+a9YwNBYGS/QYBBLtq5YW1fCQlJNVKVwojCQFfESIGap59pebBNLW+eDUBn9SehMrR1gLTmtFPCy4p4D4UEA5RMx
#Ws7bbuEt34/l6zFXmmgylmzKHBpKL9ZQcV9eaDsqbKWmHhIPvEQkPNiJWwdALrd3450n+G+8u9v00cdl3YMEBF2j1hj1tVqPt6oX
#UssaJftX3B1lvFTK9MJ50ueGHTXIWiX5VawNxUJUsP+Y+wPd/rTBigyXQDin5Klh9ywogC0FfziVgjHvkdIod3EkH3HWr7UwpDfP
#ZyUkYQ3NSkSgge6CBrK5DiNlc5zCd+kZKpZKP2AGhEcjxkz+ChaVuMFTffuuPE+XUNyRdbaiOZQnK4XsqQNaMMGXmGHXSuNhhx9p
#0reSHV5UEul1Ti2qApczmU+Avu8j57EuI7ezXLDRwYJ00pLbIDH37XHQrK93NbDDZlB8rNjOFRdlmbHAVe62rNlXKHyTj2mMGTVI
#hEbmdDqdY5SwudkKclhvMFUZAtLxx3YbE0/G8BAA8AcQBJNF4dNE1z7cwjG3btAqwgkSOUV6uz3oYYC9J2qfUw5gv5wsAH4x/MxR
#4RKhunTQgidQ4yQVVIHVE5JuHQTKJLLJOQHKfTsAlsQSLvdxZ4Fz504C51pKifWUiaSPKGkTlUpiBTO4ksAV6Zshb3uatO0RWSvq
#ZzljRtUOkJc1XRF33zL6rkpc3Fl6nPhTFVxYJcxZTV11n0/u43ZLZL9Sn9VMXbnfNRhGKx0GCg9LD9biPkn15+R/xtSTf1325xX5
#n1vNVqtVqv/W3G7e53/+u/I/lyr+UgLEdev0YoGaQm3eCFMpb6jU0iox38wpM4u596WmTYMLLqQ97QA9mFEuQDbpoXedVH/b2uKy
#SVsYX5SO4Xo4iOAqiFrvG6qgkkodJgmtRSKoRzrLNQjcFxRqQONwnmpy4JPFkgVRqjSlw76UKJFnKBtec5LPhkzRqr31R9bBrNKc
#piThbNUpyO/oBE+FDRoB1wmXftiKqZOaGOComnqpVCibJBwbp4IjeNbZ2E6V2JByvU5+xKzvpOcOwmJVZRGLFLyoX/L3wibop+ib
#HroOUVJt3j8uyxfj0/d1d++xgJNO8mW6wzSNnLKJir/Y+yW8xyi55lRwuOnQy/v6EWffpq5ZRueaKSrsORuNcM6kRx7DVhVSRoo/
#fRT8ChNAtBrM3JrK1DH2wBdvw0BgnHWy3nW0QW4uvCVH9DsnzuffcQv4N/iGfwFRLpnNR0ecxZsbt9s34vfQMH5WDSddrySeIb5B
#Jey2cmTd4D+N4Bdk3qtzf/8zyS8p9Tf+cp7Oipm/b76Z918DfGFo/oVqDtIDSgputx+nwOzdnGPA4eyERK033cmPdALdWoQmfTh0
#WqpRmMyy0QD+vTmhX77BdHkB//4zavjPppgecnxRrm54czLtYr7tce9jAqP/NJ+ln+xWWGsR86OTsyAC5wWWysPsxudUB+QNvG8E
#P7988Vt8+urs+T8Xbq1ESiJwYeXqQ5xQOiV/Pml4asBhss/OZhP/G11psdiZOjjtQMDWsJIPXutckPLymZ0+FOEfk7eFbmaGLrfE
#8768IYof+eomKK1herjShJ1ERyZVtxuTW8qbGZdzEIt5LmFkLnxF7iVWHjBnclOVXKk0Bc9jIr8xIY/bEU+XhcqP5P/rzA5JeDy7
#RPJk6oPpsZJPMcx/7H8zSacxxem4r4CQfrqOsbRRBse4kERY5xKnixRzhnBpL8kRTPke+JbiB3SZ2TeolSNWZ1j1pFZ9M5isSsZu
#kleVcrRPKYzIAWMpMzo/RJHdyiFvp7Y2IeUE6P5FWw6nNQWxJ6DA+NLJ/155xlQ1W/m3LXU/XaRuM1nhRJzPHFzEveSXQlWfkkUS
#iNJTIfGUiGT87Jn1HeDNgDwzp87XQIpVnNWzAkohqUlHyeSSHPbNqj7NCKHaFq10C09y0JSNDnCRov9TPlOWuKTMp8xSTIZtBd7N
#BhMdm1wYSl6rhQCmODQhm6gviKi7BzIt58bH8H5BU50xHPC0oZKCMsNCq0ny1E7PzlVgeRaKTpWgiUdESA7Iq/bWUssi1mmgK5fY
#aao/oXMqXV8lH9K2voWKqJtOR4PZ04fJs3DzYWL6RI2mlPkrjIKZp6/CsV006xz5TaO0sj6xJ8VRAuMI6Al6kzbciUkMgfYKtyOa
#uv+eD6Z2QKWadewLDMQhVcAP/h6xd6VHe8GBx4/4g3KAg90RzpVskSE+9XVmtKjcoZt4hGfMGUKraq+VVrW09NojmlfTu8RCOK20
#pDUAYg3617HlEbOwvK/H5PHoZBExrAhsEb6OesKviE3W8CdiQendBhw/l3Zz9NwzfvJN29Mb5JlwhJVjLnSNYzcUBrldKxkt/JJR
#pCYv1jinx+i9jszfcPwgpPNYu5GOF7VCO7xW+kOM14IXMBf23P75/OT7U54Eljv5feNnnlVJwgy2tuhvZbABUTKOoggeEzEOvnvx
#42nwNqMTnr9TG+DrBvcElbQSsJFyChh/QXPWyeWzgjijywpzwqYc9c2F+Z18++3r0/NzTF1jgrnMpTwiowzgXttJ6W+C2fkqzKlj
#a4VOThxbbguxXlKdqnMkKBgTYUw6GCRLfdCi/nl2/qb96uz1G6cPofG2SKvSYxt5ud06bB7u1Kkv5FqX9zWBTcyremlxL1iYHRnZ
#wsJWCI6qy8ew1Y+hi8fd+XQKi3ys+GLuHMXIEsACVVheXX123Ra68lQnIhljPXIj/SETIZwe7wvzyVvEYAYvXilooJHYLYNF4r/z
#DfLW1ifON/TO+oS4bLuxCi9JelskDQO7M8fgQuDqqGpW+BgX9pi+awT8B/X3WLCSYYQGylenr5+fvnzjxEwjUNg3D0Xhvaa1j/wh
#9LUliWfQUK41tdonQSIRVS0IFN4pzqLUk3D0NBWrqyURkg1tUBVTKsYaSoSk6Z6s+IJmtmgQvHRyxOWsEZlw6QSqTibHz1SSHeSm
#4o2ZfrMpC8C93xLf2d80KNzqZwMsCzIEdmho6qOpJepsx9em9+262vfpbAsbmGnjnUI6IOs7mjzVqsQ9trpBbanZsVJHgUrFUOrR
#Xqf0QG22UPQJzk+fn7389px6wK3hz0FQkQkkHcQMUlghhbbmozcdGmwpYQn7o7OJfXcALOj+BcCRo8auFtbe7uyrORHx3hK5yixN
#8q5KrFMgslCeQPc0huqp7dYwzgVUyactYuFdWPHS8IWoTLBfipIzwNrT4IY+AB5bIB/ZndhfI7jUrSA94YE7pvR8A+BGLGQWsKHI
#t6VEPt0pKwZN18xDi9osCV69PvvtX6zjCqfpMHFpH5P7+kbtiIq0sn4pmV7koZ3FXSSqQiZ3HTfbv4BpOyoRRUaKKhFhNU0KTBa/
#aoVbpqZj2hRbZb5gjUnhi9ayLwpSXmkOJYWKhKzWKq+YmvU16Vwoe4+TysooWrzvWLXivhJlSvlhQX1SWoDWoqClc8NCWK1FUZpE
#Ml1uFJJjxLY/hgUWV6Xi9O2qVLajpjNhrVLZLnRptCot94WtV9lu2t2VFCt4+q1JupoV1u3RX+128jEZDKnkMOBGMhymAPuR8jUa
#3wZj9CB0ueSWBVVLLYMH232htDL2TAsaGUq4w68XR86BwfPl+BXwgYuwSEioTJ8sIel0CuhLShGO0DRCCT8sJF7ABihK1YqEolaQ
#reC4Ru5cvVlRMDnHYOxPO+IMd1mj+Foz/GU6nBQHncDJo5hR4vcXtWISTsdTIv0E8lqzMqidS1Y7oIiyD7B9MaY6C2/tQgc4rUVb
#PhkNcqzbXCuVg+gkmBnG9yG+4Y/DG/p3US86WnCWQvyaGjAhardtbWho1WGIb7FTx2DNWdBxRB10VQBfzRUuapQUHffRorGBZI/V
#vknFHoiU6E8NYYEPXcK3yVluSx0gFdXfE/PCuRnD+teltkimdVuSF6rbKkFAt9dc+LozAyKsP0b2XlJjeT8uf22z8bobm4ir/mQB
#lT0gVS92QMz8qu+J9Dtbs3pMoNq16pz2QKC6VBqqTwFnFmp6kfFrb+L3ByFesdExhuLV7XQ93HlV5RyJe8c6M0VUr85ljguXiwyT
#ScgQwSPxAoqICwz9+SIWRdgYAUUD1UqWeWzlKxCk0CkaPmLCU3Q5hbbt9vlPJz/+eHr+JiYfn0cY0mRRGlicB5stkcacU3PTrjH6
#02Pnwl5jTOeuNsfIkXyOC/SJvWspa0B59a11FmqJPmalFmdQGrJfPWRAm7xyTCMS2adFGI4/f4lKbHKw6K8ZyshXZmWaK7oLJGG4
#tUBZkMJsXLU5rjuudJ2RHbHNYKvNypVHJbX650PYzvOFSajyYLuB7se2SIZGMXSLRssYJVRimY8zvXJSzXSaRiUkUQKjwRLFOq6/
#jLAFdLb1pGnTWcwKtBpFtajpDM8M6jqU3+0xxk4sAq45IqmrFrCGtR0wh1Tz1QnTSd6UqQuTpDCTgl6eE0wQXeRePHlTcPgC44PK
#mGlKNolem1TAwLJh9R6OHto9RGPWNOkCVHPlu1k/cqflMj/IcWXCdPmT8bmzYVWsNY1lw9g8hJvRsMAgWC/9A6PjSkHh2HCViQ3M
#4tXJZpfeCZUIpfuALEM2fTPJdAp359Pj0oX2le+urIKfpTqkSrmdNLhCs2LSyWiF9u3pW8jZB5xnXVm634j1Gvb/j6yjVRtaffzT
#i5cvXn4fn5999+bXk9en0YhqVbKe5KDetv2IROGPs6KuCeSsXkRrNfqmZ1z0l6JE/pjDDa1UTRTMcTXIUxMARJSGGuWqSGRwnlxL
#+rMsA7JyFWCdKdVHEsDEMnIds5RSYqCINvqccRENF2ExmzqbUn44/ZcxpPSb+/3dVmd/N00OW/u7h3s7rV5v93A/PdzrdZMnB53+
#3n6vv9vZ2d3fOdzeTp/spLvN/W4z7e31D5/s7Nfs9DrPT85Pz9vB25CDbPm/OH79KNh+B8O91bsd1tAX0/ppbe/s7u0fHD5JOt1e
#2r/r3zs73A06eLf2D3qH6f72/sHuwUHa6x1ud3r7T7p76V7rYK+5A+vcedLpJU/Sgyf9vYNtWFjaedLfPdhvpv1en/pAOdeiWH/2
#bFU3ONv99Emz02ruH3R6ncOk1T3sdfowwaS11+0kh91+K9nd6+509g67abJ3uL/X3N9tHfTTFuxFv3/Q2cG0SqhCkOm+MzoElnAu
#0a7bA5TppSFsfdEwqpQNF1nmpj3FeqqAr+WzInqyvKES+LHJhZOhjBLx1jSmr6vk+ggfqV7ZFEatjb5VRTpha/G0BOIJK4hUMqkA
#axbi3fu2hnIfIjjMBCHYSz/ib+8KlmY5qMciN7s+GiDrwX0pSwmxa0/ZU/6EimGmlmdHuVRmWb4hRQZaO2vfnbz4kaooesQboXme
#nMtWatJiYrmLOQq84ogmFt9C2BIQkg5a78dU226UprOcgpfogHrytiPhgj55kRH+Fbbg/AL44b82AmHHBoMKK6LQtIS4UCrlhAo0
#+jgd48d1vEN7wBn1OREdia08R09HRBJ7qivJfIoROeHtJbBBmmcAFmhIpTYusRqh9Ri9YvEFRXvjeAyGow3/Nt0sghtEgwXXoUK0
#v1n8z//23ylCB9Ox4sLgRpZ53QS17AMwVroaSUAbDX8DxBBKb6Ootf9O/XFwGEXvCmPTids8LvRcoUcj5Ee9mSB7UVm3RAtn1jhK
#R9n0WiLpkTrQaQW8uGlHrUWQw0oJvaJ0mExyYL/qykkgBkHC2W/TqT7+6K6d5K6tRNyxu+RapUApaIausTG8jQmzBN/qCMnrNLcB
#O85gv5F5Q6MewoHz1+b1mrfAJgK8QPcI7zGQvVkVU4PSU2/JscI2YmA6Dnab851t98iNyZEbQNmMImnn7hChwc6TKNrdeQes++Q6
#tqsi0+cYpDlMY0keWIEt/jPK51LnB16OBrDbzUXJ+mXYCpezwPtlf1fVh6SlYSVIAtgKROHBcebIhwFngvEgmnelQssF1fZ4Bqvy
#EoqaccioObU7yiphSZ4sLNBN0DS41NIYY3Issl2KLwnHsHVj17FFblIEJ3MLVN0AqQG2JwQCLoPfx7+P19dxb5crFmm+G1egpoFH
#kCdqprNyKrViSJQ7dsv2QYItxCHEmqdcKJcXcsYJEpN7bPlWsm1K6XzrmuPQsrdi+kmUZlE7B86ASwAomzhb3VHKdEu6I2uBeuG0
#J+EWkUmTKS4QPBmy7NQeS3+1ijLIZX+Vm0VdVUbWa7CTcaoJHqvxeCAzjq7wTM72gP4kWtomphq0soK29X5LH4W0pQ/U4yWZR5Mh
#5kGaj9LpoMtfdSgf7MP4YZU4qQWU3qBH6b6q96BSnDSwUHN0sj2hAsDW5eN8MX6jSsTVu2LsAXizqHxkhC+yLbpLq3C1PTvBN7oI
#Dbo5zj58f7XtohOCWBKJw0wrJb7IVS6SaKOY5JwutmNldvBUAaTyzP2YOXYSk5UihJ+yIkQtSK7Kr508v/L5g+Oyxceb67cATPxW
#XGPF8emGe1w0CLAeTyi+0EsaGk95Nc0dklakELnqKlpwVZIz+yLcVBPUPZaJGG4+3Fk3gl3Av6GyAR7+bw3lGULuRfAEPYfYDQL+
#APkF/uvovhvGTQ6XZmjo+CPA6PnJ6+/P4lc/fB//cvr6/MXZS9u8b5sluDg252qzbdQqLamrKil0UlCrui/d2TqvLFWVRndqUNc5
#yC141tbfR/xO9DuIu1YNgqAmTm7tAJ3JEG0ocKpuM2+myXffBSGwck4ziwhwiLpd582nZXNX8evJa9TbEAFQJScoYw2wKHJAA62Q
#nM+obqmUAlI73Zbk9CaNvqrwR55pc+Crh4pJolj9wiwpErmQv40MaxkZzE+mknv9lVvUruSXb25ER8Ft+6c4BXD9oQeuWLspv9jK
#W3lU8BxxHMDpSd3x8NCBCtxCohXEw8RqWo5NMB+cY7BX8QNfEAK3sn0svAEE3My5YLmN/37FJNWOo7PbvzPdN/C3SUJQt4HlRiTI
#HCz9i/ZtQc0zCRG2k4oVZcCfMm+rKSvmgcGP0f1AXahWBxXxB9KV7bbkUhVxLxEspUAZjSMT0s9tbBRynmC5ZdIZvA2xRVTUUzfs
#mumYaKbYipXNJn9x/V1FBRAqNChmf49uYijhgNDCCg5stzuDsRQp9HNt3WSMp1jiefGGwMYL4XmLlmyXrtzg6ttfL8S7ti3f1nwa
#DznovPxiHkvNVCtno3ySXAEDjUpsYMC0uoL86wiEDb1g2YOK69QHQb0F7Blws/H3wtGFoRzMNnviPX7Mn1kexw40V0JyGRQReDH1
#WQChy+/drD9adzYddnFbZjFGEQ3TqR6NPkA6gP+ZpiFqTE2Iabv9GmTiT2mv7oIztZl5BbQ7T2sJECS8GRPxYbURAkThWsLzzi+d
#Q49FZ4isweWM3sF0PRhOSKKdJVZqzcW7umXF9snXeIN6I35YBucGkgbFxmhhEF25HEspgPyNuFcrzrlB9HpCvlw+od1F2Nen3784
#f3P6Onh59ib49fWLN29OXwZUYA6Bw9jecE1MWDnXsjCJhYg1XtrP1oqkd6MnouBXct5jEeoyHfbshtALdczGZVj/dS4XSAOzGTAf
#y07oFm9uEhOwWJaC6MI9WI2oX/JiP6Jq3iZqz47z48v0iGRvbDXMuFM0SOkLa5gm03Gui8tRz1z3VGdZkIg8Mk0ZFMSv28EmskXF
#qKIBnLc4mVVo49jh8YHBRJIiyihooYnCKyG2sO3AfSd4hfYU0SWGuOaxAaCmOaVMEgBTCgGnPPH1Cr0/3soxwFO63eTGXq8pWgHv
#aPE4rCr4ZVNcI6RfUGgQ+zDrDeJ9GFCsVm0tDysViMULxzxaMXEMqPHD8C66clREPOsFOZBsr+5z4VK7SvFfU61pk95n0+u4LA4X
#9oA/JYjzrw1vSzzYMSvpRB1ebreonuCUchVgtXiVt0CxwzjTJSvLJ9mHdInuuNj+MsUkJ+u3l9TUJDdbLF75g884GgWcpKUYrS66
#zPh2er9Z1YcuXJPREjGjxIPwpjbo1dAJOqjhg+mkC3/VtiOyf47S2WWGr2sYSwXyw0cStGrojD3K4bl8LedvsagfVY6MRX0IQSL6
#h9I5GaYO57T4fVwj/bLSspOYOZ2GyxZE+ntAgg/VIy8q36yLHdW9wKqEJK7emZ2lO6NJ4DQVAxl2HAo3UAnVpfR4vTXYut2clGUJ
#eWIkMy5wJfdZa0/MEMA3YmgPXF3zGQdD5YDb425a1TvfUkoNiFQPj4zK8oPFGak4XFQFYTqUq+Hb2l4K4CVY4ocLE0MmPVHnOiaj
#B5P/1j55tW6D2Er0lxQbmxZBWDaRM0w+j6SQZtRY1g5IJupfpNMINydG5Un48PfxwxXk1O0Gb8TqgyB8F4xFi07zB2EafUDpo94w
#McTQKpv+AE/b7V/RgYby1wS33gYY8tw7m8/WnKS5H5YAxT9/K488TWSUko35Q2FD/Du/Lr23xDqAp8RHc2VMk6SHUXE2xZS6qNt4
#xoXPuTzaMoxAuHOXrCsRultpizCWNzintVXk0RZHoT3O2hlNqPmqbjwsFPZ2tPSjxR2p8mINJohOxGfeo8TTKb7SYsyZ+M2oBnuJ
#Qq3mzRYl5xPAYsAJwmh7zE153vBYgVHDE4uder9ccPdzlsz2hKXVTx2xdQjXfJF/HA2GILOHe25m/kL9QUpXk9gOfOymC4JLzhyv
#JCzppJQRHs6F1MaeWQnDxO59hVXDOyywKBs4puqeKrcmcZaAC4W8JHDy10FyiZnDZHSrYBQJNw7iimxD+Au/09myLN/6sEiBcOSV
#ss56WsxC8GRktKNRPwXKGqOXpjwoFLrE7LdV0rqjVwrtyUndhDxFtQZGXaw91YZZFX4do9vCEvOnfn6b3zoOHDl7QtdLaxd3iBGQ
#YpJSrkNVq2CTpnvkotDLzJKPWLkXcExzLhJ7yjn5GnbJ9Gs6tfQlHdmxrtCOLRiFkjFF5GbjC5AhOikWKuwd8cdkdqCC7Fy5YJSn
#Q5TUEDPJCw5zhV9dXnNrMkViHpOII23VudYIxafbn5CDxUmlavELl9rkIq99PsXkF8Fqf0zc7klIpHVU2Kokv+oE0CTboX+Ipzgp
#0iL8HMkRu8GXnJrG2EHu8WhZFBZheYw8kHtLUccq49Grk5/PT78F+YIbutrdRxqSVl+ODq+AWW8szYmoPhsqr4HW6bxXrgbvyZOA
#dtjRxldoRYAdkD61mtfnvqCMbmLhtcJJx/NRh2TbW4pDRtS5dXwT0J7sO5b9gtVEJ1omt0EmtwUvhzsZYY421iFj1UTrkfq0lGDn
#2Eo7xlwY9WQbwiTImIET1kxig5qKH7PiyXUmMtVcPbF1iyoxmQMQfhhTxcA1wRJ85XbxES1RyvJzl47sqUl6NMsotThS6HvC1BDV
#h6Y4PDK4Y7vcivLvY+IHxPE9Q/U9J0HlxxT0kPSoW6J6ziloky5x0EuBW+8PpCSCpBKV7BxlXSbmmUswfiPsDgeTyTVwE1kWo1c8
#+mrNKTW9pJyDE0XTiEm/6VJOsupIEky7GhRFBui/7Px07NcHv+9sNyyMwWR0gSoV7lJgGlanOizVBzdFfskLc4ap4mfCj7WaroVM
#vX1Wynu1NkO142OoLKoimHMynSbXIYcf1MskxtDMx9zmcQcluK/JVHl8wwBD+qkIkJLFis7LREupCxxEwh108Wv07SWXJUJ5SaYQ
#r+SGlJwizMrSSQih1vhLN7yQMdsHiKO4kPcj3TltamTvDZc6ZK8uRJEl81P30Vx7UdIXJWGtoDtw98rKeKgg59Yhp6mQk1LCYWq1
#QqFyw1vNPgF3Bf+hbwA/qtthM+4Z6M5kTja7itZm0QkiU6EZmrJjX/n4/hCxfFx6LBFv2W2QKSLaHUwGgBBrSKzaamT7s5hCpd6x
#Ykr3YMbjRETV21ropFCL03KqtzCFCdMKHniFC6DgH+MDkYbNzeCBcpIvO8wwqcGERQKcENs2pAM/cbAw0fhu+T6mWuPYNx+5CkaL
#T5siE3if3CxuFu3y9dIIOmQvEioqhQ6A3cYrg5grU+/LSrdEbjnKkH6ZSe2VuvW0l81CJvKOicKWXBefZ7IkJ2Z86xIzuJmEljEW
#cBhD2aXRBjL3Y0pXjPQ9pW4odTdhUIa1Dw1j+BcXNHNXwTVV9/sK38HMuo6dtI/GHRGLlLXUQSGnj29+PHv+g0EJyajFiBGEyv2i
#3hCvvQYfphv87+JO293QXncKZ+ua53nO3nQ5xuthFkfmPKzsXjl5ECIfT8GjwplIKRxhXNDOkGvTp7FAY1o9YGgAa0Ei7BGn7zPR
#tynZK7InzxTE5Y5i7QI53JM4iBrz4QBr2rSt9IB4Z13CHsLFpSoiJqLypg4iB6st/6GSPjLY8iq8DS11HROLmoV9zWiowWYD8nDj
#G6v52cbb1bwOK+btg01DF1JsAv7TYySTKssaxwfVSw6yHv8oh/3i0kKMI6UWi5VDlo005PLLWGaqKy7t2NrK1VaLqk0sTmMZfhxt
#3MF+7dMpOGuF/3hBu7gDGPfqHnexuxBv2/BJrXqD6ezaM+UvoJ3VTmY+OupSznV0wQsnOsPFzAptglgrWLUTcsJwlnZYWiFBxdUF
#3QWivvswpbgDLHFqshmEMdz3dbwjcypPgLekVa2g3X4lVhXOxBUOuDn9qyuS8gWrPKXqlp6pECejzFtLYveLHI9WbxTVExVEy8h1
#Icgy6aeGSKJqrswCYIFIMeg70p6M9tT5CIPmFX65aVrWj/+TyKalEh1O7Wse8vjGngBJdSWnmGwcEztWr04s9Dnn0MdQ4WwJmpqo
#IGts8VYPyrzVcsgsNfqolYkqaymrbiRPREEtXlQdflSpCseqbkV7pW9ple9UPXOn4mX3NuhGrXpRynBVAtiVW36c4Xa0Bi0SFt3Z
#eRUbgdOV4AmL49bBDPLI6/uzKAoG5Rk71dm/cMJk/Fc6eFW9hYoYhDxM3cgPein1zzC8+dwHvTNCWUasS64LYcm8FWzBjydX79aX
#/8jN4DrJWoyn8Zdt267BCpGRoLEPFNIu1RRE+m42IsHUpWN3NSEuVXugHZwICblgaae0VXqmP8F9zdMN+xR9Rj8UlTzv90kD/7Y5
#PzwKtpu7h4X6q1SUSA+If7FzAX/pU5ubL/89x/y8xkGMZjOf9Q9j9NoEVos7eRtRv+8885tQMthj1VeUT0DYiIFfB/FmknTTonYj
#ZP+BRsAMD6Ziwx5UokVHi9EIqt/5K1dSHBNNIXz49cO698vCfHKpcYQVlXA+5O+AU8Qbovb96ZtizHxY223uBT9xm5dwUE84QxAQ
#N+W2lqKvCbqmwedUUKq2sBQ/Qt3ICDUjIb9mu7eXhttuNoOzHySISLH3vu7Kjv0EDtjbSTyZpv3Bp7BmZ+suuVXQJVqZVIl7LRNl
#a4bUb2zNkxURBa1XJXlH0O4STL9D+dUHUa3lcUBa4G19/X9238VEGoAnqJ7DAlxeLZtTuOCB9gOu/fPNm1ePW1EruGGUW/w+/X38
#PKNClltvricgnycTQN0uUYbHODtqkcBFsIXtpkh9x9kWudDbH/+Yji8wge+N6lJcyNsBWUHxIf7/BueMahCaOweguUHaqD+JMWVE
#aEweFKW9+RDnPOgieghcmT3EdhagrdgevOlqnPOyUXh/Tjkr4TUltGy4koh104gEAuMTA2WJIjMKxL4qJqPBrGQ8c1UXh00zYaHQ
#TUPKHaFBhqQWNzDNMOTKzLyGydpTr6SLsbtojB6M8ear5GFL57Yb2VWgV91aU+aWuxEJSrNCx4AgU4oOFthE9CA0W00z5JAh4Kpi
#T0lr+iJq2hWqS29bBbUJP93GpzitooxEwyOKo20Zp6GsaFiowFfx67YA35C9MJSKE2NwMfrQXiiy4pShh5nhFGTAFFYhNWDTqIX/
#2XYSNIfNBrobo7naWqEiFDg3oBP4D3c5uQ0mEf6JgXNBjacELdTcajI5eKSnaey/bZryol7UI88osV6VgdqN7rmLkM3OGVgmAWDO
#NKhtS863XhFcid0dV+Lm31Buno9n9gh4FbpySrm8NwHPLu/tiCh8nw/u0Au2Lneh1BVlmWnF2vzaBDQ5sbWHmrvyVrXARXcGjcqK
#E/a+rJjQNP2o3Hj3mtInjCYIaKLZxbjZtjQaLHS2RbxFbIQzgLioD3qHTzm8QptpOqXG/KtGVXqmrAY1SheKTyz/B3FLgMdKlOtE
#oiOHLxiI9I1irGqOAiIep2kv7dEx8ikoVMhpyfOHsYJVnF5I6lrzS2A58cBSFjmJEIgqAzb+zSYUZdEz64U39IggmabOG6xUioD7
#RLEH0Cf80rD2a2L2i3VuPeuhiduphEJp9hR/1PbkN8BYCCm1XmsvSUWA+zPAJjWQ1PEj5RYkO1QK/K4lw4sMeJvLEX40pcKwnzCp
#hnXPK6DiOucT9UdR968IFgY9W/JtzTa/2ohiP7eao/FK8jnbrVelVaiZXAr2FqrPvZkWalZiSt9H1uvCV7b63FlTVd4G99isOC/W
#KE5TJ/OC0xTV79Dy0RJtfMN2f8DIJmVztUp7PMS0trCFgKRTdtHhIiBkYMKADa5SZIqEpJ+S7mx4bXctNfak3/TTBPCdYhAja8JO
#RQEHgM4be3uB2HEcEHOhbcN0hIoxDbwx6kTIkDV1PmFmNfDFq9cX1rhyYGJz5tdTA3u6sDzL2sgWRNo86xnOsBXYUv1ptWQVU4l8
#Y2tFwAuN81guUWjOF733amzo5lr15//guXptfcIatqovzuStPTUSts388U/sz0xVH0szP+QQ7DfIMDQwdGxiH36+SPCh58znMYh7
#pJTDqDJvPo/gK3kxZJOOGOTKcMULUizFunvEFGUjFvKvxDJLqnYc04wz2l2kJGFFC5co/OGIP9ocm80oSzfQzr9bLsL0MSwJedx0
#fdqIZeaM5ZISr9IRVlToO4AqmmBdweLdS/up2aauYZtKnJcRscr8PyYitY95N3IPOF+53S4gJR+SSP3RQF7sD/I9p+fqD6ReWL+R
#HtJv8IRMtBRzQI/Nn5ZeuV7KcXcX0UIVSi8x7CiHcaII7dWtJa6iuPmZXJ5i5Ekg44opnBjk7gzgX8Lt/TnsnGGJhDW1aT4isFfi
#tGgPC1vWEmSPtBjmJaMCeH6OBnRW6TkU0qGuqldFZQFMuec1PvbxViUyCxwMUUulg/TQZj/x/I/7n//P/eTT7mOyN0/zv2wMzKG9
#v7v7H5JOu/Bva3t/Z/8/Wnut7b2dnd1dfA6iw87OfwTNvwMAc5SIguB/1f1//PhB8HyIHrt2tB7IGag/V4k0dXm+BrlcK0PWxCmh
#KPn3JbpmAzvWETZXl9kw1TyYJ30jCsW5iQJUYZfoV9q30jpGGxsgOjmRtnRhHfFj9EEDsmf9haHINyhMNYJf0UCwsN6NMdPZjVF6
#NtCsek72A7sZ1bFrKxPi0cbGP96iLPExDb9NO/OLBoAPgCJxDehBE2DqVIp/1q6CVlh9l+oNoO2jQ+GK3UsuagkynTF7Y1hHkmOw
#IyxfJUYVS4MEK9Qb5b45KAT7o0SslA1Umdx0ghjMr5DXucvXaR9F0XDe2tduRW6/aq+HaX/GOyeRJyrXqAmbo01mJNBZ/HKV2I/H
#e4P7SBpcPZiq3g37BlDmnIjE9BahCJw5tOHi5Y2gD4w4BXLgZ9+RdR9YEqz5Tbw5PeZkt+UMM26VdfzRY3HcHEI5NYlMHoR9VNQg
#hFEEgS3DOoTiKdCo6kjBVinmSh1OuYETuRMqa1V9VfcGlJ6Z4q5MgLnTu1UI7il0vXDrl0tJ+5fG2MSSj3VU9LZZjVTpcxBqiu19
#1e35S84nt7ATYFG0HWGd2mwM51UFP9meBrv/dn74rmHyUFAQh5Xh2EFpAzhfoXvxVjg257/dFrqm/QhoJqKjrHAncDKJ+TDKCUws
#Vi38LGcIWf2f5BLRajodSQcmRwtug5OUxQShxLfl5mTir4SKhb9L4UI5f5Irj8hszZGhlcXANLM3BnzxxSPP0k9LnTVwjIJ3wyXd
#NMAao9IJrWPYhzhpYDRRWFPW4VqxyqV3gjXynJdDbFJNFiaqjEuA8pRRH3ap7Beik7bbwdu5LiVFcdtrTQmoi5gdfPOhIEUy2mOt
#eooZvoQrgFKSTdBNBm+KWQZC6iVe565TCYGNnUJoFbA7nBSbygp0E5qpLqhVU1zBFlWuIOMTDYbuYkBZ5mP6K9TbodPdyhN7920r
#L+cTY6qtPq7bFIpDMZE54tA0cgWjRLBRcDK+5jscg2TQUwPLpQdE65NhZBNK8vBkAscVgbVmSWgYsTZLaNcluyJp3zZ0f7nBrhaB
#8n5AVPtnls/agebhljotVPrrWDhNlFBRaMb4Tg0E5u1mIde1MB4PjgkOlemtl9yZxKuEm3oTvG72vrwrod5izriymhZoKMqNKSmK
#/vMckybfUKXYMhIgh0RkgrhURIiGCr6l6/xqms0oc2DI1TwwZbpORy4lORhx6kXUiLHf5fihLsR7BFmOIGeGBhQ38J8JJ7mSdPE6
#ffxgHMGcWlYMD9cNHMyIj+Ycfm6IdBTsfvrU1j0Ld9dweHqKpbNoBNKjtssiCwZMYE9iK1BUYYKa4Zdjg6vyfHV2/iZ4bA24Boas
#cqW6m79UzWV1tcg3dOJOPw/9dGeGe2kE+w46mqym86LbPiBCtQc9Kd7bYgw4/juJkafKL5eH5CDjT/FgSd4o0s9Sgip9Ca53/St1
#OGVuxwikZGwdAsMTLPHN3m1iGeLdJ08Qqnc94J4Cl4UuPGBU2yrClRQ5KvVd5fVtROyHuSR2aVBKKCD77y2PxiiKaov3GKgIZx0E
#WUxiD1QcpBRk49KxRBjyuDKsdZD5BNsWJeZAlycWKyCXXgGxdBuegPGPt8FHxhGe+J1wxOrRWBUUxrhT8eRhIXYYi3rmyldkh2uk
#qmggtsAVOLdlIEJmn+PgPFk3Tc7QnOtEU3d2jKMJmWYPRQqQpYjpqXGvNpx7rWhfg6sFP8QPyMfRbFA8TXqDT/RW4NEIWvvau5D8
#6W2mE69DaIuWlCZlisaZiJ3zKb9a0yMfYw3RgkakZ5P6eRtF2MM7J6qaYMKvaZbRO5pozIVEJfufWrdtqoIBcKP+8bbbvwixflP9
#3cYog9sTflW0k9Rn8wlmZ30kGaz/8RYbvFMyvrDqMQgLgzTHmnExHy3Xipnk6AUZp/9+ECq0qO3hnC7T4TDDX/bxP3iohj38rWlY
#FTIOQSt+abMuVq98Gms3v/Nx+B0O8u/kpBP8FvSylClv+mmQz36vLbQHT+nl8t7RGZrkBe30LPMrv6hZXsJ/j/4fzsVfqf5fof/f
#Ptjf3nH1/82Dg2brXv//d+n/XyXXSFRNsrU2Z1ZRzDDKLvMJZkjffWIqsGAaiMGQ+WFhn1mTSar/56ruz/kMGmASDFOaFDOvK+En
#fK/KJb2vN0jvj2x4ZiWbwItJ14WmvrnaC6eRHegsb5zcSNWxwupCjumAinagBb4XJKNMlmvKyQxm1DUnEhjQ/JCFkMzwlPiIioij
#GiMZwD0OrekLHDRD7yJ8Re1GVJA80aVu8qSP2eMCcjqbzieztlPahr7jTPicDKBB/c6UmxZJHwOxB6DsoHS6pHrQRMjo4Ydp8pGT
#HVjry1NeYJIDsya1JYE657y+YZZhop0jO28HpvplJc7satBNHW80kHyQyWZrTHfKZaLS3gWS+xsxPDfIAy2PYaxG8CP8KkYVaW6q
#zBHb5ry7GWYXKDhd6WwRjQBdcJRZZon5Bw0+ZOmxnulSeTfPs9EIUAwVw71BZlt58utxFxgfKhmDflDsLnYkabcMmoydo9EO9pps
#u0ITzgikJLaQsSltZOfI4hQT0QbXYD759tvXp+fnp+fxq9PX8ZvXJy/Pvzt93WYmAmtXPjlSmRDptslH5POnClJjWhX4pSOVfDHh
#WxOElOe/vKxHpMLnUZwi3sozu9WMoTF3/0YX45OFTTkvFhnyaFlZn8sTYALEASbfnOjjJ5Ww1ZLUInhJr89+fvmtWc+2DHhii9ho
#nVIJGimB51hKJeSSqATLcye5aBJzjbEATYOz1G2YSJJROn+IdpIqxDr/nEQKusM0HUhkrrBq9xypXWu/KQPX1Wp+PHlzGp989waW
#QllQzhX4dhF2vJb8Q14ouqyo2tUl6TdxeGThae4YmauKPoQEPSSfW6QhTbsfZOMwAYnEgQ3ymAo1LXVCE+G/Q+/cko5crmvt+DJR
#uGASQyqU5HNOQof9QA4Rc9omsYKi47bMgRU639bYvYSn/s56DQdvMA7pKEJn8+HQEV/gLVkrql+jCF39GmdrC0Ba6I5vTb7fQOrm
#0BQtcsnFYq9qvnowtqYgorynNhhJmuCk3gDKQoVyetlSL4sFqbQwu/70RNpulKVVhWpi1Vd5dalXyt+H8jtpK80NzKpIMjgXcFHq
#G6qWhIBIWVEv2X6VYE8qZaXz2KegKhce5bRlRdTSCIV4FGp3LP6TMmH6ECjizsKKOkk3C10S1FN38mtT6I67ETyK8nkXr5CV5S5V
#p1bRPlE2oG+4HqlRbVXS4yJ615VUXzqNq4xTpht0qbekb49liHP6oaRyuywgFRvU11EcLYcGEH1d+4Zzhol5qwCjutIGYMJmlwbi
#QvyZddHRUjlQFsuwVaYGe0RfPWBrXSGhFj6yE87KAATKUjyqPoBn41RVtZxyUkKl1oWVVeR7sUuQOhEFSc71Bvx5Y+1U4Z4r+Mui
#/otJwxdFgx07QlCGmmIOzWon1kg+9EZ/2EkIWUXk55W8uYpVAQC8pjT3SRo+HK8R+CJHGi6b5DpEUyfVKfuq4ePWmlLuTZZpCOMZ
#cuYSgZIjB0OMXkLsCYljupQtla21ewZ+Av1xSPFleY/Uo0JmaGTgjn2ZZcS4ZNLLzGefsvxrOZfHRLC8cUC+NDM0jhR3GNghMm4e
#DkFbfZqx7JKuc8qxNCTI9LJx2nY4Z1oHOjYFusRdT6vBG1WR4/RZrDIVlNM/RXgBxgCHdIxRWyGpdfIIxYpaAQncpFLoZAbCxHcD
#QP12F65MWNCmGc02sZOHEhBEyyuCR7G8KPw4tS6crPtMz6BcSbl8dgHxFUcrOG4lshneBkPytvYlzERufMWnGInk/ZbCEfiOX4OR
#tAr9cUtmBJBv7gkbUNvassp1w4NNO4pOtwEyavMN8pQgpr5zNpDfo/85/6F8qREmhdToFGYFB3eT6U4xQsKa99YWbJ/q0PAjfNqo
#PAi7F6nB6BGBsnobWQVzrAdayhH5fIQEmacpVijkkt42KAoeMYokKaLCw5cTT9GAVESmio06frYu7+KxJjSqBqy00l1dXisHsvW4
#Jov5WmawOKqos3EXMqehitW8OYMTiLfwm9DcEPPJoxxMTqMIcTjysKCFld8JD2VdNC5useNV6ZE+l9yUjqtNdbxEGblqtVa87fNw
#U/3ZkOPTQLq0miCuAiSjpak1zyoM8qelvG+2SZ4gV3MOWPES15o6Vs+5qjlz5/45WQ4lTj29YJYIuZSQt1UyETQ4yKycHPFLcx9K
#HFEnm870yL56d26FctkJKZjTDrx5Z+mydl0hckoSXXmAVuebLLI1ZY8JhQ8engVDh/6CtHjcDOSpQX6pYbjJcUqc0H/d8FR/zr2/
#J72lThMsK1g33SX+oNpNSpOvRp1Br5rghbYm/waxRx/vGwTocupn3tGV7ZnLo7VkxOXVHD00NfjfA587QxTVA69TcFyv/2V4uPoo
#azZgOSYd3W2bV18pS686JNq5Rrs/4477K4Cbz0ku+y8Ar3OKvEe89urkXz+dvnwTvDkLnv/z9PkP7UpoE5DJdJbb5qJEhC06o5zg
#ndX+RctVN5tOuR4TCKJovqv5C/a5m+gnTGZjS++/5KKgzG+kANDuFH6VwlrCvVXnTOn4md3Q5Im0q5J4geDFkoHmPxqkeuUs5qnF
#l7R1fnJS0ipdrIC/k0IT8iXtpR3Wml1TZjFUkblslesjKCcGIybQCveuoWU/Us6i5cCtYfSRi6Ct8jsyt6urlyKttp1giRRbUpkC
#u7Wc1HS9iuoKFct6VznYbSgeiaUNUD1jsxkifQcrbJOC5Q/SJgxm2oFrViwJjvK5VgNbk+1P0zTGgnRxhlkaqV55ZXUfSQOCbi0h
#ZX9Ke5LwqYfpv3HKm5vqwVP6+6uCIqqsaqbFFzXBdESPg1tjGLql7ARp9ynMBIifyGClNEyfV7WDo5E/txyHkZysPTylorIkSHNR
#N1QPKF4RNk8wnTEB3eoLdmg2p/G2100qfThlY9QyOxgnD9et7CFYbKs5UIlzi09uCfThphbdCUgf0+6Dt1p0t8xdsN2FjaCesluP
#4ACLPr7D5lRl3ORUCzgrBYvb28JisAIGL0YvA9vPMisjo3cNQkqPbbINKNxS5PHHLPtAGn67WL1Yd1EIswU2qUyfz7DaI+o/qQWl
#pBG9eTHpfoUOPZT8CznazVLyBv78DOnGzpdGopSNqf+SGpjrLuIrYjf0LFQKhRjnUwrlwzq1Sv4uOZ5W5adbK7m5rnKFUX/HChoR
#VmrjWdKvrbrtCUltYTtxOKxVcxdTgUm65lc3rypNhWP7U5j7K18hYVaZ3IxqHisGc4Rx2UW4UEp4cbTxJZwgYqdUURsHm7Ly8iku
#VA61SgytXTVrSS5KNZHZJ5yF1blbXqr6ZnUsLbrCU3VdBVqOCM664tQKN/MlWdaVnUa4Yy6JoLhpFpkFdtU1mKmLcuG1apmzIEOK
#B1mh9FF4Qx27Ugll1/AKwesUK3b/knOJ/0SmfCJSz/oSWxIIoOizK+iG/j9MMCmOfDJMuil77lwT9055qpl1xLTMAUZ/RoXqD4o0
#qbkUEsbtMJ0okLFiCQmuxgEYMbUzAekCAQXKWVlzxOvObLic4arTiRh8EQ8p09Bg0ig78Fh5ZnHvKUs6dlpdeLQoQ/mRRzsx3ZSG
#XFS6M0XBi1luyVtk3SLGHuvR5inXt+tlXaqaSHE1SgLIpSxFooKIaJNrTnLhu7pm98d0lkK73CKOI+UVHYEBhQgLaPynuCVR9ij2
#SWnwctqclu6rgCyt+Dt150Z8FzzDk5gkqlhLNYOc46FppaUcV4qQaM4rxNyKcYIRZ+jqpv6PET/4r+gQuFUHWu3ZbXa5TSHr+0WW
#IZM9/UftxqR5bDW0ANN+e2Mxam01AZ3faLupfhaNcsuO1XJvWUPKV2T1uvvkyRNu/K7hk0/aLXrb0Gyv1c2i9o+ix/qD0BUkcdVG
#Nd9iENkkEL3gJJqR9leFNvIE8W/t6zHOiIe3pOCEWf7RIM+x5EtpLg9WT8YpJ7XOGp48KS5hrdEOm2t+tonfRUKOw5rZTEwopf5q
#URjBErCu1/nvBj1+r7V/1zv7O8Zaet9++r32eSPb0HgbRa13d/mYEr2TWX0VLqG3KwvvnBAFKWx/YGempBTbqFpRh/GvPIB/yZmi
#2VcCYvF3p9HC+A/x+frLYkCWx38c7LWapfxP+/DoPv7jb4r/eKMDPx4GGB7A1lQKNuW79befXg8u0A8pAV4mxJdLwjsozOCnFy9f
#vPw+Pj/77s2vJ69Po1GPUrUQH7Nfb0jlXuJR3SxSrPzppMDZ9Djigmv7wgfUsWnJqZFYaWcFjDzMua4iJ8x14zTI8Ypjt1PSOVm9
#0UdWlyEN/kfWAU57Oh1QRMcsuWBNxYCCvzmggrI/weoy8ihnOALLzdETybTLmt48GaV2nAqpr4DhVCoSYOyUVpi6fXV29qOprN1W
#QS5S99IpwI3ptQaoqcDoFtIYo2YzfPXqx5fnGItKKXNpVA5xwZEvKe7dghkuFKGAc4BbO03yAfrMJ1OQ8hrsf6yApmKSWfeGX6iA
#FcsT/jUlqv4tSMcXABHe1UlCvG7m7Bcnz0jcqBZymJfoArWBATKfNzVMfQiMFxeNAdoLMATut1GbJNNkBMT4Rp4wVY6i6C0IMd1L
#1HxTKyLYn2qLhXT6dMt0OiVHZewDH9SewmyR03sGHwJ88DnMqcN/odjbqDGA8PYYXmTwjwj0jRqw8D2uIbxo6DTttbMfCgPrZfxB
#/epFwLx1Q73sbWvZIJ+NBjNn3b45x/QwiuAvLoDdrh2CWP2pZhaLb2EsXygP1g+pCsypiMe5+YOCo0kLYMfXiN4XdRLQSAqANAKp
#FNJAdfW3GLK/KCZv+2be5/xt8gs6iyxP6HY5n/XgBDfsKlkVud3cqJ+bE/rlZxR5lL6r3PpmNMm7DazL1Qh+ms/ST+VkcTcqu1JD
#VeeENhJY8tPJb/GPL16e6nCc/eARcAHbu0fS4MW3P57G56fPz15+q4NOnmDQCb9+jULmry9efnv2q3q7b97+59k35/EPp6/emNCb
#w6MNNwEdJl3A88WEVYfFSL44lilJSk4pFzIsMW9biciR9CQUw079YmAbZsBhYm0T1JR0EySz4iAqsubnV+dvXp+e/ATTPH118uOL
#XwAUCl6BvzBqaxtrafHnIFl/E5+/+D9OrWCpHfXy5dnL5yCCW6vfeaKidZjE9a3IQli0CTjMxnIJRnYOtP/MOq/TrpXgbGASkeln
#SBTYCXp++Mw8RhJQ8TiGI1juh4kHy9yl5H5inmKC07YI5nzcY92CTTRVl5jBXH1S6tYkQuYALATQlQEK3iJI3U1vdMNQRnSrN6xm
#3FYH+elbLJu2+07Wy9m622RkbBTSy6EHRAGwuk98YGoimWeTFK2aNtzIsRae0Ul8qg+5jD+fcIIw9V4K3ZhmzwxETgicuY0iOvST
#I+4MbguEBnDAO9c6R+J4PuqopFai9lIDqwJJpE5BAtJun6e4cWJNVRNBVV0s/bUDQ48MmMZjs1wEIaZuT5/5gEtvLAizikbV+pHS
#TPot5y92gasQRe4UA5cLrGVdAErkQDyWb8pYXkAfQDpOPU3k/ykfOJnXFTCB2RUnJGgrUuq+Ip4HutvZNlMOkQo3LPSuq03VyUuE
#V5LHFNRhkTteCgiJ5IWi5xbS7lF8g1mO6rKAvSo7uPV4MKZwPmuytGGoFy18bNKFywsrrutwCx3HhQ4IZw77gFztWOJ6zcLbQbj9
#f8IdsRW06sFj64U2rHE/mGZa7wtp+fBmEXXh/i5wAie/yfdiOlL4Bl3gU+zAojPVXXAjqxO1Lqw9yBHbinWkurHqmsKElrRlxKEi
#k66G0xt4GJBLfSPASHH4Wyqr64UOUIinKrCcPfIo2Nl+55spXTxYn5k89PGDt9u7UQSto9n0Omb9plY8qzAlgSRQ9hIknKwlSPrb
#lLEulYbo2qyH0/1RZj4h3qEd8QQdyiFm+76pe4QdUAZAGKGX8ggYv0SpYCS2jaw4nmXSf+310Tc8G8r0adFrKlSKqRY5J5WkQNr8
#hR1HXKcSJzoL9X3KHO+v5ofaHkr///D38UNP9ADTe5Xlif+qNtTJexN9wUZuK4XlII91nhyTfxRXFytS9ncu02SojdTwJUNHgvXV
#ZxVGaFWC9Vk5H2fV2v12afI1KedDsnOUESfJ0Cnq5OPlOxTlwqSHiltvt7/JHFc42+hoFZZdBRmOlCvbYu2MqCvHLqejnQyvFRog
#Bd+U1IwsQ0n2Lx9K0Hz5rKiydpS7nwoX4JPppIuZo7ajJiptVSYpjNygDMEsosk4i3q9NDF0L/XNbATXb3KRWjTjz5nZTa3L5Ta2
#Wlh6g0fB6hv828KeNa7CzNmmIzZrwmn48ksgXRPSmWBK24bJWHynO1swkwqOUCJYyZpnaHFf03rj+yAZ4/C6j2Bc9OZ0HbjCBETU
#uH4bPErQTGvJYMHTYFbEN7u7STaJpcuqGJ58PtJV86wv7aiqMAZ2Bof3h1XlE7Lhlip+8R6zx0d3mIwm4U6zYc/eNubOR6Z2F3XI
#fxUzJv6STAfoS+lwGclgRBkwkHbQNomq6D1LDMiPvVepmiMQ39HlRdRP6ZXu2pJHqEjVAFNqoLIOeOwk+PccK5dNUaM1ApkSLaiU
#TzEP0n4feC3jVUn2buArNUqEXa5WSSdGblQLO8wk27hiqqsbu+xQ+cLV1ohhMsEs3oreWSxrJO+YMqEkG0P3hZI7zleM4U+Bldnc
#1D0/tSYYPAp2o4pUmUi5K0N1saIRbcxxxaCUd+xGD/oogINvMuaqx48RQMw6hOVOnCy6sKHns3SSM1PXT7oz1ClcZSZTCqpMUbpK
#guG8++Ead3Y+5l+nc8n830+v1MHHVDd27xzcM82u2FZukCfpgOh6BJz1pxnIpqbgmfRDmXLY4wJBmpOnaB/Iid15CJNCRNHqZ+I5
#iaVUiIxKXzxbrPlA1O9mEtMr5Q2CPlBA4mNdC9Z8wttgduVRcAjgdnb6Jmjt21tA+1EqRTtAT8HQ+uyx6ZW4bEwN06qr89+M9kCC
#mRToxxWIVYTCIW8qwlIRg0c8Sj2iQHa4W+E5ebhi5+qg2HSkeAqgW5HcMOmPm73bg4ZBs8D0AQWgqckkZVpbQXGmcMg6GFn4uPTG
#OW/c39OgGW3v3e0cmW6PBWJHbmIPfljKMftDmlImmoL+yUokKzoGhWwDSXmD0pwq/kACxoc0hk5s0vUHap4sjlTolFRxuvHlM79V
#iTqmt0QkkRhyVOzdnEvF6a/jEThC1pPXWYhw676yoyiWfVWKvFI685Q2vNyp0akXe6ZU5rrnne1il0YNRmkgC4JVqNT4pczq4ph1
#rAFVW+WxV+iAXLN5DNHG1/0SAWDmoGd7M97e4gNe07PAYVrWwFVSeDJpGShrFLtesDM8vOmpdFKO0lBvglb1qZuNhf/BOFTyvgFq
#3XUotXzWyPFXzhwqgxDJUeOjDgKDM1d6Ypxv9tFODK8uK/wowvRmRdYM+cBb4gal+hcm8lBOlx6+jDrqDtNkGtYrTzk1QlYBlnuL
#BQpvA/xvBNsJvQ96RRpG7SnnJk1RaY2JI4dd1JGbeCwahOANSw9cwm4n1jlQJWwNvBvW9jRcBazEqTW06lUCJmyh2PC8NG+FY9p2
#UAm2FcwsEUFv2T4iB2qhTBtQyhD7FMsccgbbZUUKIptZMOOajXzF6n1oisNauZ8ek+ii68NZtYAVqD3Adyr0uSE/P2ZX7KzusBuC
#ymL5ZU92KsWKbIVhX0IJRC40oY4p9RkiPyqWh5hcWXiWwVR9jkboj2ldZTlkDlfbpq2UTYrDBdAO0ypHeSoiycaJk2mXFMnPdNKW
#5RUmTVnBQhS8XamSuvCWWpGakOvVo5Q4RvIqVHV1i9hJTTRbb+LrNEtkxap7+JVC7RtS/kw/KsAhcBB2zxqcd4SU745d0Zgp1MwQ
#DlJSBn1MpSWsFhhPrjXxRTl5KvP+qnzERlnCk1jiQ06iAbKqauftYveWdHk1ZgmHTJzkttFuf4NpONBKTAQHnXK7H2K0uoXbe8qm
#CY/x4xAvALzR/HoZRnoJFeVJM1ztbSogBs+JLszptKzxyS7CmuROYyY0Ue4mrCKHOWvFsjJg1PxY0R/bE3RQQhmXtD3JRQerGlHd
#l/asUKUHmULMn0A54442vqgwkG1E1mGyX1AZaM/pBE8ymuJMX/gX5QhSGovkNkiiwaSQBXx5JVJO1Y0mfuhYm/sZwWQc1E8Lkjr5
#3dxKPl/Xxa9ZHa9y5WoLYYD+fkdyHeltYRGmJhdX17aCBMWtCG4XLrL95vmr3eApYdKz4Ck1h38xc6z6pxZV6YcrAsulgBGtXXKO
#wIGqc40jclzeVJ0shUFZd44mFpUZy5MH7siNmIW2Ed4zVhFgXnStXl2qA6sDmfLjOj/hkT8sl0K2qOe4n4wGw2s8JqTwzebTbkp5
#2EN7Jg1nXsV5IF2gD7mqUbv91LiFvJhgEtdnodZ6e0JGFEpzH1423RdjLKKeulZLMWec9GhMubiq71e3DjO3YMbMyl4FnE9cvFqL
#O4BsB/EThrLlqzbCGQD1B4MJhdVsbspU9OWvJK7ubdCNGGDHBDhkB7CeeHnC0t/dZsz632ysg9KXLkGLWpL96dOMwBT101n3EulS
#2DIuPcVoucLmAX3nM2kZvDSoei6vOdLeCTYOtem/mut33jv+CjZpK7QreC5wy5fkauj25/gZcDNxNhDKUvigwsOAG7eahda2u4GB
#iq2+t3/YwwBnWY7wd/0LlJhSalblP1D5Aetp7bQK01lcrulddjWo7NHrdSC6q+rW4ojQbHjyFLh+BJUDG1cCby/KocDzUrsWeN6J
#g0HF9G1Xg8LHC0cUspOxIUUYjNG7PUTRjY6aYHuhXTGYlW1DpFKg7eWEGI1gExs3Avvq44+WCCScsyzcZFlCnWY1mVzfaDymsHJq
#XJGLLGYOP5QnJA41ZCJSaFTzI5b30AoWL8sm1dbhitufgUSFmnj4qHPNRk1mBZT74JfwA0DweQgpNfJ5WUGpTF7ljfKAmAxMXBmj
#XYbt3EvuAIIKXgSARhcraT0MLQbH1XkqaCKSRldkoSXcCxdZ8k3Ao9iTObBmkHR7WjY2SlPRD76cD4eFfWbX3WI/4tB7x748yl3u
#6I763Qp/BQyzyy4u0l48GC8V3wvCetGzwVmpODOvObPCtombN7GRZma+XD80WWUpZ1VTwZ0PPSeHeCSupa9gMK4tzS2kRvcOaLsu
#cEkbndN3kmA6qBLQhHhWhDGXFmDFMyu5hB360WVznHEsg+QIbwc3PIdFZfCyfQJ4gh78r450Ji6eU1fyJV/XWQCSOezwFHUCQuZZ
#28bAq1etl+r1DabkxYK/+NMF4XQ1dJ8tiQAvg08+O6r8xKFMOFlVzm8JYCrCwMsNGTTZJB0bFyMGD850CVDI+rhisbgZf5BRprrN
#5yrkfD9GQxfYCWLW+YiRBY1p9Ms6n7C99Tgo2BGXjLGeIbK6A2N0Y+hXfrI4WronrBvPOnU2JvkuonXolhvjpJKCkgs4XOBZr7Zi
#UTZiszEbJ1PoYzmOr1iszJocpnDSjnORSXvb/sQ5i5l1Y2MANPgD7SM1nZQ5h0dvJbYmqH1I0wmwuR/T2jtU4ktQTUBRNeufyL+R
#dixte7eUESrgZ437TioqkJsDMEf0nUVgNBVWBkn9gCOE6hWZ7JBafBh0P2CyCJOHqkzYNtXYlXQsrK8H9RIO/S1b/mdQRmWUYJEt
#+Oo4aFU3FqDyNyLJoRJlp1n9zdIEgZXI+0X4KJwNzXadzKKsXr9ZgISeC69FCUqUsketlCVnRQxIlbQGn1LVzbqMS+F0adLSuwNH
#uQQ/dWzTt2U8LQwNrDDSvjWGFZs6A1YxrFyXeGbyw5BLiHYyQTNjbjyUklwihbBuVOQ955+D93aqLMtSX4En1l24HivjsymXcl6K
#jdl2r99Etw187lib8eEaFmdsVrQ647Nqy3NpSpWWaOzHa42mQcUxoLrzRf3PoQwGgQFEdyGmykn85k8mUDUlvCQfk8EQ3Uxrf+7t
#eese9Vtz/NYUHeGIolWXeKdade5brU0w8qSfMi3KucrWmYaUDA+UCL3KQiEODComusZh6w10uVSlFdHmVVOx0jV8U/tK/RU5JaVQ
#eMaAcPqGg0Cd2G+cGGaEx5gXqYjWoMyOlKvUlQl1TR8Ss8qFzUK3apTXjtql2lHUAdcyevswetgIHn718J2tQ+AGnDjYaCRLkmu4
#SQ3fRhH0+04mRgoLHOeroBVFBc2EqST0YO0ya0q0RGTioHvKz3uFZf5mJuwf98vZod1D9KmaJnCZTnNJRa82DWdwnc2hP6AlLrot
#1AxVgkdvdZeKaZK6ZJAXM6XqSdrLuMaKet7BydHUMQJo0U9XWHCsSwjLvDsYxMlwcpmM56N0OuiyZ5wUJ34QdmGb44dwjh9u0X+j
#h3VVp2G75KCCG0TrJo6BFl3WKqObRDIY56WNw68lDH6SXLfb3jJ9XOSu/vUya5dAE6lDoSpgYvaWq4JmgPFtqf4G5GuVWhTZVuaG
#ZIOXLNRRB1M77QgmOWkKa+A2SzznuIHYBUgNWC4Azq1RBig20EfQDi30Hyd/UAt1qH1A97bReEnPSPgXNTQRwFpdvXu7i1WvJSCK
#87GSk6pGvd7gYjBjnAs7D5OHUXTcedh/aKHJZqeu4xglqXtenY+EnH5V2g+VBpW2Kvh+oKq2asGc0mZQz7wGTprKfizkRMY5orX7
#sMXxUbRuMnPicwGgZa3TciOITYolsqhMf0PlsyPGFeYnFEmOE3ZtKaWCHxWUAMpEoUwgtn/Jmn4f3MEj6rEqSkzpqcTsalmN/Art
#okXSGK+sS8TW3x0Hoe1M5bWPLfGkcmpYelyqrPdLfKskYa6JYXTsbI6JrZhmkpGW6gRjYLEur+L4S+WSW5Kc2FP8k3yqsnFBqiib
#4wophZfX5URSrrPK8QSWleYEwoKoZ5fhY/WtdUDcA9lwTqHJuBMFP+dSLoZDmUTqkvNY+IgTh2t7QogJHN+PAD7RNH9vKruWz4Nm
#f8bJKPVwP5ZnmWKE2Nnfdw5Za0E+f8fGJw1zr9DMtJuXKUKAgGh4U27s1ev+nXmY22mUCsYG76b8xa5uBd+0P8XBjZHm2FVetryB
#kSojjzIJUXUiTskT6FxEdv3R6Ab3urrCHnWQkxbhE/aWXFCeOsSvLnXxaQaECb7Y6koSrsfQLB1/hFfPT15/fxa/+uH7+JfT1+cv
#zl4Cc7pYaJpTCAg2k6JpLn4f1+pOgPBKSrvapv1lbnx3s3n70LTHSW1UjdGqRfBrCeStMCk7luQvHtU2Elq2bP6C7aMcc2u4YgDQ
#g5QS6EphN1NokGAnRlUOya2vk5PZV8J2rYMOuK0ifmtlNl97edirkbBgKRYbroKZvTvm5uVOLIP7Zxq1jW7J7hEVAZbdvWKilPxE
#4FGzbh4/G6Qvo9fEq80KN6zUV6fbpU1XKIXHXGRWmjS+enTiC5MGqEEdJ5K4Br6hfDUZRfugY5jOtD8i5q/IEzgXkHB+z4k/KDk2
#16vdltej0jvNkgfxclffQuN8kn1IKyx4xiWZMyN7CVHBG+dPLYZLDukwPxPwi/r7cqIrj/+7Qe07sKBlP30toGInhewVziXWXHGJ
#Wdox9yajr2V8uFJ8ut3lBXnoClqyi77qbndzgZL995QRaNZ9pRbkZcwFBeTrks8S1bXl0Anfp6iwWxT56Jd2GrVLSpAuQcNtijmW
#KARMombLig0VGx35Cllh8KrSe6TRB1R0YZyXypRHhcV+GGA91V+z+bD3DeWLvPU2eANz6J1JxUz/6nDQuF5docLOvq1CQ0YpcJu0
#R85+HP2ZvlveOBYEzV08i3Q1Gyb5VbUbGP3rVR5aq6ozmEtmydnWDgYymLesY9F7wOtzZA6/OfPLjjqlnLTOOPy9qPTJ8Z3tZVp3
#CVt3XaHI6bjudZyrKoBxUwkOvOBYY0vrFkfoSi9RPfpNZZ027pEhqFB0DcU6epUaI7v/QmXjk0qtT4Z2jv0sSXxeyY4+aAeSXK8Q
#HK17k6BowxWSLquQ0kmzNaNkiDxf2gvE7m8YU92j6NMeHAeHFbrhYi8+zS8QxBZbEJROSygeOvPIf4bXkV8l36Cr3Q6cXR4PW/fG
#X9zFqKkxTGo62VGIylFvhR+pYyVa6UuqHaFsvyh/LJ5NCCxz64BqcWFSKDaA3P5xG/yB0crHx4J6K6esLEqo8Pg0GUxhR5FALJ08
#oAoZLCnUeEnfMNNhqgzTg1yF1V+SNVqqQq0KUXkgptGx0jAT+vijQZVPQNnvwp5Vbz4ZDrqIF4Q9SydQQEllVzY6PmW4dZ8oVHXt
#xtLaoKztJW+nKk0UpHQNLYLZMO2TDR9mAyKBpGyNnIC31ZWigmeqc//BdvasGMhfOuZq6tt8ztGaLdDiPKKsLMQ011Fwhgmfc3Hf
#oPQvpjYNAvWtyuIaReq34Csge1E3m1zHzCTAxgFNZxQwQgBlDCwef4w/AuKsg68olXWUdP89ByS3zxe95nzVEfYUqt3bZLqzSZ4E
#xYgGLvIEzesUyQoTKBw01/aj1JvIoZG4y8YdOhY+NLQLgSUDDNRViQw3aVDzepDHnCKcmwRPLQKpKTu9eXYceAPrqe6X7ubGCeSo
#4F78J80lhVd2sLx3jRp9dhh9OHEFxZPl5lqYuY6fX0bkhaar3GLu/KXAkA6NQZAW37ppa3zfqwxgOi1E6F5UpdkoYBZ8wYpZvVr1
#8kifE/1u9DWIKJLqw5PcQyMPwRVD3vBawRDndvvVZOgEIy6pzwQUlKEVbjIxtXNYzGxtKPYZM3yDR2ZykuaniDO7ERBMQtmvTZLr
#P+a9C0qL0BZ/J5XoWaXiZ6VJg+1k6A+FOpaHuerULkhwRdn5JXNJ0MWvqVqWAovnxLASjLMCCz7acXd3i0vEmrmU9hwRCiRz9q+n
#HMJYLWWcDsNC1FUlMyxXp0yD6zE5dqA/USXBBJmgLj0t00voKS0VWVTW+0rNRMHPKxanIsp8b9haO0mh7S9GFHXhOOwZ5TCn7JIV
#3ejNwGP+Ueu/fKqv7aakKzK5vMh/arHmphUlmELgD8iPY6NqVSkwLSmAQvEdFaz9dnobiIJWvBfra0jNZz/UXAcCnsWNz55o0v0Y
#zk/l+dHHz5y3IzppZPBDTieZUh5AhGaxc0uVqvKhsHChU0eqsqPCCZVKJ+J5lmQlFWhe4K49wqPFABdr4JXl4yJvxnTAlABcTgwI
#U9gDhQhOTMVALNszEWdgVJi+bipuVfU939kuZv1lDqpRJLJAkG022Cc7kOByea0xrwQYjYqeNx7cFGPH0tY+K8eS9i72lhtaNoJx
#pk65Rh5EraJjnevhzFS/C+MNesh5JDphmC4l2blGD2jk8zB/lEorMaYkITcAPjQD5pfAx/OlWK/X/SUQ2WveTlJDHxW8YZw80+Ls
#pb16tm2HHsse+T//23+/wWnQBLC41/Y79Yf1/VawH0VSzbiED0VfnlJKnV42C5XvV+VsRe61cqCZERyFvn8SeknRDfe0qNW/qCIi
#sTEmLbowLJJs3uhzVYpQX2A8R3nm5dAjgKfvqlCZJQ0SVIXb884zNU40P13IDbA65P5O4fblqPo1IurdaHoEhv+9wJb/bWzcOYC+
#Mni+MnC+KmheAuYLTysC5ZfVsfwoqXJjI/84SI0XpJsjLJG0YcMBVsMNOCWtqslCuXCLZRLj9N8P2M86RKzcwYpydSMQbDcjrGkJ
#FJ5yRzj5+U6JVKmqUePgsBnkyjAxADkW7mygGWixuAJpW2dJbcBpnsOqekum0sJKmodYN9E7F0Lb7VL5v+KEtnHwfjK1hlY5XTlx
#K2Uc7qYrYALz2K6exl5ruzCNN1eZNYnWPsEArtqplS42H2INpMtkyPoQpb30zmEXgQHzgJ7uAo2XMguphdiW0RqSzZHLvpC74DDL
#pkvG32+g1Q8HqBx9t1zG0V7A0g7KiHWC+XeDKRezIWUVeZsvmeK24Etrb+UYVmJV5C65qc4naZzQl1Wg24t8x1W6ioFfgK5i6SqG
#K2w4wPTk+HTkHGBrHd4QklYdvXn6hZ+aH9b+HhAtsHRo97Df3e7vbR/ib83tu/Sx15ROnuxvtw7Tg72DVqvT7DWbd+lkO95TlSqh
#p+1O0k/2+93OXnMfazhW9ORkWvWsQbCvsFx/X26VEXtd9O+a49eWIpOVoZeUBBNgMa26hW1i4ljGUDWSxibtuKgQVIkTf2VjFEqz
#PiEYcoHoPc5dxdmYrM5xMo65+p6aeLG2ghMTpcKeas1W0/5pbe/s7u0fHD5JOt1e2r/z3/JTswXqWqtWSLWpI6jKGNFYEv50UIh6
#qvWb+/3dVmd/N00OW/u7h3s7rV5v93A/PdzrdZMnB53+3n6vv9vZ2d3fOdzeTp/spLvN/W4z7e31D5/s7NcWnlIhurg8YQrRsGZJ
#1TGmZDRWmDcaVzz6QptkwUdv1dLfrX+u5EPasHfGTsBPBcil5wIz/RxeoP2n3A3jA2yR/v2g6iiFOcm1b5vvIiePrH7qWNb0UzJ4
#cPgMTIJh6iMQQLJ3incZXVkrkw7jrmEjvXFPTF3uwu5Zy8EvqjbQ2ac1qRb15wOQWaK3ArYq36ZzHFtJjTEcbgIsE6u3kbao1iwX
#pugMVgYGteTs0yX9Gr4zeKMpQs25G2zMxg9WobaVERi5pvKhGnOeGe+M8J1vRju1UiOF1rrRYcWkx1S/aJ1J2/UyxPwZseiPRm8J
#BULXkrT7NH72DBdIFeNheu8KG8p5zdEAJ1tLxQQpZsfUlbCh0qGETV6gwCt1WA1EkFjXPJWz7ZXDh5SscGzHDfgFDXEdBhYFdR9I
#VGM09OQeZuVBWI6poaCY7e5eNzk8bPa7yd5BsrvX2TnYSw+TvVY3AcqW9J7AfJLDtLvdTNN0e79T81b+9nTe/Tj+6zqnmT/fe37y
#l3UuM6/Vy8nN00/JaDJUtgTEl6VljznUwLKFARJEBXU51iZTpckKbh611v5B7zDd394/2D04SHu9w+1Ob/9Jdy/dax3sNXfg4tx5
#0uklT9KDJ/29g224KdPOk/7uwX4z7ff6iHCW11G5jpmncLljacRKNy6j9l9Usvz+5/7n/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7n
#/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7n/uf+5/7nf/mf/xf7Rhw/ADACAA==
