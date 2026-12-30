#!/usr/bin/env python3
"""xtrapool-covenant-front - the front of a Covenant Standard (CVN) pool for XtraPool.

It runs on the machine of the pool, beside the CVN node started with --pool, and does two
things:

1. Miners' port. It takes the miners in and passes every byte, unchanged, to the work port
   of the pool on this machine (127.0.0.1). The pool limits a remote address to 32
   connections; behind XtraPool's relay every miner would come from one address, the
   gateway's. Coming from this machine they are not limited by the pool: the limits per
   miner are those of xtrapool-relay, in front. While it passes the lines on, the front
   reads them (never changes them) to count, for each address, its computers, their shares
   and their rate: the pool itself drops the name of the computer.

2. Figures, read-only. /pool/stats and /pool/miner/ADDRESS, in the shape XtraPool's site,
   API and administration read for its other pools (the document of xtrapool-canary), made
   from what the pool's own page says (/pool.json on the node's HTTP port) and from what
   the front counted. Nothing here can change the pool: the front holds no key and only
   ever asks the node with GET.

Standard library only. Python 3.10 or later.
"""

import argparse
import asyncio
import json
import re
import sys
import time
import urllib.error
import urllib.request
from collections import deque

VERSION = "0.1.0"
NAME = "xtrapool-covenant"

ADDRESS = re.compile(r"^CVN_[0-9a-f]{48}$")
WORKER = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
LINE_MAX = 64 * 1024            # a longer line is passed on, but no longer read
RATE_WINDOW = 600               # seconds of shares a rate is worked out from
LISTED = 50                     # blocks and payments listed
UNITS = 100_000_000             # units in one CVN
CACHE_SECONDS = 5
MINER_CACHE_MAX = 512


def log(*words):
    print(time.strftime("%Y-%m-%d %H:%M:%S"), *words, flush=True)


def host_port(text, what):
    host, _, port = text.rpartition(":")
    if not host or not port.isdigit() or not 0 < int(port) < 65536:
        raise SystemExit(f"{what}: HOST:PORT expected, not {text!r}")
    return host.strip("[]"), int(port)


def cvn(units):
    """An amount in whole units as decimal text in CVN, exact."""
    try:
        units = int(units)
    except (TypeError, ValueError):
        return "0"
    sign = "-" if units < 0 else ""
    whole, rest = divmod(abs(units), UNITS)
    return f"{sign}{whole}" + (f".{rest:08d}".rstrip("0") if rest else "")


def difficulty_of(target):
    """The difficulty a job's target stands for, as XMRig reads it; 0 when it is unreadable."""
    try:
        raw = bytes.fromhex(target)
    except (TypeError, ValueError):
        return 0
    if len(raw) == 4:
        value, top = int.from_bytes(raw, "little"), 0xFFFFFFFF
    elif len(raw) == 8:
        value, top = int.from_bytes(raw, "little"), 0xFFFFFFFFFFFFFFFF
    else:
        return 0
    return top // value if value > 0 else 0


class Miner:
    """One connection of a miner, as the front saw it."""

    __slots__ = ("address", "worker", "since", "difficulty", "accepted", "rejected",
                 "last_share", "shares", "waiting")

    def __init__(self):
        self.address = ""
        self.worker = ""
        self.since = time.time()
        self.difficulty = 0
        self.accepted = 0
        self.rejected = 0
        self.last_share = 0
        self.shares = deque()       # (time, difficulty) of accepted shares
        self.waiting = {}           # id of a submit -> difficulty it was made at

    def rate(self, now):
        while self.shares and self.shares[0][0] < now - RATE_WINDOW:
            self.shares.popleft()
        if not self.shares:
            return 0.0
        span = max(60.0, min(RATE_WINDOW, now - self.since))
        return sum(d for _, d in self.shares) / span


class Lines:
    """Cuts a stream into lines for reading. Gives up, for good, on a line too long."""

    def __init__(self):
        self.held = b""
        self.lost = False

    def feed(self, data):
        if self.lost:
            return []
        self.held += data
        if b"\n" not in self.held:
            if len(self.held) > LINE_MAX:
                self.held, self.lost = b"", True
            return []
        *whole, self.held = self.held.split(b"\n")
        if any(len(line) > LINE_MAX for line in whole):
            self.held, self.lost = b"", True
            return []
        return whole


class Front:
    def __init__(self, options):
        self.options = options
        self.pool_host, self.pool_port = host_port(options.pool, "--pool")
        self.miners_host, self.miners_port = host_port(options.miners_listen, "--miners-listen")
        self.stats_host, self.stats_port = host_port(options.stats_listen, "--stats-listen")
        self.node = options.node.rstrip("/")
        self.miners = set()
        self.started = time.time()
        self.cache = {}             # path -> (time, document or None)

    # ------------------------------------------------------------------ miners' port

    def read_from_miner(self, miner, line):
        try:
            said = json.loads(line)
        except ValueError:
            return
        if not isinstance(said, dict):
            return
        method, params = said.get("method"), said.get("params")
        if not isinstance(params, dict):
            params = {}
        if method == "login":
            login = params.get("login")
            if isinstance(login, str):
                login = login.strip()
                cut = min((i for i in (login.find("."), login.find("+")) if i > 0), default=-1)
                address, worker = (login[:cut], login[cut + 1:]) if cut > 0 else (login, "")
                if ADDRESS.match(address):
                    miner.address = address
                    miner.worker = worker if WORKER.match(worker) else ""
            miner.waiting[said.get("id")] = "login"
        elif method == "submit":
            if len(miner.waiting) < 256:
                miner.waiting[said.get("id")] = miner.difficulty

    def read_from_pool(self, miner, line):
        try:
            said = json.loads(line)
        except ValueError:
            return
        if not isinstance(said, dict):
            return
        if said.get("method") == "job":
            params = said.get("params")
            if isinstance(params, dict):
                miner.difficulty = difficulty_of(params.get("target")) or miner.difficulty
            return
        if "id" not in said or said["id"] not in miner.waiting:
            return
        asked = miner.waiting.pop(said["id"])
        result = said.get("result")
        if asked == "login":
            job = result.get("job") if isinstance(result, dict) else None
            if isinstance(job, dict):
                miner.difficulty = difficulty_of(job.get("target")) or miner.difficulty
            elif said.get("error"):
                miner.address = ""      # the pool refused this login
            return
        now = time.time()
        if said.get("error") is None and isinstance(result, dict):
            miner.accepted += 1
            miner.last_share = int(now)
            if asked:
                miner.shares.append((now, asked))
        else:
            miner.rejected += 1

    async def pump(self, reader, writer, read):
        lines = Lines()
        try:
            while True:
                data = await reader.read(65536)
                if not data:
                    break
                writer.write(data)
                await writer.drain()
                for line in lines.feed(data):
                    try:
                        read(line)
                    except Exception:   # reading never breaks the passing on
                        pass
        except (ConnectionError, OSError, asyncio.IncompleteReadError):
            pass
        finally:
            try:
                writer.close()
            except Exception:
                pass

    async def serve_miner(self, reader, writer):
        if len(self.miners) >= self.options.max_connections:
            writer.close()
            return
        try:
            up_reader, up_writer = await asyncio.wait_for(
                asyncio.open_connection(self.pool_host, self.pool_port), 5)
        except (OSError, asyncio.TimeoutError):
            writer.close()
            return
        miner = Miner()
        self.miners.add(miner)
        try:
            await asyncio.gather(
                self.pump(reader, up_writer, lambda line: self.read_from_miner(miner, line)),
                self.pump(up_reader, writer, lambda line: self.read_from_pool(miner, line)))
        finally:
            self.miners.discard(miner)

    # ------------------------------------------------------------------ the node

    def ask_node_now(self, path):
        request = urllib.request.Request(self.node + path, headers={"User-Agent": f"{NAME}-front/{VERSION}"})
        try:
            with urllib.request.urlopen(request, timeout=4) as answer:
                if answer.status != 200:
                    return None
                return json.loads(answer.read(8 * 1024 * 1024))
        except (OSError, ValueError, urllib.error.URLError):
            return None

    async def ask_node(self, path, keep=CACHE_SECONDS):
        now = time.monotonic()
        held = self.cache.get(path)
        if held and now - held[0] < keep:
            return held[1]
        document = await asyncio.to_thread(self.ask_node_now, path)
        if len(self.cache) > MINER_CACHE_MAX:
            self.cache = {k: v for k, v in self.cache.items() if now - v[0] < keep}
        self.cache[path] = (now, document if isinstance(document, dict) else None)
        return self.cache[path][1]

    # ------------------------------------------------------------------ figures

    def computers(self, address=None):
        return [m for m in self.miners if m.address and (address is None or m.address == address)]

    async def stats(self):
        pool = await self.ask_node("/pool.json")
        if pool is None or "pool_address" not in pool:
            return None
        network = await self.ask_node("/network", keep=15) or {}
        state = {"waiting": "pending", "confirmed": "confirmed", "lost": "orphaned"}
        blocks = []
        for block in (pool.get("blocks") or [])[:LISTED]:
            if not isinstance(block, dict):
                continue
            blocks.append({
                "height": block.get("height", 0), "hash": str(block.get("hash", "")),
                "time": block.get("time", 0), "finder": str(block.get("finder", "")),
                "reward": cvn(block.get("reward_units", 0)), "mode": "pplns",
                "status": state.get(block.get("state"), "pending"),
                "parts": len(block.get("parts") or []),
            })
        payments = []
        for payment in pool.get("payments") or []:
            if not isinstance(payment, dict) or payment.get("state") not in ("sent", "settled"):
                continue
            for line in payment.get("lines") or []:
                if not isinstance(line, dict) or len(payments) >= LISTED:
                    continue
                debit, receives = int(line.get("debit", 0)), int(line.get("receives", 0))
                payments.append({
                    "time": payment.get("time", 0), "address": str(line.get("address", "")),
                    "amount": cvn(receives), "fee": cvn(max(0, debit - receives)),
                    "txid": str(payment.get("tx_id", "")), "settled": payment.get("state") == "settled",
                })
        computers = self.computers()
        return {
            "pool": NAME, "version": VERSION, "coin": "CVN",
            "network": str(pool.get("network", "")),
            "algorithm": "randomx-cvn",
            "paused": "",
            "payouts": self.options.payouts == 1,
            "proxy_protocol": False,
            "fee_percent": pool.get("fee_percent", 0),
            "min_payout": str(pool.get("minimum_payment", "0")),
            "confirmations": pool.get("confirm_blocks", 0),
            "block_reward": str(network.get("reward", "0")),
            "modes": {"pplns": {
                "port": self.miners_port,
                "hashrate": pool.get("speed_hashes_per_second", 0),
                "miners": pool.get("miners_connected", 0),
                "workers": len(computers),
            }},
            "network_height": pool.get("height", 0),
            "network_difficulty": pool.get("network_difficulty", 0),
            "network_hashrate": network.get("hashrate", 0),
            "blocks": blocks,
            "blocks_pending": pool.get("blocks_waiting", 0),
            "blocks_confirmed": pool.get("blocks_confirmed", 0),
            "blocks_orphaned": pool.get("blocks_lost", 0),
            # What the pool itself owes (small parts), what is in a payment on its way, what
            # it has paid; and what the blocks paid the miners themselves, which never went
            # through the pool.
            "owed": cvn(pool.get("owed_units", 0)),
            "pending": cvn(pool.get("pending_units", 0)),
            "paid": cvn(pool.get("paid_units", 0)),
            "paid_in_blocks": cvn(pool.get("in_block_units", 0)),
            "in_blocks_waiting": cvn(pool.get("in_block_waiting_units", 0)),
            "kept": "0",
            "payments_to_check": 0,
            "payments": payments,
            "pool_address": str(pool.get("pool_address", "")),
            "in_block_floor": str(pool.get("in_block_floor", "")),
            "payment_fee": str(pool.get("payment_fee", "")),
            "smallest_payment": str(pool.get("smallest_payment", "")),
            "pay_any_amount_after_hours": pool.get("pay_any_amount_after_hours", 0),
            "window_blocks": pool.get("window_blocks", 0),
            "share_seconds": pool.get("share_seconds", 0),
            "front_since": int(self.started),
            "time": pool.get("time", int(time.time())),
        }

    async def miner(self, address):
        pool = await self.ask_node("/pool.json")
        if pool is None or "pool_address" not in pool:
            return None
        # An address the pool has never seen: the node gives no account, and that is an
        # empty one, not a fault.
        account = await self.ask_node("/pool.json?address=" + address)
        if account is None or account.get("address") != address:
            account = {}
        now = time.time()
        workers = []
        for m in sorted(self.computers(address), key=lambda m: (m.worker, m.since)):
            workers.append({
                "worker": m.worker, "mode": "pplns", "hashrate": round(m.rate(now), 3),
                "difficulty": m.difficulty, "accepted": m.accepted, "rejected": m.rejected,
                "last_share": m.last_share, "since": int(m.since),
            })
        payments = []
        fees = 0
        for payment in pool.get("payments") or []:
            if not isinstance(payment, dict) or payment.get("state") not in ("sent", "settled"):
                continue
            for line in payment.get("lines") or []:
                if isinstance(line, dict) and line.get("address") == address and len(payments) < LISTED:
                    debit, receives = int(line.get("debit", 0)), int(line.get("receives", 0))
                    fees += max(0, debit - receives)
                    payments.append({
                        "time": payment.get("time", 0), "amount": cvn(receives),
                        "fee": cvn(max(0, debit - receives)), "txid": str(payment.get("tx_id", "")),
                        "height": payment.get("mined_at_height", 0),
                    })
        # The rate: what the front measured on the computers connected now; with none
        # connected, the pool's own measure (this address's part of the recent work).
        measured = sum(w["hashrate"] for w in workers)
        share = float(account.get("window_percent", 0) or 0) / 100.0
        by_window = share * float(pool.get("speed_hashes_per_second", 0) or 0)
        return {
            "pool": NAME, "address": address,
            "hashrate": round(measured if measured > 0 else by_window, 3),
            "window_percent": account.get("window_percent", 0),
            "last_share": account.get("last_share", 0),
            "balance": cvn(account.get("owed_units", 0)),
            "pending": cvn(account.get("pending_units", 0)),
            "paid": cvn(account.get("paid_units", 0)),
            "paid_in_blocks": cvn(account.get("in_block_units", 0)),
            "in_blocks_waiting": cvn(account.get("in_block_waiting_units", 0)),
            "earned": cvn(account.get("earned_units", 0)),
            "fees": cvn(fees),
            "workers": workers,
            "payments": payments,
        }

    # ------------------------------------------------------------------ figures' port

    async def serve_figures(self, reader, writer):
        status, document = 400, {"error": "bad request"}
        try:
            head = await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 5)
            words = head.split(b"\r\n", 1)[0].decode("ascii", "replace").split(" ")
            if len(words) == 3 and words[0] in ("GET", "HEAD"):
                path = words[1].split("?", 1)[0]
                if path == "/pool/stats":
                    document = await self.stats()
                    status = 200 if document else 502
                    document = document or {"error": "the pool does not answer"}
                elif path.startswith("/pool/miner/"):
                    address = path[len("/pool/miner/"):]
                    if ADDRESS.match(address):
                        document = await self.miner(address)
                        status = 200 if document else 502
                        document = document or {"error": "the pool does not answer"}
                    else:
                        status, document = 404, {"error": "not an address"}
                else:
                    status, document = 404, {"error": "not found"}
            elif len(words) == 3:
                status, document = 405, {"error": "read-only"}
        except (asyncio.IncompleteReadError, asyncio.LimitOverrunError, asyncio.TimeoutError, OSError):
            pass
        except Exception as error:      # never let one request take the front down
            log("figures:", repr(error))
            status, document = 500, {"error": "internal"}
        try:
            body = json.dumps(document, separators=(",", ":")).encode()
            reason = {200: "OK", 400: "Bad Request", 404: "Not Found", 405: "Method Not Allowed",
                      500: "Internal Server Error", 502: "Bad Gateway"}[status]
            writer.write((f"HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\n"
                          f"Content-Length: {len(body)}\r\nCache-Control: no-store\r\n"
                          "X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n").encode() + body)
            await writer.drain()
        except (ConnectionError, OSError):
            pass
        finally:
            writer.close()

    async def run(self):
        miners = await asyncio.start_server(self.serve_miner, self.miners_host, self.miners_port, backlog=512)
        figures = await asyncio.start_server(self.serve_figures, self.stats_host, self.stats_port, limit=8192)
        log(f"{NAME}-front {VERSION}: miners {self.miners_host}:{self.miners_port} -> "
            f"{self.pool_host}:{self.pool_port}; figures {self.stats_host}:{self.stats_port}; node {self.node}")
        async with miners, figures:
            await asyncio.gather(miners.serve_forever(), figures.serve_forever())


def main():
    parser = argparse.ArgumentParser(description="Front of a Covenant Standard pool for XtraPool.")
    parser.add_argument("--miners-listen", default="0.0.0.0:3347", help="where miners connect (HOST:PORT)")
    parser.add_argument("--pool", default="127.0.0.1:18083", help="work port of the pool on this machine")
    parser.add_argument("--stats-listen", default="0.0.0.0:8661", help="read-only figures (HOST:PORT)")
    parser.add_argument("--node", default="http://127.0.0.1:18081", help="HTTP port of the pool's node")
    parser.add_argument("--payouts", type=int, choices=(0, 1), default=0, help="1: the paying timer is on")
    parser.add_argument("--max-connections", type=int, default=2000)
    parser.add_argument("--version", action="version", version=f"{NAME}-front {VERSION}")
    options = parser.parse_args()
    if not re.match(r"^http://(127\.0\.0\.1|localhost|\[::1\]):[0-9]{1,5}$", options.node.rstrip("/")):
        raise SystemExit("--node: the node of this machine only, for example http://127.0.0.1:18081")
    try:
        asyncio.run(Front(options).run())
    except KeyboardInterrupt:
        pass
    except OSError as error:
        raise SystemExit(f"{NAME}-front: {error}")


if __name__ == "__main__":
    main()
