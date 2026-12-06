//! Synchronous staging for the worker's asynchronous OPFS cover storage.
use gashuu_core::{
    BookFingerprint, BookId, ClearCacheReport, CoreError, DecodedImage, PruneCandidate, PrunePlan,
    PruneReport, ThumbSlot, ThumbStore,
};
use std::{cmp::Ordering, collections::HashMap, sync::Mutex};

/// OPFS File.lastModified milliseconds, including signed zero and NaNs.
#[derive(Debug, Clone, Copy)]
pub struct LastModifiedMs(pub f64);

impl PartialEq for LastModifiedMs {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for LastModifiedMs {}

impl PartialOrd for LastModifiedMs {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for LastModifiedMs {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Build the shared eviction plan from an OPFS directory listing.
pub fn cover_prune_plan(
    files: Vec<(String, u64, f64)>,
    max_bytes: u64,
) -> PrunePlan<String, LastModifiedMs> {
    let candidates = files
        .into_iter()
        .map(|(name, size, time)| PruneCandidate {
            name,
            size,
            modified: LastModifiedMs(time),
        })
        .collect();
    PrunePlan::new(candidates, max_bytes)
}

#[derive(Default)]
struct Staged {
    reads: HashMap<String, Vec<u8>>,
    writes: Vec<(String, Vec<u8>)>,
    removals: Vec<String>,
    clear: bool,
}

/// A cover-only `ThumbStore` that stages OPFS reads and writes so the async glue
/// can perform them around a synchronous dispatcher call.
#[derive(Default)]
pub struct StagedCoverStore(Mutex<Staged>);

impl StagedCoverStore {
    /// Stages encoded bytes read from OPFS for the named cover.
    pub fn preload(&self, name: String, bytes: Vec<u8>) {
        self.0.lock().unwrap().reads.insert(name, bytes);
    }

    /// Drops the staged read for the named cover.
    pub fn forget(&self, name: &str) {
        self.0.lock().unwrap().reads.remove(name);
    }

    /// Drains the queued cover file writes.
    pub fn take_writes(&self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.0.lock().unwrap().writes)
    }

    /// Drains the names of cover files queued for removal.
    pub fn take_removals(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().removals)
    }

    /// Returns and resets the pending cache-clear flag.
    pub fn take_clear(&self) -> bool {
        std::mem::take(&mut self.0.lock().unwrap().clear)
    }
}

impl ThumbStore for StagedCoverStore {
    fn fingerprint(&self, id: &BookId) -> BookFingerprint {
        BookFingerprint::of_id(id)
    }

    fn get(&self, fp: BookFingerprint, slot: ThumbSlot, side: u32) -> Option<DecodedImage> {
        if slot != ThumbSlot::Cover {
            return None;
        }
        self.0
            .lock()
            .unwrap()
            .reads
            .get(&ThumbSlot::Cover.file_name(fp, side))
            .and_then(|bytes| gashuu_core::decode(bytes).ok())
    }

    fn put(
        &self,
        fp: BookFingerprint,
        slot: ThumbSlot,
        side: u32,
        img: &DecodedImage,
    ) -> Result<(), CoreError> {
        if slot == ThumbSlot::Cover {
            self.0.lock().unwrap().writes.push((
                ThumbSlot::Cover.file_name(fp, side),
                gashuu_core::encode_qoi(img)?,
            ));
        }
        Ok(())
    }

    fn purge_cover(&self, fp: BookFingerprint, sides: &[u32]) -> usize {
        let mut state = self.0.lock().unwrap();
        for side in sides {
            let name = ThumbSlot::Cover.file_name(fp, *side);
            state.reads.remove(&name);
            state.writes.retain(|(n, _)| n != &name);
            state.removals.push(name);
        }
        sides.len()
    }

    fn purge_pages(&self, _: BookFingerprint, _: &[u32], _: usize) -> usize {
        0
    }

    fn clear(&self) -> ClearCacheReport {
        let mut state = self.0.lock().unwrap();
        state.reads.clear();
        state.writes.clear();
        state.removals.clear();
        state.clear = true;
        ClearCacheReport::default()
    }

    fn prune(&self, _: u64) -> PruneReport {
        PruneReport::default()
    }
}
