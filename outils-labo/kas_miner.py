#!/usr/bin/env python3
"""Lab test miner for Miningcore's Kaspa stratum (kHeavyHash, plain Kaspa only).

Usage: kas_miner.py HOST PORT ADDRESS[.WORKER] SHARES
The proof of work is computed here from the public algorithm (cSHAKE256 "ProofOfWorkHash",
64x64 matrix from xoshiro256++, cSHAKE256 "HeavyHash"); nothing of Miningcore is used.
"""
import json, os, select, socket, struct, sys, time
import numpy as np
from Crypto.Hash import cSHAKE256

M64 = (1 << 64) - 1
DIFF1B = int("00ffff" + "00" * 29, 16)

def cshake(data, custom):
    return cSHAKE256.new(data=data, custom=custom).read(32)

def rotl(v, n):
    return ((v << n) | (v >> (64 - n))) & M64

class Xoshiro:
    def __init__(self, seed):
        self.s = list(struct.unpack("<4Q", seed))
    def next(self):
        s = self.s
        result = (rotl((s[0] + s[3]) & M64, 23) + s[0]) & M64
        t = (s[1] << 17) & M64
        s[2] ^= s[0]; s[3] ^= s[1]; s[1] ^= s[2]; s[0] ^= s[3]
        s[2] ^= t
        s[3] = rotl(s[3], 45)
        return result

def rank(matrix):
    b = [[float(v) for v in row] for row in matrix]
    eps = 1e-9
    r = 0
    selected = [False] * 64
    for i in range(64):
        j = 0
        while j < 64 and (selected[j] or abs(b[j][i]) <= eps):
            j += 1
        if j != 64:
            r += 1
            selected[j] = True
            pivot = b[j][i]
            for p in range(i + 1, 64):
                b[j][p] /= pivot
            for k in range(64):
                if k != j and abs(b[k][i]) > eps:
                    f = b[k][i]
                    for p in range(i + 1, 64):
                        b[k][p] -= b[j][p] * f
    return r

def gen_matrix(pre_pow):
    gen = Xoshiro(pre_pow)
    while True:
        m = [[0] * 64 for _ in range(64)]
        for i in range(64):
            for j in range(0, 64, 16):
                val = gen.next()
                for shift in range(16):
                    m[i][j + shift] = (val >> (4 * shift)) & 0x0F
        if rank(m) == 64:
            return np.array(m, dtype=np.uint32)

def pow_hash(pre_pow, timestamp, nonce, matrix):
    h1 = cshake(pre_pow + struct.pack("<Q", timestamp) + bytes(32) + struct.pack("<Q", nonce), b"ProofOfWorkHash")
    vec = np.empty(64, dtype=np.uint32)
    d = np.frombuffer(h1, dtype=np.uint8)
    vec[0::2] = d >> 4
    vec[1::2] = d & 0x0F
    prod = ((matrix @ vec) & 0xFFFF) >> 10
    mixed = bytes(int(d[i]) ^ (((int(prod[2 * i]) << 4) & 0xFF) | (int(prod[2 * i + 1]) & 0xFF)) for i in range(32))
    return cshake(mixed, b"HeavyHash")

def main():
    host, port, user, wanted = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
    debug = os.environ.get("MINER_DEBUG") == "1"
    s = socket.create_connection((host, port), timeout=30)
    buf = bytearray()
    def send(obj):
        s.sendall((json.dumps(obj) + "\n").encode())
    state = {"extranonce": "", "diff": None, "job": None}
    def handle(line):
        msg = json.loads(line)
        if debug:
            print("<", line.decode().strip()[:200], file=sys.stderr)
        method = msg.get("method")
        if method == "set_extranonce":
            state["extranonce"] = msg["params"][0]
        elif method == "mining.set_difficulty":
            state["diff"] = float(msg["params"][0])
        elif method == "mining.notify":
            p = msg["params"]
            state["job"] = (p[0], struct.pack("<4Q", *[int(x) for x in p[1]]), int(p[2]))
        return msg
    def pump(until=None, wait=30.0):
        """Reads what the pool sent. With `until`, waits for the reply carrying that id."""
        deadline = time.time() + wait
        while True:
            while b"\n" in buf:
                line, _, rest = bytes(buf).partition(b"\n")
                del buf[:len(line) + 1]
                msg = handle(line)
                if until is not None and msg.get("id") == until:
                    return msg
            remaining = deadline - time.time()
            if remaining <= 0:
                if until is not None:
                    raise SystemExit("no reply from the pool")
                return None
            ready, _, _ = select.select([s], [], [], remaining)
            if not ready:
                continue
            data = s.recv(65536)
            if not data:
                raise SystemExit("connection closed by the pool")
            buf.extend(data)
    send({"id": 1, "method": "mining.subscribe", "params": ["xtrapool-lab/1.0"]})
    pump(until=1)
    send({"id": 2, "method": "mining.authorize", "params": [user, "x"]})
    auth = pump(until=2)
    if auth.get("result") is not True:
        raise SystemExit(f"authorize refused: {auth}")
    while state["job"] is None or state["diff"] is None:
        pump(wait=2)
    print(f"extranonce={state['extranonce']} difficulty={state['diff']}")
    accepted = rejected = 0
    next_id = 10
    matrices = {}
    counter = int.from_bytes(os.urandom(4), "big")
    hashes = 0
    start = time.time()
    while accepted + rejected < wanted:
        pump(wait=0.001)
        job_id, pre_pow, ts = state["job"]
        if pre_pow not in matrices:
            matrices.clear()
            matrices[pre_pow] = gen_matrix(pre_pow)
        matrix = matrices[pre_pow]
        target_value = DIFF1B / state["diff"]
        found = None
        for _ in range(400):
            counter = (counter + 1) & 0xFFFFFFFFFFFF
            en = state["extranonce"]
            nonce_hex = en + format(counter, "x").rjust(16 - len(en), "0")
            nonce = int(nonce_hex, 16)
            h = pow_hash(pre_pow, ts, nonce, matrix)
            hashes += 1
            if int.from_bytes(h, "little") <= target_value:
                found = nonce_hex
                break
        if not found:
            continue
        send({"id": next_id, "method": "mining.submit", "params": [user, job_id, found]})
        reply = pump(until=next_id)
        next_id += 1
        if reply.get("result") is True:
            accepted += 1
        else:
            rejected += 1
            print("rejected:", reply.get("error"))
    print(f"shares accepted={accepted} rejected={rejected} hashes={hashes} in {time.time() - start:.1f}s")

if __name__ == "__main__":
    main()
