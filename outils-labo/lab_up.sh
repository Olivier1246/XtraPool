#!/bin/bash
# Restart the lab services after the sandbox stopped them, WITHOUT wiping the database.
# The regtest chains restart near height 0 (the sandbox kills the nodes without a clean stop).
cd "$(dirname "$0")/.."; R=$PWD
B1="btc/bin/bitcoin-cli -datadir=$R/btcdata"; B2="btc/bin/bitcoin-cli -datadir=$R/btcdata2"
L1="ltc/bin/litecoin-cli -datadir=$R/ltcdata"; L2="ltc/bin/litecoin-cli -datadir=$R/ltcdata2"
D1="doge/bin/dogecoin-cli -datadir=$R/dogedata"
pg_ctlcluster 16 main start 2>/dev/null
pgrep -x bitcoind >/dev/null || { btc/bin/bitcoind -datadir=$R/btcdata >/dev/null 2>&1; btc/bin/bitcoind -datadir=$R/btcdata2 >/dev/null 2>&1; }
pgrep -x litecoind >/dev/null || { ltc/bin/litecoind -datadir=$R/ltcdata >/dev/null 2>&1; ltc/bin/litecoind -datadir=$R/ltcdata2 >/dev/null 2>&1; }
pgrep -x dogecoind >/dev/null || { doge/bin/dogecoind -datadir=$R/dogedata >/dev/null 2>&1; doge/bin/dogecoind -datadir=$R/dogedata2 >/dev/null 2>&1; }
sleep 14
$B1 loadwallet pool >/dev/null 2>&1; $B2 loadwallet miners >/dev/null 2>&1; $L1 loadwallet pool >/dev/null 2>&1; $L2 loadwallet miners >/dev/null 2>&1
. ./addrs.all.env
[ "$($B1 getblockcount)" -ge 1 ] || $B1 generatetoaddress 1 "$POOL" >/dev/null
[ "$($L1 getblockcount)" -ge 2 ] || $L1 generatetoaddress 2 "$LPOOL" >/dev/null
[ "$($D1 getblockcount)" -ge 30 ] || $D1 generatetoaddress 30 "$DPOOL" >/dev/null
echo "hauteurs: btc $($B1 getblockcount) ltc $($L1 getblockcount) doge $($D1 getblockcount) | pairs $($B1 getconnectioncount)/$($L1 getconnectioncount)/$($D1 getconnectioncount)"
