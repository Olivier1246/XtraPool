// Tests of the pool's register. Run: node --test ledger.test.mjs
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { COIN, Ledger, formatAmount, parseAmount, parseFee } from './ledger.mjs';

const A = `0x${'a'.repeat(64)}`, B = `0x${'b'.repeat(64)}`, C = `0x${'c'.repeat(64)}`;
const REWARD = 8_918_378_994n; // 89.18378994 N, a mainnet block
const sum = ledger => { const t = ledger.totals(); return t.owed + t.paid + t.fees + t.kept; };

test('amounts and fees are read and written exactly', () => {
  assert.equal(parseAmount('12.5'), 1_250_000_000n);
  assert.equal(parseAmount('0.00000001'), 1n);
  assert.equal(parseAmount('89.18378994'), REWARD);
  for (const bad of ['', '1.', '.5', '1.123456789', '-1', '1e3', 'abc', '1 2']) assert.equal(parseAmount(bad), null, bad);
  assert.equal(formatAmount(REWARD), '89.18378994');
  assert.equal(formatAmount(1n), '0.00000001');
  assert.equal(formatAmount(5n * COIN), '5');
  assert.equal(formatAmount(0n), '0');
  assert.equal(formatAmount(-195_200n), '-0.001952');
  assert.equal(formatAmount(-3n * COIN), '-3');
  assert.equal(parseFee('1'), 100);
  assert.equal(parseFee('0.5'), 50);
  assert.equal(parseFee('0'), 0);
  assert.equal(parseFee('100'), 10_000);
  for (const bad of ['100.01', '101', '1.234', '-1', 'x', '']) assert.equal(parseFee(bad), null, bad);
});

test('the PPLNS window is a sum of difficulties and keeps the newest shares', () => {
  const ledger = new Ledger();
  for (let i = 0; i < 10; i++) ledger.addShare(i % 2 ? A : B, 100n, 1000 + i * 60, 500n);
  const total = ledger.shares.reduce((all, s) => all + s.d, 0n);
  assert.equal(total, 500n);
  assert.deepEqual(ledger.windowWeights(), { [A]: 300n, [B]: 200n }); // the last five: A B A B A
});

test('shares of one address in one minute are one entry', () => {
  const ledger = new Ledger();
  for (let i = 0; i < 50; i++) ledger.addShare(A, 10n, 6000 + i, 1_000_000n);
  ledger.addShare(B, 10n, 6010, 1_000_000n);
  assert.equal(ledger.shares.length, 2);
  assert.deepEqual(ledger.windowWeights(), { [A]: 500n, [B]: 10n });
  ledger.addShare(A, 10n, 6060, 1_000_000n); // the next minute
  assert.equal(ledger.shares.length, 3);
});

test('a block does not empty the window, and is credited only when confirmed', () => {
  const ledger = new Ledger();
  ledger.addShare(A, 300n, 100, 1000n);
  ledger.addShare(B, 100n, 100, 1000n);
  const block = ledger.addBlock({ mode: 'pplns', finder: B, worker: 'w', height: 10, id: 'x', netDiff: 500n, t: 100 });
  assert.equal(block.status, 'pending');
  assert.equal(ledger.owed(), 0n);
  assert.equal(ledger.shares.length, 2);
  block.reward = REWARD;
  assert.equal(ledger.pendingOf(A, 100), ((REWARD - REWARD / 100n) * 3n) / 4n);
  ledger.confirmBlock(0, REWARD, 100);
  const net = REWARD - REWARD / 100n;
  assert.equal(ledger.account(A).balance, (net * 3n) / 4n);
  assert.equal(ledger.account(B).balance, net / 4n);
  assert.equal(sum(ledger), REWARD);
  assert.ok(ledger.kept >= REWARD / 100n);
  assert.equal(ledger.pendingOf(A, 100), 0n);
  assert.equal(ledger.confirmBlock(0, REWARD, 100), null); // never twice
  assert.equal(sum(ledger), REWARD);
});

test('shares that come after a block do not change who it pays', () => {
  const ledger = new Ledger();
  ledger.addShare(A, 100n, 100, 1000n);
  ledger.addBlock({ mode: 'pplns', finder: A, worker: 'w', height: 10, id: 'x', netDiff: 500n, t: 100 });
  ledger.addShare(C, 900n, 160, 1000n);
  ledger.confirmBlock(0, REWARD, 0);
  assert.equal(ledger.account(A).balance, REWARD);
  assert.equal(ledger.account(C).balance, 0n);
});

test('a solo block pays its finder alone, less the fee', () => {
  const ledger = new Ledger();
  ledger.addShare(A, 100n, 100, 1000n); // a PPLNS miner
  ledger.addBlock({ mode: 'solo', finder: B, worker: 'w', height: 11, id: 'y', netDiff: 500n, t: 100 });
  ledger.confirmBlock(0, REWARD, 150);
  assert.equal(ledger.account(B).balance, REWARD - (REWARD * 150n) / 10_000n);
  assert.equal(ledger.account(A).balance, 0n);
  assert.equal(ledger.kept, (REWARD * 150n) / 10_000n);
});

test('a PPLNS block found with an empty window goes to its finder', () => {
  const ledger = new Ledger();
  ledger.addBlock({ mode: 'pplns', finder: A, worker: 'w', height: 12, id: 'z', netDiff: 500n, t: 100 });
  ledger.confirmBlock(0, REWARD, 100);
  assert.equal(ledger.account(A).balance, REWARD - REWARD / 100n);
});

test('an orphan credits nothing', () => {
  const ledger = new Ledger();
  ledger.addShare(A, 100n, 100, 1000n);
  ledger.addBlock({ mode: 'pplns', finder: A, worker: 'w', height: 10, id: 'x', netDiff: 500n, t: 100 });
  ledger.orphanBlock(0);
  assert.equal(ledger.blocks[0].status, 'orphaned');
  assert.equal(sum(ledger), 0n);
  assert.equal(ledger.confirmBlock(0, REWARD, 100), null);
});

test('rounding never creates or loses a unit', () => {
  const ledger = new Ledger();
  let rewards = 0n;
  for (let i = 0; i < 200; i++) {
    ledger.addShare([A, B, C][i % 3], BigInt(1 + ((i * 7919) % 97)), 100 + i * 61, 150n);
    ledger.addBlock({ mode: i % 5 ? 'pplns' : 'solo', finder: [A, B, C][(i * 5) % 3], worker: 'w', height: i, id: String(i), netDiff: 75n, t: 100 });
    const reward = REWARD + BigInt(i * 1237);
    if (i % 11) { ledger.confirmBlock(i, reward, 137); rewards += reward; } else ledger.orphanBlock(i);
    assert.equal(sum(ledger), rewards);
  }
});

test('a payment: the network fee comes out of the miner\'s balance', () => {
  const ledger = new Ledger();
  ledger.addBlock({ mode: 'solo', finder: A, worker: 'w', height: 1, id: 'x', netDiff: 1n, t: 1 });
  ledger.confirmBlock(0, REWARD, 100);
  const balance = ledger.account(A).balance, fee = 1_125_800n;
  assert.deepEqual(ledger.payable(COIN), [[A, balance]]);
  ledger.beginPayment(A, balance - fee, fee, 50);
  assert.throws(() => ledger.beginPayment(A, 1n, 0n, 50), /already/);
  ledger.finishPayment('id1', fee, 51);
  assert.equal(ledger.account(A).balance, 0n);
  assert.equal(ledger.account(A).paid, balance - fee);
  assert.equal(ledger.account(A).fees, fee);
  assert.deepEqual(ledger.payments[0], { t: 51, addr: A, amount: balance - fee, fee, debit: balance, id: 'id1', height: null, nonce: null });
  assert.equal(sum(ledger), REWARD);
  assert.deepEqual(ledger.payable(COIN), []);
});

test('a payment above the balance is refused', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 100n;
  assert.throws(() => ledger.beginPayment(A, 100n, 1n, 1), /above the balance/);
  assert.equal(ledger.intent, null);
});

test('a fee higher than expected is taken from what the pool keeps, never from another miner', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 1000n;
  ledger.account(B).balance = 500n;
  ledger.kept = 50n;
  ledger.beginPayment(A, 990n, 10n, 1);
  ledger.finishPayment('id', 30n, 2); // the wallet charged 30, not 10
  assert.equal(ledger.account(A).balance, 0n);
  assert.equal(ledger.account(B).balance, 500n);
  assert.equal(ledger.kept, 30n);
  assert.equal(sum(ledger), 1550n);
});

test('a refused payment changes nothing; a lost answer sets the address aside', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 5n * COIN;
  ledger.account(B).balance = 3n * COIN;
  ledger.beginPayment(A, 4n * COIN, 1000n, 1);
  ledger.abortPayment();
  assert.equal(ledger.account(A).balance, 5n * COIN);
  assert.equal(ledger.payable(COIN).length, 2);
  ledger.beginPayment(A, 4n * COIN, 1000n, 2);
  ledger.suspendPayment();
  assert.equal(ledger.account(A).balance, 5n * COIN); // kept as it is
  assert.ok(ledger.isBlocked(A));
  assert.deepEqual(ledger.payable(COIN), [[B, 3n * COIN]]);
  assert.equal(ledger.unresolved.length, 1);
});

test('a payment that can never reach a block is made void: the balance comes back, once', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 1000n;
  ledger.account(B).balance = 500n;
  ledger.kept = 50n;
  const before = sum(ledger);
  ledger.beginPayment(A, 990n, 10n, 1);
  const payment = ledger.finishPayment('lost', 10n, 2, 78n);
  assert.equal(payment.nonce, '78');
  assert.equal(ledger.account(A).balance, 0n);
  assert.ok(ledger.voidPayment('lost'));
  assert.equal(ledger.account(A).balance, 1000n);
  assert.equal(ledger.account(A).paid, 0n);
  assert.equal(ledger.account(A).fees, 0n);
  assert.equal(ledger.account(B).balance, 500n);
  assert.equal(sum(ledger), before);
  assert.equal(ledger.voidPayment('lost'), null); // never twice
  assert.equal(ledger.voidPayment('unknown'), null);
  assert.equal(ledger.account(A).balance, 1000n);
  assert.deepEqual(ledger.payable(1n).map(([a]) => a), [A, B]); // and it is paid again
});

test('a void payment whose fee came partly from the pool gives that part back to the pool', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 1000n;
  ledger.kept = 50n;
  ledger.beginPayment(A, 990n, 10n, 1);
  ledger.finishPayment('lost', 30n, 2); // 20 more than expected, taken from what the pool keeps
  assert.equal(ledger.kept, 30n);
  ledger.voidPayment('lost');
  assert.equal(ledger.account(A).balance, 1000n);
  assert.equal(ledger.kept, 50n);
  const again = new Ledger(JSON.parse(JSON.stringify(ledger.toJSON())));
  assert.equal(again.payments[0].void, true);
  assert.equal(again.payments[0].debit, 1000n);
  assert.equal(again.voidPayment('lost'), null);
});

test('a payment set aside is settled by hand: it left, or it did not', () => {
  const ledger = new Ledger();
  ledger.account(A).balance = 5n * COIN;
  ledger.account(B).balance = 3n * COIN;
  ledger.beginPayment(A, 4n * COIN, 1000n, 1);
  ledger.suspendPayment();
  ledger.beginPayment(B, 2n * COIN, 1000n, 2);
  ledger.suspendPayment();
  assert.deepEqual(ledger.payable(1n), []);
  // A's payment did leave
  ledger.resolveUnresolved(0, 'seen-on-chain', 1200n, 9, 4n);
  assert.equal(ledger.account(A).balance, 5n * COIN - 4n * COIN - 1200n);
  assert.equal(ledger.account(A).paid, 4n * COIN);
  assert.equal(ledger.payments[0].id, 'seen-on-chain');
  assert.ok(!ledger.isBlocked(A));
  // B's did not
  ledger.resolveUnresolved(0, null);
  assert.equal(ledger.account(B).balance, 3n * COIN);
  assert.ok(!ledger.isBlocked(B));
  assert.equal(ledger.resolveUnresolved(0, null), null);
  assert.equal(sum(ledger), 8n * COIN);
});

test('the file: written whole, read back the same, and a payment cut in two is set aside', () => {
  const folder = mkdtempSync(join(tmpdir(), 'ledger-'));
  try {
    const path = join(folder, 'state.json');
    const ledger = new Ledger();
    ledger.addShare(A, 100n, 100, 1000n);
    ledger.addShare(B, 50n, 100, 1000n);
    ledger.addBlock({ mode: 'pplns', finder: A, worker: 'w', height: 1, id: 'one', netDiff: 500n, t: 100 });
    ledger.addBlock({ mode: 'pplns', finder: B, worker: 'w', height: 2, id: 'two', netDiff: 500n, t: 101, reward: REWARD });
    ledger.confirmBlock(0, REWARD, 100);
    ledger.beginPayment(A, COIN, 1000n, 5);
    ledger.finishPayment('paid', 1000n, 6);
    ledger.save(path);
    const again = Ledger.load(path);
    assert.deepEqual(again.toJSON(), ledger.toJSON());
    assert.equal(again.blocks[1].reward, REWARD);
    assert.equal(again.pendingOf(B, 100), ledger.pendingOf(B, 100));
    // stopped between "written down" and "answer": nobody knows if it left
    ledger.beginPayment(B, COIN, 1000n, 7);
    ledger.save(path);
    const cut = Ledger.load(path);
    assert.equal(cut.intent, null);
    assert.ok(cut.isBlocked(B));
    assert.equal(cut.account(B).balance, ledger.account(B).balance);
    assert.deepEqual(cut.payable(1n).map(([a]) => a), [A]);
    cut.save(path);
    assert.ok(Ledger.load(path).isBlocked(B)); // and it stays set aside
    assert.equal(Ledger.load(join(folder, 'none.json')).blocks.length, 0);
    writeFileSync(path, JSON.stringify({ ...JSON.parse(readFileSync(path, 'utf8')), version: 99 }));
    assert.throws(() => Ledger.load(path), /version 99/);
  } finally {
    rmSync(folder, { recursive: true });
  }
});
