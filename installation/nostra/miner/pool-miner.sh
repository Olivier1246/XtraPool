#!/bin/sh
# Mines Nostra (N) on XtraPool, on Linux or a Mac.
# Needs Node.js 22 or later, Nostra installed (https://nostra.sh) and the file
# xtrapool-nostra-miner.mjs beside this one. Set your address below, then: sh pool-miner.sh

# Your Nostra address (0x and 64 characters): what the pool pays to.
ADDRESS="0xYOUR_ADDRESS"
# The pool. Port 3349: PPLNS (blocks are shared). Port 3350: solo (the block you find is yours).
POOL="xtrapool.net:3349"
# A name for this computer on the pool. Empty: the computer's own name.
WORKER=""
# Mining threads. Empty: all cores but one.
THREADS=""
# RandomX mode. Empty: fast (2 GB of memory). "--light": 256 MB, about six times slower.
MODE=""

case "$ADDRESS" in
  0x????????????????????????????????????????????????????????????????) ;;
  *) echo "Open pool-miner.sh in a text editor and put your Nostra address (0x and 64 characters) in ADDRESS." >&2; exit 1 ;;
esac
command -v node >/dev/null 2>&1 || { echo "Node.js is not installed (version 22 or later): https://nodejs.org" >&2; exit 1; }
HERE=$(cd -- "$(dirname -- "$0")" && pwd)
set -- --pool "$POOL" --address "$ADDRESS"
[ -n "$WORKER" ] && set -- "$@" --worker "$WORKER"
[ -n "$THREADS" ] && set -- "$@" --threads "$THREADS"
[ -n "$MODE" ] && set -- "$@" "$MODE"
exec node "$HERE/xtrapool-nostra-miner.mjs" "$@"
