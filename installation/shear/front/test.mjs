// Tests of xtrapool-shear-front: node --test test.mjs  (no module beyond Node.js itself).
import test from 'node:test';
import assert from 'node:assert/strict';
import net from 'node:net';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import nodePath from 'node:path';
import { settings, startMiners, startFigures, statsDocument, stateOf, networkOf, keptBlocks, loadKept, saveKept, VERSION } from './xtrapool-shear-front.mjs';

const listen = (server) => new Promise((done) => server.listen(0, '127.0.0.1', () => done(server.address().port)));
const base = (extra = {}) => ({ XSF_LISTEN: '127.0.0.1', ...extra });
function get(port, path, method = 'GET') {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, path, method }, (res) => {
      let body = '';
      res.on('data', (c) => { body += c; });
      res.on('end', () => resolve({ status: res.statusCode, body }));
    });
    req.on('error', reject);
    req.end();
  });
}

test('settings: defaults, and what is refused', () => {
  const s = settings(base());
  assert.equal(s.minersPort, 3346);
  assert.equal(s.statsPort, 8658);
  assert.deepEqual(s.poolMiners, { host: '127.0.0.1', port: 3333 });
  assert.equal(s.feeBps, 0);
  for (const wrong of [
    { XSF_LISTEN: '' }, { XSF_LISTEN: 'pool.example' }, { XSF_LISTEN: '::1' },
    base({ XSF_MINERS_PORT: '0' }), base({ XSF_MINERS_PORT: '70000' }), base({ XSF_MINERS_PORT: '33a' }),
    base({ XSF_STATS_PORT: '3346' }), base({ XSF_FEE_BPS: '75' }), base({ XSF_FEE_BPS: '0.5' }),
    base({ XSF_POOL_MINERS: 'localhost:3333' }), base({ XSF_MAX_CONNECTIONS: '0' }), base({ XSF_IDLE_SECONDS: '5' }),
  ]) assert.throws(() => settings(wrong), undefined, JSON.stringify(wrong));
  assert.equal(settings(base({ XSF_FEE_BPS: '50' })).feeBps, 50);
});

test('the document: the pool\'s own figures inside, the network from its book', () => {
  const s = settings(base({ XSF_FEE_BPS: '50', XSF_SENTINEL_VERSION: '11.3.1' }));
  const doc = statsDocument(s, { ok: true, book: 'shear-mainnet-q1', height: 7, nodesOnline: 1 }, 3);
  assert.equal(doc.up, true);
  assert.equal(doc.state, 'ready');
  assert.equal(doc.sync_height, null);
  assert.equal(doc.pool, 'xtrapool-shear');
  assert.equal(doc.version, VERSION);
  assert.equal(doc.network, 'mainnet');
  assert.equal(doc.fee_percent, 0.5);
  assert.equal(doc.port, 3346);
  assert.equal(doc.proxy_protocol, false);
  assert.equal(doc.front_connections, 3);
  assert.equal(doc.shear.height, 7);
  const away = statsDocument(s, null, 0);
  assert.equal(away.up, false);
  assert.equal(away.state, 'down');
  assert.equal(away.shear, null);
  assert.equal(away.network, null);
  assert.equal(statsDocument(s, { ok: false }, 0).up, false);
  assert.equal(networkOf('shear-regtest-q1'), 'regtest');
  assert.equal(networkOf('other'), null);
});

test('miners: bytes pass both ways unchanged, and a connection over the limit is refused', async () => {
  const seen = [];
  const pool = net.createServer((c) => { c.on('data', (d) => { seen.push(d.toString()); c.write(`pool:${d}`); }); });
  const poolPort = await listen(pool);
  const s = settings(base({ XSF_POOL_MINERS: `127.0.0.1:${poolPort}`, XSF_MAX_CONNECTIONS: '2' }));
  const lines = [];
  const miners = startMiners(s, { log: (subject) => lines.push(subject) });
  const port = await listen(miners.server);
  const dial = () => new Promise((resolve) => { const c = net.connect(port, '127.0.0.1', () => resolve(c)); });
  const a = await dial();
  const answer = new Promise((resolve) => a.once('data', (d) => resolve(d.toString())));
  a.write('{"worker":"rig1"}\n');
  assert.equal(await answer, 'pool:{"worker":"rig1"}\n');
  assert.deepEqual(seen, ['{"worker":"rig1"}\n']);
  const b = await dial();
  const c = await dial();
  const closed = await new Promise((resolve) => { c.on('close', () => resolve(true)); setTimeout(() => resolve(false), 1000); });
  assert.equal(closed, true, 'the third connection is closed');
  assert.equal(miners.counts.refused, 1);
  assert.ok(lines.includes('full'));
  // The two first go on.
  const again = new Promise((resolve) => a.once('data', (d) => resolve(d.toString())));
  a.write('x');
  assert.equal(await again, 'pool:x');
  a.destroy(); b.destroy();
  await new Promise((r) => setTimeout(r, 100));
  assert.equal(miners.live.size, 0);
  miners.server.close(); pool.close();
});

test('miners: a pool that is away lets the miner go at once', async () => {
  const free = net.createServer();
  const dead = await listen(free);
  await new Promise((r) => free.close(r));
  const s = settings(base({ XSF_POOL_MINERS: `127.0.0.1:${dead}` }));
  const miners = startMiners(s, { log: () => {} });
  const port = await listen(miners.server);
  const c = net.connect(port, '127.0.0.1');
  const closed = await new Promise((resolve) => { c.on('close', () => resolve(true)); setTimeout(() => resolve(false), 2000); });
  assert.equal(closed, true);
  assert.equal(miners.counts.poolAway, 1);
  miners.server.close();
});

test('figures: the two addresses, read-only, and nothing else', async () => {
  let asked = 0;
  const pool = http.createServer((req, res) => {
    asked += 1;
    if (req.url === '/api/stats') { res.end(JSON.stringify({ ok: true, book: 'shear-regtest-q1', height: 12, miners: 1, connections: 1, nodesOnline: 0 })); return; }
    if (req.url === '/api/miner/rig1') { res.end(JSON.stringify({ ok: true, tag: 'rig1', accepted: 4 })); return; }
    res.statusCode = 404; res.end(JSON.stringify({ ok: false, reason: 'unknown_miner' }));
  });
  const poolPort = await listen(pool);
  const s = settings(base({ XSF_POOL_STATS: `127.0.0.1:${poolPort}`, XSF_FEE_BPS: '50' }));
  const figures = startFigures(s, { live: new Set([1, 2]) });
  const port = await listen(figures.server);
  const first = await get(port, '/pool/stats');
  assert.equal(first.status, 200);
  const doc = JSON.parse(first.body);
  assert.equal(doc.up, true);
  assert.equal(doc.network, 'regtest');
  assert.equal(doc.shear.height, 12);
  assert.equal(doc.front_connections, 2);
  assert.equal(doc.fee_percent, 0.5);
  // A second read within two seconds does not ask the pool again; a query string changes nothing.
  await get(port, '/pool/stats?x=1');
  assert.equal(asked, 1);
  assert.equal(JSON.parse((await get(port, '/pool/miner/rig1')).body).accepted, 4);
  assert.equal((await get(port, '/pool/miner/nobody')).status, 404);
  for (const path of ['/', '/pool', '/pool/miner/', '/pool/miner/a/b', '/pool/miner/has%20space', '/api/stats', `/pool/miner/${'a'.repeat(33)}`]) {
    assert.equal((await get(port, path)).status, 404, path);
  }
  assert.equal((await get(port, '/pool/stats', 'POST')).status, 405);
  assert.equal((await get(port, '/pool/miner/rig1', 'DELETE')).status, 405);
  figures.server.close(); pool.close();
});

test('figures: with the pool away the document says so, and a miner read answers 502', async () => {
  const free = net.createServer();
  const dead = await listen(free);
  await new Promise((r) => free.close(r));
  const s = settings(base({ XSF_POOL_STATS: `127.0.0.1:${dead}`, XSF_POOL_MINERS: `127.0.0.1:${dead}` }));
  const figures = startFigures(s, { live: new Set() });
  const port = await listen(figures.server);
  const doc = JSON.parse((await get(port, '/pool/stats')).body);
  assert.equal(doc.up, false);
  assert.equal(doc.state, 'down');
  assert.equal(doc.shear, null);
  assert.equal(doc.port, 3346);
  assert.equal((await get(port, '/pool/miner/rig1')).status, 502);
  figures.server.close();
});

test('the state: ready, syncing or down, from the pool\'s figures and its miners\' port', () => {
  // Level with its node, or a miner holds a job: it gives work.
  assert.equal(stateOf({ ok: true, nodesOnline: 1, connections: 0 }, true), 'ready');
  assert.equal(stateOf({ ok: true, nodesOnline: 0, connections: 2 }, true), 'ready');
  // Behind its node and no miner with a job: it reads the chain again.
  assert.equal(stateOf({ ok: true, nodesOnline: 0, connections: 0 }, true), 'syncing');
  // No figures: busy on a stretch of blocks if its port listens, down if not.
  assert.equal(stateOf(null, true), 'syncing');
  assert.equal(stateOf(null, false), 'down');
  assert.equal(stateOf({ ok: false }, false), 'down');
  const s = settings(base({ XSF_FEE_BPS: '50' }));
  const behind = statsDocument(s, { ok: true, book: 'shear-mainnet-q1', height: 80, nodesOnline: 0, connections: 0 }, 0, true);
  assert.equal(behind.up, false);
  assert.equal(behind.state, 'syncing');
  assert.equal(behind.sync_height, 80);
  assert.equal(behind.shear, null);
  assert.equal(behind.network, 'mainnet');
  assert.equal(behind.figures_age_seconds, 0);
  // Busy: the last figures it gave say how far it is, with their age.
  const busy = statsDocument(s, null, 0, true, { at: 1_000, shear: { ok: true, book: 'shear-mainnet-q1', height: 4864, nodesOnline: 0 } }, 61_000);
  assert.equal(busy.state, 'syncing');
  assert.equal(busy.sync_height, 4864);
  assert.equal(busy.figures_age_seconds, 60);
  assert.equal(busy.network, 'mainnet');
  // It gave work a moment ago and answers late: still ready for two minutes, with those figures.
  const was = { at: 1_000, shear: { ok: true, book: 'shear-mainnet-q1', height: 5946, nodesOnline: 1, connections: 3 } };
  const late = statsDocument(s, null, 3, true, was, 91_000);
  assert.equal(late.state, 'ready');
  assert.equal(late.up, true);
  assert.equal(late.shear.height, 5946);
  assert.equal(late.figures_age_seconds, 90);
  assert.equal(statsDocument(s, null, 3, true, was, 122_000).state, 'syncing');
  assert.equal(statsDocument(s, null, 3, false, was, 5_000).state, 'down');
  // Down: nothing of the past is shown.
  const down = statsDocument(s, null, 0, false, { at: 1_000, shear: { ok: true, book: 'shear-mainnet-q1', height: 4864 } }, 61_000);
  assert.equal(down.state, 'down');
  assert.equal(down.sync_height, null);
  assert.equal(down.network, null);
});

test('figures: a pool that listens and gives no figures is syncing, and its last height is kept', async () => {
  let answer = true;
  const pool = http.createServer((req, res) => {
    if (!answer) { req.socket.destroy(); return; }
    res.end(JSON.stringify({ ok: true, book: 'shear-regtest-q1', height: 48, nodesOnline: 0, connections: 0 }));
  });
  const poolPort = await listen(pool);
  const minersSide = net.createServer((sock) => sock.on('error', () => {}));
  const minersPort = await listen(minersSide);
  const s = settings(base({ XSF_POOL_STATS: `127.0.0.1:${poolPort}`, XSF_POOL_MINERS: `127.0.0.1:${minersPort}` }));
  const figures = startFigures(s, { live: new Set() });
  const port = await listen(figures.server);
  const first = JSON.parse((await get(port, '/pool/stats')).body);
  assert.equal(first.state, 'syncing');
  assert.equal(first.sync_height, 48);
  answer = false;
  await new Promise((r) => setTimeout(r, 2_100));
  const second = JSON.parse((await get(port, '/pool/stats')).body);
  assert.equal(second.state, 'syncing');
  assert.equal(second.up, false);
  assert.equal(second.sync_height, 48);
  assert.ok(second.figures_age_seconds >= 2);
  figures.server.close(); pool.close(); minersSide.close();
});

test('blocks: only those the chain kept are counted, and the count outlives the ten the pool lists', () => {
  const id = (n) => n.toString(16).padStart(96, '0');
  const st = { since: null, ids: new Set() };
  // Two found, one kept and confirmed: one.
  let r = keptBlocks(st, { since: 5, blocks: 2, recentBlocks: [{ id: id(1), status: 'confirmed' }] });
  assert.deepEqual([r.kept, r.changed], [1, true]);
  // A new one, not confirmed yet: counted while the pool lists it.
  r = keptBlocks(st, { since: 5, blocks: 3, recentBlocks: [{ id: id(2), status: 'pending' }, { id: id(1), status: 'confirmed' }] });
  assert.deepEqual([r.kept, r.changed], [2, false]);
  // The chain dropped it: no longer listed, no longer counted.
  r = keptBlocks(st, { since: 5, blocks: 3, recentBlocks: [{ id: id(1), status: 'confirmed' }] });
  assert.equal(r.kept, 1);
  // Twelve more confirmed, the pool lists ten: all are still counted.
  for (let n = 10; n < 22; n++) keptBlocks(st, { since: 5, recentBlocks: [{ id: id(n), status: 'confirmed' }] });
  r = keptBlocks(st, { since: 5, recentBlocks: Array.from({ length: 10 }, (_, k) => ({ id: id(12 + k), status: 'confirmed' })) });
  assert.equal(r.kept, 13);
  // Kept across a restart of the front.
  const dir = fs.mkdtempSync(nodePath.join(os.tmpdir(), 'xsf-'));
  saveKept(dir, st);
  const back = loadKept(dir);
  assert.equal(back.since, 5);
  assert.equal(keptBlocks(back, { since: 5, recentBlocks: [] }).kept, 13);
  // The pool started again: its figures start again, and so does the count.
  r = keptBlocks(back, { since: 9, blocks: 0, recentBlocks: [] });
  assert.deepEqual([r.kept, r.changed], [0, true]);
  // Malformed entries are not counted; no folder: in memory.
  assert.equal(keptBlocks({ since: null, ids: new Set() }, { since: 1, recentBlocks: [null, { id: 'zz', status: 'confirmed' }, { status: 'confirmed' }] }).kept, 0);
  assert.equal(loadKept(null).ids.size, 0);
  fs.rmSync(dir, { recursive: true });
});

test('figures: "blocks" is the kept count, the pool\'s own count is "blocksFound"', async () => {
  const pool = http.createServer((req, res) => res.end(JSON.stringify({ ok: true, book: 'shear-mainnet-q1', height: 6970, nodesOnline: 1, connections: 6, since: 7, blocks: 2,
    recentBlocks: [{ id: 'ac'.repeat(48), height: 6947, status: 'confirmed' }] })));
  const poolPort = await listen(pool);
  const s = settings(base({ XSF_POOL_STATS: `127.0.0.1:${poolPort}` }));
  const figures = startFigures(s, { live: new Set() });
  const port = await listen(figures.server);
  const doc = JSON.parse((await get(port, '/pool/stats')).body);
  assert.equal(doc.shear.blocks, 1);
  assert.equal(doc.shear.blocksFound, 2);
  assert.equal(doc.shear.recentBlocks.length, 1);
  figures.server.close(); pool.close();
});
