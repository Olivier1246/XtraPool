#!/usr/bin/env bash
# check-node.sh - Etat du noeud Nostra installe par install-node.sh. A lancer en root.
#
#   bash check-node.sh
#
# Affiche : service, version, reglage --public, reponse de l'API (reseau, premier
# bloc, hauteur, pairs, synchronisation), memoire, disque, puis le controle
# officiel du projet (check.js). Ne change rien sur la machine.
#
# Code de sortie : 0 si tout va bien, 1 si un probleme est releve.

set -uo pipefail

SERVICE_NAME="nostra"
SERVICE_USER="nostra"
UNIT_FILE="${NOSTRA_UNIT_FILE:-/etc/systemd/system/${SERVICE_NAME}.service}"
API_URL="http://127.0.0.1:4210/api/status"
NETWORK_NAME="nostra-mainnet-1"
GENESIS="cb1732f5204bf3b933d01f6a96f822279ccd11bceceb9ca20cd7baae2af72967"
P2P_PORT=4200

problems=0
line()    { printf '  %-22s %s\n' "$1" "$2"; }
problem() { printf '  PROBLEME : %s\n' "$*"; problems=$((problems + 1)); }

json_field() {
  node -e '
    let text = "";
    process.stdin.on("data", part => { text += part; }).on("end", () => {
      try {
        let value = JSON.parse(text);
        for (const key of process.argv[1].split(".")) value = value?.[key];
        console.log(value !== null && typeof value === "object" ? JSON.stringify(value) : String(value));
      } catch { process.exit(1); }
    });' "$1"
}

[ "$(id -u)" -eq 0 ] || { echo "Lance ce script en root." >&2; exit 1; }
[ -f "$UNIT_FILE" ] || { echo "Service introuvable (${UNIT_FILE}) : lance d'abord install-node.sh." >&2; exit 1; }

USER_HOME="$(getent passwd "$SERVICE_USER" | cut -d: -f6)"
[ -n "$USER_HOME" ] || { echo "Compte ${SERVICE_USER} introuvable." >&2; exit 1; }
NOSTRA_DIR="${USER_HOME}/nostra"
LAUNCHER="${NOSTRA_DIR}/bin/nostra"
DATA_DIR="${NOSTRA_DIR}/data/mainnet-${P2P_PORT}"
RUN_PATH="$(sed -n 's/^Environment=PATH=//p' "$UNIT_FILE" | head -n 1)"
[ -n "$RUN_PATH" ] || RUN_PATH="$PATH"
export PATH="${PATH}:${RUN_PATH}"

as_user() { runuser -u "$SERVICE_USER" -- env PATH="$RUN_PATH" HOME="$USER_HOME" "$@"; }

echo "Noeud Nostra - $(date '+%d/%m/%Y %H:%M:%S')"
echo

# --- service
if systemctl is-active --quiet "$SERVICE_NAME"; then
  line "Service" "en marche"
else
  line "Service" "ARRETE"
  problem "le service ${SERVICE_NAME} ne tourne pas (journalctl -u ${SERVICE_NAME} -n 30)"
fi
if systemctl is-enabled --quiet "$SERVICE_NAME" 2>/dev/null; then
  line "Au demarrage" "oui"
else
  line "Au demarrage" "NON"
  problem "le service n'est pas lance au demarrage (systemctl enable ${SERVICE_NAME})"
fi
if grep -Eq '^ExecStart=.* --public( |$)' "$UNIT_FILE"; then
  line "Noeuds entrants" "acceptes (--public, port ${P2P_PORT})"
else
  line "Noeuds entrants" "non (connexions sortantes seulement)"
fi
version="$(as_user "$LAUNCHER" version 2>/dev/null || true)"
line "Version" "${version:-inconnue}"
[ -n "$version" ] || problem "la commande '${LAUNCHER} version' ne repond pas"
memory="$(systemctl show "$SERVICE_NAME" -p MemoryCurrent --value 2>/dev/null || true)"
case "$memory" in
  ''|*[!0-9]*) : ;;
  *) line "Memoire du service" "$((memory / 1024 / 1024)) Mo" ;;
esac

# --- API
echo
status="$(curl -fsS -m 5 --noproxy 127.0.0.1 "$API_URL" 2>/dev/null || true)"
if [ -z "$status" ]; then
  problem "l'API ne repond pas sur ${API_URL}"
else
  network="$(printf '%s' "$status" | json_field network || echo '?')"
  genesis="$(printf '%s' "$status" | json_field genesis || echo '?')"
  height="$(printf '%s' "$status" | json_field height || echo '?')"
  net_height="$(printf '%s' "$status" | json_field sync.height || echo '?')"
  peers="$(printf '%s' "$status" | json_field peers || echo '?')"
  synced="$(printf '%s' "$status" | json_field synced || echo '?')"
  catching="$(printf '%s' "$status" | json_field catchingUp || echo '?')"
  uptime="$(printf '%s' "$status" | json_field uptime || echo '?')"
  mining="$(printf '%s' "$status" | json_field mining || echo '?')"

  line "Reseau" "$network"
  [ "$network" = "$NETWORK_NAME" ] || problem "reseau inattendu (attendu : ${NETWORK_NAME})"
  if [ "$genesis" = "$GENESIS" ]; then
    line "Premier bloc" "conforme"
  else
    line "Premier bloc" "$genesis"
    problem "premier bloc inattendu (attendu : ${GENESIS})"
  fi
  line "Hauteur du noeud" "$height"
  line "Hauteur du reseau" "${net_height} (estimation du noeud)"
  line "Pairs" "$peers"
  [ "$peers" != "0" ] || problem "aucun pair : DNS, acces Internet sortant vers le port ${P2P_PORT} ?"
  line "A jour" "$synced"
  if [ "$synced" != "true" ]; then
    if [ "$catching" = "true" ]; then
      problem "le noeud telecharge encore la chaine (normal apres une installation : relance ce controle plus tard)"
    else
      problem "le noeud n'est pas a jour"
    fi
  fi
  case "$uptime" in
    ''|*[!0-9]*) : ;;
    *) line "En marche depuis" "$((uptime / 3600)) h $(((uptime % 3600) / 60)) min" ;;
  esac
  if [ "$mining" = "null" ]; then
    line "Minage" "non (noeud seul)"
  else
    line "Minage" "OUI"
  fi
fi

# --- disque
echo
if [ -d "$DATA_DIR" ]; then
  line "Dossier de la chaine" "$DATA_DIR"
  line "Taille de la chaine" "$(du -sh "$DATA_DIR" 2>/dev/null | cut -f1)"
  line "Disque libre" "$(df -h --output=avail "$DATA_DIR" 2>/dev/null | tail -n 1 | tr -d ' ')"
else
  problem "dossier de la chaine absent : ${DATA_DIR}"
fi

# --- controle officiel du projet
CHECK_JS="${NOSTRA_DIR}/app/chain/check.js"
if [ -n "$status" ] && [ -f "$CHECK_JS" ] && [ -d "$DATA_DIR" ]; then
  echo
  echo "Controle officiel (check.js) :"
  as_user node "$CHECK_JS" --folder "$DATA_DIR" 2>&1 | sed 's/^/  /'
  rc=${PIPESTATUS[0]}
  if [ "$rc" -ne 0 ]; then
    problem "check.js signale un probleme (code ${rc}), voir ses lignes ci-dessus"
  fi
fi

echo
if [ "$problems" -eq 0 ]; then
  echo "Tout va bien."
  exit 0
fi
echo "${problems} probleme(s) releve(s)."
exit 1
