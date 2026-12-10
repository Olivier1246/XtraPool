#!/bin/bash
# Lab helper: Zcash add form with overrides (key=value replaces the default of the same key).
cd /home/claude/pool; . ./zec.addrs.env
RPW=$(grep ^rpcpassword zec/data/zcash.conf | cut -d= -f2)
declare -A F=([coin]=zcash [host]=127.0.0.1 [port]=18232 [user]=poolrpc [password]=$RPW [address]=$ZEC_POOL [shielded_address]=$ZEC_Z [fee_percent]=1 [fee_address]=$ZEC_FEE [listen]='*' [solo]=on [solo_port]=3192 [solo_diff]=0.1 [solo_mindiff]=0.01 [solo_minpay]=0.01 [pplns]=on [pplns_port]=3193 [pplns_diff]=0.1 [pplns_mindiff]=0.01 [pplns_minpay]=0.01 [pplns_factor]=2)
for kv in "$@"; do F[${kv%%=*}]=${kv#*=}; done
ARGS=(); for k in "${!F[@]}"; do ARGS+=("$k=${F[$k]}"); done
bash tools/admin_add_coin.sh "${ARGS[@]}" 2>&1 | cut -c1-${CUT:-700}; echo
