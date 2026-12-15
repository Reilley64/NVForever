//! [design] Opt-in full-block BSA timings. Loose files and prefix reads are
//! excluded: prefix inflation is interleaved with I/O. These are sums across
//! workers, not critical-path or physical disk times. Compare cold/warm routes.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Totals {
    blocks: AtomicU64,
    bytes: AtomicU64,
    queued_ns: AtomicU64,
    read_ns: AtomicU64,
    slow_reads: AtomicU64,
    decode_ns: AtomicU64,
}

static TOTALS: LazyLock<Option<Totals>> = LazyLock::new(|| {
    std::env::var("NVF_ARCHIVE_TIMING").is_ok_and(|v| v.trim() == "1").then(Totals::default)
});

/// Process totals for successfully read whole archive blocks. A block rejected
/// by a decoded-size limit still cost its read but has no decode time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArchiveStats {
    pub blocks: u64,
    pub bytes: u64,
    /// Waiting for the cursor lock, zero with positional reads.
    pub queued_ns: u64,
    /// Stored-block allocation and read, including any page-cache misses.
    pub read_ns: u64,
    /// Reads taking at least one millisecond, excluding cursor wait.
    pub slow_reads: u64,
    /// Decode attempts (inflate or copy), including failures.
    pub decode_ns: u64,
}

impl ArchiveStats {
    pub fn since(self, before: Self) -> Self {
        Self {
            blocks: self.blocks.saturating_sub(before.blocks),
            bytes: self.bytes.saturating_sub(before.bytes),
            queued_ns: self.queued_ns.saturating_sub(before.queued_ns),
            read_ns: self.read_ns.saturating_sub(before.read_ns),
            slow_reads: self.slow_reads.saturating_sub(before.slow_reads),
            decode_ns: self.decode_ns.saturating_sub(before.decode_ns),
        }
    }
}

impl Totals {
    fn read(&self, bytes: u32, queued: Duration, read: Duration) {
        self.blocks.fetch_add(1, Relaxed);
        self.bytes.fetch_add(u64::from(bytes), Relaxed);
        self.queued_ns.fetch_add(queued.as_nanos() as u64, Relaxed);
        self.read_ns.fetch_add(read.as_nanos() as u64, Relaxed);
        if read >= Duration::from_millis(1) {
            self.slow_reads.fetch_add(1, Relaxed);
        }
    }

    fn snapshot(&self) -> ArchiveStats {
        ArchiveStats {
            blocks: self.blocks.load(Relaxed),
            bytes: self.bytes.load(Relaxed),
            queued_ns: self.queued_ns.load(Relaxed),
            read_ns: self.read_ns.load(Relaxed),
            slow_reads: self.slow_reads.load(Relaxed),
            decode_ns: self.decode_ns.load(Relaxed),
        }
    }
}

/// A non-destructive snapshot when `NVF_ARCHIVE_TIMING=1`. A concurrent
/// operation may straddle two snapshots; the sums are independent counters.
pub fn archive_stats() -> Option<ArchiveStats> {
    TOTALS.as_ref().map(Totals::snapshot)
}

pub(super) fn read(bytes: u32, queued: Duration, read: Duration) {
    if let Some(stats) = TOTALS.as_ref() {
        stats.read(bytes, queued, read);
    }
}

pub(super) fn decode<T>(decode: impl FnOnce() -> T) -> T {
    let Some(stats) = TOTALS.as_ref() else { return decode() };
    let start = Instant::now();
    let result = decode();
    stats.decode_ns.fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_read_from_queue_and_decode_without_draining_totals() {
        let stats = Totals::default();
        stats.read(1, Duration::ZERO, Duration::from_millis(5));
        let before = stats.snapshot();
        stats.read(10, Duration::from_millis(4), Duration::from_micros(999));
        stats.read(20, Duration::ZERO, Duration::from_millis(1));
        stats.decode_ns.fetch_add(3_000_000, Relaxed);
        assert_eq!(stats.snapshot().since(before), ArchiveStats {
            blocks: 2, bytes: 30, queued_ns: 4_000_000, read_ns: 1_999_000, slow_reads: 1, decode_ns: 3_000_000,
        });
        assert_eq!(stats.snapshot().blocks, 3);
    }
}
