//! Who may open one more connection. Pure bookkeeping: no socket, no clock of its own.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

/// What the limits count as "one address": an IPv4 address, or an IPv6 /64 (one home or one
/// server usually holds a whole /64, so counting single IPv6 addresses would limit nothing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    V4([u8; 4]),
    V6([u8; 8]),
}

pub fn key_of(ip: IpAddr) -> Key {
    match ip.to_canonical() {
        IpAddr::V4(v4) => Key::V4(v4.octets()),
        IpAddr::V6(v6) => {
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(&Ipv6Addr::octets(&v6)[..8]);
            Key::V6(prefix)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Too many connections open from this address.
    PerAddress,
    /// Too many new connections from this address in the current minute.
    TooFast,
    /// Too many connections open in all.
    Full,
}

struct Entry {
    open: usize,
    minute_start: Instant,
    new_this_minute: u32,
}

pub struct Limits {
    max_per_address: usize,
    new_per_minute: u32,
    max_connections: usize,
    open: usize,
    refused: u64,
    by_address: HashMap<Key, Entry>,
}

const MINUTE: Duration = Duration::from_secs(60);
/// Above this many addresses in the table, the idle ones are dropped before a new one is added.
const TABLE_SWEEP: usize = 20_000;

impl Limits {
    pub fn new(max_per_address: usize, new_per_minute: u32, max_connections: usize) -> Self {
        Limits {
            max_per_address,
            new_per_minute,
            max_connections,
            open: 0,
            refused: 0,
            by_address: HashMap::new(),
        }
    }

    /// One more connection from `key` at `now`. Every `Ok` must be followed by one `release`.
    /// A refused attempt still counts in the minute: knocking faster does not help.
    pub fn admit(&mut self, key: Key, now: Instant) -> Result<(), Refusal> {
        if self.by_address.len() >= TABLE_SWEEP {
            self.forget_old(now);
        }
        let entry = self.by_address.entry(key).or_insert(Entry {
            open: 0,
            minute_start: now,
            new_this_minute: 0,
        });
        if now.duration_since(entry.minute_start) >= MINUTE {
            entry.minute_start = now;
            entry.new_this_minute = 0;
        }
        entry.new_this_minute = entry.new_this_minute.saturating_add(1);
        let refusal = if entry.new_this_minute > self.new_per_minute {
            Some(Refusal::TooFast)
        } else if entry.open >= self.max_per_address {
            Some(Refusal::PerAddress)
        } else if self.open >= self.max_connections {
            Some(Refusal::Full)
        } else {
            None
        };
        match refusal {
            Some(refusal) => {
                self.refused += 1;
                Err(refusal)
            }
            None => {
                entry.open += 1;
                self.open += 1;
                Ok(())
            }
        }
    }

    pub fn release(&mut self, key: Key) {
        if let Some(entry) = self.by_address.get_mut(&key) {
            if entry.open > 0 {
                entry.open -= 1;
                self.open -= 1;
            }
        }
    }

    /// Drops the addresses with nothing open and no attempt for a minute, so that the table
    /// does not grow with every address ever seen.
    pub fn forget_old(&mut self, now: Instant) {
        self.by_address
            .retain(|_, e| e.open > 0 || now.duration_since(e.minute_start) < MINUTE);
    }

    pub fn open(&self) -> usize {
        self.open
    }

    pub fn refused(&self) -> u64 {
        self.refused
    }

    pub fn addresses(&self) -> usize {
        self.by_address.values().filter(|e| e.open > 0).count()
    }
}
