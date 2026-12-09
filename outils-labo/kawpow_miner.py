#!/usr/bin/env python3
"""Lab test miner for a KawPow (progpow family) pool: Ravencoin-style stratum.

Usage: kawpow_miner.py HOST PORT USER SHARES [EPOCH_LENGTH]
Hashes with Miningcore's own native library (MINER_LIB, default /opt/miningcore/libkawpow.so),
light evaluation: slow, meant for the tiny difficulties of a private test chain.
Prints one JSON line: accepted, rejected (with the pool's reasons), hashes.
"""
import ctypes, json, os, socket, sys, time

host, port, user, wanted = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
epoch_length = int(sys.argv[5]) if len(sys.argv) > 5 else 7500   # Ravencoin (Miningcore: RavencoinConstants.EpochLength)

class Hash256(ctypes.Structure):
    _fields_ = [("bytes", ctypes.c_ubyte * 32)]
class Result(ctypes.Structure):
    _fields_ = [("final", Hash256), ("mix", Hash256)]
lib = ctypes.CDLL(os.environ.get("MINER_LIB", "/opt/miningcore/libkawpow.so"))
lib.ethash_create_epoch_context.restype = ctypes.c_void_p
lib.ethash_create_epoch_context.argtypes = [ctypes.c_int]
lib.hash.restype = Result
lib.hash.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(Hash256), ctypes.c_uint64]
contexts = {}
def kawpow(height, header_hex, nonce):
    epoch = height // epoch_length
    if epoch not in contexts:
        contexts[epoch] = lib.ethash_create_epoch_context(epoch)
    header = Hash256((ctypes.c_ubyte * 32)(*bytes.fromhex(header_hex)))
    r = lib.hash(contexts[epoch], height, ctypes.byref(header), nonce)
    return bytes(r.final.bytes), bytes(r.mix.bytes)

sock = socket.create_connection((host, port), timeout=30)
buf = b""
def send(obj): sock.sendall((json.dumps(obj) + "\n").encode())
def read(timeout=30):
    global buf
    sock.settimeout(timeout)
    while b"\n" not in buf:
        chunk = sock.recv(65536)
        if not chunk: raise SystemExit("connection closed by the pool")
        buf += chunk
    line, buf = buf.split(b"\n", 1)
    return json.loads(line)

job, target, extranonce, replies = None, None, "", {}
def handle(msg):
    global job, target
    if msg.get("method") == "mining.set_target": target = int(msg["params"][0], 16)
    elif msg.get("method") == "mining.notify":
        p = msg["params"]; job = {"id": p[0], "header": p[1], "seed": p[2], "height": p[5]}
        target = int(p[3], 16)
    elif msg.get("id") is not None: replies[msg["id"]] = msg

send({"id": 1, "method": "mining.subscribe", "params": ["lab-kawpow/1.0"]})
while 1 not in replies: handle(read())
extranonce = replies[1]["result"][1] if isinstance(replies[1].get("result"), list) and len(replies[1]["result"]) > 1 else ""
send({"id": 2, "method": "mining.authorize", "params": [user, "x"]})
while 2 not in replies or job is None: handle(read())
if os.environ.get("MINER_DEBUG"): print("subscribe:", replies[1], "authorize:", replies[2], "job:", job, "target:", hex(target), file=sys.stderr)

accepted, rejected, hashes, next_id, used = 0, [], 0, 10, set()
counter = int.from_bytes(os.urandom(4), "big")
t0 = time.time()
while accepted + len(rejected) < wanted + 20 and accepted < wanted:
    # One share per job.
    while job["id"] in used: handle(read(60))
    current = job
    prefix = int(extranonce, 16) << (64 - 4 * len(extranonce)) if extranonce else 0
    while True:
        counter = (counter + 1) & ((1 << (64 - 4 * len(extranonce))) - 1)
        nonce = prefix | counter
        final, mix = kawpow(current["height"], current["header"], nonce)
        hashes += 1
        if int.from_bytes(final, "big") <= target: break
    used.add(current["id"])
    send({"id": next_id, "method": "mining.submit", "params": [user, current["id"], "0x%016x" % nonce, "0x" + current["header"], "0x" + mix.hex()]})
    while next_id not in replies: handle(read())
    r = replies[next_id]
    if r.get("result") is True: accepted += 1
    else: rejected.append(r.get("error"))
    next_id += 1
print(json.dumps({"accepted": accepted, "rejected": rejected, "hashes": hashes, "seconds": round(time.time() - t0, 1), "height": job["height"]}))
