//! Content fingerprints and retention policy for browser-owned book files.

use gashuu_core::BookId;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::wire_error::WireError;

/// Index readable keys, skipping directories whose content could not be sampled.
pub fn index_stored_key(
    index: &mut HashMap<ContentKey, BookId>,
    id: BookId,
    key: Result<ContentKey, WireError>,
) {
    if let Ok(key) = key {
        index.entry(key).or_insert(id);
    }
}

/// Maximum sample size in bytes at each end of a book file (1 MiB).
const SAMPLE_BYTES: u64 = 1 << 20;

/// Retention window for recently modified book files (one hour in milliseconds).
const RECENT_WINDOW_MS: f64 = 3_600_000.;

/// SHA-256 of the little-endian size and head and tail samples, in lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentKey(String);

impl ContentKey {
    pub fn of_samples(size: u64, head: &[u8], tail: &[u8]) -> Self {
        let digest = Sha256::new()
            .chain_update(size.to_le_bytes())
            .chain_update(head)
            .chain_update(tail)
            .finalize();
        Self(gashuu_core::lower_hex(&digest))
    }

    pub fn parse(text: &str) -> Option<Self> {
        (text.len() == 64
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Return the byte ranges sampled from the beginning and end of the file.
pub fn head_tail_ranges(size: u64) -> (Range<u64>, Range<u64>) {
    let n = size.min(SAMPLE_BYTES);
    (0..n, size - n..size)
}

/// Check whether the modification is within the retention window when a clock is supplied.
pub fn is_recent(last_modified_ms: f64, now_ms: Option<f64>) -> bool {
    now_ms.is_some_and(|now| now - last_modified_ms < RECENT_WINDOW_MS)
}

/// Incrementally collect retained IDs as the worker visits each directory.
#[derive(Default)]
pub struct SweepInventory {
    pub present: Vec<BookId>,
    pub skipped_recent: u32,
    pub skipped_locked: u32,
}

impl SweepInventory {
    pub fn should_delete(
        &mut self,
        id: Option<&BookId>,
        modified: Option<f64>,
        keep: &HashSet<BookId>,
        now_ms: Option<f64>,
    ) -> bool {
        if !id.is_some_and(|id| keep.contains(id)) {
            // A directory without a timestamp may belong to an import still creating its file.
            if !now_ms.is_some_and(|now| modified.is_none_or(|time| is_recent(time, Some(now)))) {
                return true;
            }
            self.skipped_recent += 1;
        }
        self.present.extend(id.cloned());
        false
    }

    pub fn locked(&mut self, id: Option<BookId>) {
        self.skipped_locked += 1;
        self.present.extend(id);
    }
}
