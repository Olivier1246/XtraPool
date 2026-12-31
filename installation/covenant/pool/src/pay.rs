//! Paying the miners: one transfer for up to 49 addresses, built and signed by the
//! Covenant Standard project's own program (`cvn_sign`), handed to the node, then followed
//! until it is in a block. The network fee of a transfer is shared among the addresses it
//! pays, in proportion to what each is paid.
//!
//! The order is what makes a payment safe to interrupt: the register is written first,
//! then the node is asked. An answer that does not come back leaves the addresses set
//! aside for a person to look at; nothing is ever sent twice by the pool itself.

use crate::ledger::{fmt_cvn, lines_for, Line};
use crate::node::NodeError;
use crate::{log, now, stratum, Pool};
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

/// Addresses in one transfer: 50 coins at most, one of them the pool's change.
const ADDRESSES_PER_TRANSFER: usize = 49;
/// No coin smaller than this can be made (0.0001 CVN).
pub const SMALLEST_COIN: u64 = 10_000;
/// Transfers in one round: the coins of one are tied up until its block.
const TRANSFERS_PER_ROUND: usize = 20;
/// A transfer in no block this many blocks after it was sent is a person's to look at
/// (a node that mines drops a transfer that has waited two hours: 160 blocks).
const LATE_AFTER_BLOCKS: u64 = 400;

/// Asks the project's program whether a text is a CVN address (its built-in check).
pub fn address_is_valid(pool: &Pool, addr: &str) -> Result<bool, String> {
    if !stratum::is_address_shaped(addr) {
        return Ok(false);
    }
    let status = Command::new(&pool.cfg.cvn_sign)
        .args(["check", addr])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "the pool cannot check addresses for now".to_string())?;
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("the pool cannot check addresses for now".into()),
    }
}

/// The address of the key the pool pays with, as `cvn_sign` reads it.
pub fn address_of_key(cvn_sign: &std::path::Path, key: &std::path::Path) -> Result<String, String> {
    let output = Command::new(cvn_sign).arg("address").arg(key).stdin(Stdio::null()).output().map_err(|e| format!("{}: {e}", cvn_sign.display()))?;
    if !output.status.success() {
        return Err(format!("cvn_sign address {}: {}", key.display(), String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace().find(|word| stratum::is_address_shaped(word)).map(str::to_string).ok_or_else(|| format!("cvn_sign address {}: no address in its answer", key.display()))
}

fn note(pool: &Pool, text: &str) {
    let mut last = pool.last_payout_note.lock().unwrap();
    if *last != text {
        log(text);
        *last = text.to_string();
    }
}

/// One payout round.
pub fn pay(pool: &Pool) {
    let Some(key) = pool.cfg.key.as_ref() else { return };
    for _ in 0..TRANSFERS_PER_ROUND {
        if pool.stop.load(Ordering::Relaxed) {
            return;
        }
        let payable: Vec<(String, u64)> = pool.state.lock().unwrap().payable(pool.cfg.min_payout).into_iter().take(ADDRESSES_PER_TRANSFER).collect();
        let lines = lines_for(&payable, pool.cfg.payment_fee, SMALLEST_COIN);
        if lines.is_empty() {
            return;
        }
        // The pool's coins, as the node lists them now (a coin a waiting transfer spends
        // is left out by the node).
        let coins = match pool.node.get_text(&format!("/utxos?address={}", pool.cfg.pool_address)) {
            Ok(coins) => coins,
            Err(e) => return note(pool, &format!("payouts not done: the pool's coins were not listed ({e})")),
        };
        let coins_path = pool.cfg.state_path.with_extension("coins.json");
        if let Err(e) = std::fs::File::create(&coins_path).and_then(|mut f| f.write_all(coins.as_bytes())) {
            return note(pool, &format!("payouts not done: {}: {e}", coins_path.display()));
        }
        let fee: u64 = lines.iter().map(|l| l.fee).sum();
        let sent: u64 = lines.iter().map(|l| l.send).sum();
        let mut command = Command::new(&pool.cfg.cvn_sign);
        command.arg("build").arg("--network").arg(&pool.network).arg("--key").arg(key).arg("--coins").arg(&coins_path).arg("--fee").arg(fmt_cvn(fee));
        for line in &lines {
            command.arg("--pay").arg(format!("{}={}", line.addr, fmt_cvn(line.send)));
        }
        let built = command.stdin(Stdio::null()).output();
        let _ = std::fs::remove_file(&coins_path);
        let transfer = match built {
            Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout).trim().to_string(),
            Ok(output) => {
                let why: String = String::from_utf8_lossy(&output.stderr).trim().chars().take(300).collect();
                return note(pool, &format!("payouts not done: the transfer of {} CVN to {} address(es) was not built: {why}", fmt_cvn(sent), lines.len()));
            }
            Err(e) => return note(pool, &format!("payouts not done: {}: {e}", pool.cfg.cvn_sign.display())),
        };
        if !transfer_pays(&transfer, &lines, fee) {
            return note(pool, "payouts not done: the transfer built is not the one asked for (nothing was sent)");
        }

        // The register first, then the node.
        {
            let mut state = pool.state.lock().unwrap();
            state.begin_payment(lines.clone(), now());
            if let Err(e) = state.save(&pool.cfg.state_path) {
                state.abort_payment();
                log(&format!("payouts stopped: REGISTER NOT WRITTEN ({e}), nothing was sent"));
                return;
            }
        }
        match pool.node.post_transaction(&transfer) {
            Ok(txid) => {
                let mut state = pool.state.lock().unwrap();
                state.finish_payment(&txid, now(), pool.tip_height.load(Ordering::Relaxed));
                if let Err(e) = state.save(&pool.cfg.state_path) {
                    log(&format!("REGISTER NOT WRITTEN after a payment: {e}"));
                }
                drop(state);
                log(&format!("paid {} CVN to {} address(es) (network fee {}), transfer {txid}", fmt_cvn(sent), lines.len(), fmt_cvn(fee)));
                *pool.last_payout_note.lock().unwrap() = String::new();
            }
            Err(e @ (NodeError::Refused(..) | NodeError::Connect(_))) => {
                let mut state = pool.state.lock().unwrap();
                state.abort_payment();
                let _ = state.save(&pool.cfg.state_path);
                drop(state);
                return note(pool, &format!("payout of {} CVN to {} address(es) not sent: {e}", fmt_cvn(sent), lines.len()));
            }
            Err(e) => {
                let mut state = pool.state.lock().unwrap();
                state.suspend_payment();
                let _ = state.save(&pool.cfg.state_path);
                drop(state);
                log(&format!(
                    "PAYMENT TO CHECK: {} CVN to {} address(es): {e}. These addresses are not paid again until the register is corrected by hand",
                    fmt_cvn(sent),
                    lines.len()
                ));
                return;
            }
        }
        if payable.len() < ADDRESSES_PER_TRANSFER {
            return;
        }
    }
}

/// Whether a built transfer pays exactly the lines asked for, with the fee asked for: the
/// pool reads it again before it debits anybody.
fn transfer_pays(transfer: &str, lines: &[Line], fee: u64) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(transfer) else { return false };
    let Some(outputs) = value.get("outputs").and_then(Value::as_array) else { return false };
    // The fee asked for; change too small to be a coin joins it, out of the pool's own coins.
    if !value.get("free_will_offering").and_then(Value::as_u64).is_some_and(|stated| stated >= fee && stated < fee + SMALLEST_COIN) {
        return false;
    }
    let paid = |addr: &str| -> Vec<u64> { outputs.iter().filter(|o| o.get("recipient").and_then(Value::as_str) == Some(addr)).filter_map(|o| o.get("amount").and_then(Value::as_u64)).collect() };
    // Every line once, and nothing to anybody else but the pool itself (its change).
    let witness = value.get("witness").and_then(Value::as_str).unwrap_or("");
    lines.iter().all(|line| paid(&line.addr) == vec![line.send])
        && outputs.iter().all(|o| {
            let to = o.get("recipient").and_then(Value::as_str).unwrap_or("");
            to == witness || lines.iter().any(|line| line.addr == to)
        })
        && outputs.len() <= lines.len() + 1
}

/// Looks in the chain's blocks for the transfers that still wait for one.
pub fn follow_payments(pool: &Pool) {
    let (since, scanned) = {
        let state = pool.state.lock().unwrap();
        match state.waiting_since() {
            Some(since) => (since, state.pay_scan),
            None => return,
        }
    };
    let tip = pool.tip_height.load(Ordering::Relaxed);
    let mut from = scanned.max(since).max(1);
    while from <= tip && !pool.stop.load(Ordering::Relaxed) {
        let blocks = match pool.node.get(&format!("/blocks/batch?start={from}")) {
            Ok(Value::Array(blocks)) if !blocks.is_empty() => blocks,
            _ => break,
        };
        let mut state = pool.state.lock().unwrap();
        for block in &blocks {
            let Some(height) = block.get("current_height").and_then(Value::as_u64) else { continue };
            for tx in block.get("transactions").and_then(Value::as_array).into_iter().flatten() {
                if let Some(txid) = tx.get("tx_id").and_then(Value::as_str) {
                    let lines = state.settle_payment(txid, height);
                    if lines > 0 {
                        log(&format!("transfer {txid} is in block {height} ({lines} address(es) paid)"));
                    }
                }
            }
            from = from.max(height + 1);
        }
        // The newest blocks can still be replaced: they are read again next time.
        state.pay_scan = from.saturating_sub(3).max(state.pay_scan);
        state.dirty = true;
        if state.waiting_since().is_none() {
            break;
        }
    }
    let late = pool.state.lock().unwrap().flag_late(tip, LATE_AFTER_BLOCKS);
    for txid in late {
        log(&format!("PAYMENT TO CHECK: transfer {txid} is in no block {LATE_AFTER_BLOCKS} blocks after it was sent. Its addresses were debited; see the documentation before sending anything again"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(addr: &str, send: u64, fee: u64) -> Line {
        Line { addr: addr.into(), debit: send + fee, send, fee }
    }

    #[test]
    fn a_built_transfer_is_read_again() {
        let lines = vec![line("CVN_a", 2_000_000_000, 60_000), line("CVN_b", 500_000_000, 40_000)];
        let good = r#"{"version":1,"outputs":[{"recipient":"CVN_a","amount":2000000000},{"recipient":"CVN_b","amount":500000000},{"recipient":"CVN_pool","amount":2499900000}],"free_will_offering":100000,"witness":"CVN_pool"}"#;
        assert!(transfer_pays(good, &lines, 100_000));
        // Another fee, another amount, an address nobody asked for, a line missing.
        assert!(!transfer_pays(good, &lines, 100_001));
        assert!(transfer_pays(good, &lines, 99_000));
        assert!(!transfer_pays(good, &lines, 80_000));
        assert!(!transfer_pays(&good.replace("500000000}", "500000001}"), &lines, 100_000));
        assert!(!transfer_pays(&good.replace("\"recipient\":\"CVN_pool\"", "\"recipient\":\"CVN_x\""), &lines, 100_000));
        assert!(!transfer_pays(good, &lines[..1], 100_000));
        assert!(!transfer_pays("not json", &lines, 100_000));
        // No change at all is fine.
        let exact = r#"{"outputs":[{"recipient":"CVN_a","amount":2000000000},{"recipient":"CVN_b","amount":500000000}],"free_will_offering":100000,"witness":"CVN_pool"}"#;
        assert!(transfer_pays(exact, &lines, 100_000));
    }
}
