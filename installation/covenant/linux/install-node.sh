#!/usr/bin/env bash
# install-node.sh - Noeud Covenant Standard (CVN) sur le reseau d'essai public
# (cvn_testnet), sous Ubuntu 24.04 ou plus recent : conteneur Proxmox, machine
# virtuelle ou PC. A lancer en root. Les pieces de ce reseau n'ont aucune valeur.
#
#   bash install-node.sh
#       noeud seul : il ne mine pas et ne donne pas de travail (le plus leger)
#   bash install-node.sh --work-for 192.168.0.20 --miner-address CVN_...
#       noeud qui donne du travail au mineur du PC 192.168.0.20 (port 18083)
#   bash install-node.sh --node-only           revient au noeud seul
#   bash install-node.sh --tag v5.0.0-rc26     installe une autre version (mise a jour)
#   bash install-node.sh --anchor-header HEX   donne l'en-tete du bloc Bitcoin 982000
#                                              (seulement si le noeud ne le trouve pas)
#
# Ce que fait le script, dans l'ordre :
#   1. paquets curl, ca-certificates et tar ;
#   2. controle du reseau : noeuds de depart de CVN, et acces a Bitcoin
#      (le noeud lit lui-meme les en-tetes de Bitcoin pour demarrer) ;
#   3. compte systeme "cvn", dossier de la chaine /var/lib/cvn ;
#   4. paquet officiel de la version, pris sur GitHub, empreinte SHA-256 verifiee,
#      installe dans /opt/cvn/VERSION (lien /opt/cvn/current) ;
#   5. reglages gardes dans /etc/cvn-node.conf ;
#   6. service systemd "cvn-node" ;
#   7. regle ufw pour le port 18083, seulement avec --work-for et si ufw est actif ;
#   8. controle : le noeud repond, il est sur cvn_testnet, premier bloc conforme.
#
# Avec --work-for, le noeud doit etre lance "en minage" : c'est la seule facon
# d'ouvrir le port de travail. Tant qu'aucun mineur n'est connecte, il mine
# lui-meme sur 1 thread, vers l'adresse donnee, et garde environ 2,7 Go de
# memoire : prevois 4 Go pour le conteneur. Des qu'un mineur se connecte, le
# mineur du noeud se met en pause.
#
# Le noeud d'une pool (install-pool.sh) le reste : ce script garde alors son reglage.
# Son port de travail est ouvert a cette machine seulement (127.0.0.1) : c'est la pool
# de XtraPool (xtrapool-covenant) qui s'y connecte et donne le travail aux mineurs.
# A partir de la version v5.0.0-rc26 le noeud ouvre ce port sans miner (--work-server) ;
# avant, il fallait le lancer en minage pour l'adresse de la pool. Pour changer de version, passer par
# install-pool.sh --tag (la pool est compilee avec les sources de la meme version).
# Pour en refaire un noeud seul : install-pool.sh --no-pool.
#
# Relance possible a tout moment : rien n'est refait inutilement, les reglages
# sont gardes. La chaine n'est jamais touchee. Aucun portefeuille n'est cree.
#
# Sources : depot kalashnikovski/cvn_rust (Installation_Guide.md, MINING_GUIDE.md,
# EXCHANGE_GUIDE.md), paquet v5.0.0-rc25.

set -euo pipefail

SERVICE_NAME="cvn-node"
SERVICE_USER="cvn"
# CVN_LAB_NETWORK et CVN_LAB_ARGS ne servent qu'aux essais du laboratoire (chaine privee
# du reseau de developpement, sans noeud de depart). Ne pas les donner ailleurs.
NETWORK_NAME="${CVN_LAB_NETWORK:-cvn_testnet}"
LAB_ARGS="${CVN_LAB_ARGS:-}"
DEFAULT_TAG="v5.0.0-rc25"
REPO_URL="${CVN_REPO_URL:-https://github.com/kalashnikovski/cvn_rust}"
PACKAGE="cvn_rust_linux_amd64.tar.gz"
SUMS="SHA256SUMS_linux_amd64.txt"
PACKAGE_DIR="cvn_rust_linux_amd64"
INSTALL_ROOT="/opt/cvn"
DATA_DIR="/var/lib/cvn"
CONF_FILE="/etc/cvn-node.conf"
UNIT_FILE="/etc/systemd/system/${SERVICE_NAME}.service"
case "$NETWORK_NAME" in
  cvn_testnet) PORT_BASE=18080 ;;
  devnet)      PORT_BASE=28080 ;;
  *) echo "ERREUR : reseau inattendu : $NETWORK_NAME" >&2; exit 1 ;;
esac
P2P_PORT=$PORT_BASE
HTTP_PORT=$((PORT_BASE + 1))
STATUS_PORT=$((PORT_BASE + 2))
WORK_PORT=$((PORT_BASE + 3))
GLIBC_MIN="2.39"
# Premier bloc de cvn_testnet, tel que le donnent les noeuds de depart du projet
# (GET /blockhash?height=0, lu le 29/12/2026).
GENESIS="413e4adcd949a234bfeeb0e0859af0d6417a4f6d6e7112a47bdcbce8ecfbefd5"
ANCHOR_HEIGHT=982000
ANCHOR_FILE="${DATA_DIR}/genesis_anchor_${NETWORK_NAME}.txt"
# Noeuds de depart du reseau d'essai (SEED_HOSTS.md du depot).
SEEDS=(207.148.67.11 64.177.44.185 149.28.69.173 149.248.54.9 95.179.179.191 65.20.67.25)
# Noms par lesquels le noeud cherche des machines du reseau Bitcoin (port 8333).
BITCOIN_NAMES=(seed.bitcoin.sipa.be dnsseed.bluematt.me seed.bitcoin.jonasschnelli.ch seed.btc.petertodd.net)

TAG=""
MODE=""             # node | work ; vide : garde le reglage en place (pool : pose par install-pool.sh)
MINER_ADDRESS=""
WORK_FOR=""
ANCHOR_HEADER=""

say()  { printf '\n==> %s\n' "$*"; }
ok()   { printf '    OK  %s\n' "$*"; }
note() { printf '    --  %s\n' "$*"; }
warn() { printf '    ATTENTION  %s\n' "$*" >&2; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

usage() { sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; }

need_value() { [ $# -ge 2 ] && [ -n "$2" ] || die "l'option $1 demande une valeur."; }

while [ $# -gt 0 ]; do
  case "$1" in
    --tag) need_value "$@"; TAG="$2"; shift ;;
    --work-for) need_value "$@"; WORK_FOR="$2"; MODE="work"; shift ;;
    --miner-address) need_value "$@"; MINER_ADDRESS="$2"; shift ;;
    --node-only) MODE="node" ;;
    --anchor-header) need_value "$@"; ANCHOR_HEADER="$2"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "option inconnue : $1 (voir --help)" ;;
  esac
  shift
done

TMP_DIR=""
cleanup() { [ -z "$TMP_DIR" ] || rm -rf "$TMP_DIR"; }
trap cleanup EXIT

# Vrai si la version $1 est au moins la version $2.
version_ge() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n 1)" = "$2" ]; }

# Vrai si une connexion TCP vers $1:$2 aboutit en moins de $3 secondes.
tcp_open() { timeout "${3:-4}" bash -c "exec 3<>/dev/tcp/$1/$2" 2>/dev/null; }

# Lit un champ d'une reponse JSON du noeud, donnee sur l'entree standard :
# un nombre (json_number) ou un texte (json_text).
json_number() { sed -n 's/.*"'"$1"'":\([0-9][0-9]*\).*/\1/p' | head -n 1; }
json_text()   { sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p' | head -n 1; }

node_get() { curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${HTTP_PORT}$1" 2>/dev/null; }

# ---------------------------------------------------------------- 0. controles
[ "$(id -u)" -eq 0 ] || die "lance ce script en root."
command -v apt-get >/dev/null 2>&1 || die "ce script est prevu pour Ubuntu ou Debian (apt-get introuvable)."
command -v systemctl >/dev/null 2>&1 || die "systemctl introuvable : ce script installe un service systemd."
[ -d /run/systemd/system ] || die "systemd ne tourne pas sur cette machine."
[ "$(uname -m)" = "x86_64" ] || die "processeur $(uname -m) : ce script installe le paquet x86-64 (Intel ou AMD)."
GLIBC="$(ldd --version 2>/dev/null | head -n 1 | grep -o '[0-9][0-9]*\.[0-9][0-9]*$' || true)"
[ -n "$GLIBC" ] || die "version de la glibc illisible (ldd --version)."
version_ge "$GLIBC" "$GLIBC_MIN" \
  || die "glibc ${GLIBC} : le programme demande la ${GLIBC_MIN} au moins. Il faut Ubuntu 24.04 ou plus recent."

# Reglages gardes d'une installation precedente.
OLD_TAG=""; OLD_MODE=""; OLD_MINER_ADDRESS=""; OLD_WORK_FOR=""; POOL_ADDRESS=""
if [ -f "$CONF_FILE" ]; then
  POOL_ADDRESS="$(sed -n 's/^POOL_ADDRESS=//p' "$CONF_FILE" | head -n 1)"
  OLD_TAG="$(sed -n 's/^TAG=//p' "$CONF_FILE" | head -n 1)"
  OLD_MODE="$(sed -n 's/^MODE=//p' "$CONF_FILE" | head -n 1)"
  OLD_MINER_ADDRESS="$(sed -n 's/^MINER_ADDRESS=//p' "$CONF_FILE" | head -n 1)"
  OLD_WORK_FOR="$(sed -n 's/^WORK_FOR=//p' "$CONF_FILE" | head -n 1)"
fi
[ -n "$TAG" ] || TAG="${OLD_TAG:-$DEFAULT_TAG}"
if [ "$OLD_MODE" = "pool" ] && [ -n "$MODE" ] && [ "${CVN_FROM_INSTALL_POOL:-0}" != "1" ]; then
  die "ce noeud est celui d'une pool. Pour en refaire un noeud seul ou un noeud qui donne du travail, lance d'abord : bash install-pool.sh --no-pool"
fi
if [ "$OLD_MODE" = "pool" ] && [ -n "$TAG" ] && [ "$TAG" != "$OLD_TAG" ] && [ "${CVN_FROM_INSTALL_POOL:-0}" != "1" ]; then
  die "ce noeud est celui d'une pool : change de version avec  bash install-pool.sh --tag ${TAG}  (la pool doit etre recompilee pour la meme version)."
fi
[ -n "$MODE" ] || MODE="${OLD_MODE:-node}"
if [ "$MODE" = "work" ]; then
  [ -n "$MINER_ADDRESS" ] || MINER_ADDRESS="$OLD_MINER_ADDRESS"
  [ -n "$WORK_FOR" ] || WORK_FOR="$OLD_WORK_FOR"
else
  [ -z "$MINER_ADDRESS" ] || die "--miner-address ne sert qu'avec --work-for."
  MINER_ADDRESS=""; WORK_FOR=""
fi

[[ "$TAG" =~ ^v[0-9A-Za-z._-]+$ ]] || die "etiquette de version inattendue : ${TAG} (exemple : ${DEFAULT_TAG})."
# --work-server (le port de travail sans le mineur du noeud) existe depuis v5.0.0-rc26.
# Vrai pour v5.0.0-rc26 et les suivantes, v5.0.0 comprise (qui n'a pas de suffixe).
has_work_server() {
  local version="${1#v}" base rc
  base="${version%%-*}"
  if [ "$base" != "5.0.0" ]; then version_ge "$base" "5.0.0"; return; fi
  [ "$version" != "$base" ] || return 0
  rc="$(printf '%s' "$version" | sed -n 's/^5\.0\.0-rc\([0-9][0-9]*\).*$/\1/p')"
  [ -n "$rc" ] && [ "$rc" -ge 26 ]
}
WORK_SERVER_ONLY=0
if has_work_server "$TAG"; then WORK_SERVER_ONLY=1; fi
case "$MODE" in node|work|pool) ;; *) die "reglage MODE inattendu dans ${CONF_FILE} : ${MODE}." ;; esac
if [ "$MODE" = "pool" ]; then
  [[ "$POOL_ADDRESS" =~ ^CVN_[0-9a-f]{48}$ ]] \
    || die "reglage POOL_ADDRESS absent ou inattendu dans ${CONF_FILE} : relance install-pool.sh --pool-address CVN_..."
fi
WORK_FOR="${WORK_FOR//,/ }"
if [ "$MODE" = "work" ]; then
  [ -n "$MINER_ADDRESS" ] || die "--work-for demande aussi --miner-address CVN_... : l'adresse vers laquelle le noeud mine quand aucun mineur n'est connecte."
  [[ "$MINER_ADDRESS" =~ ^CVN_[0-9a-fA-F]{48}$ ]] \
    || die "adresse inattendue : ${MINER_ADDRESS}. Une adresse CVN s'ecrit CVN_ suivi de 48 caracteres (0-9, a-f)."
  [ -n "${WORK_FOR// /}" ] || die "--work-for demande l'adresse IP du PC qui mine (exemple : 192.168.0.20)."
  for ip in $WORK_FOR; do
    [[ "$ip" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}(/[0-9]{1,2})?$ ]] \
      || die "adresse IP inattendue dans --work-for : ${ip}."
  done
fi
if [ -n "$ANCHOR_HEADER" ]; then
  [[ "$ANCHOR_HEADER" =~ ^[0-9a-fA-F]{160}$ ]] \
    || die "--anchor-header demande les 160 caracteres hexadecimaux de l'en-tete du bloc Bitcoin ${ANCHOR_HEIGHT}."
fi

# ---------------------------------------------------------------- 1. paquets
say "Paquets de base"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq curl ca-certificates tar
ok "curl, ca-certificates et tar presents"

MEM_MB="$(awk '/^MemTotal:/ {print int($2 / 1024)}' /proc/meminfo)"
if [ "$MODE" = "work" ]; then
  if [ "$MEM_MB" -lt 3500 ]; then
    warn "${MEM_MB} Mo de memoire : en minage le noeud en garde environ 2 700 (mesure sur le laboratoire). Prevois 4 Go."
  else
    ok "${MEM_MB} Mo de memoire"
  fi
elif [ "$MODE" = "pool" ] && [ "$WORK_SERVER_ONLY" -eq 1 ]; then
  if [ "$MEM_MB" -lt 1900 ]; then
    warn "${MEM_MB} Mo de memoire : prevois 2 Go pour le noeud et la pool ensemble."
  else
    ok "${MEM_MB} Mo de memoire"
  fi
elif [ "$MODE" = "pool" ]; then
  if [ "$MEM_MB" -lt 3500 ]; then
    warn "${MEM_MB} Mo de memoire : en minage le noeud en garde environ 2 700 (mesure sur le laboratoire), et la pool en prend en plus. Prevois 4 Go."
  else
    ok "${MEM_MB} Mo de memoire"
  fi
elif [ "$MEM_MB" -lt 1000 ]; then
  warn "${MEM_MB} Mo de memoire : le projet a releve 550 Mo sur un noeud. Prevois 1 Go au moins."
else
  ok "${MEM_MB} Mo de memoire"
fi

# ---------------------------------------------------------------- 2. reseau
if [ "$NETWORK_NAME" != "cvn_testnet" ]; then SEEDS=(); fi
say "Noeuds de depart de CVN (port ${P2P_PORT})"
seeds_ok=0
for seed in ${SEEDS[@]+"${SEEDS[@]}"}; do
  if tcp_open "$seed" "$P2P_PORT" 4; then seeds_ok=$((seeds_ok + 1)); fi
done
if [ "${#SEEDS[@]}" -eq 0 ]; then
  note "reseau ${NETWORK_NAME} : pas de noeud de depart (laboratoire)"
elif [ "$seeds_ok" -gt 0 ]; then
  ok "${seeds_ok} sur ${#SEEDS[@]} repondent"
else
  warn "aucun des ${#SEEDS[@]} noeuds de depart ne repond sur le port ${P2P_PORT} : le noeud ne pourra pas telecharger la chaine."
  warn "Regarde le pare-feu de sortie de cette machine et de la box."
fi

say "Acces a Bitcoin (bloc ${ANCHOR_HEIGHT}, depart du reseau d'essai)"
if [ "$NETWORK_NAME" != "cvn_testnet" ]; then
  note "reseau ${NETWORK_NAME} : sans objet (laboratoire)"
elif [ -s "$ANCHOR_FILE" ]; then
  ok "en-tete deja connu : ${ANCHOR_FILE}"
else
  names_ok=0
  for name in "${BITCOIN_NAMES[@]}"; do
    if getent ahostsv4 "$name" >/dev/null 2>&1; then names_ok=$((names_ok + 1)); fi
  done
  explorer_ok=0
  if curl -fsS -m 8 -o /dev/null "https://mempool.space/api/blocks/tip/height" 2>/dev/null; then explorer_ok=1; fi
  if [ "$names_ok" -gt 0 ]; then ok "${names_ok} sur ${#BITCOIN_NAMES[@]} noms du reseau Bitcoin sont resolus par le DNS"; fi
  if [ "$explorer_ok" -eq 1 ]; then ok "mempool.space repond"; fi
  if [ "$names_ok" -eq 0 ] && [ "$explorer_ok" -eq 0 ] && [ -z "$ANCHOR_HEADER" ]; then
    warn "ni le reseau Bitcoin (DNS) ni mempool.space ne sont joignables d'ici."
    warn "Le noeud attendra sans demarrer. Deux remedes :"
    warn "  - autoriser dans ton DNS : ${BITCOIN_NAMES[*]} (et le port 8333 en sortie) ;"
    warn "  - ou donner l'en-tete toi-meme. Sur ton noeud Bitcoin :"
    warn "      bitcoin-cli getblockheader \$(bitcoin-cli getblockhash ${ANCHOR_HEIGHT}) false"
    warn "    puis : bash install-node.sh --anchor-header LES_160_CARACTERES"
  fi
fi

# ---------------------------------------------------------------- 3. compte
say "Compte ${SERVICE_USER}"
if id "$SERVICE_USER" >/dev/null 2>&1; then
  ok "le compte existe deja"
else
  useradd --system --home-dir "$DATA_DIR" --no-create-home --shell /usr/sbin/nologin "$SERVICE_USER"
  ok "compte cree"
fi
install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 750 "$DATA_DIR"
ok "dossier de la chaine : ${DATA_DIR}"

# ---------------------------------------------------------------- 4. programme
say "Programme CVN ${TAG}"
TARGET_DIR="${INSTALL_ROOT}/${TAG}"
PROGRAM="${TARGET_DIR}/cvn_miner"
installed_now=0
if [ -x "$PROGRAM" ]; then
  ok "deja installe dans ${TARGET_DIR}"
else
  TMP_DIR="$(mktemp -d)"
  base="${REPO_URL}/releases/download/${TAG}"
  note "telechargement de ${PACKAGE}"
  curl -fsSL -m 300 -o "${TMP_DIR}/${PACKAGE}" "${base}/${PACKAGE}" \
    || die "telechargement de ${base}/${PACKAGE} impossible. L'etiquette ${TAG} existe-t-elle ?"
  curl -fsSL -m 60 -o "${TMP_DIR}/${SUMS}" "${base}/${SUMS}" \
    || die "telechargement de ${base}/${SUMS} impossible."
  wanted="$(awk -v f="$PACKAGE" '$2 == f {print $1; exit}' "${TMP_DIR}/${SUMS}")"
  [[ "$wanted" =~ ^[0-9a-f]{64}$ ]] || die "empreinte de ${PACKAGE} absente de ${SUMS}."
  got="$(sha256sum "${TMP_DIR}/${PACKAGE}" | awk '{print $1}')"
  [ "$got" = "$wanted" ] || die "empreinte SHA-256 inattendue pour ${PACKAGE} : ${got}, attendu ${wanted}. Rien n'est installe."
  ok "empreinte SHA-256 conforme a ${SUMS}"
  tar -xzf "${TMP_DIR}/${PACKAGE}" -C "$TMP_DIR" --no-same-owner
  [ -f "${TMP_DIR}/${PACKAGE_DIR}/cvn_miner" ] || die "cvn_miner est absent du paquet."
  wanted_bin="$(awk -v f="${PACKAGE_DIR}/cvn_miner" '$2 == f {print $1; exit}' "${TMP_DIR}/${SUMS}")"
  if [[ "$wanted_bin" =~ ^[0-9a-f]{64}$ ]]; then
    got_bin="$(sha256sum "${TMP_DIR}/${PACKAGE_DIR}/cvn_miner" | awk '{print $1}')"
    [ "$got_bin" = "$wanted_bin" ] || die "empreinte SHA-256 inattendue pour cvn_miner. Rien n'est installe."
  fi
  install -d -m 755 "$INSTALL_ROOT"
  rm -rf "${TARGET_DIR}.new"
  mv "${TMP_DIR}/${PACKAGE_DIR}" "${TARGET_DIR}.new"
  chown -R root:root "${TARGET_DIR}.new"
  chmod 755 "${TARGET_DIR}.new" "${TARGET_DIR}.new/cvn_miner"
  rm -rf "$TARGET_DIR"
  mv "${TARGET_DIR}.new" "$TARGET_DIR"
  installed_now=1
  ok "installe dans ${TARGET_DIR}"
fi
previous="$(readlink "${INSTALL_ROOT}/current" 2>/dev/null || true)"
ln -sfn "$TARGET_DIR" "${INSTALL_ROOT}/current"
if [ -n "$previous" ] && [ "$previous" != "$TARGET_DIR" ]; then
  note "version precedente gardee : ${previous}"
  installed_now=1
fi

# ---------------------------------------------------------------- 5. reglages
say "Reglages"
conf_new="$(mktemp)"
cat > "$conf_new" <<EOF
# Ecrit par install-node.sh. Pour changer un reglage, relance le script.
TAG=${TAG}
MODE=${MODE}
MINER_ADDRESS=${MINER_ADDRESS}
WORK_FOR=${WORK_FOR}
EOF
# Les reglages de la pool (install-pool.sh) sont gardes tels quels.
if [ -f "$CONF_FILE" ]; then
  grep -E '^[A-Z_]+=' "$CONF_FILE" | grep -v -E '^(TAG|MODE|MINER_ADDRESS|WORK_FOR)=' >> "$conf_new" || true
fi
install -m 644 "$conf_new" "$CONF_FILE"; rm -f "$conf_new"
if [ "$MODE" = "pool" ]; then
  ok "noeud d'une pool : les blocs trouves vont a l'adresse de la pool, ${POOL_ADDRESS}"
  note "port de travail ${WORK_PORT} ouvert a cette machine seulement (127.0.0.1), pour xtrapool-covenant"
  if [ "$WORK_SERVER_ONLY" -eq 1 ]; then note "le noeud ne mine pas lui-meme (--work-server, version ${TAG})"; else note "version ${TAG} : le noeud est lance en minage pour avoir ce port (plus besoin a partir de v5.0.0-rc26)"; fi
elif [ "$MODE" = "work" ]; then
  ok "noeud qui donne du travail sur le port ${WORK_PORT} a : ${WORK_FOR}"
  ok "adresse de minage du noeud : ${MINER_ADDRESS}"
else
  ok "noeud seul : pas de minage, pas de port de travail"
fi
anchor_written=0
if [ -n "$ANCHOR_HEADER" ]; then
  if [ -s "$ANCHOR_FILE" ]; then
    note "en-tete deja present, laisse tel quel : ${ANCHOR_FILE}"
  else
    printf '%s\n' "$ANCHOR_HEADER" > "$ANCHOR_FILE"
    chown "$SERVICE_USER:$SERVICE_USER" "$ANCHOR_FILE"
    anchor_written=1
    ok "en-tete du bloc Bitcoin ${ANCHOR_HEIGHT} ecrit : ${ANCHOR_FILE}"
  fi
fi

# ---------------------------------------------------------------- 6. service
say "Service systemd ${SERVICE_NAME}"
EXEC_START="${INSTALL_ROOT}/current/cvn_miner --network ${NETWORK_NAME} --private"
[ -z "$LAB_ARGS" ] || EXEC_START="${EXEC_START} ${LAB_ARGS}"
if [ "$MODE" = "pool" ] && [ "$WORK_SERVER_ONLY" -eq 1 ]; then
  # Le port de travail seul : pas de mineur dans le noeud, pas de memoire de minage.
  # Chaque bloc paie l'adresse avec laquelle la pool s'y connecte : la sienne.
  EXEC_START="${EXEC_START} --work-server --mining-listen 127.0.0.1"
elif [ "$MODE" = "pool" ]; then
  # Avant la rc26, le port de travail n'existe que sur un noeud lance en minage. Son
  # mineur (1 thread) se met en pause des qu'un programme y est connecte : la pool
  # l'est en permanence.
  EXEC_START="${EXEC_START} --miner builtin --threads 1 --miner-address ${POOL_ADDRESS} --mining-listen 127.0.0.1"
elif [ "$MODE" = "work" ]; then
  EXEC_START="${EXEC_START} --miner builtin --threads 1 --miner-address ${MINER_ADDRESS} --mining-listen 0.0.0.0"
else
  EXEC_START="${EXEC_START} --no-mining"
fi

if ! systemctl is-active --quiet "$SERVICE_NAME"; then
  for port in "$P2P_PORT" "$HTTP_PORT"; do
    if tcp_open 127.0.0.1 "$port" 2; then
      die "le port ${port} est deja pris sur cette machine. Un noeud CVN lance a la main tourne-t-il ? Arrete-le, puis relance ce script."
    fi
  done
fi

UNIT_WHAT="Noeud"; [ "$MODE" != "pool" ] || UNIT_WHAT="Noeud de la pool"
unit_new="$(mktemp)"
cat > "$unit_new" <<EOF
[Unit]
Description=${UNIT_WHAT} Covenant Standard (${NETWORK_NAME})
Documentation=${REPO_URL}
After=network-online.target
Wants=network-online.target

[Service]
User=${SERVICE_USER}
Group=${SERVICE_USER}
WorkingDirectory=${DATA_DIR}
Environment=CVN_DISABLE_UPNP=1
Environment=CVN_NO_RELEASE_CHECK=1
ExecStart=${EXEC_START}
Restart=always
RestartSec=10
LimitNOFILE=65536
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
EOF
unit_changed=0
if [ -f "$UNIT_FILE" ] && cmp -s "$unit_new" "$UNIT_FILE"; then
  ok "fichier de service deja a jour"
else
  install -m 644 "$unit_new" "$UNIT_FILE"
  unit_changed=1
  ok "fichier ecrit : ${UNIT_FILE}"
fi
rm -f "$unit_new"

systemctl daemon-reload
systemctl enable "$SERVICE_NAME" >/dev/null 2>&1 || die "systemctl enable ${SERVICE_NAME} a echoue."
if systemctl is-active --quiet "$SERVICE_NAME"; then
  if [ "$unit_changed" -eq 1 ] || [ "$installed_now" -eq 1 ] || [ "$anchor_written" -eq 1 ]; then
    systemctl restart "$SERVICE_NAME"
    ok "service redemarre"
  else
    ok "service deja en marche, laisse tel quel"
  fi
else
  systemctl start "$SERVICE_NAME"
  ok "service demarre"
fi

# ---------------------------------------------------------------- 7. pare-feu
say "Pare-feu"
ufw_state=""
if command -v ufw >/dev/null 2>&1; then ufw_state="$(ufw status 2>/dev/null || true)"; fi
if [[ "$ufw_state" == "Status: active"* ]]; then
  if [ "$MODE" = "work" ]; then
    for ip in $WORK_FOR; do
      ufw allow from "$ip" to any port "$WORK_PORT" proto tcp comment 'CVN - mineur' >/dev/null
      ok "ufw : port ${WORK_PORT}/tcp ouvert a ${ip}"
    done
  elif [ "$MODE" = "pool" ]; then
    ok "ufw actif : les ports de la pool sont regles par install-pool.sh"
  else
    ok "ufw actif : rien a ouvrir pour un noeud seul (il n'a besoin que de sortir)"
  fi
  if [ -n "$OLD_WORK_FOR" ] && [ "$OLD_WORK_FOR" != "$WORK_FOR" ]; then
    note "anciennes adresses autorisees (${OLD_WORK_FOR}) : leurs regles ufw ne sont pas retirees. Voir : ufw status numbered"
  fi
else
  note "ufw absent ou inactif : le script n'active pas de pare-feu."
  note "Les ports ${P2P_PORT}, ${HTTP_PORT} et ${STATUS_PORT} du noeud sont ouverts sur toutes les adresses de"
  note "cette machine, sans mot de passe. Ne redirige aucun de ces ports depuis la box."
  if [ "$MODE" = "work" ]; then note "Le port ${WORK_PORT} l'est aussi : toute machine du reseau local peut y miner."; fi
fi

# ---------------------------------------------------------------- 8. controle
say "Controle du noeud"
tip=""
waiting_bitcoin=0
for _ in $(seq 1 45); do
  if tip="$(node_get /tip)" && [ -n "$tip" ]; then break; fi
  tip=""
  if ! systemctl is-active --quiet "$SERVICE_NAME"; then break; fi
  if journalctl -u "$SERVICE_NAME" -n 30 --no-pager 2>/dev/null | grep -q "Waiting for Bitcoin block"; then
    waiting_bitcoin=1
  fi
  sleep 2
done
if [ -z "$tip" ]; then
  journalctl -u "$SERVICE_NAME" -n 15 --no-pager 2>/dev/null || true
  if [ "$waiting_bitcoin" -eq 1 ]; then
    die "le noeud tourne, mais il attend l'en-tete du bloc Bitcoin ${ANCHOR_HEIGHT} et ne le trouve pas (voir son journal ci-dessus). Remedes : voir l'etape 'Acces a Bitcoin' plus haut, puis relance ce script."
  fi
  die "le noeud ne repond pas sur http://127.0.0.1:${HTTP_PORT}/tip. Les dernieres lignes de son journal sont ci-dessus."
fi
height="$(printf '%s' "$tip" | json_number current_height)"
[ -n "$height" ] || die "reponse de /tip illisible : ${tip}"

network="$(node_get /network | json_text network || true)"
if [ -n "$network" ]; then
  [ "$network" = "$NETWORK_NAME" ] || die "le noeud est sur le reseau '${network}', pas sur ${NETWORK_NAME}."
  ok "reseau ${network}"
else
  note "nom du reseau non lu (/network ne repond pas encore)"
fi
genesis="$(node_get '/blockhash?height=0' | json_text hash || true)"
if [ -n "$genesis" ] && [ "$NETWORK_NAME" = "cvn_testnet" ]; then
  [ "$genesis" = "$GENESIS" ] || die "premier bloc inattendu : ${genesis}. Attendu : ${GENESIS}."
  ok "premier bloc conforme"
fi

seed_height=""
for seed in ${SEEDS[@]+"${SEEDS[@]}"}; do
  seed_height="$(curl -fsS -m 5 "http://${seed}:${HTTP_PORT}/tip" 2>/dev/null | json_number current_height || true)"
  [ -z "$seed_height" ] || break
done
if [ -n "$seed_height" ]; then
  ok "hauteur ${height} ; un noeud de depart est a ${seed_height}"
  if [ "$height" -lt $((seed_height - 2)) ]; then
    note "le noeud telecharge la chaine : laisse-le tourner, puis lance check-node.sh"
  fi
else
  ok "hauteur ${height}"
  note "aucun noeud de depart n'a donne sa hauteur : comparaison non faite"
fi

MY_IP="$(hostname -I 2>/dev/null | awk '{print $1}')"
cat <<EOF

Installation terminee.

  Etat complet         : bash check-node.sh
  Journal              : journalctl -u ${SERVICE_NAME} -f
  Explorateur du noeud : http://${MY_IP:-ADRESSE_DE_CETTE_MACHINE}:${HTTP_PORT}/
  Mise a jour          : $([ "$MODE" = "pool" ] && echo "bash install-pool.sh --tag vX.Y.Z-rcNN  (noeud et pool ensemble)" || echo "bash install-node.sh --tag vX.Y.Z-rcNN")
  Dossier de la chaine : ${DATA_DIR}
  Reglages             : ${CONF_FILE}
EOF
if [ "$MODE" = "work" ]; then
  cat <<EOF
  Mineur du PC         : dans miner.cmd, NOEUD=${MY_IP:-ADRESSE_DE_CETTE_MACHINE}
EOF
fi
