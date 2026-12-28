#!/usr/bin/env bash
# update-node.sh - Met a jour le noeud Nostra installe par install-node.sh. A lancer en root.
#
#   bash update-node.sh            met a jour s'il existe une version plus recente
#   bash update-node.sh --check    dit seulement s'il en existe une
#
# Utilise la commande officielle "nostra update" : elle telecharge la version publiee,
# controle son SHA-256 et remplace le programme. La chaine est gardee. Le service
# n'est redemarre que si la version a change.

set -euo pipefail

SERVICE_NAME="nostra"
SERVICE_USER="nostra"
UNIT_FILE="${NOSTRA_UNIT_FILE:-/etc/systemd/system/${SERVICE_NAME}.service}"
API_URL="http://127.0.0.1:4210/api/status"

die() { printf '\nERREUR : %s\n' "$*" >&2; exit 1; }

CHECK_ONLY=0
case "${1:-}" in
  '') ;;
  --check) CHECK_ONLY=1 ;;
  -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) die "option inconnue : $1 (voir --help)" ;;
esac

[ "$(id -u)" -eq 0 ] || die "lance ce script en root."
[ -f "$UNIT_FILE" ] || die "service introuvable (${UNIT_FILE}) : lance d'abord install-node.sh."

USER_HOME="$(getent passwd "$SERVICE_USER" | cut -d: -f6)"
[ -n "$USER_HOME" ] || die "compte ${SERVICE_USER} introuvable."
LAUNCHER="${USER_HOME}/nostra/bin/nostra"
[ -x "$LAUNCHER" ] || die "${LAUNCHER} est absent : lance d'abord install-node.sh."
RUN_PATH="$(sed -n 's/^Environment=PATH=//p' "$UNIT_FILE" | head -n 1)"
[ -n "$RUN_PATH" ] || RUN_PATH="$PATH"

as_user() { runuser -u "$SERVICE_USER" -- env PATH="$RUN_PATH" HOME="$USER_HOME" "$@"; }

before="$(as_user "$LAUNCHER" version)"
echo "Version installee : ${before}"
echo

if [ "$CHECK_ONLY" -eq 1 ]; then
  as_user "$LAUNCHER" update --check
  exit $?
fi

as_user "$LAUNCHER" update || die "la mise a jour a echoue : rien n'est redemarre."

after="$(as_user "$LAUNCHER" version)"
echo
if [ "$before" = "$after" ]; then
  echo "Aucun changement de version : le service n'est pas redemarre."
  exit 0
fi

echo "Version passee de '${before}' a '${after}' : redemarrage du service."
systemctl restart "$SERVICE_NAME"
for _ in $(seq 1 60); do
  if curl -fsS -m 3 --noproxy 127.0.0.1 "$API_URL" >/dev/null 2>&1; then
    echo "Le noeud repond. Etat complet : bash check-node.sh"
    # The pool keeps its own copy of Nostra (install-pool.sh): it must follow the node.
    if [ -f /etc/nostra/pool.env ]; then
      echo
      echo "Une pool est installee sur cette machine : elle garde sa propre copie de Nostra."
      echo "Relancer maintenant install-pool.sh (sans option), pour qu'elle passe a la meme version."
    fi
    exit 0
  fi
  systemctl is-active --quiet "$SERVICE_NAME" || break
  sleep 2
done
journalctl -u "$SERVICE_NAME" -n 20 --no-pager 2>/dev/null || true
die "le noeud ne repond pas apres le redemarrage. Les dernieres lignes de son journal sont ci-dessus."
