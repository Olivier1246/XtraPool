#!/bin/bash
# Lab only: everything back up after the sandbox stopped the processes.
cd /home/claude/pool
bash tools/lab_up.sh | tail -1
bash tools/xmr_lab_up.sh
bash tools/rvn_lab_up.sh > /dev/null 2>&1
bash tools/kas_lab_up.sh | tail -1
[ -x zec/bin/zcashd ] && bash tools/zec_lab_up.sh | tail -1
LAB_DB=${LAB_DB:-xtrapool_fresh2} bash tools/lab_release_marker.sh >/dev/null 2>&1
sudo -n /home/claude/pool/tools/mc_restart_prodlike.sh
pgrep -x nginx >/dev/null || nginx
bash tools/admin_lab_start.sh | tail -1
for _ in $(seq 1 40); do curl -s --noproxy '*' http://127.0.0.1:4000/api/pools >/dev/null 2>&1 && break; sleep 1; done
echo "pools servies: $(curl -s --noproxy '*' http://127.0.0.1:4000/api/pools | python3 -c "import json,sys; print([p['id'] for p in json.load(sys.stdin)['pools']])" 2>/dev/null)"
