#!/usr/bin/env node
// xtrapool-nostra-miner: mines Nostra (N) on an XtraPool pool (xtrapool-nostra), on Windows,
// Linux or a Mac. Written for XtraPool: the Nostra project's own miner only mines with its
// own node and has no pool mode.
//
// It needs Node.js 22 or later and the installed Nostra release (the project's installer,
// https://nostra.sh): the hashing is Nostra's own code, scrypt or RandomX
// through the release's addon, loaded from its "chain" folder. Nothing else is installed,
// no chain is downloaded and no wallet is needed: only your address.
//
//   node xtrapool-nostra-miner.mjs --pool xtrapool.net:3349 --address 0x... [--worker NAME]
//                                  [--threads N] [--light] [--nostra-app DIR]
import { existsSync } from 'node:fs';
import { availableParallelism, homedir, hostname, totalmem } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads';

const MINER_VERSION = '0.1.1';
const HEADER = 117, NONCE_AT = HEADER - 8;
const nostra = (app, file) => import(pathToFileURL(join(app, file)).href);

// ---- one mining thread ----------------------------------------------------------------------
// Nonce, 8 bytes: 3 given by the pool for this connection, 1 for the thread, 4 counted here.
if (!isMainThread) {
  const [{ powHash }, { randomx, sized }] = await Promise.all([nostra(workerData.app, 'block.js'), nostra(workerData.app, 'randomx.js')]);
  const current = new Int32Array(workerData.current), tries = new BigUint64Array(workerData.tries);
  const number = bytes => BigInt(`0x${Buffer.from(bytes).toString('hex')}`);
  parentPort.on('message', ({ generation, job, header, key, algorithm, target, network, prefix, fast, threads }) => {
    const stale = () => Atomics.load(current, 0) !== generation;
    if (stale()) return;
    const bytes = Buffer.from(header, 'hex'), limit = BigInt(`0x${target}`), block = network ? BigInt(`0x${network}`) : -1n;
    let work, light = null, mode = 'scrypt';
    if (algorithm === 'randomx') {
      const rx = randomx(), seed = Buffer.from(key, 'hex');
      light = input => number(sized(rx.hash(seed, input)));
      work = light;
      mode = 'RandomX, light';
      if (fast) {
        // The first thread builds the 2 GB table, the others wait for it. Not enough memory: light mode.
        try { rx.mineSetup(seed, threads); work = input => number(sized(rx.mineHash(seed, input))); mode = 'RandomX, fast'; } catch {}
        if (stale()) return;
      }
    } else work = powHash;
    parentPort.postMessage({ mode });
    bytes.write(prefix, NONCE_AT, 'hex');
    bytes[NONCE_AT + 3] = workerData.index;
    const start = (Math.random() * 2 ** 32) >>> 0;
    for (let count = start; ;) {
      if (stale()) return;
      bytes.writeUInt32BE(count, NONCE_AT + 4);
      let hash;
      try { hash = work(bytes); } catch (error) {
        // At a key change another thread may rebuild the table while this one still hashes.
        if (stale()) return;
        if (!light || work === light) throw error;
        work = light;
        parentPort.postMessage({ mode: 'RandomX, light' });
        continue;
      }
      Atomics.add(tries, workerData.index, 1n);
      if (hash <= limit) parentPort.postMessage({ share: { job, nonce: bytes.subarray(NONCE_AT).toString('hex'), block: hash <= block } });
      count = (count + 1) >>> 0;
      if (count === start) return; // every number of this thread was tried: wait for the next job
    }
  });
}

// ---- the miner --------------------------------------------------------------------------------
const say = text => console.log(`${new Date().toTimeString().slice(0, 8)}  ${text}`);
const speed = rate => (rate >= 1e6 ? `${(rate / 1e6).toFixed(2)} MH/s` : rate >= 1e3 ? `${(rate / 1e3).toFixed(2)} kH/s` : `${rate.toFixed(1)} H/s`);

async function main() {
  const { values } = parseArgs({ options: {
    pool: { type: 'string' }, address: { type: 'string' }, worker: { type: 'string' }, threads: { type: 'string' },
    light: { type: 'boolean' }, 'nostra-app': { type: 'string' }, help: { type: 'boolean', short: 'h' },
  } });
  if (values.help || !values.pool || !values.address) {
    console.log(`xtrapool-nostra-miner ${MINER_VERSION}: mines Nostra on an XtraPool pool.

  node xtrapool-nostra-miner.mjs --pool HOST:PORT --address 0x... [options]

  --pool HOST:PORT    the pool: one port for PPLNS, another for solo
  --address 0x...     your Nostra address, 0x and 64 characters: what you are paid to
  --worker NAME       this machine's name on the pool (default: the computer's name)
  --threads N         mining threads (default: all cores but one)
  --light             RandomX with 256 MB instead of 2 GB, about six times slower
  --nostra-app DIR    the "chain" folder of the Nostra release (default: ~/nostra/app/chain)`);
    process.exit(values.help ? 0 : 1);
  }
  const address = values.address.toLowerCase();
  if (!/^0x[0-9a-f]{64}$/.test(address)) throw new Error('--address: a Nostra address is 0x and 64 hex characters.');
  const worker = (values.worker ?? hostname()).replace(/[^A-Za-z0-9_.-]/g, '-').slice(0, 32) || 'x';
  const threads = values.threads === undefined ? Math.max(1, Math.min(64, availableParallelism() - 1)) : Number(values.threads);
  if (!Number.isInteger(threads) || threads < 1 || threads > 255) throw new Error('--threads: a whole number from 1 to 255.');
  const app = values['nostra-app'] ?? join(process.env.NOSTRA_HOME ?? join(homedir(), 'nostra'), 'app', 'chain');
  if (!existsSync(join(app, 'block.js')) || !existsSync(join(app, 'randomx.js'))) {
    throw new Error(`Nostra is not installed in ${app}.
The miner computes with Nostra's own code, so install Nostra first (https://nostra.sh):
  Linux, Mac:            curl -fsSL https://nostra.sh/install.sh | sh
  Windows (PowerShell):  irm https://nostra.sh/install.ps1 | iex
Then start the miner again. If Nostra is installed somewhere else, give its "chain" folder with --nostra-app.`);
  }
  const pool = (/^https?:\/\//.test(values.pool) ? values.pool : `http://${values.pool}`).replace(/\/+$/, '');
  const fast = !values.light && totalmem() >= 4 * 1024 ** 3;

  const current = new SharedArrayBuffer(4), tries = new SharedArrayBuffer(8 * threads);
  const generation = new Int32Array(current), counts = new BigUint64Array(tries);
  let mode = '';
  const workers = Array.from({ length: threads }, (_, index) => {
    const thread = new Worker(fileURLToPath(import.meta.url), { workerData: { app, index, current, tries } });
    thread.on('message', message => {
      if (message.mode && message.mode !== mode) { mode = message.mode; say(`mining with ${mode}, ${threads} thread${threads === 1 ? '' : 's'}`); }
      if (message.share) submit(message.share);
    });
    thread.on('error', error => { console.error(`A mining thread stopped: ${error.message}`); process.exit(2); });
    return thread;
  });

  const heights = new Map(); // job -> the block it was for
  let session = null, have = null, accepted = 0, rejected = 0, early = 0, blocks = 0, difficulty = '', height = 0, said = '', polling = null;
  const stopHashing = () => { Atomics.add(generation, 0, 1); };
  const once = text => { if (said !== text) { said = text; say(text); } };

  async function submit(share) {
    if (!session) return;
    const body = JSON.stringify({ session, job: share.job, nonce: share.nonce, ...(share.block && { block: true }) });
    const tries = share.block ? 8 : 3; // a share that is a block is worth more tries
    for (let attempt = 0; attempt < tries; attempt++) {
      try {
        const response = await fetch(`${pool}/v1/submit`, { method: 'POST', headers: { 'content-type': 'application/json' }, body, signal: AbortSignal.timeout(20_000) });
        const answer = await response.json();
        // The pool is busy: the share is still good, so it is sent again a little later.
        if (response.status === 503 && attempt < tries - 1) { await new Promise(resolve => setTimeout(resolve, 1500)); continue; }
        if (answer.accepted) {
          accepted++;
          if (answer.block) { blocks++; say(`*** BLOCK ${heights.get(share.job) ?? height} found by this machine ***`); }
        } else {
          // "too-fast": the pool is raising the difficulty and the next job has it; these are counted apart.
          if (answer.error === 'too-fast') { early++; return; }
          rejected++;
          // "stale": the block was found meanwhile.
          if (answer.error === 'unknown-session') { session = null; have = null; polling?.abort(); } else if (answer.error !== 'stale' && answer.error !== 'too-fast') say(`share refused: ${answer.error}`);
        }
        return;
      } catch {
        await new Promise(resolve => setTimeout(resolve, 1000));
      }
    }
    rejected++;
    say('a share could not be sent: the pool does not answer');
  }

  let last = { at: Date.now(), tries: 0n };
  setInterval(() => {
    const total = counts.reduce((sum, value) => sum + value, 0n), at = Date.now();
    const rate = Number(total - last.tries) / ((at - last.at) / 1000);
    last = { at, tries: total };
    if (have && have !== 'paused') say(`${speed(rate)}   shares ${accepted} accepted, ${rejected} refused${early ? `, ${early} too early` : ''}${blocks ? `, ${blocks} block${blocks === 1 ? '' : 's'}` : ''}   difficulty ${difficulty}   block ${height}`);
  }, 15_000).unref();

  say(`xtrapool-nostra-miner ${MINER_VERSION}: pool ${pool}, address ${address.slice(0, 10)}..${address.slice(-4)}, machine ${worker}`);
  process.on('SIGINT', () => { say('stopped.'); process.exit(0); });

  for (;;) {
    try {
      const query = new URLSearchParams(session ? { session, address, worker } : { address, worker });
      if (session && have !== null) query.set('have', have);
      polling = new AbortController();
      const response = await fetch(`${pool}/v1/job?${query}`, { signal: AbortSignal.any([polling.signal, AbortSignal.timeout(60_000)]) });
      const job = await response.json();
      if (response.status === 400) { console.error(`The pool refuses this miner: ${job.error}`); process.exit(1); }
      if (!response.ok) throw new Error(job.error ?? `the pool answered ${response.status}`);
      if (job.error === 'unknown-session') { session = null; have = null; continue; }
      session = job.session;
      if (job.paused) {
        if (have !== 'paused') stopHashing();
        have = 'paused';
        once(`the pool is paused: ${job.reason}`);
        continue;
      }
      if (job.job === have) continue;
      const first = have === null || have === 'paused';
      have = job.job;
      const moved = job.height !== height;
      height = job.height;
      heights.set(job.job, job.height);
      if (heights.size > 64) heights.delete(heights.keys().next().value);
      difficulty = job.difficulty;
      const next = Atomics.add(generation, 0, 1) + 1;
      for (const thread of workers) thread.postMessage({ generation: next, job: job.job, header: job.header, key: job.key, algorithm: job.algorithm, target: job.target, network: job.network_target, prefix: job.prefix, fast, threads });
      if (first) once(`connected (${job.mode}), block ${height}, share difficulty ${difficulty}`);
      else if (moved) said = '';
    } catch (error) {
      if (polling?.signal.aborted) continue;
      stopHashing();
      have = null;
      once(`the pool does not answer (${error.cause?.code ?? error.message}). Trying again every 5 seconds.`);
      await new Promise(resolve => setTimeout(resolve, 5000));
    }
  }
}

if (isMainThread) main().catch(error => { console.error(error.message); process.exit(1); });
