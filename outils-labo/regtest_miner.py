#!/usr/bin/env python3
"""Minimal Stratum V1 test miner, SHA-256d or Scrypt (regtest / lab use only).

Usage: regtest_miner.py HOST PORT USERNAME SHARES [PAUSE_SECONDS]

Environment:
  MINER_ALGO      sha256d (default), scrypt (Litecoin / Dogecoin family), or quark, c11,
                  nist5, x15 hashed by Miningcore's native library (MINER_LIB, default
                  /opt/miningcore/libmultihash.so; MINER_MULTIPLIER, default 1)
  MINER_PASSWORD  Stratum password (default "x"); for Litecoin + Dogecoin
                  merged mining use "doge=DOGE_ADDRESS"

Submits SHARES accepted shares, one per job, then exits with a JSON summary.
It is deliberately slow and single-threaded: it exists to exercise a pool's
share, block and payout accounting on a private regtest chain, nothing else.
"""
import hashlib
import json
import os
import socket
import struct
import sys
import time

DIFF1 = 0x00000000FFFF0000000000000000000000000000000000000000000000000000


def sha256d(data: bytes) -> bytes:
    return hashlib.sha256(hashlib.sha256(data).digest()).digest()


def scrypt_pow(header: bytes) -> bytes:
    return hashlib.scrypt(header, salt=header, n=1024, r=1, p=1, dklen=32)


def swap_words(data: bytes) -> bytes:
    return b"".join(data[i:i + 4][::-1] for i in range(0, len(data), 4))


class Client:
    def __init__(self, host, port):
        self.sock = socket.create_connection((host, port), timeout=30)
        self.buf = b""
        self.next_id = 1
        self.difficulty = 1.0
        self.job = None
        self.responses = {}

    def send(self, method, params):
        msg_id = self.next_id
        self.next_id += 1
        line = json.dumps({"id": msg_id, "method": method, "params": params}) + "\n"
        self.sock.sendall(line.encode())
        return msg_id

    def pump(self, timeout=30.0):
        """Read one line and dispatch it. Returns False on timeout."""
        deadline = time.time() + timeout
        while b"\n" not in self.buf:
            remaining = deadline - time.time()
            if remaining <= 0:
                return False
            self.sock.settimeout(remaining)
            try:
                chunk = self.sock.recv(65536)
            except socket.timeout:
                return False
            if not chunk:
                raise ConnectionError("pool closed the connection")
            self.buf += chunk
        line, self.buf = self.buf.split(b"\n", 1)
        if not line.strip():
            return True
        msg = json.loads(line)
        method = msg.get("method")
        if method == "mining.set_difficulty":
            self.difficulty = float(msg["params"][0])
        elif method == "mining.notify":
            self.job = msg["params"]
        elif msg.get("id") is not None:
            self.responses[msg["id"]] = msg
        return True

    def wait_response(self, msg_id, timeout=30.0):
        deadline = time.time() + timeout
        while msg_id not in self.responses:
            if not self.pump(max(0.1, deadline - time.time())):
                raise TimeoutError(f"no response to request {msg_id}")
        return self.responses.pop(msg_id)


def main():
    host, port, user, wanted = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
    pause = float(sys.argv[5]) if len(sys.argv) > 5 else 0.0
    algo = os.environ.get("MINER_ALGO", "sha256d").lower()
    password = os.environ.get("MINER_PASSWORD", "x")
    if algo == "scrypt":
        pow_hash, multiplier = scrypt_pow, 65536   # Scrypt pools: share difficulty 1 = Diff1 * 2^16
    elif algo == "sha256d":
        pow_hash, multiplier = sha256d, 1
    elif algo in ("quark", "c11", "nist5", "x15"):
        # Algorithms of Miningcore's native library, called through its exports.
        import ctypes
        lib = ctypes.CDLL(os.environ.get("MINER_LIB", "/opt/miningcore/libmultihash.so"))
        export = getattr(lib, algo + "_export")

        def native(header: bytes) -> bytes:
            out = ctypes.create_string_buffer(32)
            export(header, out, ctypes.c_uint32(len(header)))
            return out.raw

        pow_hash, multiplier = native, float(os.environ.get("MINER_MULTIPLIER", "1"))
    else:
        raise SystemExit(f"unknown MINER_ALGO {algo!r}")

    c = Client(host, port)
    sub = c.wait_response(c.send("mining.subscribe", ["regtest-lab-miner/1.0"]))
    if sub.get("error"):
        raise SystemExit(f"subscribe failed: {sub['error']}")
    extranonce1 = sub["result"][1]
    en2_size = int(sub["result"][2])

    auth = c.wait_response(c.send("mining.authorize", [user, password]))
    if auth.get("error") or not auth.get("result"):
        raise SystemExit(f"authorize failed: {auth}")

    while c.job is None:
        if not c.pump(30):
            raise SystemExit("no job received")

    accepted, rejected, hashes, en2_counter = 0, [], 0, 0
    last_job_id = None

    while accepted < wanted:
        # One share per job: wait for work we have not used yet.
        while c.job[0] == last_job_id:
            if not c.pump(60):
                raise SystemExit("timed out waiting for a new job")
        job_id, prevhash, coinb1, coinb2, branches, version, nbits, ntime, _clean = c.job
        target = int(DIFF1 * multiplier / c.difficulty)

        en2_counter += 1
        extranonce2 = en2_counter.to_bytes(en2_size, "big").hex()
        coinbase = bytes.fromhex(coinb1 + extranonce1 + extranonce2 + coinb2)
        merkle_root = sha256d(coinbase)
        for branch in branches:
            merkle_root = sha256d(merkle_root + bytes.fromhex(branch))

        prefix = (bytes.fromhex(version)[::-1]
                  + swap_words(bytes.fromhex(prevhash))
                  + merkle_root
                  + bytes.fromhex(ntime)[::-1]
                  + bytes.fromhex(nbits)[::-1])

        found = None
        for nonce in range(0, 0xFFFFFFFF):
            hashes += 1
            digest = pow_hash(prefix + struct.pack("<I", nonce))
            if int.from_bytes(digest, "little") <= target:
                found = nonce
                break
        if found is None:
            continue

        resp = c.wait_response(c.send(
            "mining.submit", [user, job_id, extranonce2, ntime, f"{found:08x}"]))
        last_job_id = job_id
        if resp.get("result") is True:
            accepted += 1
        else:
            rejected.append(resp.get("error"))
            if len(rejected) > 20:
                break
        if pause:
            end = time.time() + pause
            while time.time() < end:
                c.pump(max(0.05, end - time.time()))

    print(json.dumps({"user": user, "port": port, "algo": algo, "accepted": accepted,
                      "rejected": rejected, "hashes": hashes,
                      "last_difficulty": c.difficulty}))


if __name__ == "__main__":
    main()
