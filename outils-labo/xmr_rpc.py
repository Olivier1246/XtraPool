#!/usr/bin/env python3
"""Lab: one JSON-RPC call to a Monero node or wallet service. Usage: xmr_rpc.py PORT METHOD [JSON_PARAMS]"""
import json, sys, urllib.request
port, method = sys.argv[1], sys.argv[2]
params = json.loads(sys.argv[3]) if len(sys.argv) > 3 else {}
body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": method, "params": params}).encode()
request = urllib.request.Request(f"http://127.0.0.1:{port}/json_rpc", data=body, headers={"Content-Type": "application/json"})
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
print(json.dumps(json.load(opener.open(request, timeout=120))))
