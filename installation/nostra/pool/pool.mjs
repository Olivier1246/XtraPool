#!/usr/bin/env node
// xtrapool-nostra: a pool server for Nostra (N), written for XtraPool.
//
// The Nostra project ships no pool server and no pool miner. This one runs beside a Nostra
// node (nostra node) and talks to its local API only:
//   GET  /api/work?miner=<pool address>   the header to mine and the network's target
//   POST /api/work                        a header that reached the network's target
// It hands that header to the miners with an easier target, checks every share with
// Nostra's own code (scrypt, or RandomX through the release's addon), keeps the register
// (PPLNS and solo, ledger.mjs) and pays from the pool's wallet with the official command
// "wallet.js send". No dependency but Node.js 22 and the installed Nostra release.
//
// Miners speak HTTP and JSON (xtrapool-nostra-miner.mjs):
//   GET  /v1/job?address=0x..&worker=name[&session=..&have=<job>]   waits for new work
//   POST /v1/submit  {"session":"..","job":"..","nonce":"16 hex"}
//   GET  /v1/info
// Figures for the site, read-only, on another port: /pool/stats, /pool/miner/<address>.
import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import { availableParallelism } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads';

export const POOL_VERSION = '0.1.0';
const HEADER = 117;                 // bytes of a Nostra block header
const NONCE_AT = HEADER - 8;        // the nonce is its last 8 bytes
const MINER_AT = 69;                // the miner's address, 32 bytes
const TWO256 = 2n ** 256n;
const NETWORKS = { mainnet: 'nostra-mainnet-1', testnet: 'nostra-testnet-1', local: 'nostra-local' };
const MAINNET_GENESIS = 'cb1732f5204bf3b933d01f6a96f822279ccd11bceceb9ca20cd7baae2af72967';
const SIZE_WITH_KEYS = 13_210n, SIZE_SHORT = 11_258n; // a payment's bytes: the account's first ones, then the others

const nostra = (app, file) => import(pathToFileURL(join(app, file)).href);

// ---- share checking, in worker threads ----------------------------------------------------
if (!isMainThread) {
  const [{ powHash }, { randomxHash }] = await Promise.all([nostra(workerData.app, 'block.js'), nostra(workerData.app, 'randomx.js')]);
  parentPort.on('message', ({ id, algorithm, key, header }) => {
    try {
      const hash = algorithm === 'randomx' ? randomxHash(key, header) : powHash(header);
      parentPort.postMessage({ id, hash: hash.toString(16) });
    } catch (error) {
      parentPort.postMessage({ id, error: String(error.message ?? error) });
    }
  });
}

class Checkers {
  constructor(app, count) {
    this.waiting = new Map();
    this.next = 0;
    this.turn = 0;
    this.workers = Array.from({ length: count }, () => {
      const worker = new Worker(fileURLToPath(import.meta.url), { workerData: { app } });
      worker.on('message', ({ id, hash, error }) => {
        const done = this.waiting.get(id);
        this.waiting.delete(id);
        if (!done) return;
        if (error) done.reject(new Error(error)); else done.resolve(BigInt(`0x${hash}`));
      });
      worker.on('error', error => { for (const done of this.waiting.values()) done.reject(error); this.waiting.clear(); });
      return worker;
    });
  }

  hash(algorithm, key, header) {
    const id = ++this.next;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.workers[this.turn++ % this.workers.length].postMessage({ id, algorithm, key, header });
    });
  }

  close() {
    return Promise.all(this.workers.map(worker => worker.terminate()));
  }
}

// ---- small helpers -------------------------------------------------------------------------
const now = () => Math.floor(Date.now() / 1000);
export const log = text => console.log(`${new Date().toISOString().replace('T', ' ').slice(0, 19)}  ${text}`);
const short = address => `${address.slice(0, 10)}..${address.slice(-4)}`;
const workOf = target => TWO256 / (target + 1n);                 // average tries a target takes
const targetOf = difficulty => TWO256 / (difficulty < 1n ? 1n : difficulty) - 1n;
const hostPort = text => {
  const found = /^(.+):(\d{1,5})$/.exec(text ?? '');
  if (!found || Number(found[2]) < 1 || Number(found[2]) > 65535) throw new Error(`"${text}" is not ADDRESS:PORT`);
  return { host: found[1].replace(/^\[|\]$/g, ''), port: Number(found[2]) };
};

// ---- the pool ---------------------------------------------------------------------------------
export async function startPool(options) {
  const { Ledger, formatAmount, lockHolder, parseAmount, parseFee } = await import('./ledger.mjs');
  const cfg = readConfig(options, { parseAmount, parseFee });
  const { decodeAddress } = await nostra(cfg.app, 'address.js');
  const { randomxProblem } = await nostra(cfg.app, 'randomx.js');
  const appVersion = JSON.parse(readFileSync(join(cfg.app, 'package.json'), 'utf8')).version;
  const poolBytes = Buffer.from(decodeAddress(cfg.poolAddress));
  const problem = randomxProblem({ hash: true });
  if (problem) throw new Error(`RandomX does not work on this machine: ${problem}`);

  // One pool for one register: a second one would pay the same balances again.
  const lock = `${cfg.state}.lock`;
  const holder = lockHolder(lock);
  if (holder) throw new Error(`the register ${cfg.state} is in use by another pool (process ${holder})`);
  writeFileSync(lock, `${process.pid}\n`, { mode: 0o600 });
  const ledger = Ledger.load(cfg.state);
  for (const intent of ledger.unresolved) log(`PAYMENT TO CHECK: ${formatAmount(intent.send)} N to ${intent.addr} (started ${new Date(intent.t * 1000).toISOString()}). This address is not paid again until the register is corrected by hand`);
  const checkers = new Checkers(cfg.app, cfg.checkers);
  const started = now();
  let dirty = false, stopping = false;
  const save = why => {
    try { ledger.save(cfg.state); dirty = false; return true; } catch (error) { log(`REGISTER NOT WRITTEN (${why}): ${error.message}`); return false; }
  };

  // ---- the node ---------------------------------------------------------------------------
  async function node(path, { body, timeout = 8000 } = {}) {
    const response = await fetch(`http://127.0.0.1:${cfg.api}/api/${path}`, {
      method: body ? 'POST' : 'GET',
      headers: body ? { 'content-type': 'application/json' } : undefined,
      body: body ? JSON.stringify(body) : undefined,
      signal: AbortSignal.timeout(timeout),
    });
    let answer;
    try { answer = JSON.parse(await response.text()); } catch { throw Object.assign(new Error(`the node answered ${response.status}, not JSON`), { status: response.status }); }
    if (!response.ok) throw Object.assign(new Error(answer?.error ?? `the node answered ${response.status}`), { status: response.status });
    return answer;
  }

  // ---- work -------------------------------------------------------------------------------
  const chain = { tip: null, height: 0, peers: 0, paused: 'starting', job: null, jobs: new Map(), seen: new Set(), counter: 0, asked: 0, reward: null, network: null };
  const waiters = new Set(); // long polls: () => void
  const wake = () => { for (const go of [...waiters]) go(); };
  const pause = reason => {
    if (chain.paused === reason) return;
    chain.paused = reason;
    chain.job = null;
    log(`PAUSED: ${reason}`);
    wake();
  };

  async function refresh() {
    let status;
    try { status = await node('status', { timeout: 4000 }); } catch (error) { return pause(`the node does not answer (${error.message})`); }
    chain.network = status.network;
    chain.peers = status.peers;
    chain.height = status.height;
    if (status.network !== NETWORKS[cfg.network]) return pause(`the node is on ${status.network}, this pool is set for ${NETWORKS[cfg.network]}`);
    if (cfg.network === 'mainnet' && status.genesis !== MAINNET_GENESIS) return pause('the node does not have the mainnet first block');
    if (status.miningPaused) return pause(status.loading ? 'the node is still loading the chain' : 'the node has no other node to talk to');
    const changed = status.tip !== chain.tip;
    if (!changed && chain.job && Date.now() - chain.asked < cfg.refreshMs) return;
    let work;
    try { work = await node(`work?miner=${cfg.poolAddress}`); } catch (error) { return pause(`the node gives no work (${error.message})`); }
    const header = Buffer.from(work.header ?? '', 'hex');
    if (header.length !== HEADER || !header.subarray(MINER_AT, MINER_AT + 32).equals(poolBytes) || !/^[0-9a-f]{64}$/.test(work.target ?? '')) return pause('the node gave work this pool does not understand');
    if (work.algorithm !== 'scrypt' && work.algorithm !== 'randomx') return pause(`the node asks for "${work.algorithm}", which this pool cannot check`);
    const previous = header.subarray(5, 37).toString('hex');
    if (previous !== chain.tip) { chain.jobs.clear(); chain.seen.clear(); }
    chain.tip = previous;
    chain.asked = Date.now();
    const same = chain.job && chain.job.header.equals(header);
    if (same && !chain.paused) return;
    const target = BigInt(`0x${work.target}`);
    const job = {
      id: (++chain.counter).toString(36), header, target, difficulty: workOf(target), algorithm: work.algorithm,
      key: work.key ? Buffer.from(work.key, 'hex') : null, height: header.readUInt32BE(1), previous, t: now(),
    };
    chain.jobs.set(job.id, job);
    while (chain.jobs.size > 12) chain.jobs.delete(chain.jobs.keys().next().value);
    chain.job = job;
    if (chain.paused) log(`work again: block ${job.height}, ${job.algorithm}, network difficulty ${job.difficulty}`);
    chain.paused = null;
    wake();
  }

  // ---- sessions ---------------------------------------------------------------------------
  const sessions = new Map();
  let nextPrefix = randomBytes(3).readUIntBE(0, 3);
  const usedPrefixes = new Set();
  function newSession(mode, address, worker, from) {
    if (sessions.size >= cfg.maxSessions) return null;
    do { nextPrefix = (nextPrefix + 1) & 0xffffff; } while (usedPrefixes.has(nextPrefix));
    usedPrefixes.add(nextPrefix);
    const network = chain.job?.difficulty ?? cfg.startDiff;
    const session = {
      id: randomBytes(12).toString('hex'), mode, address, worker, from, prefix: nextPrefix, prefixHex: nextPrefix.toString(16).padStart(6, '0'),
      difficulty: cfg.startDiff > network ? network : cfg.startDiff, epoch: 0, issued: new Map(), recent: [], accepted: 0, rejected: 0, invalid: 0,
      since: now(), last: now(), firstShare: 0, lastShare: 0, win: { at: Date.now(), n: 0, sum: 0 }, tokens: 40, tokensAt: Date.now(), wake: null,
    };
    sessions.set(session.id, session);
    return session;
  }
  function dropSession(session) {
    sessions.delete(session.id);
    usedPrefixes.delete(session.prefix);
    session.wake?.();
  }
  // What a miner does, from the shares of the last five minutes.
  const rateOf = (session, span = 300) => {
    if (!session.firstShare) return 0;
    const t = now(), from = t - span;
    const sum = session.recent.reduce((all, s) => (s.t >= from ? all + Number(s.d) : all), 0);
    return sum / Math.max(15, Math.min(span, t - session.firstShare));
  };
  // Aims for one share every cfg.shareSeconds, from the shares since the last change: six of
  // them are enough to raise the difficulty at once, so a fast miner is followed in a second or two.
  // A new difficulty reaches the miner with its next job, which this wakes.
  function tune(session) {
    const win = session.win, ms = Date.now();
    if (chain.paused || !chain.job) { win.at = ms; win.n = 0; win.sum = 0; return; } // no work: nothing to measure
    const elapsed = (ms - win.at) / 1000, network = chain.job.difficulty;
    let wanted;
    if (win.n >= 6 || (win.n >= 1 && elapsed >= cfg.shareSeconds * 6)) wanted = BigInt(Math.max(1, Math.round((win.sum / Math.max(elapsed, 0.25)) * cfg.shareSeconds)));
    else if (win.n === 0 && elapsed >= cfg.shareSeconds * 6) wanted = session.difficulty / 4n; // six share times with nothing: far too high
    else return;
    win.at = ms; win.n = 0; win.sum = 0;
    if (wanted < cfg.minDiff) wanted = cfg.minDiff;
    if (wanted > network) wanted = network;
    if (wanted < 1n) wanted = 1n;
    const ratio = Number(wanted) / Number(session.difficulty);
    if (ratio < 1.5 && ratio > 0.67) return;
    session.difficulty = wanted;
    session.epoch++;
    session.wake?.();
  }

  // ---- blocks -------------------------------------------------------------------------------
  async function foundBlock(session, job, header) {
    let answer;
    try { answer = await node('work', { body: { header: header.toString('hex') }, timeout: 15_000 }); } catch (error) {
      // Said once for a block: a second share may reach the same target before the next work comes.
      const said = `${job.height} ${error.message}`;
      if (chain.refused !== said) log(`a share of ${short(session.address)} reached the network's target for block ${job.height}, but the node refused it: ${error.message}`);
      chain.refused = said;
      return false;
    }
    const block = ledger.addBlock({ mode: session.mode, finder: session.address, worker: session.worker, height: answer.height, id: answer.id, netDiff: job.difficulty, t: now() });
    try { block.reward = BigInt((await node(`blocks/${answer.id}`)).reward); } catch {}
    save('block found');
    log(`BLOCK ${answer.height} found by ${short(session.address)}.${session.worker} (${session.mode}), id ${answer.id}${block.reward != null ? `, ${formatAmount(block.reward)} N` : ''}`);
    refresh().catch(() => {});
    return true;
  }

  async function settleBlocks() {
    const pending = ledger.blocks.map((block, index) => ({ block, index })).filter(({ block }) => block.status === 'pending');
    if (!pending.length || !chain.height) return;
    for (const { block, index } of pending) {
      if (chain.height - block.height + 1 < cfg.confirmations) continue;
      let onChain;
      try { onChain = await node(`blocks/${block.height}`); } catch (error) {
        if (error.status !== 404) { log(`block ${block.height} not checked: ${error.message}`); continue; }
        onChain = null;
      }
      if (onChain?.id === block.id) {
        const done = ledger.confirmBlock(index, BigInt(onChain.reward), cfg.feeBps);
        const credited = Object.values(done.credits).reduce((sum, c) => sum + c, 0n);
        log(`block ${block.height} confirmed: ${formatAmount(credited)} N credited to ${Object.keys(done.credits).length} address(es), ${formatAmount(done.reward - credited)} N kept`);
      } else {
        ledger.orphanBlock(index);
        log(`block ${block.height} is no longer on the chain (orphan): nothing credited`);
      }
      save('block settled');
    }
  }

  // ---- payments -----------------------------------------------------------------------------
  let payoutNote = '', paying = false, walletOk = null;
  const note = text => { if (payoutNote !== text) { log(text); payoutNote = text; } };
  const wallet = (args, timeout) => new Promise(resolve => {
    execFile(process.execPath, [join(cfg.app, 'wallet.js'), ...args, '--file', cfg.walletFile, '--api', String(cfg.api), '--network', cfg.network, '--json'], {
      timeout, maxBuffer: 1 << 20, cwd: cfg.walletHome,
      env: { PATH: process.env.PATH ?? '/usr/bin:/bin', HOME: cfg.walletHome, NOSTRA_PASSWORD: cfg.password ?? '' },
    }, (error, stdout, stderr) => {
      // The wallet answers with one JSON object, sometimes after a line of plain words.
      const parse = text => { const from = String(text).indexOf('{'), to = String(text).lastIndexOf('}'); if (from < 0 || to < from) return null; try { return JSON.parse(String(text).slice(from, to + 1)); } catch { return null; } };
      resolve({ code: error ? (error.killed ? 'timeout' : error.code ?? 1) : 0, out: parse(stdout), err: parse(stderr), raw: `${stderr}`.trim().split('\n').at(-1) });
    });
  });

  async function checkWallet() {
    if (!cfg.password) { walletOk = false; return log('payouts: OFF (no wallet password was given)'); }
    if (!existsSync(cfg.walletFile)) { walletOk = false; return log(`payouts: OFF (no wallet file at ${cfg.walletFile})`); }
    const seen = await wallet(['address'], 60_000);
    const address = seen.out?.address;
    // The first time an account opens a wallet file, "address" checks it with the password.
    if (!address) { walletOk = false; return log(`payouts: OFF (${seen.err?.error ?? seen.out?.error ?? seen.raw ?? 'the wallet did not answer'})`); }
    if (address !== cfg.poolAddress) { walletOk = false; return log(`payouts: OFF (the wallet file is for ${address}, the pool mines to ${cfg.poolAddress})`); }
    // "address" does not open the wallet. A locked copy does: it is the wallet's own check of the
    // password, made here before any payment and removed at once.
    const copy = join(cfg.walletHome, '.password-check.json');
    rmSync(copy, { force: true });
    const opened = await wallet(['export-backup', copy], 120_000);
    rmSync(copy, { force: true });
    if (opened.code !== 0) { walletOk = false; return log(`payouts: OFF (${opened.err?.error ?? opened.out?.error ?? opened.raw ?? 'the wallet did not answer'})`); }
    walletOk = true;
    log(`payouts: ON, from ${cfg.walletFile}`);
  }

  // One payout round. The network fee of each payment is taken from the miner's balance.
  async function pay() {
    if (paying || stopping || !walletOk || chain.paused) return;
    const list = ledger.payable(cfg.minPayout);
    if (!list.length) return;
    paying = true;
    try {
      // Nothing new is sent while an earlier payment is neither in a block nor waiting on the node.
      if (!await checkPayments()) return;
      const [account, status] = await Promise.all([node(`accounts/${cfg.poolAddress}`), node('status')]);
      // A node keeps at most 10 waiting payments of one sender.
      let room = Math.min(cfg.maxPayouts, 8 - Number(BigInt(account.nextNonce) - BigInt(account.nonce)));
      let spendable = BigInt(account.spendable);
      const fee = ((account.keysStored ? SIZE_SHORT : SIZE_WITH_KEYS) * BigInt(status.feePerKB) + 999n) / 1000n;
      for (const [address, balance] of list) {
        if (room <= 0 || stopping) break;
        if (balance <= fee) continue;
        if (balance > spendable) { note(`payouts wait: the wallet can spend ${formatAmount(spendable)} N now, ${short(address)} is owed ${formatAmount(balance)} N (rewards unlock 20 blocks after their block)`); continue; }
        const send = balance - fee;
        ledger.beginPayment(address, send, fee, now());
        if (!save('before a payment')) { ledger.abortPayment(); note('payouts stopped: the register could not be written, nothing was sent'); break; }
        const done = await wallet(['send', address, formatAmount(send), '--yes', '--no-wait'], 300_000);
        if (done.code === 0 && done.out?.id) {
          const charged = parseAmount(done.out.fee ?? '') ?? fee;
          let counter = null; // the payment's counter in the pool's account: the node knows it at once
          try { counter = (await node(`payments/${done.out.id}`)).nonce ?? null; } catch {}
          ledger.finishPayment(done.out.id, charged, now(), counter);
          save('after a payment');
          log(`paid ${formatAmount(send)} N to ${short(address)} (network fee ${formatAmount(charged)} N), payment ${done.out.id}`);
          payoutNote = '';
          spendable -= send + charged;
          room--;
          continue;
        }
        const said = done.err?.error ?? done.out?.error ?? done.raw ?? '';
        // Only an answer in the wallet's own words, and not one of its "may have been sent", is a plain refusal.
        const refused = done.code !== 'timeout' && typeof (done.err?.error ?? done.out?.error) === 'string' && !/may have been sent|holds this payment back|wasn't about this payment/i.test(said);
        if (refused) {
          ledger.abortPayment();
          save('payment not sent');
          note(`payout to ${short(address)} not sent: ${said}`);
        } else {
          ledger.suspendPayment();
          save('payment to check');
          log(`PAYMENT TO CHECK: ${formatAmount(send)} N to ${address}: ${done.code === 'timeout' ? 'the wallet did not answer in 5 minutes' : said || 'the wallet gave no answer'}. This address is not paid again until the register is corrected by hand`);
        }
        break;
      }
    } catch (error) {
      note(`payouts not done: ${error.message}`);
    } finally {
      paying = false;
    }
  }

  // Follows every payment until it is `confirmations` deep in the chain, and says if new ones may be sent.
  //  - in a block or waiting on the node: all is well;
  //  - on neither, its counter still free: it is sent again as it was signed ("wallet resend":
  //    the same bytes, it can only go in once). Until that works, nothing new is sent: a new
  //    payment would take its counter and the lost one could never arrive;
  //  - on neither, its counter used by another payment, for `confirmations` blocks: it can never
  //    arrive. It is made void and its amount goes back to the miner's balance.
  // Called with `paying` held, so that the wallet is never run twice at once.
  async function checkPayments() {
    const open = ledger.payments.filter(p => !p.settled && !p.void);
    if (!open.length) return true;
    const tip = chain.height;
    let account = null, clear = true;
    for (const payment of open) {
      let seen = null;
      try { seen = await node(`payments/${payment.id}`); } catch (error) {
        if (error.status !== 404) return false; // no answer: nothing is known, nothing is done
      }
      if (seen) {
        if (payment.gone != null || payment.height !== seen.height) dirty = true;
        payment.gone = null;
        payment.height = seen.height;
        if (seen.height != null && tip - seen.height + 1 >= cfg.confirmations) { payment.settled = true; dirty = true; }
        continue;
      }
      if (payment.height != null) { payment.height = null; dirty = true; } // its block left the chain
      try { account ??= await node(`accounts/${cfg.poolAddress}`); } catch { return false; }
      const what = `${payment.id} (${formatAmount(payment.amount)} N to ${payment.addr})`;
      if (payment.nonce != null && BigInt(account.nonce) > BigInt(payment.nonce)) {
        if (payment.gone == null) { payment.gone = tip; dirty = true; }
        if (tip - payment.gone >= cfg.confirmations) {
          ledger.voidPayment(payment.id);
          save('payment void');
          log(`PAYMENT VOID: ${what} never reached a block and its counter was used by another payment. Its amount is back in the miner's balance`);
        }
        continue;
      }
      if (payment.gone != null) { payment.gone = null; dirty = true; }
      if (payment.dropped) continue;
      if (now() - (payment.resent ?? 0) < 60) { clear = false; continue; }
      payment.resent = now();
      dirty = true;
      const done = await wallet(['resend', payment.id], 120_000);
      const said = done.err?.error ?? done.out?.error ?? done.raw ?? 'no answer';
      if (done.code === 0) log(`payment ${what} was no longer on the node: sent again, the same one`);
      else if (/has no payment starting with/.test(said)) {
        // The wallet no longer keeps it: it lets a new payment take its counter, and then this one is void.
        payment.dropped = true;
        log(`PAYMENT NOT ON THE NODE: ${what}, and the wallet no longer keeps it.${payment.nonce == null ? ' Its counter is not known: check it and correct the register by hand (register.mjs)' : ' It is made void once another payment has taken its counter'}`);
      } else {
        clear = false;
        note(`payouts wait: payment ${what} is no longer on the node and could not be sent again: ${said}`);
      }
    }
    return clear;
  }

  // ---- the miners' side ---------------------------------------------------------------------
  const reply = (response, code, body) => {
    const text = JSON.stringify(body);
    response.writeHead(code, { 'content-type': 'application/json', 'content-length': Buffer.byteLength(text), 'cache-control': 'no-store' }).end(text);
  };
  const readJson = request => new Promise((resolve, reject) => {
    let size = 0;
    const parts = [];
    request.on('data', part => { size += part.length; if (size > 4096) { reject(new Error('too big')); request.destroy(); } else parts.push(part); });
    request.on('end', () => { try { resolve(JSON.parse(Buffer.concat(parts).toString())); } catch { reject(new Error('not JSON')); } });
    request.on('error', reject);
  });
  const settings = () => ({ pool: 'xtrapool-nostra', version: POOL_VERSION, coin: 'N', network: chain.network, fee_percent: cfg.feeBps / 100, min_payout: formatAmount(cfg.minPayout), confirmations: cfg.confirmations });

  function jobFor(session) {
    if (chain.paused || !chain.job) return { session: session.id, paused: true, reason: chain.paused ?? 'no work yet' };
    const job = chain.job;
    const difficulty = session.difficulty > job.difficulty ? job.difficulty : session.difficulty;
    const name = `${job.id}-${session.epoch}`;
    for (const key of session.issued.keys()) if (!chain.jobs.has(key.split('-')[0])) session.issued.delete(key);
    session.issued.set(name, { job, difficulty });
    return {
      session: session.id, job: name, prefix: session.prefixHex, header: job.header.toString('hex'), algorithm: job.algorithm,
      key: job.key?.toString('hex') ?? null, target: (difficulty >= job.difficulty ? job.target : targetOf(difficulty)).toString(16).padStart(64, '0'),
      // The network's own target: a miner marks a share that reaches it, and sends it again if it must.
      network_target: job.target.toString(16).padStart(64, '0'),
      difficulty: String(difficulty), height: job.height, mode: session.mode,
    };
  }

  async function giveJob(mode, query, request, response) {
    let session = sessions.get(query.get('session') ?? '');
    if (session && session.mode !== mode) session = null;
    if (!session) {
      const address = (query.get('address') ?? '').toLowerCase(), worker = query.get('worker') || 'x';
      try { decodeAddress(address); } catch { return reply(response, 400, { error: 'address: a Nostra address is 0x and 64 hex characters' }); }
      if (!/^[A-Za-z0-9_.-]{1,32}$/.test(worker)) return reply(response, 400, { error: 'worker: 1 to 32 letters, digits, dot, dash or underscore' });
      if (address === cfg.poolAddress) return reply(response, 400, { error: 'address: this is the pool\'s own address' });
      session = newSession(mode, address, worker, request.socket.realAddress ?? request.socket.remoteAddress);
      if (!session) return reply(response, 503, { error: 'the pool is full, try again later' });
      log(`+ ${short(address)}.${worker} (${mode}) from ${session.from}`);
    }
    session.last = now();
    tune(session);
    const have = query.get('have');
    const current = () => (chain.paused || !chain.job ? 'paused' : `${chain.job.id}-${session.epoch}`);
    if (have !== null && have === current()) {
      await new Promise(resolve => {
        const go = () => { clearTimeout(timer); waiters.delete(go); session.wake = null; resolve(); };
        const timer = setTimeout(go, cfg.pollMs);
        waiters.add(go);
        session.wake = go;
        response.once('close', go);
      });
      if (request.socket.destroyed) return;
      if (!sessions.has(session.id)) return reply(response, 200, { error: 'unknown-session' });
    }
    session.last = now();
    reply(response, 200, jobFor(session));
  }

  async function takeShare(mode, request, response) {
    let body;
    try { body = await readJson(request); } catch (error) { return reply(response, 400, { error: error.message }); }
    const session = sessions.get(String(body.session ?? ''));
    if (!session || session.mode !== mode) return reply(response, 200, { accepted: false, error: 'unknown-session' });
    session.last = now();
    const refuse = (error, invalid = false) => {
      session.rejected++;
      if (invalid && ++session.invalid >= 20) { log(`- ${short(session.address)}.${session.worker}: 20 invalid shares, session closed`); dropSession(session); }
      reply(response, 200, { accepted: false, error });
    };
    const nonce = String(body.nonce ?? '').toLowerCase();
    if (!/^[0-9a-f]{16}$/.test(nonce)) return refuse('bad-nonce', true);
    // At most 4 shares a second, 40 at once: the difficulty follows the miner well before that.
    // A share the miner marks as a block is never held back; a wrong mark counts as an invalid share.
    const marked = body.block === true, ms = Date.now();
    session.tokens = Math.min(40, session.tokens + ((ms - session.tokensAt) / 1000) * 4);
    session.tokensAt = ms;
    if (session.tokens < 1 && !marked) return refuse('too-fast');
    session.tokens = Math.max(0, session.tokens - 1);
    const issued = session.issued.get(String(body.job ?? ''));
    if (!issued || !chain.jobs.has(issued.job.id)) return refuse('stale');
    if (!nonce.startsWith(session.prefixHex)) return refuse('bad-nonce', true);
    const { job, difficulty } = issued;
    const mark = `${job.id}:${nonce}`;
    if (chain.seen.has(mark)) return refuse('duplicate', true);
    chain.seen.add(mark);
    if (checkers.waiting.size >= 2000) return reply(response, 503, { error: 'the pool is busy, send this share again' });
    const header = Buffer.from(job.header);
    header.write(nonce, NONCE_AT, 'hex');
    let hash;
    try { hash = await checkers.hash(job.algorithm, job.key, header); } catch (error) {
      log(`a share could not be checked: ${error.message}`);
      return reply(response, 503, { error: 'the pool could not check this share' });
    }
    if (hash > (difficulty >= job.difficulty ? job.target : targetOf(difficulty))) return refuse('low-difficulty', true);
    if (marked && hash > job.target && ++session.invalid >= 20) { log(`- ${short(session.address)}.${session.worker}: 20 invalid shares, session closed`); dropSession(session); }
    const t = now();
    session.accepted++;
    session.lastShare = t;
    session.firstShare ||= t;
    session.win.n++;
    session.win.sum += Number(difficulty);
    session.recent.push({ t, d: difficulty });
    if (session.recent.length > 2000 || session.recent[0].t < t - 600) session.recent = session.recent.filter(s => s.t >= t - 300);
    if (mode === 'pplns') { ledger.addShare(session.address, difficulty, t, job.difficulty * cfg.windowTimes10 / 10n); dirty = true; }
    let block = false;
    if (hash <= job.target && job.previous === chain.tip) block = await foundBlock(session, job, header);
    tune(session);
    reply(response, 200, { accepted: true, block, difficulty: String(difficulty) });
  }

  const minerServer = mode => {
    const server = http.createServer({ keepAliveTimeout: 60_000, requestTimeout: 60_000 }, (request, response) => {
      const url = new URL(request.url, 'http://pool');
      const work = request.method === 'GET' && url.pathname === '/v1/job' ? giveJob(mode, url.searchParams, request, response)
        : request.method === 'POST' && url.pathname === '/v1/submit' ? takeShare(mode, request, response)
        : request.method === 'GET' && url.pathname === '/v1/info' ? Promise.resolve(reply(response, 200, { ...settings(), mode, paused: Boolean(chain.paused) }))
        : Promise.resolve(reply(response, 404, { error: 'not found' }));
      work.catch(error => { log(`miner request failed: ${error.message}`); if (!response.headersSent) reply(response, 500, { error: 'pool error' }); });
    });
    server.maxConnections = cfg.maxSessions * 2;
    if (!cfg.proxyProtocol) return server;
    // Behind the relay of the pool server: every connection starts with one "PROXY ..." line
    // naming the miner's real address. It is read here, and the rest goes to the HTTP server.
    const front = net.createServer(socket => {
      let seen = Buffer.alloc(0);
      const timer = setTimeout(() => socket.destroy(), 5000);
      const onData = part => {
        seen = Buffer.concat([seen, part]);
        const end = seen.indexOf('\r\n');
        if (end < 0) { if (seen.length > 200) { clearTimeout(timer); socket.destroy(); } return; }
        clearTimeout(timer);
        socket.off('data', onData);
        socket.pause();
        const words = seen.subarray(0, end).toString('latin1').split(' ');
        if (words[0] !== 'PROXY') return socket.destroy();
        if (net.isIP(words[2] ?? '')) socket.realAddress = words[2];
        const rest = seen.subarray(end + 2);
        if (rest.length) socket.unshift(rest);
        server.emit('connection', socket);
        socket.resume();
      };
      socket.on('data', onData);
      socket.on('error', () => {});
    });
    front.http = server;
    return front;
  };

  // ---- figures, read-only --------------------------------------------------------------------
  function poolStats() {
    const t = now(), totals = ledger.totals();
    const mode = (name, listen) => {
      const list = [...sessions.values()].filter(s => s.mode === name);
      return { port: listen?.port ?? null, miners: new Set(list.map(s => s.address)).size, workers: list.length, hashrate: Math.round(list.reduce((sum, s) => sum + rateOf(s), 0)) };
    };
    const count = status => ledger.blocks.filter(b => b.status === status).length;
    let pending = 0n;
    for (const b of ledger.blocks) if (b.status === 'pending' && b.reward != null) pending += b.reward - (b.reward * BigInt(cfg.feeBps)) / 10_000n;
    return {
      ...settings(), time: t, uptime: t - started, nostra_version: appVersion, payouts: Boolean(walletOk), paused: chain.paused, // null, or why the pool is paused (as xtrapool-canary)
      proxy_protocol: cfg.proxyProtocol, hashrate_unit: 'H/s', algorithm: chain.job?.algorithm ?? null,
      modes: { pplns: mode('pplns', cfg.listenPplns), solo: mode('solo', cfg.listenSolo) },
      network_height: chain.height, network_difficulty: chain.job ? String(chain.job.difficulty) : null, node_peers: chain.peers,
      blocks_pending: count('pending'), blocks_confirmed: count('confirmed'), blocks_orphaned: count('orphaned'),
      owed: formatAmount(totals.owed), pending: formatAmount(pending), paid: formatAmount(totals.paid), kept: formatAmount(totals.kept), payments_to_check: ledger.unresolved.length,
      blocks: ledger.blocks.slice(-50).reverse().map(b => ({ height: b.height, hash: b.id, mode: b.mode, finder: b.finder, worker: b.worker, time: b.t, reward: b.reward == null ? null : formatAmount(b.reward), status: b.status, confirmations_needed: cfg.confirmations })),
      payments: ledger.payments.slice(-50).reverse().map(p => ({ time: p.t, address: p.addr, amount: formatAmount(p.amount), fee: formatAmount(p.fee), txid: p.id, height: p.height, void: Boolean(p.void) })),
    };
  }
  function minerStats(address) {
    const account = ledger.accounts.get(address) ?? { balance: 0n, paid: 0n, fees: 0n };
    const workers = [...sessions.values()].filter(s => s.address === address).map(s => ({
      worker: s.worker, mode: s.mode, hashrate: Math.round(rateOf(s)), difficulty: String(s.difficulty), accepted: s.accepted, rejected: s.rejected, since: s.since, last_share: s.lastShare || null,
    }));
    return {
      address, hashrate: workers.reduce((sum, w) => sum + w.hashrate, 0), hashrate_unit: 'H/s', workers,
      balance: formatAmount(account.balance), pending: formatAmount(ledger.pendingOf(address, cfg.feeBps)), paid: formatAmount(account.paid), fees: formatAmount(account.fees),
      payment_to_check: ledger.isBlocked(address),
      payments: ledger.payments.filter(p => p.addr === address).slice(-50).reverse().map(p => ({ time: p.t, amount: formatAmount(p.amount), fee: formatAmount(p.fee), txid: p.id, height: p.height, void: Boolean(p.void) })),
    };
  }
  const statsServer = http.createServer({ requestTimeout: 10_000 }, (request, response) => {
    const path = new URL(request.url, 'http://pool').pathname;
    if (request.method !== 'GET') return reply(response, 405, { error: 'GET only' });
    if (path === '/pool/stats') return reply(response, 200, poolStats());
    const found = /^\/pool\/miner\/(0x[0-9a-f]{64})$/.exec(path);
    if (found) return reply(response, 200, minerStats(found[1]));
    reply(response, 404, { error: 'not found' });
  });

  // ---- start ---------------------------------------------------------------------------------
  // The wallet and the node are looked at before any port opens: whoever reads the figures
  // right after a start sees the pool as it is, not half started.
  log(`xtrapool-nostra ${POOL_VERSION}, Nostra ${appVersion}, pool address ${cfg.poolAddress}`);
  log(`fee ${cfg.feeBps / 100} %, payout from ${formatAmount(cfg.minPayout)} N, ${cfg.confirmations} confirmations, PPLNS window ${Number(cfg.windowTimes10) / 10} x the network difficulty`);
  await checkWallet();
  await refresh();
  const listening = [];
  const listen = (server, where, what) => new Promise((resolve, reject) => {
    server.once('error', reject).listen(where.port, where.host, () => { listening.push(server); log(`${what}: ${where.host}:${where.port}`); resolve(); });
  });
  try {
    if (cfg.listenPplns) await listen(minerServer('pplns'), cfg.listenPplns, `PPLNS miners${cfg.proxyProtocol ? ' (PROXY line expected)' : ''}`);
    if (cfg.listenSolo) await listen(minerServer('solo'), cfg.listenSolo, `solo miners${cfg.proxyProtocol ? ' (PROXY line expected)' : ''}`);
    if (cfg.stats) await listen(statsServer, cfg.stats, 'figures (read-only)');
  } catch (error) {
    for (const server of listening) { server.close(); server.http?.close(); }
    await checkers.close();
    rmSync(lock, { force: true });
    throw error;
  }

  const every = (ms, work) => {
    let busy = false;
    return setInterval(async () => { if (busy || stopping) return; busy = true; try { await work(); } catch (error) { log(`internal error: ${error.message}`); } busy = false; }, ms);
  };
  const timers = [
    every(cfg.statusMs, refresh),
    every(15_000, async () => {
      await settleBlocks();
      if (paying || !walletOk || chain.paused) return;
      paying = true;
      try { await checkPayments(); } finally { paying = false; }
    }),
    every(cfg.payoutMs, pay),
    every(10_000, () => {
      const t = now();
      for (const session of [...sessions.values()]) {
        if (t - session.last > 600) { log(`- ${short(session.address)}.${session.worker}: silent for 10 minutes`); dropSession(session); } else tune(session);
      }
      if (dirty && t % 30 < 10) save('periodic');
    }),
  ];

  const close = async () => {
    if (stopping) return;
    stopping = true;
    timers.forEach(clearInterval);
    wake();
    for (const server of listening) { server.close(); server.http?.close(); server.closeAllConnections?.(); server.http?.closeAllConnections?.(); }
    // A payment being sent is given a minute to finish: cut short, nobody would know if it left.
    for (let i = 0; paying && i < 600; i++) await new Promise(resolve => setTimeout(resolve, 100));
    save('stop');
    rmSync(lock, { force: true });
    await checkers.close();
    log('stopped, register written');
  };
  return { close, cfg, ledger, chain, sessions, pay, settleBlocks, refresh };
}

// Everything a start needs, checked before anything is opened.
function readConfig(o, { parseAmount, parseFee }) {
  const need = (name, value) => { if (value === undefined || value === null || value === '') throw new Error(`--${name} is missing`); return value; };
  const whole = (name, value, min, max) => {
    if (!/^\d{1,9}$/.test(String(value)) || Number(value) < min || Number(value) > max) throw new Error(`--${name} must be a whole number from ${min} to ${max}`);
    return Number(value);
  };
  const network = o.network ?? 'mainnet';
  if (!Object.hasOwn(NETWORKS, network)) throw new Error(`--network must be one of: ${Object.keys(NETWORKS).join(', ')}`);
  const app = need('nostra-app', o['nostra-app']);
  if (!existsSync(join(app, 'block.js')) || !existsSync(join(app, 'randomx.js')) || !existsSync(join(app, 'wallet.js'))) throw new Error(`--nostra-app: ${app} is not the "chain" folder of a Nostra release`);
  const poolAddress = String(need('pool-address', o['pool-address'])).toLowerCase();
  if (!/^0x[0-9a-f]{64}$/.test(poolAddress)) throw new Error('--pool-address: a Nostra address is 0x and 64 hex characters');
  const feeBps = parseFee(o.fee ?? '1');
  if (feeBps === null) throw new Error('--fee: a percentage from 0 to 100, with at most two decimals');
  const minPayout = parseAmount(o['min-payout'] ?? '1');
  if (minPayout === null || minPayout < 10_000_000n) throw new Error('--min-payout: an amount in N, 0.1 at least');
  const window = /^\d{1,3}(\.\d)?$/.test(o['pplns-window'] ?? '2') ? Math.round(Number(o['pplns-window'] ?? '2') * 10) : 0;
  if (window < 1) throw new Error('--pplns-window: a number like 2 or 1.5 (times the network difficulty)');
  const listenPplns = o['listen-pplns'] ? hostPort(o['listen-pplns']) : null, listenSolo = o['listen-solo'] ? hostPort(o['listen-solo']) : null;
  if (!listenPplns && !listenSolo) throw new Error('give --listen-pplns, --listen-solo, or both');
  const walletFile = o['wallet-file'] ?? '';
  return {
    app, network, poolAddress, feeBps, minPayout, listenPplns, listenSolo,
    api: whole('api', o.api ?? '4210', 1, 65535),
    state: need('state', o.state),
    stats: o.stats ? hostPort(o.stats) : null,
    // 20 is the chain's own wait before a reward can be spent.
    confirmations: whole('confirmations', o.confirmations ?? '31', 20, 100_000),
    windowTimes10: BigInt(window),
    startDiff: BigInt(whole('start-diff', o['start-diff'] ?? '5000', 1, 999_999_999)),
    minDiff: BigInt(whole('min-diff', o['min-diff'] ?? '100', 1, 999_999_999)),
    shareSeconds: whole('share-seconds', o['share-seconds'] ?? '15', 1, 600),
    payoutMs: whole('payout-interval', o['payout-interval'] ?? '600', 5, 86_400) * 1000,
    maxPayouts: whole('max-payouts', o['max-payouts'] ?? '8', 1, 8),
    maxSessions: whole('max-sessions', o['max-sessions'] ?? '5000', 1, 100_000),
    checkers: whole('checkers', o.checkers ?? String(Math.max(1, Math.min(4, availableParallelism() - 1))), 1, 64),
    proxyProtocol: Boolean(o['proxy-protocol']),
    walletFile, walletHome: o['wallet-home'] ?? process.env.HOME ?? '/tmp',
    password: o.password ?? null,
    statusMs: whole('status-ms', o['status-ms'] ?? '500', 100, 60_000),
    refreshMs: whole('refresh-ms', o['refresh-ms'] ?? '10000', 1000, 120_000),
    pollMs: whole('poll-ms', o['poll-ms'] ?? '20000', 100, 50_000),
  };
}

const OPTIONS = ['nostra-app', 'network', 'api', 'pool-address', 'state', 'listen-pplns', 'listen-solo', 'stats', 'fee', 'min-payout', 'confirmations', 'pplns-window',
  'start-diff', 'min-diff', 'share-seconds', 'payout-interval', 'max-payouts', 'max-sessions', 'checkers', 'wallet-file', 'wallet-home', 'status-ms', 'refresh-ms', 'poll-ms'];

const HELP = `xtrapool-nostra ${POOL_VERSION}: a pool server for Nostra, beside a Nostra node.

  node pool.mjs --nostra-app DIR --pool-address 0x.. --state FILE --listen-pplns ADDRESS:PORT [options]

  --nostra-app DIR        the "chain" folder of the installed Nostra release (~/nostra/app/chain)
  --network NAME          mainnet (default), testnet or local
  --api PORT              the node's local API (default 4210)
  --pool-address 0x..     the address every block is mined to: the pool wallet's own
  --state FILE            the register
  --listen-pplns A:P      where PPLNS miners connect
  --listen-solo A:P       where solo miners connect
  --stats A:P             read-only figures in JSON: /pool/stats, /pool/miner/<address>
  --fee PERCENT           pool fee (default 1)
  --min-payout N          a balance is paid from this amount (default 1)
  --confirmations N       blocks, the found one counted, before it is credited (default 31, 20 at least)
  --pplns-window X        size of the PPLNS window, in network difficulties (default 2)
  --wallet-file FILE      the pool's wallet file; with --password-stdin the pool pays from it
  --wallet-home DIR       a folder the pool may write to, for the wallet's own notes
  --password-stdin        read the wallet password from the first line of standard input
  --proxy-protocol        every miner connection starts with a PROXY line (relay of the pool server)
  --start-diff N, --min-diff N, --share-seconds N, --payout-interval SECONDS, --max-payouts N,
  --max-sessions N, --checkers N`;

if (isMainThread && process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    const { values } = parseArgs({
      options: { ...Object.fromEntries(OPTIONS.map(name => [name, { type: 'string' }])), 'proxy-protocol': { type: 'boolean' }, 'password-stdin': { type: 'boolean' }, help: { type: 'boolean', short: 'h' } },
    });
    if (values.help) { console.log(HELP); process.exit(0); }
    if (values['password-stdin']) {
      const text = await new Promise(resolve => { let all = ''; process.stdin.setEncoding('utf8').on('data', part => { all += part; }).on('end', () => resolve(all)).on('error', () => resolve(all)); });
      values.password = text.split('\n')[0].replace(/\r$/, '') || null;
    }
    const pool = await startPool(values);
    const stop = async () => { await pool.close(); process.exit(0); };
    process.once('SIGTERM', stop).once('SIGINT', stop);
  } catch (error) {
    console.error(`xtrapool-nostra: ${error.message}`);
    process.exit(1);
  }
}
