#!/usr/bin/env python3
"""Build the Miningcore lab configuration from a per-coin state file.

Usage: make_config.py ADDRS_ENV COIN_STATE_JSON OUTPUT_CONFIG_JSON

COIN_STATE_JSON maps each coin to one of three states:

  "on"     mining open: pools enabled, Stratum ports bound
  "drain"  mining stopped, payouts still running: pools enabled, Stratum closed
  "off"    coin fully disabled: pools disabled (no Stratum, no payouts)

This is the lab prototype of the rule the administration interface will apply
when a coin is ticked or unticked. Lab passwords only: never reuse them.
"""
import json
import sys

VALID = {"on", "drain", "off"}

# coin -> list of (pool id, payout scheme, stratum port)
POOLS = {
    "bitcoin": [("btc-solo", "SOLO", 3032), ("btc-pplns", "PPLNS", 3042)],
    "litecoin": [("ltc-solo", "SOLO", 3052), ("ltc-pplns", "PPLNS", 3062)],
    "dogecoin": [("doge-solo", "SOLO", 3072), ("doge-pplns", "PPLNS", 3082)],
}
DAEMONS = {
    "bitcoin": {"host": "127.0.0.1", "port": 18443, "user": "poolrpc",
                "password": "test-only-regtest-rpc",
                "zmqBlockNotifySocket": "tcp://127.0.0.1:28332"},
    "litecoin": {"host": "127.0.0.1", "port": 19443, "user": "ltcrpc",
                 "password": "test-only-regtest-ltc"},
    "dogecoin": {"host": "127.0.0.1", "port": 18532, "user": "dogerpc",
                 "password": "test-only-regtest-doge"},
}
# Litecoin pool -> Dogecoin pool fed by merged mining
MERGED = {"ltc-solo": "doge-solo", "ltc-pplns": "doge-pplns"}


def load_env(path):
    out = {}
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if line and "=" in line:
            key, value = line.split("=", 1)
            out[key] = value
    return out


def build(addrs, state):
    for coin in POOLS:
        if state.get(coin) not in VALID:
            raise SystemExit(f"state for {coin!r} must be one of {sorted(VALID)}")

    address = {"bitcoin": (addrs["POOL"], addrs["FEE"]),
               "litecoin": (addrs["LPOOL"], addrs["LFEE"]),
               "dogecoin": (addrs["DPOOL"], addrs["DFEE"])}
    pools = []
    for coin, entries in POOLS.items():
        coin_state = state[coin]
        for pool_id, scheme, port in entries:
            # Dogecoin never has its own Stratum: it is fed by the Litecoin pools.
            stratum = coin_state == "on" and coin != "dogecoin"
            difficulty = 0.000001 if coin == "bitcoin" else 0.001
            # Direct Bitcoin SOLO pays miners inside the block itself: the pool owes
            # nothing afterwards, and Miningcore refuses to start such a pool without
            # Stratum. For this pool "drain" is therefore the same as "off".
            direct_solo = pool_id == "btc-solo"
            enabled = coin_state == "on" if direct_solo else coin_state != "off"
            pool = {
                "id": pool_id,
                "enabled": enabled,
                "coin": coin,
                "address": address[coin][0],
                "rewardRecipients": [{"address": address[coin][1], "percentage": 1}],
                "enableInternalStratum": stratum,
                "blockRefreshInterval": 1000,
                "jobRebroadcastTimeout": 10,
                "clientConnectionTimeout": 600,
                "ports": {str(port): {"name": pool_id.upper(),
                                      "listenAddress": "127.0.0.1",
                                      "difficulty": difficulty}},
                "daemons": [dict(DAEMONS[coin])],
                "banning": {"enabled": False},
                "paymentProcessing": {
                    "enabled": True,
                    "minimumPayment": 1.0 if coin == "dogecoin" else 0.001,
                    "payoutScheme": scheme,
                },
            }
            if scheme == "PPLNS":
                pool["paymentProcessing"]["payoutSchemeConfig"] = {"factor": 30.0}
            if pool_id == "btc-solo":
                pool["soloCoinbasePayout"] = True
            if pool_id == "btc-pplns":
                pool.update({"addressType": "BechSegwit", "bechPrefix": "bcrt"})
            if coin == "litecoin":
                pool.update({"addressType": "Litecoin", "bechPrefix": "rltc"})
                # Merged mining only while both coins are open for mining.
                if state["litecoin"] == "on" and state["dogecoin"] == "on":
                    pool["mergedMining"] = {
                        "enabled": True,
                        "auxPoolId": MERGED[pool_id],
                        "addressParameter": "doge",
                        "requireAuxAddress": True,
                        "auxiliaryTemplatePollTimeoutMs": 500,
                    }
            pools.append(pool)

    return {
        "clusterName": "regtest-lab-multicoin",
        "logging": {"level": "info", "enableConsoleLog": True,
                    "enableConsoleColors": False, "logFile": "miningcore.log",
                    "logBaseDirectory": "/home/claude/pool/run/logs",
                    "perPoolLogFile": False},
        "banning": {"manager": "Integrated", "banOnJunkReceive": False,
                    "banOnInvalidShares": False},
        "api": {"enabled": True, "listenAddress": "127.0.0.1", "port": 4000,
                "adminPort": 4001, "metricsPort": 4002,
                "adminIpWhitelist": ["127.0.0.1"],
                "metricsIpWhitelist": ["127.0.0.1"],
                "rateLimiting": {"disabled": True}},
        "persistence": {"postgres": {"host": "127.0.0.1", "port": 5432,
                                     "user": "miningcore",
                                     "password": "test-only-regtest-pw",
                                     "database": "miningcore"}},
        "paymentProcessing": {"enabled": True, "interval": 30,
                              "coinbaseString": "RegtestLab"},
        "shareRecoveryFile": "/home/claude/pool/run/recovered-shares.txt",
        "pools": pools,
    }


def main():
    addrs_path, state_path, out_path = sys.argv[1:4]
    state = json.load(open(state_path, encoding="utf-8"))
    config = build(load_env(addrs_path), state)
    with open(out_path, "w", encoding="utf-8") as handle:
        json.dump(config, handle, indent=2)
    print(json.dumps({p["id"]: ("off" if not p["enabled"] else
                                "stratum" if p["enableInternalStratum"] else
                                "payouts-only") + ("+merged" if "mergedMining" in p else "")
                      for p in config["pools"]}))


if __name__ == "__main__":
    main()
