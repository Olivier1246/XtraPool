//! The proof-of-work engine: the Covenant Standard project's own RandomX (`cvn-randomx`),
//! with the key's programs made the way the network makes them at each height
//! (`cvn-core`), and run as the processor's own code where the system gives memory for
//! that. The answers are the same either way; the second way takes less than half the time.

use cvn_core::network::Network;
use cvn_randomx::{Maker, Runnable, Settings, Verifier};
use std::sync::Arc;

pub struct Engine {
    verifier: Verifier,
    network: Network,
}

impl Engine {
    /// The engine of a network, by the name the node gives it. A network this copy of the
    /// project's sources does not know is refused: its rules are not known either.
    pub fn for_network(name: &str) -> Result<Engine, String> {
        let network = Network::named(name).map_err(|_| format!("the network '{name}' is not known to the Covenant Standard sources this pool was built with: install the pool again for the node's version"))?;
        Ok(Engine { verifier: Verifier::new(Settings::cvn()).with_runnable_memory(Arc::new(runnable_memory)), network })
    }

    fn maker(&self, height: u64) -> Maker {
        if self.network.randomx_is_published_at(i64::try_from(height).unwrap_or(i64::MAX)) {
            Maker::Published
        } else {
            Maker::AsGo
        }
    }

    /// The hash a block at `height` is judged by, for its mining blob under its key.
    pub fn hash(&self, height: u64, key: &[u8], blob: &[u8]) -> Option<[u8; 32]> {
        let maker = self.maker(height);
        self.verifier.hash_quick_as(maker, key, blob).or_else(|| self.verifier.hash_as(maker, key, blob))
    }

    /// Makes the memory of a key ahead of the first share under it.
    pub fn make_ready(&self, height: u64, key: &[u8]) {
        if !self.verifier.holds(key) {
            self.verifier.make_ready_as(self.maker(height), key);
        }
    }

    /// Whether the system gave memory to run the programs as the processor's own code.
    pub fn runs_own_code(&self, height: u64, key: &[u8]) -> bool {
        self.verifier.makes_code_for(key).unwrap_or(false) && self.verifier.hash_quick_as(self.maker(height), key, &[0u8; 43]).is_some()
    }
}

/// Memory that is written, then changed over to be run: never both at once.
struct ChangedOver {
    at: *mut u8,
    bytes: usize,
}

// SAFETY: the memory belongs to this value alone and goes where it goes.
unsafe impl Send for ChangedOver {}
unsafe impl Sync for ChangedOver {}

// SAFETY: after `hold` has said yes, `start` is the beginning of memory the processor may
// run, holding exactly the bytes given, which nothing writes to again: it is no longer
// writable, and only `hold` makes it so, before it writes.
unsafe impl Runnable for ChangedOver {
    fn hold(&mut self, code: &[u8]) -> bool {
        if code.len() > self.bytes {
            return false;
        }
        // SAFETY: `at` is `bytes` of memory this value was given by the system and still holds.
        unsafe {
            if libc::mprotect(self.at.cast(), self.bytes, libc::PROT_READ | libc::PROT_WRITE) != 0 {
                return false;
            }
            std::ptr::copy_nonoverlapping(code.as_ptr(), self.at, code.len());
            libc::mprotect(self.at.cast(), self.bytes, libc::PROT_READ | libc::PROT_EXEC) == 0
        }
    }

    fn start(&self) -> *const u8 {
        self.at
    }
}

impl Drop for ChangedOver {
    fn drop(&mut self) {
        // SAFETY: the memory is this value's, and nothing runs in it once the value goes.
        unsafe {
            libc::munmap(self.at.cast(), self.bytes);
        }
    }
}

fn runnable_memory(bytes: usize) -> Option<Box<dyn Runnable>> {
    if bytes == 0 || !cfg!(target_arch = "x86_64") {
        return None;
    }
    // SAFETY: the system is asked for new memory of its own choosing, belonging to no file.
    let at = unsafe { libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0) };
    if at == libc::MAP_FAILED {
        return None;
    }
    Some(Box::new(ChangedOver { at: at.cast(), bytes }))
}
