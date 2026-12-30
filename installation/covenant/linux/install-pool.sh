#!/usr/bin/env bash
# install-pool.sh - Pool Covenant Standard (CVN) pour XtraPool, sur le reseau d'essai
# public (cvn_testnet) : etape 2, sur la machine du noeud (install-node.sh). A lancer
# en root. Les pieces de ce reseau n'ont aucune valeur.
#
#   bash install-pool.sh --pool-address CVN_... --allow 192.168.0.38
#       fait du noeud une pool, et ouvre ses ports a la passerelle 192.168.0.38
#   bash install-pool.sh                  relance : garde les reglages en place
#   bash install-pool.sh --allow IP,IP    change les machines autorisees (passerelle, PC)
#   bash install-pool.sh --pay-hours 5    paiements automatiques toutes les 5 heures (1 a 24)
#   bash install-pool.sh --no-payer       arrete les paiements automatiques
#   bash install-pool.sh --no-pool        refait du noeud un noeud seul (front et payeur arretes)
#
# La pool est le programme du projet lui-meme (cvn_miner --pool) : rien n'est ecrit ni
# compile pour elle. Ce qu'elle fait, d'apres son guide (POOL_GUIDE.md) :
#   - chaque bloc trouve paie DIRECTEMENT jusqu'a 50 mineurs, selon leurs parts recentes ;
#     ces pieces ne passent jamais par la pool ;
#   - seules les petites parts (moins de 0,01 CVN) vont a l'adresse de la pool et sont dues ;
#   - frais de pool : 0 %, sans reglage dans le programme.
#
# Ce que ce script installe :
#   1. le reglage "pool" du noeud (meme service cvn-node, relance par install-node.sh) ;
#   2. le front de XtraPool (xtrapool-covenant-front.py, compte "cvn-front", service
#      cvn-front) : il donne le port des mineurs (3347) et les chiffres en lecture seule
#      (8661) a la passerelle. Les mineurs arrivent a la pool depuis cette machine, donc
#      sans la limite de 32 connexions par adresse ; les limites par mineur sont celles
#      du relais du VPS (xtrapool-relay) ;
#   3. le payeur des petites parts : cvn-pool-pay.service et son minuteur. Il n'est mis
#      en route que si la cle de la pool et son mot de passe sont dans
#      /root/cvn_pool_keys/cvn_testnet (voir la fin du script). La cle ne quitte jamais
#      cette machine : le VPS n'en a aucune ;
#   4. les regles ufw des deux ports, si ufw est actif.
#
# Le serveur de XtraPool (le VPS) ne fait que relayer le port des mineurs et lire les
# chiffres : installation/install.sh --covenant-upstream <adresse de cette machine>.
#
# Sources : depot kalashnikovski/cvn_rust (POOL_GUIDE.md, deploy/install_pool.sh), paquet
# v5.0.0-rc25.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NETWORK_NAME="${CVN_LAB_NETWORK:-cvn_testnet}"
case "$NETWORK_NAME" in
  cvn_testnet) PORT_BASE=18080 ;;
  devnet)      PORT_BASE=28080 ;;
  *) echo "ERREUR : reseau inattendu : $NETWORK_NAME" >&2; exit 1 ;;
esac
HTTP_PORT=$((PORT_BASE + 1))
WORK_PORT=$((PORT_BASE + 3))
SERVICE_NAME="cvn-node"
SERVICE_USER="cvn"
FRONT_SERVICE="cvn-front"
FRONT_USER="cvn-front"
PAY_SERVICE="cvn-pool-pay"
INSTALL_ROOT="/opt/cvn"
DATA_DIR="/var/lib/cvn"
CONF_FILE="/etc/cvn-node.conf"
FRONT_DIR="${INSTALL_ROOT}/front"
FRONT_BIN="${FRONT_DIR}/xtrapool-covenant-front.py"
KEYS_DIR="/root/cvn_pool_keys/${NETWORK_NAME}"
UNIT_DIR="/etc/systemd/system"

POOL_ADDRESS=""; MINERS_PORT=""; STATS_PORT=""; ALLOW=""; ALLOW_GIVEN=0; PAY_HOURS=""
NO_PAYER=0; NO_POOL=0

say()  { printf '\n==> %s\n' "$*"; }
ok()   { printf '    OK  %s\n' "$*"; }
note() { printf '    --  %s\n' "$*"; }
warn() { printf '    ATTENTION  %s\n' "$*" >&2; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }
usage() { sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; }
need_value() { [ $# -ge 2 ] && [ -n "$2" ] || die "l'option $1 demande une valeur."; }

while [ $# -gt 0 ]; do
  case "$1" in
    --pool-address) need_value "$@"; POOL_ADDRESS="$2"; shift ;;
    --miners-port) need_value "$@"; MINERS_PORT="$2"; shift ;;
    --stats-port) need_value "$@"; STATS_PORT="$2"; shift ;;
    --allow) need_value "$@"; ALLOW="$2"; ALLOW_GIVEN=1; shift ;;
    --pay-hours) need_value "$@"; PAY_HOURS="$2"; shift ;;
    --no-payer) NO_PAYER=1 ;;
    --no-pool) NO_POOL=1 ;;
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
[ -f "${HERE}/install-node.sh" ] || die "install-node.sh doit etre dans le meme dossier que ce script."
OLD_MODE="$(conf_get MODE)"

# ---------------------------------------------------------------- retour au noeud seul
if [ "$NO_POOL" -eq 1 ]; then
  say "Retour au noeud seul"
  systemctl disable --now "${PAY_SERVICE}.timer" >/dev/null 2>&1 || true
  systemctl disable --now "$FRONT_SERVICE" >/dev/null 2>&1 || true
  rm -f "${UNIT_DIR}/${PAY_SERVICE}.timer" "${UNIT_DIR}/${PAY_SERVICE}.service" "${UNIT_DIR}/${FRONT_SERVICE}.service"
  systemctl daemon-reload
  ok "front et payeur arretes et retires"
  note "le registre de la pool (${DATA_DIR}/pool_${NETWORK_NAME}.db) et le dossier des cles (${KEYS_DIR}) sont gardes"
  note "les regles ufw des ports de la pool, s'il y en a, restent a retirer : ufw status numbered"
  CVN_FROM_INSTALL_POOL=1 exec bash "${HERE}/install-node.sh" --node-only
fi

[ -n "$POOL_ADDRESS" ] || POOL_ADDRESS="$(conf_get POOL_ADDRESS)"
[ -n "$MINERS_PORT" ] || MINERS_PORT="$(conf_get MINERS_PORT)"; [ -n "$MINERS_PORT" ] || MINERS_PORT=3347
[ -n "$STATS_PORT" ] || STATS_PORT="$(conf_get STATS_PORT)"; [ -n "$STATS_PORT" ] || STATS_PORT=8661
[ "$ALLOW_GIVEN" -eq 1 ] || ALLOW="$(conf_get ALLOW)"
[ -n "$PAY_HOURS" ] || PAY_HOURS="$(conf_get PAY_HOURS)"; [ -n "$PAY_HOURS" ] || PAY_HOURS=5
ALLOW="${ALLOW//,/ }"

[ -n "$POOL_ADDRESS" ] || die "donne l'adresse de la pool : --pool-address CVN_... (un portefeuille qui ne sert qu'a la pool, cree sur ton PC)."
POOL_ADDRESS="$(printf '%s' "$POOL_ADDRESS" | tr 'A-Z' 'a-z' | sed 's/^cvn_/CVN_/')"
[[ "$POOL_ADDRESS" =~ ^CVN_[0-9a-f]{48}$ ]] \
  || die "adresse inattendue : ${POOL_ADDRESS}. Une adresse CVN s'ecrit CVN_ suivi de 48 caracteres (0-9, a-f)."
for port in "$MINERS_PORT" "$STATS_PORT"; do
  [[ "$port" =~ ^[0-9]{4,5}$ ]] && [ "$port" -ge 1024 ] && [ "$port" -le 65535 ] || die "port inattendu : ${port} (1024 a 65535)."
  [ "$port" -lt "$PORT_BASE" ] || [ "$port" -gt $((PORT_BASE + 4)) ] || die "le port ${port} est un port du noeud lui-meme."
done
[ "$MINERS_PORT" != "$STATS_PORT" ] || die "--miners-port et --stats-port doivent differer."
[[ "$PAY_HOURS" =~ ^[0-9]{1,2}$ ]] && [ "$PAY_HOURS" -ge 1 ] && [ "$PAY_HOURS" -le 24 ] || die "--pay-hours : de 1 a 24."
for ip in $ALLOW; do
  [[ "$ip" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}(/[0-9]{1,2})?$ ]] || die "adresse IP inattendue dans --allow : ${ip}."
done
MINER_ADDRESS="$(conf_get MINER_ADDRESS)"
if [ "$POOL_ADDRESS" = "$MINER_ADDRESS" ]; then
  warn "l'adresse de la pool est aussi celle avec laquelle ce noeud minait."
  warn "La pool refuse qu'un mineur se connecte avec sa propre adresse : il te faudra une autre adresse pour miner."
fi

# ---------------------------------------------------------------- 1. paquets
say "Paquets"
if ! command -v python3 >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq python3
fi
python3 -c 'import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)' \
  || die "Python 3.10 ou plus est necessaire pour le front (lu : $(python3 --version 2>&1))."
ok "$(python3 --version 2>&1)"
[ -f "${HERE}/../front/xtrapool-covenant-front.py" ] && FRONT_SRC="${HERE}/../front/xtrapool-covenant-front.py" || FRONT_SRC="${HERE}/xtrapool-covenant-front.py"
[ -f "$FRONT_SRC" ] || die "xtrapool-covenant-front.py est introuvable (dans ce dossier ou dans ../front/)."
python3 -I -c 'import ast, sys; ast.parse(open(sys.argv[1], encoding="utf-8").read())' "$FRONT_SRC" 2>/dev/null || die "xtrapool-covenant-front.py n'est pas lisible par Python : fichier abime ?"

# ---------------------------------------------------------------- 2. le noeud devient la pool
say "Reglages de la pool"
if [ "$OLD_MODE" != "pool" ] && systemctl is-active --quiet "$FRONT_SERVICE" 2>/dev/null; then systemctl stop "$FRONT_SERVICE" || true; fi
conf_set MODE pool
conf_set POOL_ADDRESS "$POOL_ADDRESS"
conf_set MINERS_PORT "$MINERS_PORT"
conf_set STATS_PORT "$STATS_PORT"
conf_set ALLOW "$ALLOW"
conf_set PAY_HOURS "$PAY_HOURS"
conf_set MINER_ADDRESS ""
conf_set WORK_FOR ""
ok "adresse de la pool : ${POOL_ADDRESS}"
ok "port des mineurs ${MINERS_PORT}, port des chiffres ${STATS_PORT}"
if [ "$OLD_MODE" != "pool" ]; then note "le noeud passe du reglage '${OLD_MODE:-node}' au reglage 'pool' : il redemarre"; fi

CVN_FROM_INSTALL_POOL=1 bash "${HERE}/install-node.sh" || die "install-node.sh a echoue : la pool n'est pas en place (voir ses messages ci-dessus)."

# ---------------------------------------------------------------- 3. le front
say "Front de XtraPool (ports ${MINERS_PORT} et ${STATS_PORT})"
if ! id "$FRONT_USER" >/dev/null 2>&1; then
  useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$FRONT_USER"
  ok "compte ${FRONT_USER} cree"
fi
install -d -m 755 "$FRONT_DIR"
front_changed=0
if ! cmp -s "$FRONT_SRC" "$FRONT_BIN"; then
  install -m 644 -o root -g root "$FRONT_SRC" "$FRONT_BIN"
  front_changed=1
fi
PAYER_READY=0
if [ "$NO_PAYER" -eq 0 ] && [ -s "${KEYS_DIR}/wallet_key.json" ] && [ -s "${KEYS_DIR}/password" ]; then PAYER_READY=1; fi
unit_new="$(mktemp)"
cat > "$unit_new" <<EOF
[Unit]
Description=XtraPool: front of the Covenant Standard pool (miners' port, read-only figures)
After=network-online.target ${SERVICE_NAME}.service
Wants=network-online.target

[Service]
User=${FRONT_USER}
Group=${FRONT_USER}
ExecStart=/usr/bin/python3 -I ${FRONT_BIN} --miners-listen 0.0.0.0:${MINERS_PORT} --pool 127.0.0.1:${WORK_PORT} --stats-listen 0.0.0.0:${STATS_PORT} --node http://127.0.0.1:${HTTP_PORT} --payouts ${PAYER_READY}
Restart=always
RestartSec=3
LimitNOFILE=8192
MemoryMax=256M
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_INET AF_INET6
CapabilityBoundingSet=
AmbientCapabilities=

[Install]
WantedBy=multi-user.target
EOF
if ! cmp -s "$unit_new" "${UNIT_DIR}/${FRONT_SERVICE}.service" 2>/dev/null; then
  install -m 644 "$unit_new" "${UNIT_DIR}/${FRONT_SERVICE}.service"
  front_changed=1
fi
rm -f "$unit_new"
if ! systemctl is-active --quiet "$FRONT_SERVICE"; then
  for port in "$MINERS_PORT" "$STATS_PORT"; do
    ! tcp_open 127.0.0.1 "$port" 2 || die "le port ${port} est deja pris sur cette machine par un autre programme (ss -ltnp)."
  done
fi
systemctl daemon-reload
systemctl enable "$FRONT_SERVICE" >/dev/null 2>&1 || die "systemctl enable ${FRONT_SERVICE} a echoue."
if systemctl is-active --quiet "$FRONT_SERVICE" && [ "$front_changed" -eq 0 ]; then
  ok "service ${FRONT_SERVICE} deja en marche, laisse tel quel"
else
  systemctl restart "$FRONT_SERVICE"
  ok "service ${FRONT_SERVICE} (re)demarre : les mineurs connectes se reconnectent seuls"
fi

# ---------------------------------------------------------------- 4. le payeur
say "Payeur des petites parts (toutes les ${PAY_HOURS} heures)"
install -d -m 700 -o root -g root "$(dirname "$KEYS_DIR")" "$KEYS_DIR"
cat > "${UNIT_DIR}/${PAY_SERVICE}.service" <<EOF
[Unit]
Description=Covenant Standard pool (${NETWORK_NAME}): pay what is owed
After=${SERVICE_NAME}.service
ConditionPathExists=${KEYS_DIR}/wallet_key.json
ConditionPathExists=${KEYS_DIR}/password

[Service]
Type=oneshot
TimeoutStartSec=30min
WorkingDirectory=${KEYS_DIR}
ExecStart=${INSTALL_ROOT}/current/cvn_miner --network ${NETWORK_NAME} --pool-pay --password-file ${KEYS_DIR}/password --pay-key-file ${DATA_DIR}/pay_port.key
MemoryMax=1G
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=${KEYS_DIR}
ProtectHome=read-only
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectKernelLogs=true
EOF
# Les heures se comptent depuis le dernier passage, et quinze minutes apres le
# demarrage de la machine : le temps pour la pool de rattraper le reseau.
cat > "${UNIT_DIR}/${PAY_SERVICE}.timer" <<EOF
[Unit]
Description=Covenant Standard pool (${NETWORK_NAME}): pay what is owed, every ${PAY_HOURS} hours

[Timer]
OnBootSec=15min
OnUnitActiveSec=${PAY_HOURS}h
AccuracySec=1min

[Install]
WantedBy=timers.target
EOF
systemctl daemon-reload
if [ "$NO_PAYER" -eq 1 ]; then
  systemctl disable --now "${PAY_SERVICE}.timer" >/dev/null 2>&1 || true
  ok "paiements automatiques arretes (--no-payer). La cle et le mot de passe, s'ils sont la, ne sont pas retires."
elif [ "$PAYER_READY" -eq 0 ]; then
  systemctl disable --now "${PAY_SERVICE}.timer" >/dev/null 2>&1 || true
  note "pas encore de cle : les paiements automatiques ne sont PAS en route."
  note "Ce que la pool doit est note et attend. Ce que les blocs paient eux-memes n'en depend pas."
else
  mode="$(stat -c '%a' "${KEYS_DIR}/password")"
  case "$mode" in 600|400) ;; *) chmod 600 "${KEYS_DIR}/password"; note "droits du fichier password remis a 600 (etaient ${mode})" ;; esac
  chmod 600 "${KEYS_DIR}/wallet_key.json"
  if systemctl is-enabled --quiet "${PAY_SERVICE}.timer" 2>/dev/null; then
    systemctl restart "${PAY_SERVICE}.timer"
    ok "minuteur ${PAY_SERVICE}.timer deja en route"
  else
    # Premier passage a la main, lu avant de mettre le minuteur en route (guide du projet).
    note "premier passage du payeur, pour lire ce qu'il dit :"
    if systemctl start "${PAY_SERVICE}.service"; then
      journalctl -u "${PAY_SERVICE}.service" -n 12 --no-pager 2>/dev/null | sed 's/^/      /' || true
      systemctl enable --now "${PAY_SERVICE}.timer" >/dev/null 2>&1 || die "systemctl enable ${PAY_SERVICE}.timer a echoue."
      ok "minuteur ${PAY_SERVICE}.timer mis en route"
    else
      journalctl -u "${PAY_SERVICE}.service" -n 20 --no-pager 2>/dev/null | sed 's/^/      /' || true
      warn "le premier passage du payeur a echoue (lignes ci-dessus) : le minuteur n'est PAS mis en route."
      warn "Corrige, puis relance ce script. Une ligne 'CREDENTIALS' ou 'pay_port.key' : la pool n'a pas fini de demarrer."
      PAYER_READY=0
      sed -i 's/ --payouts 1$/ --payouts 0/' "${UNIT_DIR}/${FRONT_SERVICE}.service"
      systemctl daemon-reload
      systemctl restart "$FRONT_SERVICE"
    fi
  fi
fi

# ---------------------------------------------------------------- 5. pare-feu
say "Pare-feu"
ufw_state=""
if command -v ufw >/dev/null 2>&1; then ufw_state="$(ufw status 2>/dev/null || true)"; fi
if [[ "$ufw_state" == "Status: active"* ]]; then
  if [ -z "${ALLOW// /}" ]; then
    warn "ufw est actif et --allow n'a jamais ete donne : la passerelle ne joindra pas la pool."
    warn "Relance avec : bash install-pool.sh --allow ADRESSE_DE_LA_PASSERELLE"
  fi
  for ip in $ALLOW; do
    ufw allow from "$ip" to any port "$MINERS_PORT" proto tcp comment 'CVN pool - mineurs' >/dev/null
    ufw allow from "$ip" to any port "$STATS_PORT" proto tcp comment 'CVN pool - chiffres' >/dev/null
    ok "ufw : ports ${MINERS_PORT} et ${STATS_PORT} ouverts a ${ip}"
  done
else
  note "ufw absent ou inactif : le script n'active pas de pare-feu."
  note "Les ports ${MINERS_PORT}, ${STATS_PORT} et ceux du noeud (${PORT_BASE} a ${WORK_PORT}) sont joignables de tout le reseau local."
  note "Ne redirige aucun de ces ports depuis la box : les mineurs d'Internet passent par le VPS."
fi

# ---------------------------------------------------------------- 6. controle
say "Controle de la pool"
answer=""
for _ in $(seq 1 30); do
  answer="$(curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${STATS_PORT}/pool/stats" 2>/dev/null || true)"
  [ -z "$answer" ] || break
  sleep 2
done
if [ -z "$answer" ]; then
  journalctl -u "$FRONT_SERVICE" -n 10 --no-pager 2>/dev/null || true
  die "le front ne donne pas les chiffres de la pool sur http://127.0.0.1:${STATS_PORT}/pool/stats. Le noeud est-il bien en reglage pool ? (journalctl -u ${SERVICE_NAME} -n 30)"
fi
said_pool="$(printf '%s' "$answer" | json_text pool)"
said_address="$(printf '%s' "$answer" | json_text pool_address)"
[ "$said_pool" = "xtrapool-covenant" ] || die "reponse inattendue du front : ${answer:0:200}"
[ "$said_address" = "$POOL_ADDRESS" ] || die "la pool paie ${said_address}, pas ${POOL_ADDRESS} : le noeud n'a pas pris le nouveau reglage."
ok "reseau $(printf '%s' "$answer" | json_text network), hauteur $(printf '%s' "$answer" | json_number network_height), frais $(printf '%s' "$answer" | json_number fee_percent) %"
if tcp_open 127.0.0.1 "$MINERS_PORT" 3; then ok "port des mineurs ${MINERS_PORT} ouvert"; else warn "le port des mineurs ${MINERS_PORT} ne repond pas"; fi

MY_IP="$(hostname -I 2>/dev/null | awk '{print $1}')"; MY_IP="${MY_IP:-ADRESSE_DE_CETTE_MACHINE}"
cat <<EOF

Pool en place.

  Mineur, en reseau local : xmrig -o ${MY_IP}:${MINERS_PORT} -u TON_ADRESSE.NOM -a rx/0 --keepalive
                            (dans miner.cmd : NOEUD=${MY_IP} et PORT=${MINERS_PORT})
  Chiffres                : curl -s http://127.0.0.1:${STATS_PORT}/pool/stats
  Page de la pool         : http://${MY_IP}:${HTTP_PORT}/pool
  Etat                    : bash check-node.sh
  Journaux                : journalctl -u ${SERVICE_NAME} -f     journalctl -u ${FRONT_SERVICE} -f

  Passerelle : ajouter les couples  ${MY_IP} . ${MINERS_PORT}  et  ${MY_IP} . ${STATS_PORT}
  VPS        : bash installation/install.sh --covenant-upstream ${MY_IP}
EOF
if [ "$NO_PAYER" -eq 0 ] && [ "$PAYER_READY" -eq 0 ]; then
  cat <<EOF

Paiements automatiques : a mettre en route, une fois.
  1. Enregistre la cle de la pool sur cette machine, verrouillee par un mot de passe :
       cd ${KEYS_DIR} && ${INSTALL_ROOT}/current/cvn_miner --network ${NETWORK_NAME} --wallet
     Choix 6 (Recovery words and saved key), puis c (Save a key on this computer) :
     les 24 mots de la pool, puis un mot de passe long, qui ne sert nulle part ailleurs.
  2. Mets ce mot de passe dans un fichier que seul root peut lire :
       ( umask 077; read -rsp 'Mot de passe : ' p; echo; printf '%s\n' "\$p" > ${KEYS_DIR}/password )
  3. Relance : bash install-pool.sh
     Le script lance le payeur une fois, montre ce qu'il dit, puis met le minuteur en route.
  Avec la cle et son mot de passe sur cette machine, qui y devient root peut prendre ce
  que l'adresse de la pool detient : n'utilise ce portefeuille que pour la pool.
EOF
fi
