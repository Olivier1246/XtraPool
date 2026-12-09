#!/bin/bash
# Lab: posts the "add a coin" form for Kaspa with the lab's values; arguments override
# fields (field=value). Needs a session (tools/admin_login.sh).
. /home/claude/pool/kas.addrs.env
declare -A F=( [coin]=kaspa [host]=127.0.0.1 [port]=16510 [wallet_host]=127.0.0.1 [wallet_port]=8082
  [wallet_password]="$(cat /home/claude/pool/kas/wallet/pool.pw)" [node_service]=protowire.RPC
  [wallet_service]=kaspawalletd.kaspawalletd [address]="$KAS_POOL" [fee_percent]=1 [fee_address]="$KAS_FEE"
  [listen]=127.0.0.1 [solo]=on [solo_port]=3172 [solo_diff]=4 [solo_mindiff]=2 [solo_minpay]=1
  [pplns]=on [pplns_port]=3182 [pplns_diff]=4 [pplns_mindiff]=2 [pplns_minpay]=1 [pplns_factor]=0.5 )
for kv in "$@"; do k=${kv%%=*}; v=${kv#*=}; if [ "$v" = "-" ]; then unset "F[$k]"; else F[$k]=$v; fi; done
ARGS=(); for k in "${!F[@]}"; do ARGS+=("$k=${F[$k]}"); done
bash /home/claude/pool/tools/admin_add_coin.sh "${ARGS[@]}" | sed 's/Ajouter une monnaie | Retour | //' | cut -c1-${TEXT_MAX:-330}
