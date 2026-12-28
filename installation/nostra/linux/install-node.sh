#!/usr/bin/env bash
# install-node.sh - Noeud Nostra (reseau principal) sur Debian ou Ubuntu :
# conteneur Proxmox, machine virtuelle ou PC. A lancer en root.
#
#   bash install-node.sh               installe le noeud, connexions sortantes seulement
#   bash install-node.sh --public      accepte aussi les noeuds entrants (port 4200 TCP)
#   bash install-node.sh --no-public   revient aux connexions sortantes seulement
#   bash install-node.sh --reinstall   relance aussi l'installeur officiel de Nostra
#   bash install-node.sh --no-nodejs   n'installe pas Node.js : s'arrete s'il manque
#
# Ce que fait le script, dans l'ordre :
#   1. paquets curl et ca-certificates ;
#   2. controle que les noeuds de depart de Nostra sont resolus par le DNS ;
#   3. Node.js 22 ou plus (depot NodeSource s'il manque ou s'il est trop ancien) ;
#   4. compte systeme "nostra" ;
#   5. installeur officiel https://nostra.sh/install.sh, lance sous ce compte
#      (programme dans /home/nostra/nostra, chaine dans /home/nostra/nostra/data) ;
#   6. service systemd "nostra" (commande officielle : nostra node) ;
#   7. regle ufw pour le port 4200, seulement avec --public et si ufw est actif ;
#   8. controle : le noeud repond et il est bien sur le reseau principal.
#
# Relance possible a tout moment : rien n'est refait inutilement. La chaine et la
# cle du noeud ne sont jamais touchees. Aucun portefeuille n'est cree.
#
# Sources : docs.nostra.sh/run-a-node, depot NostraPQ/nostra-chain (version 1.2.6).

set -euo pipefail

SERVICE_NAME="nostra"
SERVICE_USER="nostra"
NODE_MIN=22
NODESOURCE_MAJOR=22
INSTALL_URL="${NOSTRA_INSTALL_URL:-https://nostra.sh/install.sh}"
UNIT_FILE="${NOSTRA_UNIT_FILE:-/etc/systemd/system/${SERVICE_NAME}.service}"
API_URL="http://127.0.0.1:4210/api/status"
NETWORK_NAME="nostra-mainnet-1"
GENESIS="cb1732f5204bf3b933d01f6a96f822279ccd11bceceb9ca20cd7baae2af72967"
SEEDS=(seed1.nostra.sh seed2.nostra.sh seed3.nostra.sh)
P2P_PORT=4200
API_PORT=4210

PUBLIC="keep"      # keep : garde le reglage en place ; yes ; no
REINSTALL=0
INSTALL_NODEJS=1

say()  { printf '\n==> %s\n' "$*"; }
ok()   { printf '    OK  %s\n' "$*"; }
note() { printf '    --  %s\n' "$*"; }
warn() { printf '    ATTENTION  %s\n' "$*" >&2; }
die()  { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

usage() { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; }

while [ $# -gt 0 ]; do
  case "$1" in
    --public) PUBLIC="yes" ;;
    --no-public) PUBLIC="no" ;;
    --reinstall) REINSTALL=1 ;;
    --no-nodejs) INSTALL_NODEJS=0 ;;
    -h|--help) usage; exit 0 ;;
    *) die "option inconnue : $1 (voir --help)" ;;
  esac
  shift
done

TMP_FILES=()
cleanup() { [ ${#TMP_FILES[@]} -eq 0 ] || rm -f "${TMP_FILES[@]}"; }
trap cleanup EXIT

# Version majeure de Node.js, ou 0 s'il est absent.
node_major() {
  command -v node >/dev/null 2>&1 || { echo 0; return; }
  node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0
}

# Lit un champ de la reponse JSON de l'API, donnee sur l'entree standard.
json_field() {
  node -e '
    let text = "";
    process.stdin.on("data", part => { text += part; }).on("end", () => {
      try {
        const value = JSON.parse(text)[process.argv[1]];
        console.log(value !== null && typeof value === "object" ? JSON.stringify(value) : String(value));
      } catch { process.exit(1); }
    });' "$1"
}

# ---------------------------------------------------------------- 0. controles
[ "$(id -u)" -eq 0 ] || die "lance ce script en root."
command -v apt-get >/dev/null 2>&1 || die "ce script est prevu pour Debian ou Ubuntu (apt-get introuvable)."
command -v systemctl >/dev/null 2>&1 || die "systemctl introuvable : ce script installe un service systemd."
[ -d /run/systemd/system ] || die "systemd ne tourne pas sur cette machine."

# ---------------------------------------------------------------- 1. paquets
say "Paquets de base"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq curl ca-certificates
ok "curl et ca-certificates presents"

# ---------------------------------------------------------------- 2. DNS
say "Noeuds de depart de Nostra (DNS)"
resolved=0
for seed in "${SEEDS[@]}"; do
  if getent ahostsv4 "$seed" >/dev/null 2>&1; then
    ok "$seed"
    resolved=$((resolved + 1))
  else
    warn "$seed n'est pas resolu par le DNS de cette machine"
  fi
done
if [ "$resolved" -eq 0 ]; then
  warn "aucun noeud de depart n'est resolu : le noeud demarrera sans pair."
  warn "Autorise seed1.nostra.sh, seed2.nostra.sh et seed3.nostra.sh dans ton DNS."
fi

# ---------------------------------------------------------------- 3. Node.js
say "Node.js ${NODE_MIN} ou plus"
major="$(node_major)"
if [ "$major" -lt "$NODE_MIN" ]; then
  if [ "$major" -eq 0 ]; then note "Node.js est absent"; else note "Node.js $(node --version) est trop ancien"; fi
  [ "$INSTALL_NODEJS" -eq 1 ] || die "Node.js ${NODE_MIN} ou plus est necessaire. Installe-le, puis relance ce script."
  note "installation par le depot NodeSource (setup_${NODESOURCE_MAJOR}.x)"
  setup="$(mktemp)"; TMP_FILES+=("$setup")
  curl -fsSL "https://deb.nodesource.com/setup_${NODESOURCE_MAJOR}.x" -o "$setup" \
    || die "telechargement du script NodeSource impossible."
  bash "$setup"
  apt-get install -y -qq nodejs
  hash -r
  major="$(node_major)"
  [ "$major" -ge "$NODE_MIN" ] || die "Node.js ${NODE_MIN} ou plus n'est toujours pas disponible (version majeure lue : ${major})."
fi
NODE_BIN="$(command -v node)"
NODE_DIR="$(dirname "$NODE_BIN")"
ok "Node.js $(node --version) dans ${NODE_DIR}"

# ---------------------------------------------------------------- 4. compte
say "Compte ${SERVICE_USER}"
if id "$SERVICE_USER" >/dev/null 2>&1; then
  ok "le compte existe deja"
else
  adduser --disabled-password --gecos "" "$SERVICE_USER" >/dev/null
  ok "compte cree"
fi
USER_HOME="$(getent passwd "$SERVICE_USER" | cut -d: -f6)"
[ -n "$USER_HOME" ] && [ -d "$USER_HOME" ] || die "dossier personnel du compte ${SERVICE_USER} introuvable."
runuser -u "$SERVICE_USER" -- "$NODE_BIN" --version >/dev/null 2>&1 \
  || die "le compte ${SERVICE_USER} ne peut pas lancer ${NODE_BIN}. Node.js est sans doute installe dans un dossier prive (nvm sous root, par exemple) : installe-le pour tout le systeme, puis relance ce script."

NOSTRA_DIR="${USER_HOME}/nostra"
LAUNCHER="${NOSTRA_DIR}/bin/nostra"
DATA_DIR="${NOSTRA_DIR}/data/mainnet-${P2P_PORT}"
RUN_PATH="${NODE_DIR}:/usr/bin:/bin"

as_user() { runuser -u "$SERVICE_USER" -- env PATH="$RUN_PATH" HOME="$USER_HOME" "$@"; }

# ---------------------------------------------------------------- 5. Nostra
say "Programme Nostra"
installed_now=0
if [ -x "$LAUNCHER" ] && [ "$REINSTALL" -eq 0 ]; then
  ok "deja installe dans ${NOSTRA_DIR} (mise a jour : update-node.sh)"
else
  installer="$(mktemp)"; TMP_FILES+=("$installer")
  curl -fsSL "$INSTALL_URL" -o "$installer" || die "telechargement de ${INSTALL_URL} impossible."
  [ -s "$installer" ] || die "l'installeur telecharge est vide."
  chmod 644 "$installer"
  note "installeur officiel lance sous le compte ${SERVICE_USER}"
  runuser -l "$SERVICE_USER" -c "sh '$installer'" || die "l'installeur officiel de Nostra a echoue (voir ses messages ci-dessus)."
  [ -x "$LAUNCHER" ] || die "l'installeur s'est termine, mais ${LAUNCHER} est absent."
  installed_now=1
fi
VERSION="$(as_user "$LAUNCHER" version 2>/dev/null || true)"
[ -n "$VERSION" ] || die "la commande '${LAUNCHER} version' ne repond pas."
ok "$VERSION"

# ---------------------------------------------------------------- 6. service
say "Service systemd ${SERVICE_NAME}"
if [ "$PUBLIC" = "keep" ]; then
  if [ -f "$UNIT_FILE" ] && grep -Eq '^ExecStart=.* --public( |$)' "$UNIT_FILE"; then PUBLIC="yes"; else PUBLIC="no"; fi
fi
EXEC_START="${LAUNCHER} node"
[ "$PUBLIC" = "yes" ] && EXEC_START="${EXEC_START} --public"

# Vrai si un programme ecoute deja sur ce port de la machine.
port_open() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
if ! systemctl is-active --quiet "$SERVICE_NAME"; then
  for port in "$P2P_PORT" "$API_PORT"; do
    if port_open "$port"; then
      die "le port ${port} est deja pris sur cette machine. Un mineur ou un noeud Nostra lance a la main tourne-t-il ? Arrete-le, puis relance ce script."
    fi
  done
fi

unit_new="$(mktemp)"; TMP_FILES+=("$unit_new")
cat > "$unit_new" <<EOF
[Unit]
Description=Noeud Nostra (mainnet)
Documentation=https://docs.nostra.sh/run-a-node
After=network-online.target
Wants=network-online.target

[Service]
User=${SERVICE_USER}
Environment=PATH=${RUN_PATH}
ExecStart=${EXEC_START}
Restart=always
RestartSec=10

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
if [ "$PUBLIC" = "yes" ]; then note "noeud ouvert aux autres noeuds (--public)"; else note "connexions sortantes seulement"; fi

systemctl daemon-reload
systemctl enable "$SERVICE_NAME" >/dev/null 2>&1 || die "systemctl enable ${SERVICE_NAME} a echoue."
if systemctl is-active --quiet "$SERVICE_NAME"; then
  if [ "$unit_changed" -eq 1 ] || [ "$installed_now" -eq 1 ]; then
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
if [ "$PUBLIC" = "yes" ]; then
  say "Pare-feu (port ${P2P_PORT})"
  ufw_state=""
  if command -v ufw >/dev/null 2>&1; then ufw_state="$(ufw status 2>/dev/null || true)"; fi
  if [[ "$ufw_state" == "Status: active"* ]]; then
    ufw allow "${P2P_PORT}/tcp" comment 'Nostra - noeuds entrants' >/dev/null
    ok "ufw : port ${P2P_PORT}/tcp ouvert"
  else
    note "ufw absent ou inactif : rien a ouvrir sur cette machine"
  fi
  note "pense a rediriger le port ${P2P_PORT} TCP de la box vers cette machine"
fi

# ---------------------------------------------------------------- 8. controle
say "Controle du noeud"
status=""
for _ in $(seq 1 60); do
  if status="$(curl -fsS -m 3 --noproxy 127.0.0.1 "$API_URL" 2>/dev/null)" && [ -n "$status" ]; then break; fi
  status=""
  if ! systemctl is-active --quiet "$SERVICE_NAME"; then break; fi
  sleep 2
done
if [ -z "$status" ]; then
  journalctl -u "$SERVICE_NAME" -n 20 --no-pager 2>/dev/null || true
  die "le noeud ne repond pas sur ${API_URL}. Les dernieres lignes de son journal sont ci-dessus."
fi

network="$(printf '%s' "$status" | json_field network)" || die "reponse de l'API illisible."
genesis="$(printf '%s' "$status" | json_field genesis)"
height="$(printf '%s' "$status" | json_field height)"
peers="$(printf '%s' "$status" | json_field peers)"
synced="$(printf '%s' "$status" | json_field synced)"

[ "$network" = "$NETWORK_NAME" ] || die "le noeud est sur le reseau '${network}', pas sur ${NETWORK_NAME}."
[ "$genesis" = "$GENESIS" ] || die "premier bloc inattendu : ${genesis}. Attendu : ${GENESIS}."
ok "reseau ${network}, premier bloc conforme"
ok "hauteur ${height}, pairs ${peers}, a jour : ${synced}"
if [ "$peers" = "0" ]; then
  note "aucun pair pour l'instant : c'est normal dans la premiere minute"
fi
if [ "$synced" != "true" ]; then
  note "le noeud telecharge la chaine : laisse-le tourner, puis lance check-node.sh"
fi

cat <<EOF

Installation terminee.

  Etat complet        : bash check-node.sh
  Journal             : journalctl -u ${SERVICE_NAME} -f
  Ecran en direct     : runuser -u ${SERVICE_USER} -- env PATH=${RUN_PATH} ${LAUNCHER} watch
  Mise a jour         : bash update-node.sh
  Dossier de la chaine: ${DATA_DIR}
  Explorateur         : https://explorer.nostra.sh/
EOF
