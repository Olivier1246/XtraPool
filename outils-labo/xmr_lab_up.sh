#!/bin/bash
# Lab only: a Monero regtest node (current consensus rules after a few blocks, fixed
# difficulty), the lab relay that makes Miningcore accept it (see xmr_relay.py), and the
# wallet service of the pool. Started without login: Miningcore cannot authenticate to
# these programs.
#   node 28081 (real answers) · relay 28091 (what Miningcore is given) · pool wallet 28082
R=/home/claude/pool/xmr; L=/home/claude/pool/logs; T=/home/claude/pool/tools; mkdir -p "$R/regtest" "$R/rw-pool" "$R/rw-others" "$L"
q() { curl -s --noproxy '*' "http://127.0.0.1:$1/json_rpc" -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":\"0\",\"method\":\"$2\",\"params\":${3:-{\}}}"; }
field() { python3 -c "import json,sys; r=json.load(sys.stdin).get('result',{}); print(r.get('$1',''))"; }
pgrep -x monerod >/dev/null || (nohup monerod --regtest --offline --fixed-difficulty "${XMR_DIFF:-12}" --no-igd --no-zmq --non-interactive \
  --data-dir "$R/regtest" --p2p-bind-ip 127.0.0.1 --p2p-bind-port 28080 --rpc-bind-ip 127.0.0.1 --rpc-bind-port 28081 \
  --log-file "$L/monerod.log" --log-level 0 >/dev/null 2>&1 &)
pgrep -f 'xmr_relay.py 28091' >/dev/null || (nohup python3 "$T/xmr_relay.py" 28091 28081 >/dev/null 2>&1 &)
wallet() { # port, directory
  pgrep -f "monero-wallet-rpc.*--rpc-bind-port $1" >/dev/null || (nohup monero-wallet-rpc --daemon-address 127.0.0.1:28081 --trusted-daemon \
    --allow-mismatched-daemon-version --rpc-bind-ip 127.0.0.1 --rpc-bind-port "$1" --wallet-dir "$2" --disable-rpc-login \
    --non-interactive --log-file "$L/monero-wallet-rpc-$1.log" --log-level 0 >/dev/null 2>&1 &)
}
wallet 28082 "$R/rw-pool"; wallet 28093 "$R/rw-others"
for _ in $(seq 1 40); do q 28082 get_version 2>/dev/null | grep -q version && q 28093 get_version 2>/dev/null | grep -q version && break; sleep 1; done
open() { # port, wallet name: open it, creating it the first time
  q "$1" open_wallet "{\"filename\":\"$2\",\"password\":\"\"}" | grep -q '"error"' && \
    q "$1" create_wallet "{\"filename\":\"$2\",\"password\":\"\",\"language\":\"English\"}" >/dev/null
  q "$1" get_address '{"account_index":0}' | field address
}
if [ ! -s "$R/addrs.regtest.env" ]; then
  { echo "XMR_MINER1=$(open 28093 miner1)"; echo "XMR_FEES=$(open 28093 fees)"; echo "XMR_OTHER=$(open 28093 other)"; echo "XMR_POOL=$(open 28082 pool)"; } > "$R/addrs.regtest.env"
else
  open 28082 pool >/dev/null
fi
. "$R/addrs.regtest.env"
# the first blocks only walk through the old consensus versions; 80 puts the chain on the current one
[ "$(q 28081 get_info | field height)" -ge 80 ] || q 28081 generateblocks "{\"amount_of_blocks\":80,\"wallet_address\":\"$XMR_OTHER\"}" >/dev/null
echo "monerod: réseau $(q 28081 get_info | field nettype), hauteur $(q 28081 get_info | field height), difficulté $(q 28081 get_info | field difficulty) | par le relais: réseau $(q 28091 get_info | field nettype)"
echo "portefeuille de la pool: $(q 28082 get_address '{"account_index":0}' | field address | cut -c1-24)…"
