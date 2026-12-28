#!/usr/bin/env node
// xtrapool-nostra: the register, by hand. To look at it at any time, and to correct it in
// the two cases the pool leaves to a person. The pool must be stopped for a correction
// (systemctl stop nostra-pool): this refuses to write while it runs. The register is
// copied beside itself before any change.
//
//   node register.mjs show     --state FILE
//   node register.mjs sent     --state FILE --address 0x.. --payment ID [--fee N]
//        a payment "to check" did leave: it is written as paid (ID: its id on the chain)
//   node register.mjs not-sent --state FILE --address 0x..
//        a payment "to check" did not leave: the balance stays, the address is paid again
//   node register.mjs void     --state FILE --payment ID
//        a payment written as paid never reached a block and never will: its amount
//        goes back to the miner's balance
import { copyFileSync, existsSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { Ledger, formatAmount, lockHolder, parseAmount } from './ledger.mjs';

const fail = text => { console.error(`register: ${text}`); process.exit(1); };
let parsed;
try {
  parsed = parseArgs({ allowPositionals: true, options: { state: { type: 'string' }, address: { type: 'string' }, payment: { type: 'string' }, fee: { type: 'string' }, help: { type: 'boolean', short: 'h' } } });
} catch (error) { fail(error.message); }
const { values, positionals: [command] } = parsed;
if (values.help || !command) {
  console.log(`Usage:
  node register.mjs show     --state FILE
  node register.mjs sent     --state FILE --address 0x.. --payment ID [--fee N]
  node register.mjs not-sent --state FILE --address 0x..
  node register.mjs void     --state FILE --payment ID
The pool must be stopped for sent, not-sent and void.`);
  process.exit(values.help ? 0 : 1);
}
if (!values.state) fail('--state FILE is missing');
let ledger;
try { ledger = Ledger.load(values.state); } catch (error) { fail(error.message); }
const address = (values.address ?? '').toLowerCase();
const when = t => new Date(t * 1000).toISOString().replace('T', ' ').slice(0, 19);

function change(what, work) {
  const holder = lockHolder(`${values.state}.lock`);
  if (holder) fail(`the pool is running (process ${holder}): stop it first, it would write over this change.`);
  let copy = `${values.state}.before-${new Date().toISOString().replace(/[-:]/g, '').slice(0, 15)}`;
  for (let n = 2; existsSync(copy); n++) copy = `${copy.replace(/-\d+$/, '')}-${n}`; // two changes in the same second
  work();
  copyFileSync(values.state, copy);
  ledger.save(values.state);
  console.log(`${what}\nThe register as it was: ${copy}`);
}

if (command === 'show') {
  const totals = ledger.totals(), count = status => ledger.blocks.filter(b => b.status === status).length;
  console.log(`Blocks: ${count('pending')} waiting, ${count('confirmed')} confirmed, ${count('orphaned')} orphaned`);
  console.log(`Owed to miners: ${formatAmount(totals.owed)} N   paid: ${formatAmount(totals.paid)} N   network fees: ${formatAmount(totals.fees)} N   kept by the pool: ${formatAmount(totals.kept)} N`);
  const owed = [...ledger.accounts].filter(([, a]) => a.balance > 0n).sort((x, y) => (x[1].balance < y[1].balance ? 1 : -1));
  for (const [who, account] of owed.slice(0, 30)) console.log(`  ${who}  ${formatAmount(account.balance)} N${ledger.isBlocked(who) ? '   (set aside: payment to check)' : ''}`);
  if (owed.length > 30) console.log(`  ... and ${owed.length - 30} more`);
  console.log(`Payments to check: ${ledger.unresolved.length}`);
  for (const intent of ledger.unresolved) console.log(`  ${when(intent.t)}  ${formatAmount(intent.send)} N to ${intent.addr} (fee expected ${formatAmount(intent.fee)} N)`);
  const open = ledger.payments.filter(p => p.height == null && !p.void), made = ledger.payments.filter(p => p.void);
  console.log(`Payments sent and not in a block yet: ${open.length}`);
  for (const p of open) console.log(`  ${when(p.t)}  ${formatAmount(p.amount)} N to ${p.addr}  ${p.id}${p.dropped ? '   (the wallet no longer keeps it)' : ''}`);
  console.log(`Payments made void: ${made.length}`);
  for (const p of made) console.log(`  ${when(p.t)}  ${formatAmount(p.amount)} N to ${p.addr}  ${p.id}`);
} else if (command === 'sent' || command === 'not-sent') {
  if (!/^0x[0-9a-f]{64}$/.test(address)) fail('--address: a Nostra address is 0x and 64 hex characters');
  const found = ledger.unresolved.map((intent, index) => ({ intent, index })).filter(({ intent }) => intent.addr === address);
  if (!found.length) fail(`no payment to check for ${address}`);
  if (found.length > 1) fail(`${found.length} payments to check for ${address}: this tool settles one. Ask for help before going on.`);
  const { intent, index } = found[0];
  if (command === 'sent') {
    const id = (values.payment ?? '').toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(id)) fail('--payment: the id of the payment on the chain, 64 hex characters');
    if (ledger.payments.some(p => p.id === id)) fail(`payment ${id} is already in the register`);
    const fee = values.fee === undefined ? intent.fee : parseAmount(values.fee);
    if (fee === null) fail('--fee: an amount in N, as the chain shows it');
    change(`Written as paid: ${formatAmount(intent.send)} N to ${address}, network fee ${formatAmount(fee)} N, payment ${id}.`, () => ledger.resolveUnresolved(index, id, fee, Math.floor(Date.now() / 1000)));
  } else change(`Written as not sent: ${formatAmount(intent.send)} N to ${address}. The balance is unchanged and the pool will pay it.`, () => ledger.resolveUnresolved(index, null));
} else if (command === 'void') {
  const id = (values.payment ?? '').toLowerCase();
  const payment = ledger.payments.find(p => p.id === id);
  if (!payment) fail(`no payment ${id || '(--payment is missing)'} in the register`);
  if (payment.void) fail('this payment is already void');
  change(`Made void: ${formatAmount(payment.amount)} N to ${payment.addr}, payment ${id}. ${formatAmount(payment.debit)} N are back in the miner's balance and the pool will pay them.`, () => ledger.voidPayment(id));
} else fail(`unknown command "${command}" (show, sent, not-sent, void)`);
