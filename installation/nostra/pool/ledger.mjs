// xtrapool-nostra: the pool's register. Shares of the PPLNS window, blocks found, what is
// owed, what was paid, and what the pool keeps. Amounts are BigInt units (1 N = 100,000,000
// units) in memory and decimal strings in the file. No Nostra code is needed here.
//
// Same rules as xtrapool-canary:
//   - a PPLNS share joins a window whose size is a sum of difficulties; a block does not
//     empty the window;
//   - a block is "pending" until it has enough confirmations; only then is it credited
//     ("confirmed"), or dropped ("orphaned") when the chain no longer has it;
//   - a payment is written down before it is sent (intent). An answer that never came
//     leaves the address set aside ("to check") until the register is corrected by hand
//     (register.mjs);
//   - a payment that was sent but can never reach a block (its counter was used by another
//     one) is made void: what it took from the balance comes back.
import { closeSync, existsSync, fsyncSync, openSync, readFileSync, renameSync, writeSync } from 'node:fs';

export const COIN = 100_000_000n;
export const VERSION = 1;

// "12.5" -> 1250000000n. Null when the text is not an amount.
export function parseAmount(text) {
  const found = /^(\d{1,12})(?:\.(\d{1,8}))?$/.exec(String(text).trim());
  if (!found) return null;
  return BigInt(found[1]) * COIN + BigInt((found[2] ?? '').padEnd(8, '0'));
}

// 1250000000n -> "12.5". What the pool keeps can go below zero (a network fee it had to cover).
export function formatAmount(units) {
  const signed = BigInt(units), value = signed < 0n ? -signed : signed;
  const whole = value / COIN, part = String(value % COIN).padStart(8, '0').replace(/0+$/, '');
  return `${signed < 0n ? '-' : ''}${part ? `${whole}.${part}` : whole}`;
}

// "1" -> 100 basis points, "0.5" -> 50. Null when it is not a percentage from 0 to 100 with
// at most two decimals.
export function parseFee(text) {
  const found = /^(\d{1,3})(?:\.(\d{1,2}))?$/.exec(String(text).trim());
  if (!found) return null;
  const bps = Number(found[1]) * 100 + Number((found[2] ?? '').padEnd(2, '0'));
  return bps <= 10_000 ? bps : null;
}

// The process that holds a register's lock (FILE.lock, written by the pool), or null: a
// lock left by a pool that is gone (a power cut) does not count. The process must still
// be a pool (Linux: /proc).
export function lockHolder(lock) {
  let pid;
  try { pid = Number(readFileSync(lock, 'utf8').trim()); } catch { return null; }
  if (!Number.isInteger(pid) || pid < 1 || pid === process.pid) return null;
  try { return readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes('pool.mjs') ? pid : null; } catch { return null; }
}

const big = value => BigInt(value ?? 0);

export class Ledger {
  constructor(data = {}) {
    this.shares = (data.shares ?? []).map(s => ({ a: s.a, d: big(s.d), t: s.t }));
    this.blocks = (data.blocks ?? []).map(b => ({
      ...b,
      reward: b.reward == null ? null : big(b.reward),
      fee: big(b.fee),
      netDiff: String(b.netDiff ?? '0'),
      weights: Object.fromEntries(Object.entries(b.weights ?? {}).map(([a, w]) => [a, big(w)])),
      credits: Object.fromEntries(Object.entries(b.credits ?? {}).map(([a, c]) => [a, big(c)])),
    }));
    this.accounts = new Map(Object.entries(data.accounts ?? {}).map(([a, v]) => [a, { balance: big(v.balance), paid: big(v.paid), fees: big(v.fees) }]));
    this.payments = (data.payments ?? []).map(p => ({ ...p, amount: big(p.amount), fee: big(p.fee), debit: big(p.debit ?? big(p.amount) + big(p.fee)) }));
    const intent = i => ({ ...i, send: big(i.send), fee: big(i.fee) });
    this.unresolved = (data.unresolved ?? []).map(intent);
    this.intent = null;
    // A payment was being sent when the pool stopped: nobody knows if it left.
    if (data.intent) this.unresolved.push(intent(data.intent));
    this.kept = big(data.kept);
    this.bucket = new Map(); // address -> the share entry of the current minute
    this.bucketMinute = -1;
  }

  static load(path) {
    if (!existsSync(path)) return new Ledger();
    const data = JSON.parse(readFileSync(path, 'utf8'));
    if (data.version !== VERSION) throw new Error(`register ${path}: version ${data.version}, this program reads version ${VERSION}`);
    return new Ledger(data);
  }

  toJSON() {
    const text = map => Object.fromEntries(Object.entries(map).map(([a, v]) => [a, String(v)]));
    return {
      version: VERSION,
      kept: String(this.kept),
      accounts: Object.fromEntries([...this.accounts].map(([a, v]) => [a, { balance: String(v.balance), paid: String(v.paid), fees: String(v.fees) }])),
      blocks: this.blocks.map(b => ({ ...b, reward: b.reward == null ? null : String(b.reward), fee: String(b.fee), weights: text(b.weights), credits: text(b.credits) })),
      payments: this.payments.map(p => ({ ...p, amount: String(p.amount), fee: String(p.fee), debit: String(p.debit) })),
      intent: this.intent && { ...this.intent, send: String(this.intent.send), fee: String(this.intent.fee) },
      unresolved: this.unresolved.map(i => ({ ...i, send: String(i.send), fee: String(i.fee) })),
      shares: this.shares.map(s => ({ a: s.a, d: String(s.d), t: s.t })),
    };
  }

  // Written beside the file, synced, then renamed over it: a cut never leaves half a register.
  save(path) {
    const temp = `${path}.new`;
    const file = openSync(temp, 'w', 0o600);
    try {
      writeSync(file, JSON.stringify(this.toJSON()));
      fsyncSync(file);
    } finally {
      closeSync(file);
    }
    renameSync(temp, path);
  }

  account(address) {
    let account = this.accounts.get(address);
    if (!account) this.accounts.set(address, account = { balance: 0n, paid: 0n, fees: 0n });
    return account;
  }

  // Adds a PPLNS share and drops the oldest ones beyond `window` (a sum of difficulties).
  // Shares of one address in the same minute are kept as one entry.
  addShare(address, difficulty, t, window) {
    const minute = Math.floor(t / 60);
    if (minute !== this.bucketMinute) { this.bucket.clear(); this.bucketMinute = minute; }
    const entry = this.bucket.get(address);
    if (entry && this.shares.includes(entry)) entry.d += difficulty;
    else {
      const made = { a: address, d: difficulty, t };
      this.shares.push(made);
      this.bucket.set(address, made);
    }
    let total = this.shares.reduce((sum, s) => sum + s.d, 0n);
    while (this.shares.length > 1 && total - this.shares[0].d >= window) total -= this.shares.shift().d;
  }

  windowWeights() {
    const weights = {};
    for (const s of this.shares) weights[s.a] = (weights[s.a] ?? 0n) + s.d;
    return weights;
  }

  // A block the node accepted. Who gets what is fixed now (the window as it stands, or the
  // finder alone in solo); the amounts are worked out when the block is confirmed.
  addBlock({ mode, finder, worker, height, id, netDiff, t, reward = null }) {
    const weights = mode === 'solo' ? { [finder]: 1n } : this.windowWeights();
    if (!Object.keys(weights).length) weights[finder] = 1n;
    const block = { mode, finder, worker, height, id, netDiff: String(netDiff), t, reward, fee: 0n, status: 'pending', weights, credits: {} };
    this.blocks.push(block);
    return block;
  }

  // The chain kept the block: fee to the pool, the rest shared by weight. Units lost to
  // rounding stay with the pool.
  confirmBlock(index, reward, feeBps) {
    const block = this.blocks[index];
    if (!block || block.status !== 'pending') return null;
    const fee = (reward * BigInt(feeBps)) / 10_000n;
    const net = reward - fee;
    const total = Object.values(block.weights).reduce((sum, w) => sum + w, 0n);
    let given = 0n;
    for (const [address, weight] of Object.entries(block.weights)) {
      const credit = (net * weight) / total;
      if (credit === 0n) continue;
      block.credits[address] = credit;
      this.account(address).balance += credit;
      given += credit;
    }
    block.reward = reward;
    block.fee = fee;
    block.status = 'confirmed';
    block.weights = {};
    this.kept += reward - given;
    return block;
  }

  orphanBlock(index) {
    const block = this.blocks[index];
    if (!block || block.status !== 'pending') return null;
    block.status = 'orphaned';
    block.weights = {};
    return block;
  }

  isBlocked(address) {
    return this.unresolved.some(i => i.addr === address);
  }

  owed() {
    let sum = 0n;
    for (const account of this.accounts.values()) sum += account.balance;
    return sum;
  }

  // What blocks still waiting for their confirmations would give this address, as far as
  // the reward is known.
  pendingOf(address, feeBps) {
    let sum = 0n;
    for (const block of this.blocks) {
      if (block.status !== 'pending' || block.reward == null) continue;
      const total = Object.values(block.weights).reduce((all, w) => all + w, 0n);
      const weight = block.weights[address];
      if (!weight || !total) continue;
      const net = block.reward - (block.reward * BigInt(feeBps)) / 10_000n;
      sum += (net * weight) / total;
    }
    return sum;
  }

  // Balances to pay, biggest first. An address set aside is left out.
  payable(minPayout) {
    return [...this.accounts]
      .filter(([address, account]) => account.balance >= minPayout && !this.isBlocked(address))
      .map(([address, account]) => [address, account.balance])
      .sort((a, b) => (a[1] < b[1] ? 1 : a[1] > b[1] ? -1 : 0));
  }

  // `send` leaves for the miner, `fee` is the network fee taken from the same balance.
  beginPayment(address, send, fee, t) {
    if (this.intent) throw new Error('a payment is already being sent');
    if (send + fee > this.account(address).balance) throw new Error('payment above the balance');
    this.intent = { addr: address, send, fee, t };
  }

  // `nonce`: the payment's counter in the pool's account, as the node gives it (null: not known).
  finishPayment(id, fee, t, nonce = null) {
    const intent = this.intent;
    if (!intent) throw new Error('no payment is being sent');
    const account = this.account(intent.addr);
    // The fee the wallet really charged may differ from the estimate: what the balance cannot
    // cover comes out of what the pool keeps, never out of another miner's balance.
    const debit = intent.send + fee > account.balance ? account.balance : intent.send + fee;
    account.balance -= debit;
    account.paid += intent.send;
    account.fees += fee;
    this.kept -= intent.send + fee - debit;
    const payment = { t, addr: intent.addr, amount: intent.send, fee, debit, id, height: null, nonce: nonce == null ? null : String(nonce) };
    this.payments.push(payment);
    this.intent = null;
    return payment;
  }

  // A payment that can never reach a block: everything it changed is put back.
  voidPayment(id) {
    const payment = this.payments.find(p => p.id === id);
    if (!payment || payment.void) return null;
    const account = this.account(payment.addr);
    account.balance += payment.debit;
    account.paid -= payment.amount;
    account.fees -= payment.fee;
    this.kept += payment.amount + payment.fee - payment.debit;
    payment.void = true;
    return payment;
  }

  // By hand, once it is known what became of a payment set aside: `id` when it did leave
  // (it is then written as paid), null when it did not (the balance stays as it is).
  resolveUnresolved(index, id, fee, t, nonce = null) {
    const intent = this.unresolved[index];
    if (!intent) return null;
    if (this.intent) throw new Error('a payment is being sent');
    this.unresolved.splice(index, 1);
    if (id) { this.intent = intent; this.finishPayment(id, fee ?? intent.fee, t, nonce); }
    return intent;
  }

  abortPayment() {
    this.intent = null;
  }

  // The answer was lost: the balance is kept as it is and the address is set aside.
  suspendPayment() {
    if (!this.intent) return;
    this.unresolved.push(this.intent);
    this.intent = null;
  }

  totals() {
    let paid = 0n, fees = 0n;
    for (const account of this.accounts.values()) { paid += account.paid; fees += account.fees; }
    return { owed: this.owed(), paid, fees, kept: this.kept };
  }
}
