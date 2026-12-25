//! The pool's register: shares of the PPLNS window, blocks found, what is owed, what was
//! paid. One JSON file, written whole (temporary file, then rename). Amounts are in
//! feathers (1 CANARY = 100 000 000 feathers), never in floating point.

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
}

/// A payment handed to the node. It is written to the register BEFORE the node is asked,
/// so that a crash or a lost answer can never lead to paying twice.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Intent {
    pub t: u64,
    pub addr: String,
    /// Taken from the balance: `send` + `fee`.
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
    pub unresolved: Vec<Intent>,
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
                if let Some(intent) = state.intent.take() {
                    state.unresolved.push(intent);
                    state.dirty = true;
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

    pub fn begin_payment(&mut self, addr: &str, send: u64, fee: u64, t: u64) {
        self.intent = Some(Intent { t, addr: addr.to_string(), debit: send + fee, send, fee });
        self.dirty = true;
    }

    /// The node gave a transaction: the balance is debited.
    pub fn finish_payment(&mut self, txid: &str, t: u64) {
        let Some(intent) = self.intent.take() else { return };
        let account = self.accounts.entry(intent.addr.clone()).or_default();
        account.balance = account.balance.saturating_sub(intent.debit);
        account.paid += intent.send;
        account.fees += intent.fee;
        self.payments.push(Payment { t, addr: intent.addr, amount: intent.send, fee: intent.fee, txid: txid.to_string() });
        if self.payments.len() > KEPT_PAYMENTS {
            let extra = self.payments.len() - KEPT_PAYMENTS;
            self.payments.drain(0..extra);
        }
        self.dirty = true;
    }

    /// The node refused before sending anything: nothing is debited.
    pub fn abort_payment(&mut self) {
        if self.intent.take().is_some() {
            self.dirty = true;
        }
    }

    /// The answer was lost: the balance is kept as it is and the address is set aside.
    pub fn suspend_payment(&mut self) {
        if let Some(intent) = self.intent.take() {
            self.unresolved.push(intent);
            self.dirty = true;
        }
    }
}

/// "12.5" -> feathers. At most 8 decimals, no sign, no exponent.
pub fn parse_canary(text: &str) -> Option<u64> {
    let text = text.trim();
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || frac.len() > 8 || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let frac: u64 = format!("{frac:0<8}").parse().ok()?;
    whole.checked_mul(COIN)?.checked_add(frac)
}

pub fn fmt_canary(feathers: u64) -> String {
    format!("{}.{:08}", feathers / COIN, feathers % COIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REWARD: u64 = 875_500_000;

    #[test]
    fn amounts() {
        assert_eq!(parse_canary("1"), Some(COIN));
        assert_eq!(parse_canary("8.755"), Some(REWARD));
        assert_eq!(parse_canary("0.00000001"), Some(1));
        assert_eq!(parse_canary("0.000000001"), None);
        assert_eq!(parse_canary("-1"), None);
        assert_eq!(parse_canary("1e3"), None);
        assert_eq!(parse_canary(""), None);
        assert_eq!(fmt_canary(REWARD), "8.75500000");
        assert_eq!(parse_canary(&fmt_canary(123_456_789_012)), Some(123_456_789_012));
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
        s.begin_payment("a", 5 * COIN - 1000, 1000, 7);
        s.finish_payment("tx1", 8);
        assert_eq!(s.accounts["a"].balance, 0);
        assert_eq!(s.accounts["a"].paid, 5 * COIN - 1000);
        assert_eq!(s.accounts["a"].fees, 1000);
        assert_eq!(s.payments.len(), 1);
        assert!(s.intent.is_none());
        // Refused by the node: nothing moves.
        s.accounts.get_mut("b").unwrap().balance = 2 * COIN;
        s.begin_payment("b", 2 * COIN - 1000, 1000, 9);
        s.abort_payment();
        assert_eq!(s.accounts["b"].balance, 2 * COIN);
        assert_eq!(s.payable(COIN).len(), 1);
        // Answer lost: balance kept, address set aside.
        s.begin_payment("b", 2 * COIN - 1000, 1000, 10);
        s.suspend_payment();
        assert_eq!(s.accounts["b"].balance, 2 * COIN);
        assert!(s.payable(COIN).is_empty());
        assert_eq!(s.unresolved.len(), 1);
    }

    #[test]
    fn save_load_and_interrupted_payment() {
        let dir = std::env::temp_dir().join(format!("xp-canary-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let mut s = State::load(&path).unwrap();
        assert_eq!(s.version, 1);
        s.accounts.insert("a".into(), Account { balance: 3 * COIN, ..Account::default() });
        s.add_share("a", 10, 1, 100.0);
        s.add_block(Mode::Pplns, "a", "rig", 12, "hh", REWARD, 100, 10.0, 2);
        s.begin_payment("a", 3 * COIN - 500, 500, 3);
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
