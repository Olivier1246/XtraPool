#!/usr/bin/env bash
# check-node.sh - Etat du noeud Covenant Standard (cvn_testnet) installe par
# install-node.sh. Lecture seule : ne change rien. A lancer en root (pour le journal).
#
#   bash check-node.sh
#
# Montre : le service, la version, le mode, la hauteur du noeud comparee a celle
# des noeuds de depart, si le noeud est sur la meme chaine qu'eux, la puissance
# du reseau ; pour un noeud qui donne du travail, le mineur connecte, les blocs
# payes a son adresse (lus dans la chaine) et son solde ; pour une pool, le
# programme de la pool, les mineurs, les blocs trouves, ce qu'elle doit et paie.

set -uo pipefail

SERVICE_NAME="cvn-node"
NETWORK_NAME="cvn_testnet"
CONF_FILE="/etc/cvn-node.conf"
DATA_DIR="/var/lib/cvn"
# CVN_LAB_NETWORK=devnet : essais en laboratoire (ports 2808x).
if [ "${CVN_LAB_NETWORK:-cvn_testnet}" = "devnet" ]; then HTTP_PORT=28081; WORK_PORT=28083; else HTTP_PORT=18081; WORK_PORT=18083; fi
SEEDS=(207.148.67.11 64.177.44.185 149.28.69.173 149.248.54.9 95.179.179.191 65.20.67.25)

say()  { printf '\n==> %s\n' "$*"; }
ok()   { printf '    OK  %s\n' "$*"; }
note() { printf '    --  %s\n' "$*"; }
warn() { printf '    ATTENTION  %s\n' "$*"; }

json_number() { sed -n 's/.*"'"$1"'":\([0-9][0-9]*\).*/\1/p' | head -n 1; }
json_text()   { sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p' | head -n 1; }
node_get() { curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${HTTP_PORT}$1" 2>/dev/null; }
seed_get() { curl -fsS -m 5 "http://$1:${HTTP_PORT}$2" 2>/dev/null; }
tcp_open() { timeout "${3:-3}" bash -c "exec 3<>/dev/tcp/$1/$2" 2>/dev/null; }

TAG=""; MODE="node"; MINER_ADDRESS=""; WORK_FOR=""
if [ -f "$CONF_FILE" ]; then
  TAG="$(sed -n 's/^TAG=//p' "$CONF_FILE" | head -n 1)"
  MODE="$(sed -n 's/^MODE=//p' "$CONF_FILE" | head -n 1)"
  MINER_ADDRESS="$(sed -n 's/^MINER_ADDRESS=//p' "$CONF_FILE" | head -n 1)"
  WORK_FOR="$(sed -n 's/^WORK_FOR=//p' "$CONF_FILE" | head -n 1)"
else
  warn "${CONF_FILE} est absent : le noeud a-t-il ete installe par install-node.sh ?"
fi
problems=0

say "Service ${SERVICE_NAME}"
if systemctl is-active --quiet "$SERVICE_NAME"; then
  ok "en marche (version ${TAG:-inconnue})"
else
  warn "le service ne tourne pas. Journal : journalctl -u ${SERVICE_NAME} -n 50"
  problems=$((problems + 1))
fi
if [ "$MODE" = "pool" ]; then
  note "mode : noeud d'une pool (les mineurs passent par xtrapool-covenant, service cvn-pool)"
elif [ "$MODE" = "work" ]; then
  note "mode : donne du travail sur le port ${WORK_PORT} a ${WORK_FOR}"
else
  note "mode : noeud seul (pas de minage, pas de port de travail)"
fi
pid="$(pgrep -u cvn -x cvn_miner 2>/dev/null | head -n 1)"
if [ -n "$pid" ] && [ -r "/proc/${pid}/status" ]; then
  rss_kb="$(awk '/^VmRSS:/ {print $2}' "/proc/${pid}/status")"
  [ -z "$rss_kb" ] || note "memoire du noeud : $((rss_kb / 1024)) Mo"
fi
if [ -d "$DATA_DIR" ]; then
  note "dossier de la chaine : $(du -sh "$DATA_DIR" 2>/dev/null | awk '{print $1}') (${DATA_DIR})"
fi

say "Chaine"
tip="$(node_get /tip)"
if [ -z "$tip" ]; then
  warn "le noeud ne repond pas sur http://127.0.0.1:${HTTP_PORT}/tip"
  if journalctl -u "$SERVICE_NAME" -n 30 --no-pager 2>/dev/null | grep -q "Waiting for Bitcoin block"; then
    warn "il attend l'en-tete du bloc Bitcoin 982000 : voir install-node.sh --anchor-header"
  fi
  problems=$((problems + 1))
else
  height="$(printf '%s' "$tip" | json_number current_height)"
  hash="$(printf '%s' "$tip" | json_text block_hash)"
  stamp="$(printf '%s' "$tip" | json_number timestamp)"
  age=""
  if [ -n "$stamp" ]; then age=$(( $(date +%s) - stamp )); fi
  ok "hauteur ${height}, dernier bloc il y a ${age:-?} s"
  network="$(node_get /network)"
  if [ -n "$network" ]; then
    name="$(printf '%s' "$network" | json_text network)"
    if [ "$name" = "$NETWORK_NAME" ]; then ok "reseau ${name}"; else warn "reseau inattendu : ${name}"; problems=$((problems + 1)); fi
    note "difficulte $(printf '%s' "$network" | json_number difficulty), puissance du reseau $(printf '%s' "$network" | json_number hashrate) H/s"
  fi

  best=0; answered=0
  for seed in "${SEEDS[@]}"; do
    h="$(seed_get "$seed" /tip | json_number current_height)"
    if [ -n "$h" ]; then
      answered=$((answered + 1))
      [ "$h" -le "$best" ] || best="$h"
    fi
  done
  if [ "$answered" -eq 0 ]; then
    warn "aucun noeud de depart n'a donne sa hauteur (port ${HTTP_PORT}) : comparaison impossible"
  else
    note "${answered} noeuds de depart sur ${#SEEDS[@]} repondent ; le plus haut est a ${best}"
    if [ "$height" -ge $((best - 2)) ]; then
      ok "le noeud est a jour"
    else
      warn "le noeud a $((best - height)) blocs de retard (normal pendant le telechargement de la chaine)"
    fi
    # Meme chaine ? On compare un bloc un peu sous la hauteur du noeud.
    probe=$((height - 5)); [ "$probe" -ge 0 ] || probe=0
    mine="$(node_get "/blockhash?height=${probe}" | json_text hash)"
    same=0; other=0
    for seed in "${SEEDS[@]}"; do
      theirs="$(seed_get "$seed" "/blockhash?height=${probe}" | json_text hash)"
      [ -n "$theirs" ] || continue
      if [ "$theirs" = "$mine" ]; then same=$((same + 1)); else other=$((other + 1)); fi
    done
    if [ "$other" -gt 0 ]; then
      warn "bloc ${probe} : ${other} noeuds de depart ont un autre bloc que ce noeud (${same} le meme). Le noeud est peut-etre sur une autre branche."
      problems=$((problems + 1))
    elif [ "$same" -gt 0 ]; then
      ok "bloc ${probe} : identique sur ${same} noeuds de depart"
    fi
  fi
fi

if [ "$MODE" = "work" ]; then
  say "Travail pour les mineurs (port ${WORK_PORT})"
  if tcp_open 127.0.0.1 "$WORK_PORT" 3; then
    ok "le port ${WORK_PORT} est ouvert"
  else
    warn "le port ${WORK_PORT} n'est pas ouvert : le noeud n'a peut-etre pas fini de demarrer"
    problems=$((problems + 1))
  fi
  log="$(journalctl -u "$SERVICE_NAME" --since "-24h" --no-pager 2>/dev/null)"
  last="$(printf '%s\n' "$log" | grep -E "External miner connected|No external miner is connected" | tail -n 1)"
  case "$last" in
    *"External miner connected"*) ok "un mineur est connecte : ${last#*\[WORK SERVER\] }" ;;
    *"No external miner"*) note "aucun mineur connecte : le noeud mine lui-meme sur 1 thread" ;;
    *) note "aucun mineur ne s'est connecte dans les dernieres 24 heures" ;;
  esac
  # Les blocs trouves ne sont pas ecrits au journal (le programme ne les affiche
  # que dans sa fenetre) : on les lit dans la chaine, par l'adresse payee.
  paid="$(printf '%s\n' "$last" | grep -o 'CVN_[0-9a-fA-F]\{48\}' | head -n 1)"
  [ -n "$paid" ] || paid="$MINER_ADDRESS"
  if [ -n "$paid" ] && [ -n "${height:-}" ]; then
    coins="$(node_get "/utxos?address=${paid}")"
    heights="$(printf '%s' "$coins" | grep -o 'TX_COINBASE_H[0-9]*' | sed 's/.*_H//' | sort -n)"
    total="$(printf '%s\n' "$heights" | grep -c '[0-9]')"
    floor=$((height - 1920))
    recent="$(printf '%s\n' "$heights" | awk -v f="$floor" '$1 != "" && $1 > f' | wc -l)"
    note "adresse payee : ${paid}"
    note "blocs payes a cette adresse, d'apres la chaine : ${recent} sur les 1 920 derniers blocs (24 heures environ), ${total} en tout"
    if [ "$total" -gt 0 ]; then
      note "les derniers, par hauteur : $(printf '%s\n' "$heights" | tail -n 8 | tr '\n' ' ')"
    fi
    note "(tous les blocs de l'adresse sont comptes, quel que soit le noeud qui les a trouves ; une piece depensee n'est plus comptee)"
    units="$(node_get "/audit?address=${paid}" | json_number balance_units)"
    if [ -n "$units" ]; then
      note "solde : $((units / 100000000)) CVN (pieces d'essai, sans valeur)"
    fi
  fi
fi

if [ "$MODE" = "pool" ]; then
  PPLNS_PORT="$(sed -n 's/^PPLNS_PORT=//p' "$CONF_FILE" | head -n 1)"
  SOLO_PORT="$(sed -n 's/^SOLO_PORT=//p' "$CONF_FILE" | head -n 1)"
  STATS_PORT="$(sed -n 's/^STATS_PORT=//p' "$CONF_FILE" | head -n 1)"
  say "Pool (PPLNS ${PPLNS_PORT:-?}, solo ${SOLO_PORT:-?}, chiffres ${STATS_PORT:-?})"
  if [ -z "$PPLNS_PORT" ] || [ -z "$STATS_PORT" ]; then
    warn "reglages de la pool absents de ${CONF_FILE} : ce noeud est encore regle pour l'ancienne pool. Lance install-pool.sh."
    problems=$((problems + 1))
  else
    if systemctl is-active --quiet cvn-pool; then
      ok "service cvn-pool en marche"
    else
      warn "le service cvn-pool ne tourne pas : les mineurs ne peuvent pas se connecter. Journal : journalctl -u cvn-pool -n 30"
      problems=$((problems + 1))
    fi
    if tcp_open 127.0.0.1 "$WORK_PORT" 3; then ok "port de travail du noeud ${WORK_PORT} ouvert a cette machine"; else warn "port de travail du noeud ${WORK_PORT} ferme : la pool n'a pas de travail a donner"; problems=$((problems + 1)); fi
    stats="$(curl -fsS -m 5 --noproxy '*' "http://127.0.0.1:${STATS_PORT}/pool/stats" 2>/dev/null)"
    if [ -z "$stats" ]; then
      warn "la pool ne donne pas ses chiffres (http://127.0.0.1:${STATS_PORT}/pool/stats)"
      problems=$((problems + 1))
    else
      mode_of() { printf '%s' "$stats" | sed -n 's/.*"'"$1"'":{\([^}]*\)}.*/\1/p'; }
      mode_line() {   # $1 : pplns ou solo ; $2 : nom affiche
        local m; m="$(mode_of "$1")"
        [ -n "$m" ] || return 0
        note "$2 : port $(printf '%s' "$m" | json_number port), $(printf '%s' "$m" | json_number miners) mineur(s), $(printf '%s' "$m" | json_number workers) machine(s), $(printf '%s' "$m" | sed -n 's/.*"hashrate":\([0-9]*\).*/\1/p') H/s"
      }
      ok "xtrapool-covenant $(printf '%s' "$stats" | json_text version), reseau $(printf '%s' "$stats" | json_text network), frais $(printf '%s' "$stats" | sed -n 's/.*"fee_percent":\([0-9.]*\).*/\1/p') %"
      ok "adresse de la pool : $(printf '%s' "$stats" | json_text pool_address)"
      mode_line pplns "PPLNS"
      mode_line solo "Solo "
      note "blocs : $(printf '%s' "$stats" | json_number blocks_pending) en attente, $(printf '%s' "$stats" | json_number blocks_confirmed) confirmes, $(printf '%s' "$stats" | json_number blocks_orphaned) orphelins"
      note "du aux mineurs : $(printf '%s' "$stats" | json_text owed) CVN ; en attente de confirmations : $(printf '%s' "$stats" | json_text pending) ; deja paye : $(printf '%s' "$stats" | json_text paid) ; garde par la pool (frais) : $(printf '%s' "$stats" | json_text kept)"
      paused="$(printf '%s' "$stats" | json_text paused)"
      if [ -n "$paused" ]; then warn "pool en pause : ${paused}"; problems=$((problems + 1)); fi
      if printf '%s' "$stats" | grep -q '"payouts":true'; then
        ok "paiements en route (des $(printf '%s' "$stats" | json_text min_payout) CVN, toutes les $(( $(printf '%s' "$stats" | json_number payout_interval) / 60 )) minutes)"
      else
        warn "paiements PAS en route : la pool a demarre sans sa cle. Relance install-pool.sh."
        problems=$((problems + 1))
      fi
      to_check="$(printf '%s' "$stats" | json_number payments_to_check)"
      if [ -n "$to_check" ] && [ "$to_check" -gt 0 ]; then
        warn "${to_check} paiement(s) a verifier : journalctl -u cvn-pool | grep 'PAYMENT TO CHECK'"
        problems=$((problems + 1))
      fi
    fi
    for port in "$PPLNS_PORT" "$SOLO_PORT"; do
      [ -n "$port" ] && [ "$port" != 0 ] || continue
      if tcp_open 127.0.0.1 "$port" 3; then ok "port des mineurs ${port} ouvert"; else warn "port des mineurs ${port} ferme"; problems=$((problems + 1)); fi
    done
  fi
fi

echo
if [ "$problems" -eq 0 ]; then echo "Rien d'anormal releve."; else echo "${problems} point(s) a regarder ci-dessus."; fi
exit 0
