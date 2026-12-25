//! Jobs and share checks. The proof-of-work code is the project's own (canary-consensus,
//! canary-pow); this file only calls it, the way the project's libcanary_ffi does.

use canary_consensus::{Block, Header, SealAttempt};
use canary_primitives::Hash;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

/// One block template handed out to the miners.
pub struct Job {
    pub id: String,
    pub height: u64,
    pub prev: String,
    /// The whole block of the node's template, unsealed.
    pub block: Vec<u8>,
    /// Its header with nonce and vector cleared: what the miners receive.
    pub header: Vec<u8>,
    pub net_target: [u8; 32],
    pub net_diff: f64,
    /// Value of the first coinbase output: what the pool address receives.
    pub reward: u64,
    /// Nonces already accepted for this job.
    pub seen: Mutex<HashSet<u64>>,
    /// A block of this height was already given to the node by the pool.
    pub solved: AtomicBool,
}

/// Header of `block` with nonce and vector cleared.
pub fn header_of(block: &[u8]) -> Option<Vec<u8>> {
    let mut parsed = Block::decode(block).ok()?;
    parsed.header.nonce = 0;
    parsed.header.vector.clear();
    Some(Block { header: parsed.header, txs: Vec::new() }.encode_header())
}

/// Cheap check: `vector` is in the lattice of `nonce`, short enough, and gives a block
/// hash below `target`. It does not prove that the vector is the one the search returns.
pub fn precheck(header: &[u8], nonce: u64, vector: &[i64], target: &[u8; 32]) -> Option<[u8; 32]> {
    let mut header: Header = Block::decode_header(header).ok()?;
    if vector.len() != usize::from(header.dimension) {
        return None;
    }
    header.nonce = nonce;
    header.vector.clear();
    let seed = header.lattice_seed();
    header.vector = vector.to_vec();
    let hash = header.hash();
    canary_pow::verify_stored(&seed.0, header.dimension, header.f_millis, vector, &hash, &Hash(*target)).ok()?;
    Some(hash.0)
}

/// Full check: runs the lattice search for `nonce` again (the costly part) and returns the
/// block hash it leads to, when there is a vector.
pub fn ticket(header: &[u8], nonce: u64) -> Option<[u8; 32]> {
    let mut header: Header = Block::decode_header(header).ok()?;
    match header.attempt(nonce) {
        SealAttempt::Miss => None,
        SealAttempt::Ticket | SealAttempt::Solved => Some(header.hash().0),
    }
}

/// The block ready for submitblock.
pub fn seal(block: &[u8], nonce: u64) -> Option<Vec<u8>> {
    let mut parsed = Block::decode(block).ok()?;
    match parsed.header.attempt(nonce) {
        SealAttempt::Miss => None,
        SealAttempt::Ticket | SealAttempt::Solved => Some(parsed.encode()),
    }
}

/// Share target of a difficulty: (2^256 - 1) / diff. Difficulty 1 accepts every ticket.
pub fn target_for(diff: u64) -> [u8; 32] {
    let d = u128::from(diff.max(1));
    let mut out = [0u8; 32];
    let mut rem: u128 = 0;
    for byte in out.iter_mut() {
        let cur = (rem << 8) | 0xff;
        *byte = (cur / d) as u8;
        rem = cur % d;
    }
    out
}

/// Tickets needed on average for a hash below `target`: 2^256 / target.
pub fn diff_of_target(target: &[u8; 32]) -> f64 {
    let Some(first) = target.iter().position(|b| *b != 0) else {
        return f64::INFINITY;
    };
    let mut mantissa: u64 = 0;
    for i in 0..8 {
        mantissa = (mantissa << 8) | u64::from(*target.get(first + i).unwrap_or(&0));
    }
    2f64.powi(64 + 8 * first as i32) / mantissa as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(target_for(1), [0xff; 32]);
        let two = target_for(2);
        assert_eq!(two[0], 0x7f);
        assert!(two[1..].iter().all(|b| *b == 0xff));
        let t = target_for(1 << 20);
        assert_eq!(&t[..3], &[0, 0, 0x0f]);
        assert!((diff_of_target(&t) / 1_048_576.0 - 1.0).abs() < 1e-9);
        assert!((diff_of_target(&target_for(2791)) / 2791.0 - 1.0).abs() < 1e-9);
        assert!((diff_of_target(&[0xff; 32]) - 1.0).abs() < 1e-9);
        assert!(diff_of_target(&[0; 32]).is_infinite());
        // A harder difficulty always gives a lower target.
        assert!(target_for(33) < target_for(32));
    }
}
