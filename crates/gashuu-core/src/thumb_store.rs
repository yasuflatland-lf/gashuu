//! Book fingerprints and persistent storage for covers and strip thumbnails.

use crate::{BookId, CoreError, DecodedImage};
use std::path::Path;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Metadata that changes when a book file's content changes, read without opening it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentStamp {
    modified_secs: i64,
    modified_nanos: u32,
    len: u64,
}

impl ContentStamp {
    /// A missing or unreadable file.
    pub const UNKNOWN: Self = Self::new(0, 0, 0);

    pub const fn new(modified_secs: i64, modified_nanos: u32, len: u64) -> Self {
        Self {
            modified_secs,
            modified_nanos,
            len,
        }
    }
}

/// Identity of one version of a book for thumbnail naming.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BookFingerprint {
    book: u64,
    version: Option<u64>,
}

impl BookFingerprint {
    /// A mutable desktop file: path hash plus content stamp.
    pub fn of_path(path: &Path, stamp: ContentStamp) -> Self {
        let book = Self::path_hash(path);
        let version = fnv1a(book, &stamp.modified_secs.to_le_bytes());
        let version = fnv1a(version, &stamp.modified_nanos.to_le_bytes());
        let version = fnv1a(version, &stamp.len.to_le_bytes());
        Self {
            book,
            version: Some(version),
        }
    }

    /// An immutable book identified by its UTF-8 ID.
    pub fn of_id(id: &BookId) -> Self {
        Self {
            book: fnv1a(FNV_OFFSET_BASIS, id.as_str().as_bytes()),
            version: None,
        }
    }

    /// File-name prefix shared by every desktop thumbnail of the book at `path`.
    pub fn path_prefix(path: &Path) -> String {
        format!("{:016x}-", Self::path_hash(path))
    }

    fn path_hash(path: &Path) -> u64 {
        fnv1a(FNV_OFFSET_BASIS, path.as_os_str().as_encoded_bytes())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThumbSlot {
    Cover,
    Page(usize),
}

/// File extension of every stored thumbnail.
pub const THUMB_FILE_EXTENSION: &str = "qoi";

impl ThumbSlot {
    /// Persistent file name shared by desktop and browser thumbnail stores.
    pub fn file_name(self, fp: BookFingerprint, max_side: u32) -> String {
        let mut entry = fnv1a(fp.version.unwrap_or(fp.book), &max_side.to_le_bytes());
        if let Self::Page(index) = self {
            entry = fnv1a(entry, &(index as u64).to_le_bytes());
        }
        match fp.version {
            Some(_) => format!("{:016x}-{entry:016x}.{THUMB_FILE_EXTENSION}", fp.book),
            None => format!("{entry:016x}.{THUMB_FILE_EXTENSION}"),
        }
    }
}

/// One stored file considered for eviction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneCandidate<N, T> {
    pub name: N,
    pub size: u64,
    pub modified: T,
}

/// Evicts the oldest files first, breaking ties by name. Only successful
/// removals reduce the retained total.
pub struct PrunePlan<N, T> {
    candidates: std::vec::IntoIter<PruneCandidate<N, T>>,
    retained: u128,
    max_bytes: u64,
}

impl<N: Ord, T: Ord> PrunePlan<N, T> {
    pub fn new(mut candidates: Vec<PruneCandidate<N, T>>, max_bytes: u64) -> Self {
        let retained = candidates.iter().map(|f| u128::from(f.size)).sum();
        candidates.sort_by(|a, b| {
            a.modified
                .cmp(&b.modified)
                .then_with(|| a.name.cmp(&b.name))
        });
        Self {
            candidates: candidates.into_iter(),
            retained,
            max_bytes,
        }
    }

    /// Next file to remove while over budget, or None when candidates run out.
    pub fn next_victim(&mut self) -> Option<PruneCandidate<N, T>> {
        if self.retained <= u128::from(self.max_bytes) {
            return None;
        }
        self.candidates.next()
    }

    /// Report the size of a victim successfully removed.
    pub fn removed(&mut self, size: u64) {
        self.retained -= u128::from(size);
    }

    /// Size of surviving files, saturating at the largest representable count.
    pub fn retained_bytes(&self) -> u64 {
        u64::try_from(self.retained).unwrap_or(u64::MAX)
    }
}

/// Result of one [`ThumbStore::clear`] sweep. The cache is best-effort:
/// these counts describe entries actually unlinked, not merely discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearCacheReport {
    /// Cache-owned files actually unlinked by the clear operation.
    pub removed_files: usize,
    /// Sum of the unlinked files' sizes, in bytes.
    pub removed_bytes: u64,
}

/// Result of one [`ThumbStore::prune`] sweep. A named struct (not a tuple)
/// so call sites read; the caller (UI) logs these — core stays log-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PruneReport {
    /// Files actually unlinked by the sweep.
    pub removed_files: usize,
    /// Sum of the unlinked files' sizes, in bytes.
    pub removed_bytes: u64,
    /// Post-sweep total of the surviving `*.qoi` payload, in bytes — lets the
    /// caller log "under the cap" without re-scanning the directory.
    pub retained_bytes: u64,
}

/// Best-effort persistent thumbnail storage. Implementations handle failures
/// without panicking. Reads miss on any failure and cleanup counts only files
/// actually removed.
pub trait ThumbStore: Send + Sync {
    /// Resolve the book's current version, including its content stamp on desktop.
    fn fingerprint(&self, id: &BookId) -> BookFingerprint;
    fn get(&self, fp: BookFingerprint, slot: ThumbSlot, max_side: u32) -> Option<DecodedImage>;
    fn put(
        &self,
        fp: BookFingerprint,
        slot: ThumbSlot,
        max_side: u32,
        img: &DecodedImage,
    ) -> Result<(), CoreError>;
    /// Remove every stored thumbnail (cover and strip, every size, every content stamp)
    /// of `id`. Returns the number of files this call removed. A store that defers
    /// removal returns 0.
    fn purge_book(&self, id: &BookId) -> usize;
    fn clear(&self) -> ClearCacheReport;
    fn prune(&self, max_bytes: u64) -> PruneReport;
}

/// A store for platforms without persistent thumbnail storage.
pub struct NullThumbStore;

impl ThumbStore for NullThumbStore {
    fn fingerprint(&self, id: &BookId) -> BookFingerprint {
        BookFingerprint::of_id(id)
    }

    fn get(&self, _: BookFingerprint, _: ThumbSlot, _: u32) -> Option<DecodedImage> {
        None
    }

    fn put(
        &self,
        _: BookFingerprint,
        _: ThumbSlot,
        _: u32,
        _: &DecodedImage,
    ) -> Result<(), CoreError> {
        Ok(())
    }

    fn purge_book(&self, _: &BookId) -> usize {
        0
    }

    fn clear(&self) -> ClearCacheReport {
        ClearCacheReport::default()
    }

    fn prune(&self, _: u64) -> PruneReport {
        PruneReport::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_names_match_pinned_values() {
        let path = Path::new("/books/a.cbz");
        let fp = BookFingerprint::of_path(path, ContentStamp::new(1_700_000_000, 0, 1234));
        assert_eq!(
            ThumbSlot::Cover.file_name(fp, 512),
            "cf7c8acca41511cf-182539239a286400.qoi"
        );
        assert_eq!(
            ThumbSlot::Page(3).file_name(fp, 160),
            "cf7c8acca41511cf-0d0064725e9eaf55.qoi"
        );
        let larger = BookFingerprint::of_path(path, ContentStamp::new(1_700_000_000, 0, 1235));
        assert_eq!(
            ThumbSlot::Cover.file_name(larger, 512),
            "cf7c8acca41511cf-b5d9b88511e8a7b5.qoi"
        );
        assert_eq!(BookFingerprint::path_prefix(path), "cf7c8acca41511cf-");
    }

    #[test]
    fn desktop_names_pin_negative_mtime_and_max_nanos() {
        let fp = BookFingerprint::of_path(
            Path::new("/本/本.cbz"),
            ContentStamp::new(-19, 999_999_999, 0),
        );
        assert_eq!(
            ThumbSlot::Cover.file_name(fp, 160),
            "de21322fcf20a636-1d7c3aaaa6ba396f.qoi"
        );
        #[cfg(target_pointer_width = "64")]
        assert_eq!(
            ThumbSlot::Page(usize::MAX).file_name(fp, 160),
            "de21322fcf20a636-4c46ea1c2a4301c7.qoi"
        );
    }

    #[test]
    fn browser_cover_name_is_unchanged() {
        let fp = BookFingerprint::of_id(&BookId::new("books/uuid/本.cbz"));
        assert_eq!(ThumbSlot::Cover.file_name(fp, 512), "c608b6ac012007f9.qoi");
        let fp = BookFingerprint::of_id(&BookId::new("immutable:本"));
        assert_eq!(ThumbSlot::Cover.file_name(fp, 160), "5d4bbd182bdd1b5b.qoi");
    }

    #[test]
    fn stamp_parts_each_change_the_name() {
        let path = Path::new("/books/a.cbz");
        let prefix = BookFingerprint::path_prefix(path);
        let original = ThumbSlot::Cover.file_name(
            BookFingerprint::of_path(path, ContentStamp::new(1_700_000_000, 0, 1234)),
            512,
        );
        let original_entry = original.strip_prefix(&prefix).unwrap();
        for stamp in [
            ContentStamp::new(1_700_000_001, 0, 1234),
            ContentStamp::new(1_700_000_000, 1, 1234),
            ContentStamp::new(1_700_000_000, 0, 1235),
        ] {
            let name = ThumbSlot::Cover.file_name(BookFingerprint::of_path(path, stamp), 512);
            assert_ne!(name.strip_prefix(&prefix).unwrap(), original_entry);
        }
    }

    #[test]
    fn cover_and_page_zero_names_are_disjoint() {
        let fp = BookFingerprint::of_path(
            Path::new("/books/a.cbz"),
            ContentStamp::new(1_700_000_000, 0, 1234),
        );
        assert_ne!(
            ThumbSlot::Cover.file_name(fp, 160),
            ThumbSlot::Page(0).file_name(fp, 160)
        );
    }

    fn candidate(name: &str, size: u64, modified: i64) -> PruneCandidate<&str, i64> {
        PruneCandidate {
            name,
            size,
            modified,
        }
    }

    #[test]
    fn prune_plan_removes_oldest_first_until_it_fits() {
        let mut plan = PrunePlan::new(
            vec![
                candidate("b", 40, 2),
                candidate("a", 40, 2),
                candidate("c", 40, 1),
            ],
            50,
        );
        for name in ["c", "a"] {
            let victim = plan.next_victim().unwrap();
            assert_eq!(victim.name, name);
            plan.removed(victim.size);
        }
        assert_eq!(plan.next_victim(), None);
        assert_eq!(plan.retained_bytes(), 40);
    }

    #[test]
    fn prune_plan_skips_a_failed_removal() {
        let mut plan = PrunePlan::new(
            vec![
                candidate("old", 60, 1),
                candidate("mid", 60, 2),
                candidate("new", 60, 3),
            ],
            100,
        );
        assert_eq!(plan.next_victim().unwrap().name, "old");
        for name in ["mid", "new"] {
            let victim = plan.next_victim().unwrap();
            assert_eq!(victim.name, name);
            plan.removed(victim.size);
        }
        assert_eq!(plan.next_victim(), None);
        assert_eq!(plan.retained_bytes(), 60);
    }

    #[test]
    fn prune_plan_handles_u64_max_sizes() {
        let mut plan = PrunePlan::new(
            vec![candidate("old", u64::MAX, 1), candidate("new", u64::MAX, 2)],
            u64::MAX,
        );
        assert_eq!(plan.retained_bytes(), u64::MAX);
        let victim = plan.next_victim().unwrap();
        assert_eq!(victim.name, "old");
        plan.removed(victim.size);
        assert_eq!(plan.next_victim(), None);
        assert_eq!(plan.retained_bytes(), u64::MAX);
    }
}

#[cfg(test)]
mod props {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_prune_plan_removes_minimal_oldest_first_prefix(
            entries in prop::collection::vec(
                (prop_oneof![4 => 0u64..100, 1 => Just(u64::MAX)], prop_oneof![0i64..3, any::<i64>()]),
                0..=12,
            ),
            max_bytes in prop_oneof![0u64..400, Just(0), Just(u64::MAX)],
        ) {
            let mut files: Vec<_> = entries.into_iter().zip((0..12).rev())
                .map(|((size, modified), name)| PruneCandidate { name, size, modified }).collect();
            let mut plan = PrunePlan::new(files.clone(), max_bytes);
            files.sort_by_key(|f| (f.modified, f.name));
            let mut removed = Vec::new();
            while let Some(victim) = plan.next_victim() {
                plan.removed(victim.size);
                removed.push(victim);
            }
            prop_assert!(files.starts_with(&removed));
            let remaining: u128 = files[removed.len()..].iter().map(|f| u128::from(f.size)).sum();
            prop_assert!(remaining <= u128::from(max_bytes));
            prop_assert_eq!(u128::from(plan.retained_bytes()), remaining);
            if let Some(last) = removed.last() {
                prop_assert!(remaining + u128::from(last.size) > u128::from(max_bytes));
            }
        }
    }
}
