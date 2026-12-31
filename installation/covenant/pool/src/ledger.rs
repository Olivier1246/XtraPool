//! The pool's register: shares of the PPLNS window, blocks found, what is owed, what was
//! paid. One JSON file, written whole (temporary file, then rename). Amounts are in
//! units (1 CVN = 100 000 000 units), never in floating point. A payment is one transfer to
//! several addresses (up to 49): it is written here before the node is asked.

#![allow(clippy::manual_checked_ops, clippy::unnecessary_sort_by)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;

pub const COIN: u64 = 100_000_000;
const KEPT_PAYMENTS: usize = 1000;
const KEPT_BLOCKS: usize = 2000;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Pplns,
    Solo,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum BlockStatus {
    Pending,
    Confirmed,
    Orphaned,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Share {
    pub addr: String,
    pub diff: u64,
    pub t: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BlockRec {
    pub height: u64,
    pub hash: String,
    pub mode: Mode,
    pub finder: String,
    pub worker: String,
    pub t: u64,
    /// What the pool address received for this block.
    pub reward: u64,
    /// What the pool keeps: its fee, plus the rounding remainder of the split.
    pub fee: u64,
    pub net_diff: f64,
    pub status: BlockStatus,
    /// Address and amount, credited to the balances when the block is confirmed.
    pub credits: Vec<(String, u64)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Account {
    /// Confirmed and not yet sent.
    pub balance: u64,
    /// Received by the miner.
    pub paid: u64,
    /// Network fees of those payments, taken from the miner's balance.
    pub fees: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Payment {
    pub t: u64,
    pub addr: String,
    pub amount: u64,
    pub fee: u64,
    pub txid: String,
    /// The chain's height when the transfer was handed to the node.
    pub sent_height: u64,
    /// The block the transfer was seen in; none while it waits for one.
    pub height: Option<u64>,
    /// Still in no block long after it was sent: a person must look.
    #[serde(default)]
    pub flagged: bool,
}

/// One address of a transfer: what it receives and its part of the network fee.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub addr: String,
    /// Taken from the balance: `send` + `fee`.
    pub debit: u64,
    pub send: u64,
    pub fee: u64,
}

/// A transfer handed to the node. It is written to the register BEFORE the node is asked,
/// so that a crash or a lost answer can never lead to paying twice.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Intent {
    pub t: u64,
    pub lines: Vec<Line>,
}

/// A line of a transfer whose outcome is unknown.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Unresolved {
    pub t: u64,
    pub addr: String,
    pub debit: u64,
    pub send: u64,
    pub fee: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct State {
    pub version: u32,
    pub shares: VecDeque<Share>,
    pub blocks: Vec<BlockRec>,
    pub accounts: BTreeMap<String, Account>,
    pub payments: Vec<Payment>,
    /// The payment in progress, if any.
    pub intent: Option<Intent>,
    /// Payments whose outcome is unknown. Their addresses are not paid again until a
    /// person has looked (see the documentation: "paiement à vérifier").
    pub unresolved: Vec<Unresolved>,
    /// Blocks up to this height were read for the transfers that wait for one.
    #[serde(default)]
    pub pay_scan: u64,
    /// Kept by the pool on confirmed blocks.
    pub kept: u64,
    #[serde(skip)]
    pub dirty: bool,
}

impl State {
    pub fn load(path: &Path) -> Result<State, String> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut state: State = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                // A payment in progress when the pool stopped: its outcome is unknown.
                if state.intent.is_some() {
                    state.suspend_payment();
                }
                Ok(state)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State { version: 1, ..State::default() }),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let mut file = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(&bytes).and_then(|_| file.sync_all()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.dirty = false;
        Ok(())
    }

    /// Adds a PPLNS share and drops the oldest ones beyond `window` (a sum of difficulties).
    pub fn add_share(&mut self, addr: &str, diff: u64, t: u64, window: f64) {
        self.shares.push_back(Share { addr: addr.to_string(), diff, t });
        let mut total: u128 = self.shares.iter().map(|s| u128::from(s.diff)).sum();
        while self.shares.len() > 1 {
            let oldest = u128::from(self.shares[0].diff);
            if ((total - oldest) as f64) < window {
                break;
            }
            total -= oldest;
            self.shares.pop_front();
        }
        self.dirty = true;
    }

    /// Records a block the node accepted, with the split of its reward.
    #[allow(clippy::too_many_arguments)]
    pub fn add_block(&mut self, mode: Mode, finder: &str, worker: &str, height: u64, hash: &str, reward: u64, fee_bps: u64, net_diff: f64, t: u64) -> &BlockRec {
        let fee = (u128::from(reward) * u128::from(fee_bps) / 10_000) as u64;
        let to_split = reward - fee;
        let mut credits: Vec<(String, u64)> = Vec::new();
        match mode {
            Mode::Solo => credits.push((finder.to_string(), to_split)),
            Mode::Pplns => {
                let mut weights: BTreeMap<&str, u128> = BTreeMap::new();
                for share in &self.shares {
                    *weights.entry(share.addr.as_str()).or_default() += u128::from(share.diff);
                }
                let total: u128 = weights.values().sum();
                if total == 0 {
                    credits.push((finder.to_string(), to_split));
                } else {
                    for (addr, weight) in weights {
                        let part = (u128::from(to_split) * weight / total) as u64;
                        if part > 0 {
                            credits.push((addr.to_string(), part));
                        }
                    }
                }
            }
        }
        let credited: u64 = credits.iter().map(|(_, v)| *v).sum();
        self.blocks.push(BlockRec {
            height,
            hash: hash.to_string(),
            mode,
            finder: finder.to_string(),
            worker: worker.to_string(),
            t,
            reward,
            fee: reward - credited,
            net_diff,
            status: BlockStatus::Pending,
            credits,
        });
        self.dirty = true;
        self.blocks.last().unwrap()
    }

    /// The block is deep enough and still on the chain: its credits become balances.
    pub fn confirm_block(&mut self, index: usize) {
        let block = &mut self.blocks[index];
        if block.status != BlockStatus::Pending {
            return;
        }
        block.status = BlockStatus::Confirmed;
        self.kept += block.fee;
        for (addr, value) in block.credits.clone() {
            self.accounts.entry(addr).or_default().balance += value;
        }
        self.trim_blocks();
        self.dirty = true;
    }

    /// The block is no longer on the chain: its credits are dropped.
    pub fn orphan_block(&mut self, index: usize) {
        if self.blocks[index].status == BlockStatus::Pending {
            self.blocks[index].status = BlockStatus::Orphaned;
            self.trim_blocks();
            self.dirty = true;
        }
    }

    fn trim_blocks(&mut self) {
        let mut settled = self.blocks.iter().filter(|b| b.status != BlockStatus::Pending).count();
        if settled > KEPT_BLOCKS {
            self.blocks.retain(|b| {
                if b.status != BlockStatus::Pending && settled > KEPT_BLOCKS {
                    settled -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }

    /// Credits of `addr` in blocks that are not confirmed yet.
    pub fn pending_of(&self, addr: &str) -> u64 {
        self.blocks
            .iter()
            .filter(|b| b.status == BlockStatus::Pending)
            .flat_map(|b| b.credits.iter())
            .filter(|(a, _)| a == addr)
            .map(|(_, v)| *v)
            .sum()
    }

    pub fn is_blocked(&self, addr: &str) -> bool {
        self.unresolved.iter().any(|i| i.addr == addr)
    }

    /// Addresses to pay now, largest balance first.
    pub fn payable(&self, min_payout: u64) -> Vec<(String, u64)> {
        let mut list: Vec<(String, u64)> = self
            .accounts
            .iter()
            .filter(|(addr, account)| account.balance >= min_payout && account.balance > 0 && !self.is_blocked(addr))
            .map(|(addr, account)| (addr.clone(), account.balance))
            .collect();
        list.sort_by(|a, b| b.1.cmp(&a.1));
        list
    }

    pub fn begin_payment(&mut self, lines: Vec<Line>, t: u64) {
        self.intent = Some(Intent { t, lines });
        self.dirty = true;
    }

    /// The node holds the transfer: the balances are debited.
    pub fn finish_payment(&mut self, txid: &str, t: u64, sent_height: u64) {
        let Some(intent) = self.intent.take() else { return };
        for line in intent.lines {
            let account = self.accounts.entry(line.addr.clone()).or_default();
            account.balance = account.balance.saturating_sub(line.debit);
            account.paid += line.send;
            account.fees += line.fee;
            self.payments.push(Payment { t, addr: line.addr, amount: line.send, fee: line.fee, txid: txid.to_string(), sent_height, height: None, flagged: false });
        }
        // The oldest are dropped, never one that still waits for a block.
        while self.payments.len() > KEPT_PAYMENTS && self.payments[0].height.is_some() {
            self.payments.remove(0);
        }
        self.dirty = true;
    }

    /// The transfer `txid` is in the block at `height`.
    pub fn settle_payment(&mut self, txid: &str, height: u64) -> usize {
        let mut lines = 0;
        for payment in self.payments.iter_mut().filter(|p| p.height.is_none() && p.txid == txid) {
            payment.height = Some(height);
            payment.flagged = false;
            lines += 1;
        }
        if lines > 0 {
            self.dirty = true;
        }
        lines
    }

    /// The lowest height at which a transfer that still waits for a block was sent.
    pub fn waiting_since(&self) -> Option<u64> {
        self.payments.iter().filter(|p| p.height.is_none()).map(|p| p.sent_height).min()
    }

    /// Transfers that wait for a block since more than `blocks` blocks: marked, and given
    /// back once each so that the journal says so.
    pub fn flag_late(&mut self, tip: u64, blocks: u64) -> Vec<String> {
        let mut late: Vec<String> = Vec::new();
        for payment in self.payments.iter_mut().filter(|p| p.height.is_none() && !p.flagged && tip > p.sent_height + blocks) {
            payment.flagged = true;
            if !late.contains(&payment.txid) {
                late.push(payment.txid.clone());
            }
        }
        if !late.is_empty() {
            self.dirty = true;
        }
        late
    }

    pub fn late_payments(&self) -> usize {
        let mut seen: Vec<&str> = Vec::new();
        for payment in self.payments.iter().filter(|p| p.flagged) {
            if !seen.contains(&payment.txid.as_str()) {
                seen.push(&payment.txid);
            }
        }
        seen.len()
    }

    /// The node refused before sending anything: nothing is debited.
    pub fn abort_payment(&mut self) {
        if self.intent.take().is_some() {
            self.dirty = true;
        }
    }

    /// The answer was lost: the balances are kept as they are and the addresses set aside.
    pub fn suspend_payment(&mut self) {
        if let Some(intent) = self.intent.take() {
            for line in intent.lines {
                self.unresolved.push(Unresolved { t: intent.t, addr: line.addr, debit: line.debit, send: line.send, fee: line.fee });
            }
            self.dirty = true;
        }
    }
}

/// Shares the network fee of one transfer among the addresses it pays, in proportion to
/// what each is paid, rounded up to a unit: the parts add up to `fee` or a few units more,
/// and the transfer states exactly their sum. An address whose part would leave it less
/// than `least` is left out (its balance waits for more).
pub fn lines_for(payable: &[(String, u64)], fee: u64, least: u64) -> Vec<Line> {
    let mut chosen: Vec<(String, u64)> = payable.to_vec();
    loop {
        let total: u128 = chosen.iter().map(|(_, v)| u128::from(*v)).sum();
        if total == 0 {
            return Vec::new();
        }
        let lines: Vec<Line> = chosen
            .iter()
            .map(|(addr, debit)| {
                let part = (u128::from(fee) * u128::from(*debit)).div_ceil(total) as u64;
                Line { addr: addr.clone(), debit: *debit, send: debit.saturating_sub(part), fee: part.min(*debit) }
            })
            .collect();
        let before = chosen.len();
        chosen = lines.iter().filter(|l| l.send >= least).map(|l| (l.addr.clone(), l.debit)).collect();
        if chosen.len() == before {
            return lines;
        }
    }
}

/// "12.5" -> units. At most 8 decimals, no sign, no exponent.
pub fn parse_cvn(text: &str) -> Option<u64> {
    let text = text.trim();
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || frac.len() > 8 || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let frac: u64 = format!("{frac:0<8}").parse().ok()?;
    whole.checked_mul(COIN)?.checked_add(frac)
}

pub fn fmt_cvn(feathers: u64) -> String {
    format!("{}.{:08}", feathers / COIN, feathers % COIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REWARD: u64 = 875_500_000;
    const _: () = assert!(COIN == 100_000_000);

    #[test]
    fn amounts() {
        assert_eq!(parse_cvn("1"), Some(COIN));
        assert_eq!(parse_cvn("8.755"), Some(REWARD));
        assert_eq!(parse_cvn("0.00000001"), Some(1));
        assert_eq!(parse_cvn("0.000000001"), None);
        assert_eq!(parse_cvn("-1"), None);
        assert_eq!(parse_cvn("1e3"), None);
        assert_eq!(parse_cvn(""), None);
        assert_eq!(fmt_cvn(REWARD), "8.75500000");
        assert_eq!(parse_cvn(&fmt_cvn(123_456_789_012)), Some(123_456_789_012));
    }

    #[test]
    fn solo_block() {
        let mut s = State::default();
        s.add_share("other", 50, 1, 1000.0);
        let b = s.add_block(Mode::Solo, "finder", "rig", 10, "h", REWARD, 100, 2791.0, 5).clone();
        assert_eq!(b.fee, 8_755_000);
        assert_eq!(b.credits, vec![("finder".to_string(), REWARD - 8_755_000)]);
        assert_eq!(b.fee + b.credits[0].1, REWARD);
    }

    #[test]
    fn pplns_split_and_window() {
        let mut s = State::default();
        // Window of 100: the first share of "old" falls out once 100 newer units are in.
        s.add_share("old", 40, 1, 100.0);
        s.add_share("a", 30, 2, 100.0);
        s.add_share("b", 30, 3, 100.0);
        assert_eq!(s.shares.len(), 3);
        s.add_share("a", 40, 4, 100.0);
        assert_eq!(s.shares.iter().map(|x| x.addr.as_str()).collect::<Vec<_>>(), vec!["a", "b", "a"]);
        let b = s.add_block(Mode::Pplns, "a", "rig", 11, "h", REWARD, 100, 50.0, 9).clone();
        let fee = 8_755_000;
        let split = REWARD - fee;
        assert_eq!(b.credits, vec![("a".to_string(), split * 70 / 100), ("b".to_string(), split * 30 / 100)]);
        let credited: u64 = b.credits.iter().map(|c| c.1).sum();
        assert_eq!(credited + b.fee, REWARD);
        assert!(b.fee >= fee && b.fee - fee < 2);
        // The window is not emptied by a block.
        assert_eq!(s.shares.len(), 3);
        assert_eq!(s.pending_of("a"), split * 70 / 100);
        s.confirm_block(0);
        assert_eq!(s.pending_of("a"), 0);
        assert_eq!(s.accounts["a"].balance, split * 70 / 100);
        assert_eq!(s.kept, b.fee);
        s.confirm_block(0);
        assert_eq!(s.accounts["a"].balance, split * 70 / 100);
    }

    #[test]
    fn fee_zero_and_orphan() {
        let mut s = State::default();
        s.add_share("a", 10, 1, 100.0);
        let b = s.add_block(Mode::Pplns, "a", "", 12, "h", REWARD, 0, 10.0, 2).clone();
        assert_eq!(b.fee, 0);
        assert_eq!(b.credits[0].1, REWARD);
        s.orphan_block(0);
        assert_eq!(s.pending_of("a"), 0);
        assert!(s.accounts.is_empty());
        s.confirm_block(0);
        assert!(s.accounts.is_empty());
    }

    #[test]
    fn payments() {
        let mut s = State::default();
        s.accounts.insert("a".into(), Account { balance: 5 * COIN, ..Account::default() });
        s.accounts.insert("b".into(), Account { balance: COIN / 2, ..Account::default() });
        assert_eq!(s.payable(COIN), vec![("a".to_string(), 5 * COIN)]);
        let line = |addr: &str, debit: u64, fee: u64| Line { addr: addr.into(), debit, send: debit - fee, fee };
        s.begin_payment(vec![line("a", 5 * COIN, 1000)], 7);
        s.finish_payment("tx1", 8, 100);
        assert_eq!(s.accounts["a"].balance, 0);
        assert_eq!(s.accounts["a"].paid, 5 * COIN - 1000);
        assert_eq!(s.accounts["a"].fees, 1000);
        assert_eq!(s.payments.len(), 1);
        assert!(s.intent.is_none());
        // Waiting for a block, then seen in one.
        assert_eq!(s.waiting_since(), Some(100));
        assert!(s.flag_late(400, 400).is_empty());
        assert_eq!(s.flag_late(501, 400), vec!["tx1".to_string()]);
        assert!(s.flag_late(600, 400).is_empty());
        assert_eq!(s.late_payments(), 1);
        assert_eq!(s.settle_payment("tx1", 502), 1);
        assert_eq!((s.payments[0].height, s.late_payments(), s.waiting_since()), (Some(502), 0, None));
        assert_eq!(s.settle_payment("tx1", 503), 0);
        // Refused by the node: nothing moves.
        s.accounts.get_mut("b").unwrap().balance = 2 * COIN;
        s.begin_payment(vec![line("b", 2 * COIN, 1000)], 9);
        s.abort_payment();
        assert_eq!(s.accounts["b"].balance, 2 * COIN);
        assert_eq!(s.payable(COIN).len(), 1);
        // Answer lost: balance kept, address set aside.
        s.begin_payment(vec![line("b", 2 * COIN, 1000)], 10);
        s.suspend_payment();
        assert_eq!(s.accounts["b"].balance, 2 * COIN);
        assert!(s.payable(COIN).is_empty());
        assert_eq!(s.unresolved.len(), 1);
    }

    #[test]
    fn one_transfer_for_several_addresses() {
        // 0.001 CVN of fee shared in proportion, rounded up: never less than the fee.
        let payable = vec![("a".to_string(), 30 * COIN), ("b".to_string(), 10 * COIN), ("c".to_string(), COIN)];
        let lines = lines_for(&payable, 100_000, 10_000);
        assert_eq!(lines.iter().map(|l| l.fee).collect::<Vec<_>>(), vec![73_171, 24_391, 2_440]);
        assert!(lines.iter().map(|l| l.fee).sum::<u64>() >= 100_000);
        assert!(lines.iter().all(|l| l.send + l.fee == l.debit));
        // An address that would receive less than a coin can hold is left for later, and
        // the fee is shared again among the others.
        let small = vec![("a".to_string(), 30 * COIN), ("dust".to_string(), 10_000)];
        let lines = lines_for(&small, 100_000, 10_000);
        assert_eq!(lines, vec![Line { addr: "a".into(), debit: 30 * COIN, send: 30 * COIN - 100_000, fee: 100_000 }]);
        assert!(lines_for(&[], 100_000, 10_000).is_empty());

        let mut s = State::default();
        for (addr, balance) in &payable {
            s.accounts.insert(addr.clone(), Account { balance: *balance, ..Account::default() });
        }
        s.begin_payment(lines_for(&payable, 100_000, 10_000), 5);
        s.finish_payment("tx9", 6, 40);
        assert_eq!(s.payments.len(), 3);
        assert!(s.accounts.values().all(|a| a.balance == 0));
        assert_eq!(s.accounts["b"].paid + s.accounts["b"].fees, 10 * COIN);
        assert_eq!(s.settle_payment("tx9", 41), 3);
    }

    #[test]
    fn save_load_and_interrupted_payment() {
        let dir = std::env::temp_dir().join(format!("xp-covenant-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let mut s = State::load(&path).unwrap();
        assert_eq!(s.version, 1);
        s.accounts.insert("a".into(), Account { balance: 3 * COIN, ..Account::default() });
        s.add_share("a", 10, 1, 100.0);
        s.add_block(Mode::Pplns, "a", "rig", 12, "hh", REWARD, 100, 10.0, 2);
        s.begin_payment(vec![Line { addr: "a".into(), debit: 3 * COIN, send: 3 * COIN - 500, fee: 500 }], 3);
        s.save(&path).unwrap();
        let again = State::load(&path).unwrap();
        assert_eq!(again.accounts["a"].balance, 3 * COIN);
        assert_eq!(again.blocks.len(), 1);
        assert_eq!(again.shares.len(), 1);
        assert!(again.intent.is_none());
        assert_eq!(again.unresolved.len(), 1);
        assert!(again.payable(COIN).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
