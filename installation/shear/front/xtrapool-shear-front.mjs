#!/usr/bin/env node
// xtrapool-shear-front: what stands between the Shear pool and the rest of XtraPool.
//
// The Shear pool (pool/src/main.js of the Shear project) listens on 127.0.0.1 only: its
// miners' port and its read-only stats service. This program, on the same machine, gives
// both an address the gateway of the local network can reach:
//
//   miners   LISTEN:MINERS_PORT  ->  127.0.0.1:<pool's miners' port>   plain TCP, byte for
//            byte, nothing read, nothing added (the pool reads no PROXY line)
//   figures  LISTEN:STATS_PORT       GET /pool/stats          one document: what this
//                                                             front is, and the pool's own
//                                                             /api/stats inside it
//                                    GET /pool/miner/<name>   the pool's /api/miner/<name>
//            Everything else: 404; any method but GET: 405.
//
// It holds no key and no secret, writes no file, and reads nothing of what miners and the
// pool say to each other. It runs on the Node.js runtime the Shear Sentinel pack carries:
// no module of its own.
//
// Settings (environment; install-pool.sh writes them in /etc/shear/front.env):
//   XSF_LISTEN            address to listen on (the machine's own address on the local network)
//   XSF_MINERS_PORT       miners' port offered (default 3346)
//   XSF_STATS_PORT        figures port offered (default 8658)
//   XSF_POOL_MINERS       the pool's miners' port (default 127.0.0.1:3333)
//   XSF_POOL_STATS        the pool's stats service (default 127.0.0.1:8088)
//   XSF_FEE_BPS           the fee the pool was started with, in basis points (0, 50, 100, 150, 200)
//   XSF_MAX_CONNECTIONS   miner connections held at once (default 2000)
//   XSF_IDLE_SECONDS      a miner connection silent both ways this long is closed (default 1800)
//   XSF_STATE_DIR         a folder of the front's own, where it keeps the list of the pool's
//                         blocks the chain kept (optional: without it the list is in memory)
//   XSF_SENTINEL_VERSION  the version of the node pack, for the document (optional)
import net from 'node:net';
import http from 'node:http';
import fs from 'node:fs';

export const VERSION = '0.3.0';
const WORKER_NAME = /^[A-Za-z0-9_-]{1,32}$/;
const FEES_BPS = new Set([0, 50, 100, 150, 200]);

class SettingsError extends Error {}
const bad = (text) => { throw new SettingsError(text); };

function port(text, what) {
  if (!/^[0-9]{1,5}$/.test(text)) bad(`${what}: "${text}" is not a port`);
  const n = Number(text);
  if (n < 1 || n > 65535) bad(`${what}: port ${text} is out of range`);
  return n;
}
function hostPort(text, what) {
  const m = /^([0-9]{1,3}(?:\.[0-9]{1,3}){3}):([0-9]{1,5})$/.exec(text);
  if (!m) bad(`${what}: "${text}" is not ADDRESS:PORT`);
  return { host: m[1], port: port(m[2], what) };
}
function whole(text, what, min, max) {
  if (!/^[0-9]{1,9}$/.test(text)) bad(`${what}: "${text}" is not a whole number`);
  const n = Number(text);
  if (n < min || n > max) bad(`${what}: ${text} is not between ${min} and ${max}`);
  return n;
}

export function settings(env = process.env) {
  const listen = env.XSF_LISTEN || '';
  if (net.isIPv4(listen) === false) bad('XSF_LISTEN: an IPv4 address is needed');
  const s = {
    listen,
    minersPort: port(env.XSF_MINERS_PORT || '3346', 'XSF_MINERS_PORT'),
    statsPort: port(env.XSF_STATS_PORT || '8658', 'XSF_STATS_PORT'),
    poolMiners: hostPort(env.XSF_POOL_MINERS || '127.0.0.1:3333', 'XSF_POOL_MINERS'),
    poolStats: hostPort(env.XSF_POOL_STATS || '127.0.0.1:8088', 'XSF_POOL_STATS'),
    feeBps: whole(env.XSF_FEE_BPS || '0', 'XSF_FEE_BPS', 0, 200),
    maxConnections: whole(env.XSF_MAX_CONNECTIONS || '2000', 'XSF_MAX_CONNECTIONS', 1, 100000),
    idleMs: whole(env.XSF_IDLE_SECONDS || '1800', 'XSF_IDLE_SECONDS', 30, 86400) * 1000,
    stateDir: typeof env.XSF_STATE_DIR === 'string' && env.XSF_STATE_DIR.startsWith('/') ? env.XSF_STATE_DIR : null,
    sentinelVersion: /^[0-9A-Za-z.+-]{1,32}$/.test(env.XSF_SENTINEL_VERSION || '') ? env.XSF_SENTINEL_VERSION : null,
  };
  if (!FEES_BPS.has(s.feeBps)) bad('XSF_FEE_BPS: one of 0, 50, 100, 150, 200');
  if (s.minersPort === s.statsPort) bad('XSF_MINERS_PORT and XSF_STATS_PORT are the same port');
  return s;
}

const stamp = (line) => process.stdout.write(`${new Date().toISOString()} ${line}\n`);
// One line a subject a minute at most: a pool that is away would otherwise fill the journal.
const lastSaid = new Map();
function sayOnce(subject, line, now = Date.now()) {
  if (now - (lastSaid.get(subject) ?? 0) < 60_000) return;
  lastSaid.set(subject, now);
  stamp(line);
}

// --- miners: a plain relay -------------------------------------------------------------
export function startMiners(s, { log = sayOnce } = {}) {
  const live = new Set();
  const counts = { opened: 0, refused: 0, poolAway: 0 };
  const server = net.createServer({ allowHalfOpen: false, noDelay: true }, (miner) => {
    if (live.size >= s.maxConnections) {
      counts.refused += 1;
      log('full', `miners: ${s.maxConnections} connections held, a new one is refused`);
      miner.destroy();
      return;
    }
    counts.opened += 1;
    live.add(miner);
    const pool = net.connect({ host: s.poolMiners.host, port: s.poolMiners.port, noDelay: true });
    let ended = false;
    const end = () => {
      if (ended) return;
      ended = true;
      live.delete(miner);
      miner.destroy();
      pool.destroy();
    };
    // The pool must answer the dial within five seconds, or the miner is let go: it dials again.
    const dial = setTimeout(() => { counts.poolAway += 1; log('away', 'miners: the pool does not answer on its miners\' port'); end(); }, 5_000);
    let reached = false;
    pool.once('connect', () => { reached = true; clearTimeout(dial); });
    pool.on('error', () => {
      if (!ended && !reached) { counts.poolAway += 1; log('away', 'miners: the pool refuses the connection on its miners\' port'); }
      clearTimeout(dial);
      end();
    });
    miner.on('error', end);
    miner.on('close', () => { clearTimeout(dial); end(); });
    pool.on('close', () => { clearTimeout(dial); end(); });
    // A byte either way is read on one socket and written on the other, so it keeps both
    // awake: a socket's timeout means silence both ways.
    for (const side of [miner, pool]) {
      side.setTimeout(s.idleMs);
      side.on('timeout', end);
    }
    miner.pipe(pool);
    pool.pipe(miner);
  });
  server.maxConnections = s.maxConnections + 64;
  return { server, live, counts };
}

// --- figures: read-only ----------------------------------------------------------------
function poolGet(s, path, { timeoutMs = 3_000, maxBytes = 2 * 1024 * 1024 } = {}) {
  return new Promise((resolve) => {
    const req = http.get({ host: s.poolStats.host, port: s.poolStats.port, path, timeout: timeoutMs, headers: { connection: 'close' } }, (res) => {
      const parts = [];
      let size = 0;
      res.on('data', (c) => {
        size += c.length;
        if (size > maxBytes) { req.destroy(); resolve(null); return; }
        parts.push(c);
      });
      res.on('end', () => resolve({ status: res.statusCode, body: Buffer.concat(parts) }));
      res.on('error', () => resolve(null));
    });
    req.on('timeout', () => { req.destroy(); resolve(null); });
    req.on('error', () => resolve(null));
  });
}

// Whether the pool's miners' port takes a connection. Nothing is sent on it: the pool counts a
// worker from its login, and there is none.
function poolListens(s, timeoutMs = 1_500) {
  return new Promise((resolve) => {
    const sock = net.connect({ host: s.poolMiners.host, port: s.poolMiners.port });
    const done = (yes) => { sock.destroy(); resolve(yes); };
    sock.setTimeout(timeoutMs, () => done(false));
    sock.once('connect', () => done(true));
    sock.once('error', () => done(false));
  });
}

// The network a book names: 'shear-mainnet-q1' is mainnet. Any other text is given as it is.
export function networkOf(book) {
  const m = typeof book === 'string' ? /^shear-(mainnet|testnet|regtest)-/.exec(book) : null;
  return m ? m[1] : null;
}

// What the pool is doing, from its own figures (`shear`, null when it gave none) and from
// whether its miners' port takes a connection (`listening`):
//   'ready'    it gives work: it is level with its node (nodesOnline counts the node peers at
//              its tip), or a miner holds a job (the pool counts a connection from the job it
//              gives, and gives none while it is behind);
//   'syncing'  it runs and gives no work yet: it reads the whole chain again from its node at
//              each start, and answers little meanwhile;
//   'down'     nothing listens on its miners' port.
export function stateOf(shear, listening) {
  const answered = shear !== null && typeof shear === 'object' && shear.ok === true;
  if (!answered) return listening ? 'syncing' : 'down';
  return Number(shear.nodesOnline) >= 1 || Number(shear.connections) > 0 ? 'ready' : 'syncing';
}

const HOLD_READY_MS = 120_000;

// The pool's count of its blocks ("blocks") is of every share that was worth a block when it
// came, and never goes down: a block another miner's beat is still in it. Its list
// ("recentBlocks") holds only those the chain kept, and only the ten latest. Shown instead of
// the count: how many of its blocks the chain kept, counted here from that list as it is read.
// A block is counted for good once the pool says it confirmed, and while it is in the list
// before that. The pool's figures start again with it ("since"), and so does this count.
// Not seen, so not counted: blocks that came and left the ten latest while the front was down.
export function keptBlocks(state, shear) {
  const since = Number.isFinite(shear.since) ? shear.since : null;
  let changed = false;
  if (state.since !== since) { state.since = since; state.ids = new Set(); changed = true; }
  let pending = 0;
  for (const b of Array.isArray(shear.recentBlocks) ? shear.recentBlocks : []) {
    if (b === null || typeof b !== 'object' || typeof b.id !== 'string' || !/^[0-9a-f]{16,128}$/.test(b.id)) continue;
    if (b.status === 'confirmed') { if (!state.ids.has(b.id)) { state.ids.add(b.id); changed = true; } }
    else if (!state.ids.has(b.id)) pending += 1;
  }
  return { kept: state.ids.size + pending, changed };
}
const KEPT_FILE = 'kept-blocks.json';
export function loadKept(dir) {
  const state = { since: null, ids: new Set() };
  if (!dir) return state;
  try {
    const d = JSON.parse(fs.readFileSync(path.join(dir, KEPT_FILE), 'utf8'));
    if (Number.isFinite(d.since) && Array.isArray(d.ids) && d.ids.length <= 100_000) {
      state.since = d.since;
      for (const id of d.ids) if (typeof id === 'string' && /^[0-9a-f]{16,128}$/.test(id)) state.ids.add(id);
    }
  } catch { /* none yet, or unreadable: the count starts from what the pool lists */ }
  return state;
}
export function saveKept(dir, state) {
  if (!dir) return;
  try {
    const tmp = path.join(dir, `${KEPT_FILE}.tmp`);
    fs.writeFileSync(tmp, JSON.stringify({ since: state.since, ids: [...state.ids] }), { mode: 0o600 });
    fs.renameSync(tmp, path.join(dir, KEPT_FILE));
  } catch { /* the count is still right in memory */ }
}

// last: { at, shear } of the pool's last own figures, or null: shown while it syncs and does
// not answer, with their age, so that its height can be followed.
export function statsDocument(s, shear, minerConnections, listening = false, last = null, now = Date.now()) {
  const answered = shear !== null && typeof shear === 'object' && shear.ok === true;
  // A pool at work answers late now and then (the check of a block takes seconds): for two
  // minutes after figures that said it gave work, it is still said to, with those figures.
  const held = !answered && listening && last !== null && now - last.at <= HOLD_READY_MS && stateOf(last.shear, true) === 'ready';
  const state = held ? 'ready' : stateOf(shear, listening);
  const up = state === 'ready';
  const shown = answered ? shear : ((held || state === 'syncing') && last !== null ? last.shear : null);
  return {
    pool: 'xtrapool-shear',
    version: VERSION,
    sentinel: s.sentinelVersion,
    network: shown !== null ? networkOf(shown.book) : null,
    port: s.minersPort,
    fee_percent: s.feeBps / 100,
    proxy_protocol: false,
    front_connections: minerConnections,
    // `up`: the pool gives work. (Before 0.2.0 it meant only that the pool answered.)
    up,
    state,
    sync_height: state === 'syncing' && shown !== null && Number.isSafeInteger(shown.height) ? shown.height : null,
    figures_age_seconds: !answered && shown !== null ? Math.max(0, Math.round((now - last.at) / 1000)) : 0,
    shear: up ? shown : null,
  };
}

export function startFigures(s, miners) {
  let kept = null;      // { at, text }: the pool is asked once every two seconds at most
  let last = null;      // { at, shear }: the pool's last own figures
  const keptState = loadKept(s.stateDir);
  let asking = null;
  async function stats() {
    const now = Date.now();
    if (kept !== null && now - kept.at < 2_000) return kept.text;
    if (asking === null) {
      asking = (async () => {
        const got = await poolGet(s, '/api/stats');
        let shear = null;
        if (got !== null && got.status === 200) {
          try { shear = JSON.parse(got.body.toString('utf8')); } catch { shear = null; }
        }
        const answered = shear !== null && typeof shear === 'object' && shear.ok === true;
        if (answered) {
          // "blocks" becomes the blocks the chain kept; the pool's own count stays as "blocksFound".
          const { kept, changed } = keptBlocks(keptState, shear);
          if (changed) saveKept(s.stateDir, keptState);
          shear = { ...shear, blocksFound: shear.blocks, blocks: kept };
          last = { at: Date.now(), shear };
        }
        const listening = answered ? true : await poolListens(s);
        kept = { at: Date.now(), text: `${JSON.stringify(statsDocument(s, shear, miners.live.size, listening, last))}\n` };
        asking = null;
        return kept.text;
      })();
    }
    return asking;
  }
  const send = (res, status, text) => {
    res.writeHead(status, {
      'content-type': 'application/json; charset=utf-8',
      'content-length': Buffer.byteLength(text),
      'cache-control': 'no-store',
      'x-content-type-options': 'nosniff',
      connection: 'close',
    });
    res.end(text);
  };
  const server = http.createServer(async (req, res) => {
    try {
      if (req.method !== 'GET') { send(res, 405, '{"ok":false,"reason":"method"}\n'); return; }
      const path = (req.url || '').split('?', 1)[0];
      if (path === '/pool/stats') { send(res, 200, await stats()); return; }
      const m = /^\/pool\/miner\/([^/]+)$/.exec(path);
      if (m && WORKER_NAME.test(m[1])) {
        const got = await poolGet(s, `/api/miner/${m[1]}`, { maxBytes: 64 * 1024 });
        if (got === null) { send(res, 502, '{"ok":false,"reason":"pool_away"}\n'); return; }
        if (got.status === 200 || got.status === 404) { send(res, got.status, `${got.body.toString('utf8').trimEnd()}\n`); return; }
        send(res, 502, '{"ok":false,"reason":"pool_answer"}\n');
        return;
      }
      send(res, 404, '{"ok":false,"reason":"not_found"}\n');
    } catch {
      try { send(res, 500, '{"ok":false,"reason":"front"}\n'); } catch { /* the client has gone */ }
    }
  });
  server.requestTimeout = 10_000;
  server.headersTimeout = 5_000;
  server.keepAliveTimeout = 1;
  server.maxConnections = 256;
  return { server };
}

function listen(server, host, port) {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => { server.off('error', reject); resolve(); });
  });
}

export async function main(env = process.env) {
  let s;
  try {
    s = settings(env);
  } catch (e) {
    if (!(e instanceof SettingsError)) throw e;
    process.stderr.write(`xtrapool-shear-front: ${e.message}\n`);
    return 2;
  }
  if (env.XSF_CHECK === '1') {
    process.stdout.write(`${JSON.stringify({ ok: true, version: VERSION, ...s })}\n`);
    return 0;
  }
  const miners = startMiners(s);
  const figures = startFigures(s, miners);
  try {
    await listen(miners.server, s.listen, s.minersPort);
    await listen(figures.server, s.listen, s.statsPort);
  } catch (e) {
    process.stderr.write(`xtrapool-shear-front: cannot listen on ${s.listen}: ${e.code || e.message}\n`);
    return 1;
  }
  stamp(`xtrapool-shear-front ${VERSION}: miners ${s.listen}:${s.minersPort} -> ${s.poolMiners.host}:${s.poolMiners.port}, figures ${s.listen}:${s.statsPort} (read-only), fee ${s.feeBps / 100}%, ${s.maxConnections} connections at most`);
  let last = '';
  setInterval(() => {
    const line = `miners: ${miners.live.size} connections held, ${miners.counts.opened} opened, ${miners.counts.refused} refused, ${miners.counts.poolAway} with the pool away`;
    if (line !== last) { last = line; stamp(line); }
  }, 600_000).unref();
  const stop = () => {
    stamp('stopping');
    miners.server.close();
    figures.server.close();
    for (const c of miners.live) c.destroy();
    setTimeout(() => process.exit(0), 200);
  };
  process.on('SIGTERM', stop);
  process.on('SIGINT', stop);
  return null;
}

import { fileURLToPath } from 'node:url';
import path from 'node:path';
if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  main().then((code) => { if (code !== null) process.exit(code); });
}
