#!/bin/bash
# Reset the regtest lab: fresh Bitcoin / Litecoin / Dogecoin chains, fresh
# Miningcore database, fresh addresses. Lab use only (throwaway passwords,
# everything bound to 127.0.0.1). Run from the lab root directory.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

B1="btc/bin/bitcoin-cli -datadir=$ROOT/btcdata";   B2="btc/bin/bitcoin-cli -datadir=$ROOT/btcdata2"
L1="ltc/bin/litecoin-cli -datadir=$ROOT/ltcdata";  L2="ltc/bin/litecoin-cli -datadir=$ROOT/ltcdata2"
D1="doge/bin/dogecoin-cli -datadir=$ROOT/dogedata"; D2="doge/bin/dogecoin-cli -datadir=$ROOT/dogedata2"

echo "== stop"
pkill -f build4/Miningcore 2>/dev/null || true
for cli in "$B1" "$B2" "$L1" "$L2" "$D1" "$D2"; do $cli stop >/dev/null 2>&1 || true; done
sleep 6
pkill -f 'bitcoind|litecoind|dogecoind' 2>/dev/null || true
sleep 1
rm -rf btcdata/regtest btcdata2/regtest ltcdata/regtest ltcdata2/regtest dogedata/regtest dogedata2/regtest

echo "== nodes"
btc/bin/bitcoind  -datadir="$ROOT/btcdata"  >/dev/null; btc/bin/bitcoind  -datadir="$ROOT/btcdata2"  >/dev/null
ltc/bin/litecoind -datadir="$ROOT/ltcdata"  >/dev/null; ltc/bin/litecoind -datadir="$ROOT/ltcdata2"  >/dev/null
doge/bin/dogecoind -datadir="$ROOT/dogedata" >/dev/null; doge/bin/dogecoind -datadir="$ROOT/dogedata2" >/dev/null
sleep 12

echo "== wallets and addresses"
$B1 createwallet pool >/dev/null; $B2 createwallet miners >/dev/null
$L1 createwallet pool >/dev/null; $L2 createwallet miners >/dev/null
{
  echo "POOL=$($B1 getnewaddress pool bech32)";  echo "FEE=$($B1 getnewaddress fee bech32)"
  echo "M1=$($B2 getnewaddress m1 bech32)"; echo "M2=$($B2 getnewaddress m2 bech32)"; echo "M3=$($B2 getnewaddress m3 bech32)"
  echo "LPOOL=$($L1 getnewaddress pool bech32)"; echo "LFEE=$($L1 getnewaddress fee bech32)"
  echo "LM1=$($L2 getnewaddress m1 bech32)"; echo "LM2=$($L2 getnewaddress m2 bech32)"; echo "LM3=$($L2 getnewaddress m3 bech32)"
  # Dogecoin Core 1.14: no account name, so funds stay in the default account Miningcore pays from.
  echo "DPOOL=$($D1 getnewaddress)"; echo "DFEE=$($D1 getnewaddress)"
  echo "DM1=$($D2 getnewaddress)"; echo "DM2=$($D2 getnewaddress)"; echo "DM3=$($D2 getnewaddress)"
} > addrs.all.env
. ./addrs.all.env
$B1 generatetoaddress 1 "$POOL" >/dev/null
$L1 generatetoaddress 2 "$LPOOL" >/dev/null
$D1 generatetoaddress 30 "$DPOOL" >/dev/null

echo "== database"
pg_ctlcluster 16 main start 2>/dev/null || true
S=mc4/src/Miningcore/Persistence/Postgres/Scripts
cp "$S/add_wallet_payout_control.sql" /tmp/awpc.sql && chmod 644 /tmp/awpc.sql
su postgres -c "psql -X -q -v ON_ERROR_STOP=1 -c 'DROP DATABASE IF EXISTS miningcore;' -c 'CREATE DATABASE miningcore OWNER miningcore;'"
su postgres -c "psql -X -q -v ON_ERROR_STOP=1 -d miningcore --single-transaction -f -" < "$S/createdb.sql" >/dev/null 2>&1
su postgres -c "psql -X -q -v ON_ERROR_STOP=1 -d miningcore -c \"SELECT set_config('miningcore.wallet_control_app_role','miningcore',false);\" -f /tmp/awpc.sql" >/dev/null
su postgres -c "psql -X -q -A -t -d miningcore -c \"SELECT miningcore_payout_control.set_paused(false, 1, 'LAB regtest resume');\"" >/dev/null

echo "== ready: btc $($B1 getblockcount) ltc $($L1 getblockcount) doge $($D1 getblockcount) | peers $($B1 getconnectioncount)/$($L1 getconnectioncount)/$($D1 getconnectioncount)"
