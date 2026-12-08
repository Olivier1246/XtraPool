#!/bin/bash
# LAB ONLY: answer the fork's payout-ownership recovery assistant after a stop caused by the
# test itself. On a real pool the operator must do the checks the assistant asks for
# (previous process stopped, wallet history reconciled) before typing these answers.
# LAB_DB: database of the running configuration (default: miningcore).
cd "$(dirname "$0")/.."
TOKEN=$(su postgres -c "psql -tA -d ${LAB_DB:-miningcore} -c 'select owner_id from payout_manager_ownership where released is null'")
[ -n "$TOKEN" ] || { echo "aucune marque à lever"; exit 0; }
echo "paiements enregistrés depuis la prise de la marque: $(su postgres -c "psql -tA -d ${LAB_DB:-miningcore} -c 'select count(*) from payment_batches b, payout_manager_ownership o where o.released is null and b.created > o.acquired'" 2>&1 | tail -1)"
python3 tools/pty_drive.py 90 "3|STOPPED|CHECKED|${1:-LAB test}|RELEASE $TOKEN" -- bash tools/mc_fg.sh --recover-payout-ownership 2>&1 | grep -E '^Released|^Recovery completed|^EXIT' | cut -c1-120
