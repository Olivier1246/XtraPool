#!/usr/bin/env python3
"""Lab miner for a Monero-family pool (RandomX), stratum as spoken by xmrig.

Usage: xmr_miner.py HOST PORT LOGIN SHARES [WORKER]
Stops after SHARES accepted shares. Hashes with the system RandomX library (light mode).
"""
import ctypes, json, socket, struct, sys, time

HOST, PORT, LOGIN, WANTED = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
WORKER = sys.argv[5] if len(sys.argv) > 5 else "rig1"
rx = ctypes.CDLL("librandomx.so.0")
rx.randomx_get_flags.restype = ctypes.c_int
rx.randomx_alloc_cache.restype = ctypes.c_void_p; rx.randomx_alloc_cache.argtypes = [ctypes.c_int]
rx.randomx_init_cache.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
rx.randomx_create_vm.restype = ctypes.c_void_p; rx.randomx_create_vm.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p]
rx.randomx_calculate_hash.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p]
FLAGS = rx.randomx_get_flags()
vms = {}
def vm_for(seed_hex):
    if seed_hex not in vms:
        cache = rx.randomx_alloc_cache(FLAGS); key = bytes.fromhex(seed_hex)
        rx.randomx_init_cache(cache, key, len(key))
        vms[seed_hex] = rx.randomx_create_vm(FLAGS, cache, None)
    return vms[seed_hex]

sock = socket.create_connection((HOST, PORT), timeout=30); buf = b""
def send(obj): sock.sendall((json.dumps(obj) + "\n").encode())
def read():
    global buf
    while b"\n" not in buf:
        chunk = sock.recv(65536)
        if not chunk: raise SystemExit("connexion fermée par la pool")
        buf += chunk
    line, buf = buf.split(b"\n", 1)
    return json.loads(line)

send({"id": 1, "jsonrpc": "2.0", "method": "login", "params": {"login": f"{LOGIN}.{WORKER}", "pass": "x", "agent": "xtrapool-lab/1.0"}})
reply = read()
if reply.get("error"): raise SystemExit(f"login refusé: {reply['error']}")
session, job = reply["result"]["id"], reply["result"]["job"]
accepted = rejected = hashes = 0; nonce = 0; next_id = 2; started = time.time(); pending = {}
out = ctypes.create_string_buffer(32)
while accepted < WANTED:
    blob = bytearray.fromhex(job["blob"])
    target = struct.unpack("<I", bytes.fromhex(job["target"]))[0]
    difficulty = 0xFFFFFFFF // target
    vm = vm_for(job["seed_hash"])
    sock.settimeout(0.0)
    try:
        chunk = sock.recv(65536)
        if chunk: buf += chunk
    except BlockingIOError:
        pass
    sock.settimeout(30)
    new_job = False
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1); msg = json.loads(line)
        if msg.get("method") == "job": job = msg["params"]; new_job = True
        elif msg.get("id") in pending:
            pending.pop(msg["id"])
            if msg.get("error"): rejected += 1; print("part refusée:", msg["error"], flush=True)
            else: accepted += 1
    if new_job: continue
    nonce += 1; hashes += 1
    blob[39:43] = struct.pack("<I", nonce)
    rx.randomx_calculate_hash(vm, bytes(blob), len(blob), out)
    value = int.from_bytes(out.raw, "little")
    if value == 0 or (2**256 - 1) // value >= difficulty:
        send({"id": next_id, "jsonrpc": "2.0", "method": "submit", "params": {"id": session, "job_id": job["job_id"], "nonce": struct.pack("<I", nonce).hex(), "result": out.raw.hex()}})
        pending[next_id] = True; next_id += 1
        time.sleep(0.05)
elapsed = time.time() - started
print(f"{accepted} part(s) acceptée(s), {rejected} refusée(s), {hashes} hachages en {elapsed:.1f} s ({hashes/elapsed:.0f} H/s), difficulté des parts {difficulty}, hauteur {job.get('height')}")
