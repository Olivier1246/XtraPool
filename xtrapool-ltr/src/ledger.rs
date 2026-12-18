//! What ltr-pool writes in its ledger, and what this service keeps of it.
//!
//! The ledger is a file of JSON lines, of two kinds (read on ltr-pool 0.1.1):
//!   {"share":{"address":"lt1…","work":"16384"}}
//!   {"block":{"finder":"lt1…","hash":"…","height":5868,"payouts":[{"address":"lt1…","units":495000000}],"reward":500000000,"time":1797580312}}
//! A share carries no time and no worker name. This service dates each share when it sees
//! it appended, which is the only way to tell how fast one address is mining.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub const DAY: u64 = 86_400;
/// Width of one bucket of dated shares.
pub const BUCKET: u64 = 60;

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub height: u64,
    pub hash: String,
    pub time: u64,
    pub reward: u64,
    pub finder: String,
    pub payouts: Vec<(String, u64)>,
}

#[derive(Debug, PartialEq)]
pub enum Line {
    Share { address: String, work: f64 },
    Block(Block),
    Other,
}

/// A miner's address as ltr-pool accepts them: Bech32m, lower case. Only the shape is
/// checked here; it is what the public route lets through.
pub fn valid_address(text: &str) -> bool {
    (8..=120).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn number(value: &serde_json::Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
}

pub fn parse_line(line: &str) -> Line {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Line::Other;
    };
    if let Some(share) = value.get("share") {
        let address = share.get("address").and_then(|a| a.as_str()).unwrap_or("");
        // Work is a decimal string and can exceed 64 bits on paper; a float is enough for a rate.
        let work = match share.get("work") {
            Some(serde_json::Value::String(s)) => s.parse::<f64>().ok(),
            Some(other) => other.as_f64(),
            None => None,
        };
        return match work {
            Some(work) if valid_address(address) && work.is_finite() && work > 0.0 => Line::Share {
                address: address.to_string(),
                work,
            },
            _ => Line::Other,
        };
    }
    if let Some(block) = value.get("block") {
        let text = |key: &str| {
            block
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let (Some(height), Some(time)) = (
            block.get("height").and_then(number),
            block.get("time").and_then(number),
        ) else {
            return Line::Other;
        };
        let hash = text("hash");
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Line::Other;
        }
        let payouts = block
            .get("payouts")
            .and_then(|p| p.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|p| {
                        let address = p.get("address")?.as_str()?;
                        let units = number(p.get("units")?)?;
                        valid_address(address).then(|| (address.to_string(), units))
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Line::Block(Block {
            height,
            hash: hash.to_ascii_lowercase(),
            time,
            reward: block.get("reward").and_then(number).unwrap_or(0),
            finder: text("finder"),
            payouts,
        });
    }
    Line::Other
}

/// Dated shares of one address: work and number of shares per minute, 24 hours kept.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Dated {
    /// Start of the minute (Unix time) -> (work, shares).
    pub buckets: BTreeMap<u64, (f64, u32)>,
    pub last_share: u64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Shares {
    /// When this service began to date shares: nothing is known before.
    pub since: u64,
    pub by_address: HashMap<String, Dated>,
}

impl Shares {
    pub fn add(&mut self, address: &str, work: f64, now: u64) {
        if self.since == 0 {
            self.since = now;
        }
        let dated = self.by_address.entry(address.to_string()).or_default();
        let bucket = dated.buckets.entry(now - now % BUCKET).or_insert((0.0, 0));
        bucket.0 += work;
        bucket.1 = bucket.1.saturating_add(1);
        dated.last_share = now;
    }

    /// Drops what is older than 24 hours, and the addresses left with nothing.
    pub fn prune(&mut self, now: u64) {
        let oldest = now.saturating_sub(DAY + BUCKET);
        for dated in self.by_address.values_mut() {
            dated.buckets = dated.buckets.split_off(&oldest);
        }
        self.by_address.retain(|_, dated| !dated.buckets.is_empty());
    }

    /// Work and shares of an address over the last `window` seconds.
    pub fn total(&self, address: &str, window: u64, now: u64) -> (f64, u64) {
        let from = now.saturating_sub(window);
        self.by_address.get(address).map_or((0.0, 0), |dated| {
            dated
                .buckets
                .range(from - from % BUCKET..)
                .fold((0.0, 0), |sum, (_, b)| {
                    (sum.0 + b.0, sum.1 + u64::from(b.1))
                })
        })
    }

    /// Estimated hashes per second over the last `window` seconds. The work of a share is
    /// the number of hashes it stands for on average. While this service has watched for
    /// less than the window, the time it has watched is used instead (one minute at least).
    pub fn hashrate(&self, address: &str, window: u64, now: u64) -> f64 {
        let watched = now.saturating_sub(self.since).max(BUCKET);
        self.total(address, window, now).0 / window.min(watched) as f64
    }

    /// One point per `step` seconds over the last 24 hours, oldest first: (start, hashes per second).
    pub fn series(&self, address: &str, step: u64, now: u64) -> Vec<(u64, f64)> {
        let end = now - now % step + step;
        let start = end - DAY;
        let mut points: Vec<(u64, f64)> =
            (0..DAY / step).map(|i| (start + i * step, 0.0)).collect();
        if let Some(dated) = self.by_address.get(address) {
            for (&minute, bucket) in dated.buckets.range(start..end) {
                points[((minute - start) / step) as usize].1 += bucket.0 / step as f64;
            }
        }
        points
    }
}

/// Follows the ledger file: every call returns the lines appended since the previous one.
#[derive(Debug, Default)]
pub struct Follower {
    offset: u64,
    inode: u64,
    started: bool,
}

pub struct Read {
    /// True when the file was read from its first byte (first call, or ltr-pool rewrote
    /// it at a restart): its shares are then old ones, of unknown date.
    pub from_start: bool,
    pub lines: Vec<String>,
}

impl Follower {
    pub fn poll(&mut self, path: &std::path::Path) -> std::io::Result<Read> {
        use std::io::{Read as _, Seek, SeekFrom};
        use std::os::unix::fs::MetadataExt;
        let mut file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        let from_start = !self.started || meta.ino() != self.inode || meta.len() < self.offset;
        if from_start {
            self.offset = 0;
            self.inode = meta.ino();
            self.started = true;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(meta.len().saturating_sub(self.offset))
            .read_to_end(&mut bytes)?;
        // Only whole lines: a line being written is read at the next call.
        let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        self.offset += whole as u64;
        let lines = String::from_utf8_lossy(&bytes[..whole])
            .lines()
            .map(str::to_string)
            .collect();
        Ok(Read { from_start, lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "rlt1pn4er3fc0kearcy393kyajyqzj507pzkn34cskzgsjy9qecegwd4q8rvsmj";

    #[test]
    fn parses_the_two_kinds_of_lines_of_ltr_pool() {
        let share = format!(r#"{{"share":{{"address":"{A}","work":"16384"}}}}"#);
        assert_eq!(
            parse_line(&share),
            Line::Share {
                address: A.into(),
                work: 16384.0
            }
        );
        let block = format!(
            r#"{{"block":{{"finder":"{A}","hash":"302e9bfdb44674af79aa5922b233acc55901e8f6043d0f71448e17ca7c16b56c","height":291,"payouts":[{{"address":"{A}","units":4950000000}},{{"address":"rlt1ps6zhumth2t20xc848feltk6h099tg7k3y3q7cf5qsumkpp0xvjmsu2p2rw","units":50000000}}],"reward":5000000000,"time":1797582345}}}}"#
        );
        let Line::Block(b) = parse_line(&block) else {
            panic!("not a block")
        };
        assert_eq!(
            (b.height, b.time, b.reward, b.payouts.len()),
            (291, 1797582345, 5000000000, 2)
        );
        assert_eq!(b.payouts[0], (A.to_string(), 4950000000));
    }

    #[test]
    fn ignores_what_it_does_not_know() {
        for line in [
            "",
            "not json",
            "{}",
            r#"{"share":{"address":"<b>","work":"2"}}"#,
            r#"{"share":{"address":"lt1pabcdefgh","work":"-1"}}"#,
            r#"{"block":{"hash":"zz","height":1,"time":1}}"#,
            r#"{"dry_run":{}}"#,
        ] {
            assert_eq!(parse_line(line), Line::Other, "{line}");
        }
    }

    #[test]
    fn address_shape() {
        assert!(valid_address(A));
        for bad in [
            "",
            "short",
            "LT1PABCDEFGH",
            "lt1p/../etc",
            "lt1p abc defg",
            &"a".repeat(121),
        ] {
            assert!(!valid_address(bad), "{bad}");
        }
    }

    #[test]
    fn hashrate_is_work_over_time() {
        let mut shares = Shares::default();
        let start = 1_000_000_020;
        shares.add(A, 6000.0, start); // the service begins here
        let now = start + 3600;
        for i in 0..10 {
            shares.add(A, 1200.0, now - 590 + i * 59);
        }
        assert_eq!(shares.hashrate(A, 600, now), 12000.0 / 600.0);
        assert_eq!(shares.total(A, 3600, now), (18000.0, 11));
        assert_eq!(shares.hashrate("lt1punknownaddress", 600, now), 0.0);
        assert_eq!(shares.by_address[A].last_share, now - 590 + 9 * 59);
    }

    #[test]
    fn a_young_service_divides_by_the_time_it_has_watched() {
        let mut shares = Shares::default();
        shares.add(A, 3000.0, 5_000_000);
        shares.add(A, 3000.0, 5_000_100);
        // Watched for 120 seconds only: 6000 hashes in 120 s, not in 3600 s.
        assert_eq!(shares.hashrate(A, 3600, 5_000_120), 50.0);
    }

    #[test]
    fn prune_keeps_24_hours() {
        let mut shares = Shares::default();
        let now = 2_000_000_000;
        shares.add(A, 1.0, now - 2 * DAY);
        shares.add("lt1poldminer00", 1.0, now - 2 * DAY);
        shares.add(A, 1.0, now - 100);
        shares.prune(now);
        assert_eq!(shares.by_address.len(), 1);
        assert_eq!(shares.by_address[A].buckets.len(), 1);
    }

    #[test]
    fn series_has_one_point_per_step() {
        let mut shares = Shares::default();
        let now = 1_800_000_900;
        shares.add(A, 18000.0, now - 10);
        let points = shares.series(A, 1800, now);
        assert_eq!(points.len(), 48);
        assert_eq!(points.last().unwrap().1, 10.0);
        assert!(points[..47].iter().all(|p| p.1 == 0.0));
        assert!(points.windows(2).all(|w| w[1].0 - w[0].0 == 1800));
    }

    #[test]
    fn follower_reads_appended_whole_lines_and_restarts_on_a_rewrite() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("xtrapool-ltr-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ledger.jsonl");
        std::fs::write(&path, "one\ntwo\n").unwrap();
        let mut follower = Follower::default();
        let first = follower.poll(&path).unwrap();
        assert!(first.from_start);
        assert_eq!(first.lines, ["one", "two"]);

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b"three\nfo").unwrap();
        let second = follower.poll(&path).unwrap();
        assert!(!second.from_start);
        assert_eq!(second.lines, ["three"]);
        file.write_all(b"ur\n").unwrap();
        assert_eq!(follower.poll(&path).unwrap().lines, ["four"]);
        assert!(follower.poll(&path).unwrap().lines.is_empty());

        // ltr-pool compacts its ledger at a restart: a new file takes the place.
        let other = dir.join("ledger.new");
        std::fs::write(&other, "one\nfour\n").unwrap();
        std::fs::rename(&other, &path).unwrap();
        let third = follower.poll(&path).unwrap();
        assert!(third.from_start);
        assert_eq!(third.lines, ["one", "four"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
